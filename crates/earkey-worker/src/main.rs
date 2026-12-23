//! Root command and service entry point.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let command = match args.as_slice() {
        [command @ ("run" | "daemon")] => Command::Service(command),
        [
            command @ ("status" | "report" | "enable" | "disable" | "pause" | "resume"
            | "disable-next-boot" | "enable-next-boot" | "clear-latch"),
        ] => Command::Control(command, None, None),
        ["enroll", kind @ ("usb" | "jack")] => Command::Control("enroll", Some(kind), None),
        ["apply", selection] => Command::Control("apply", Some(selection), None),
        ["apply", selection, "enable"] => Command::Control("apply", Some(selection), Some(true)),
        ["apply", selection, "disable"] => Command::Control("apply", Some(selection), Some(false)),
        _ => return usage(),
    };
    run(command)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
enum Command<'a> {
    Service(&'a str),
    /// A root control operation: name, selection or kind, and `enable`/`disable` for `apply`.
    Control(&'a str, Option<&'a str>, Option<bool>),
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: earkey-worker enroll <usb|jack> | status | report | apply <selection> [enable|disable] | enable | disable | pause | resume\n       \
         earkey-worker disable-next-boot | enable-next-boot | clear-latch | daemon | run\n\
         selection: block-all, passthrough, or a comma list of center, volume-up, volume-down, tracks, assistant, call, other"
    );
    ExitCode::from(2)
}

