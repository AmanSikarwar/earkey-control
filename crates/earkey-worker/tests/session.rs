#![cfg(any(target_os = "linux", target_os = "android"))]

use earkey_supervisor::{Gate, InactiveReason, Limits, Phase};
use earkey_worker::session::{daemon, daemon_status, due_failure, failure_status};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const STARTED: &str = r"printf '\001\000\000\000\000\000\000\000\000'";
const PROGRESS: &str = r#"n=1; while [ $n -lt 250 ]; do printf "\\002\\$(printf %03o $n)\\000\\000\\000\\000\\000\\000\\000"; n=$((n+1)); sleep 0.05; done"#;

fn sh(script: &str) -> (PathBuf, Vec<String>) {
    ("/bin/sh".into(), vec!["-c".into(), script.into()])
}

const FAST: Limits = Limits {
    start: Duration::from_millis(500),
    progress: Duration::from_millis(300),
    pause: Duration::from_millis(300),
    kill: Duration::from_millis(500),
    restart: Duration::from_millis(50),
};

fn wait(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_running_worker_is_supervised_until_stop() {
    let (exe, args) = sh(&format!("{STARTED}; {PROGRESS}"));
    let stop = AtomicBool::new(false);
    let statuses = Mutex::new(Vec::<String>::new());
    let phase = thread::scope(|scope| {
        let daemon = scope.spawn(|| {
            // SAFETY: This test thread reaps children only through the adapter.
            unsafe {
                daemon(
                    exe,
                    args,
                    FAST,
                    || Ok(Gate::OPEN),
                    || Ok(()),
                    &stop,
                    |s, failed| {
                        assert!(!failed);
                        statuses.lock().unwrap().push(daemon_status(s));
                    },
                )
            }
        });
        wait("running", || {
            statuses
                .lock()
                .unwrap()
                .iter()
                .any(|s| s.starts_with("phase=Running"))
        });
        thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::SeqCst);
        daemon.join().unwrap()
    });
    assert_eq!(
        phase.unwrap(),
        Phase::Inactive(earkey_supervisor::InactiveReason::Paused)
    );
    let statuses = statuses.into_inner().unwrap();
    assert!(
        statuses.iter().all(|s| s.contains("failures=0")),
        "{statuses:?}"
    );
}

#[test]
fn repeated_failures_persist_the_latch_and_clearing_it_restarts() {
    let (exe, args) = sh("exit 1");
    let stop = AtomicBool::new(false);
    let latched = Arc::new(AtomicBool::new(false));
    let writes = AtomicU32::new(0);
    let statuses = Mutex::new(Vec::<String>::new());
    let failed = Mutex::new(Vec::<earkey_supervisor::Status>::new());
    let phase = thread::scope(|scope| {
        let daemon = scope.spawn(|| {
            // SAFETY: As above.
            unsafe {
                daemon(
                    exe,
                    args,
                    FAST,
                    || {
                        Ok(Gate {
                            latched: latched.load(Ordering::SeqCst),
                            ..Gate::OPEN
                        })
                    },
                    || {
                        writes.fetch_add(1, Ordering::SeqCst);
                        latched.store(true, Ordering::SeqCst);
                        Ok(())
                    },
                    &stop,
                    |s, new_failure| {
                        statuses.lock().unwrap().push(daemon_status(s));
                        if new_failure {
                            failed.lock().unwrap().push(*s);
                        }
                    },
                )
            }
        });
        wait("first latch", || writes.load(Ordering::SeqCst) == 1);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(writes.load(Ordering::SeqCst), 1, "no restart while latched");
        latched.store(false, Ordering::SeqCst);
        wait("second latch after clearing", || {
            writes.load(Ordering::SeqCst) == 2
        });
        stop.store(true, Ordering::SeqCst);
        daemon.join().unwrap()
    });
    assert_eq!(phase.unwrap(), Phase::Latched);
    let failed = failed.into_inner().unwrap();
    assert_eq!(
        failed.iter().map(|s| s.failures).collect::<Vec<_>>(),
        [1, 2, 3, 1, 2, 3]
    );
    assert_eq!(
        failure_status(
            &failed[2],
            std::time::UNIX_EPOCH + Duration::from_secs(1_797_834_083),
            Some("state=proxy:PermissionDenied\nactive_generation=0\n"),
        ),
        "time=1797834083\nfault=UnexpectedExit\nfailures=3\nworker_state=proxy:PermissionDenied\n"
    );
    let statuses = statuses.into_inner().unwrap();
    assert!(
        statuses
            .iter()
            .any(|s| s.starts_with("phase=Latched\nfailures=3")),
        "{statuses:?}"
    );
}

#[test]
fn a_failed_latch_write_stops_the_daemon() {
    let (exe, args) = sh("exit 1");
    let stop = AtomicBool::new(false);
    let mut failed = 0;
    // SAFETY: As above.
    let result = unsafe {
        daemon(
            exe,
            args,
            FAST,
            || Ok(Gate::OPEN),
            || Err(io::ErrorKind::PermissionDenied.into()),
            &stop,
            |status, _| failed = status.failures,
        )
    };
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(failed, 3);
}

#[test]
fn a_failure_is_saved_at_the_restart_but_not_during_a_shutdown() {
    let paused = Phase::Inactive(InactiveReason::Paused);
    let mut pending = Some("crash".to_string());
    assert_eq!(
        due_failure(&mut pending, Phase::WaitingToRestart, false),
        None
    );
    assert_eq!(
        due_failure(&mut pending, Phase::Starting, false).as_deref(),
        Some("crash")
    );
    assert_eq!(due_failure(&mut pending, Phase::Running, false), None);

    for (phase, closing) in [
        (paused, false),
        (Phase::Latched, false),
        (Phase::Latched, true),
    ] {
        let mut pending = Some("crash".to_string());
        assert_eq!(
            due_failure(&mut pending, phase, closing).as_deref(),
            Some("crash")
        );
    }

    let mut pending = Some("reboot".to_string());
    assert_eq!(
        due_failure(&mut pending, Phase::WaitingToRestart, true),
        None
    );
    assert_eq!(due_failure(&mut pending, paused, true), None);
    assert_eq!(pending, None);
}
