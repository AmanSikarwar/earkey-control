//! The supervisor side of the module service.

use crate::forward;
use earkey_supervisor::process::{Adapter, Host};
use earkey_supervisor::{Gate, Limits, Phase, Supervisor};
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

/// Initial production deadlines, chosen from the drill and proxy measurements:
/// Android opened the proxy about 7 s after creation at early boot, pause took
/// 105 ms and the forced-kill path about 1 s on the reference phone.
pub const LIMITS: Limits = Limits {
    start: Duration::from_secs(20),
    progress: Duration::from_secs(1),
    pause: Duration::from_secs(1),
    kill: Duration::from_secs(2),
    restart: Duration::from_secs(5),
};
/// Forwarding bounds inside the worker.
pub const FORWARD: forward::Limits = forward::Limits {
    stall: Duration::from_millis(250),
    session: None,
    tick: Duration::from_millis(100),
};
const TICK: Duration = Duration::from_millis(50);

struct DaemonHost<'a, G, P> {
    gate: G,
    persist: P,
    exe: PathBuf,
    args: Vec<String>,
    stop: &'a AtomicBool,
}

impl<G: FnMut() -> io::Result<Gate>, P: FnMut() -> io::Result<()>> Host for DaemonHost<'_, G, P> {
    fn gate(&mut self) -> io::Result<Gate> {
        let mut gate = (self.gate)()?;
        gate.paused |= self.stop.load(std::sync::atomic::Ordering::SeqCst);
        Ok(gate)
    }

    fn command(&mut self) -> Command {
        let mut command = Command::new(&self.exe);
        command.args(&self.args);
        command
    }

    fn persist_latch(&mut self) -> io::Result<()> {
        (self.persist)()
    }
}

/// `supervisor.status` text for one status snapshot.
pub fn daemon_status(status: &earkey_supervisor::Status) -> String {
    format!(
        "phase={:?}\nfailures={}\nlast_fault={}\n",
        status.phase,
        status.failures,
        status
            .last_fault
            .map_or("none".into(), |fault| format!("{fault:?}"))
    )
}

/// `failure.status` text for a failure at `time`, with the worker's last reported state.
pub fn failure_status(
    status: &earkey_supervisor::Status,
    time: SystemTime,
    worker: Option<&str>,
) -> String {
    format!(
        "time={}\nfault={}\nfailures={}\nworker_state={}\n",
        time.duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs()),
        status
            .last_fault
            .map_or("none".into(), |fault| format!("{fault:?}")),
        status.failures,
        worker
            .and_then(|text| text.lines().find_map(|line| line.strip_prefix("state=")))
            .unwrap_or("none"),
    )
}

/// Takes a failure record once supervision continues after it. A shutdown can
/// end the worker first, and its record is dropped.
pub fn due_failure(pending: &mut Option<String>, phase: Phase, closing: bool) -> Option<String> {
    if matches!(phase, Phase::Stopping { .. } | Phase::WaitingToRestart) {
        return None;
    }
    let shutdown = closing && matches!(phase, Phase::Inactive(_));
    pending.take().filter(|_| !shutdown)
}

/// Unbounded supervision for the module service.
///
/// The restart latch is persisted through `persist_latch`; a failed write is
/// returned so the service stops instead of continuing unlatched. A latch is
/// cleared in the supervisor only after the stored latch has been cleared by
/// the operator. `stop` closes the gate, and the function returns once no
/// worker runs. `status` receives a snapshot on every change, and whether it
/// newly counted a failure, even when the latch write then fails.
///
/// # Safety
/// As for [`Adapter::new`]: nothing else may reap this process's children.
pub unsafe fn daemon(
    exe: PathBuf,
    args: Vec<String>,
    limits: Limits,
    gate: impl FnMut() -> io::Result<Gate>,
    persist_latch: impl FnMut() -> io::Result<()>,
    stop: &AtomicBool,
    mut status: impl FnMut(&earkey_supervisor::Status, bool),
) -> io::Result<Phase> {
    let mut host = DaemonHost {
        gate,
        persist: persist_latch,
        exe,
        args,
        stop,
    };
    let mut supervisor = Supervisor::new(limits)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("{error:?}")))?;
    // SAFETY: Forwarded from the caller's contract.
    let mut adapter = unsafe { Adapter::new() };
    let mut last: Option<earkey_supervisor::Status> = None;
    loop {
        let step = adapter.step(&mut supervisor, &mut host, TICK);
        let snapshot = supervisor.status();
        if last != Some(snapshot) {
            let failures = last.map_or(0, |last| last.failures);
            status(&snapshot, snapshot.failures > failures);
            last = Some(snapshot);
        }
        step?;
        let stopping = stop.load(std::sync::atomic::Ordering::SeqCst);
        match snapshot.phase {
            Phase::Unsafe(_) => return Ok(snapshot.phase),
            Phase::Latched if stopping => return Ok(snapshot.phase),
            Phase::Inactive(_) if stopping => return Ok(snapshot.phase),
            Phase::Latched if host.gate().is_ok_and(|gate| !gate.latched) => {
                supervisor.clear_latch();
            }
            _ => {}
        }
    }
}