#[cfg(target_os = "android")]
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
extern "C" fn on_terminate(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(target_os = "android")]
fn run(command: Command<'_>) -> ExitCode {
    use earkey_policy::store::Store;
    use earkey_supervisor::process::Lock;
    use std::path::Path;
    use std::time::Duration;

    const LOCK: &str = "/data/adb/earkey_control/supervisor.lock";
    let store_gate = || {
        let store = Store::open().map_err(|error| std::io::Error::other(format!("{error:?}")))?;
        earkey_supervisor::store::read_gate(&store)
    };
    let command = match command {
        Command::Service(command) => command,
        Command::Control(name, selection, enable) => return control(name, selection, enable),
    };
    if command == "daemon" {
        // SAFETY: The handler only stores to an atomic, which is async-signal-safe.
        unsafe {
            libc::signal(
                libc::SIGTERM,
                on_terminate as *const () as libc::sighandler_t,
            )
        };
        let lock = match Lock::acquire(Path::new(LOCK)) {
            Ok(lock) => lock,
            Err(error) => {
                eprintln!("daemon_lock=error:{:?}", error.kind());
                return ExitCode::FAILURE;
            }
        };
        let (store, exe) = match (Store::open(), std::env::current_exe()) {
            (Ok(store), Ok(exe)) => (store, exe),
            _ => {
                eprintln!("daemon=error:storage_or_exe");
                return ExitCode::FAILURE;
            }
        };
        let mut pending = None;
        // SAFETY: This process reaps children only through the adapter.
        let result = unsafe {
            earkey_worker::session::daemon(
                exe,
                vec!["run".into()],
                earkey_worker::session::LIMITS,
                || {
                    let mut gate = earkey_supervisor::store::read_gate(&store)?;
                    gate.paused |= shutting_down();
                    Ok(gate)
                },
                || earkey_supervisor::store::persist_latch(&store),
                &STOP,
                |status, failed| {
                    use earkey_policy::store::Runtime;
                    use earkey_worker::session::{daemon_status, due_failure, failure_status};
                    use std::sync::atomic::Ordering;
                    let _ = store.write_runtime(Runtime::Supervisor, &daemon_status(status));
                    if failed {
                        let worker = store.read_runtime(Runtime::Worker).ok().flatten();
                        let now = std::time::SystemTime::now();
                        pending = Some(failure_status(status, now, worker.as_deref()));
                    }
                    let closing = shutting_down() || STOP.load(Ordering::SeqCst);
                    if let Some(text) = due_failure(&mut pending, status.phase, closing) {
                        let _ = store.write_runtime(Runtime::Failure, &text);
                    }
                },
            )
        };
        drop(lock);
        let _ = std::fs::remove_file(LOCK);
        return match result {
            Ok(earkey_supervisor::Phase::Unsafe(fault)) => {
                eprintln!("daemon=unsafe:{fault:?}");
                ExitCode::FAILURE
            }
            Ok(phase) => {
                eprintln!("daemon=stopped:{phase:?}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("daemon=error:{:?}", error.kind());
                ExitCode::FAILURE
            }
        };
    }
    // SAFETY: The handler only stores to an atomic, which is async-signal-safe.
    unsafe {
        libc::signal(
            libc::SIGTERM,
            on_terminate as *const () as libc::sighandler_t,
        )
    };
    if !store_gate().is_ok_and(|gate| gate == earkey_supervisor::Gate::OPEN) {
        eprintln!("worker_gate=closed");
        return ExitCode::FAILURE;
    }
    let store = match Store::open() {
        Ok(store) => store,
        Err(error) => {
            eprintln!("worker_state=storage:{error:?}");
            return ExitCode::FAILURE;
        }
    };
    let ctx = earkey_worker::run::Context {
        root: Path::new("/"),
        store: &store,
        poll: Duration::from_millis(500),
        readiness: Duration::from_secs(15),
        forward: earkey_worker::session::FORWARD,
    };
    let passed = earkey_worker::run::run(
        &ctx,
        &STOP,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr(),
    );
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Android sets this property once a shutdown or reboot begins.
#[cfg(target_os = "android")]
fn shutting_down() -> bool {
    let mut value = [0; libc::PROP_VALUE_MAX as usize];
    // SAFETY: The name is NUL-terminated and the buffer has the required size.
    unsafe { libc::__system_property_get(c"sys.powerctl".as_ptr(), value.as_mut_ptr()) > 0 }
}

/// Runs one root control operation against the private store.
#[cfg(target_os = "android")]
fn control(name: &str, selection: Option<&str>, enable: Option<bool>) -> ExitCode {
    use earkey_policy::identity::Kind;
    use earkey_policy::store::{RecoveryOperation, Store};
    use earkey_worker::control;
    use earkey_worker::selection::Selection;

    let store = match Store::open() {
        Ok(store) => store,
        Err(error) => {
            println!("{name}=error:storage:{error:?}");
            return ExitCode::FAILURE;
        }
    };
    let result =
        match name {
            "status" => {
                for (key, value) in control::status(&store) {
                    println!("{key}={value}");
                }
                return ExitCode::SUCCESS;
            }
            "report" => {
                let property = |name: &str| {
                    let output = std::process::Command::new("/system/bin/getprop")
                        .arg(name)
                        .output();
                    String::from_utf8(output.ok()?.stdout)
                        .ok()
                        .map(|value| value.trim().to_owned())
                };
                for (key, value) in
                    earkey_worker::report::lines(&store, std::path::Path::new("/"), property)
                {
                    println!("{key}={value}");
                }
                return ExitCode::SUCCESS;
            }
            "enroll" => {
                let kind = if selection == Some("jack") {
                    Kind::Jack
                } else {
                    Kind::Usb
                };
                control::enroll(&store, std::path::Path::new("/"), kind)
                    .map(|ids| format!("enrolled:{}", ids.join(",")))
            }
            "apply" => match selection.and_then(Selection::parse) {
                Some(selection) => control::apply(&store, &selection, enable)
                    .map(|g| format!("saved_generation:{g}")),
                None => return usage(),
            },
            "enable" | "disable" => control::set_enabled(&store, name == "enable")
                .map(|g| format!("saved_generation:{g}")),
            _ => {
                let operation = match name {
                    "pause" => RecoveryOperation::Pause,
                    "resume" => RecoveryOperation::Resume,
                    "disable-next-boot" => RecoveryOperation::DisableNextBoot,
                    "clear-latch" => RecoveryOperation::ClearRestartLimit,
                    _ => RecoveryOperation::EnableNextBoot,
                };
                control::recovery(&store, operation).map(|g| format!("saved_generation:{g}"))
            }
        };
    match result {
        Ok(value) => {
            println!("{name}=ok:{value}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("{name}=error:{error:?}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "android"))]
fn run(command: Command<'_>) -> ExitCode {
    let (Command::Service(name) | Command::Control(name, ..)) = command;
    println!("{name}=android_required");
    ExitCode::FAILURE
}
