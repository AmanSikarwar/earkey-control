//! Production worker loop driven by the durable policy.
//!
//! Each enrolled input has its own thread, proxy and grab, so one input that is
//! absent, refused or held cannot stop another from being blocked. An input
//! waits without failing while the policy is disabled or unreadable, it is
//! absent, its layout only works with every button blocked, an allowed key is
//! down at acquisition, or another program holds a grab. It forwards with the
//! policy's blocked groups, returns to waiting on unplug, and reacquires at the
//! next neutral boundary when the saved generation changes. Progress is reported
//! only after every thread has advanced. Only `SIGTERM` (the stop flag) ends the
//! loop successfully; any other session fault ends it with failure so the
//! supervisor counts it.

use crate::device::Opened;
use crate::forward::{self, Counts, End, Tally};
use crate::inventory;
use crate::layout;
use crate::proxy::{Proxy, wait_ready};
use crate::selection::blocked_keys;
use earkey_engine::Fault;
use earkey_policy::identity::{Accessory, Group};
use earkey_policy::policy::{Policy, RecoveryLatch};
use earkey_policy::store::{Runtime, Store};
use earkey_supervisor::process::{progress_frame, started_frame};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const READY_POLL: Duration = Duration::from_millis(50);
/// Shortest time between updates of the blocked-press counts.
const PRESSES_INTERVAL: Duration = Duration::from_secs(5);
const WAITING: &str = "waiting_accessory";

/// Inputs for one worker process.
pub struct Context<'a> {
    pub root: &'a Path,
    pub store: &'a Store,
    /// Wait between passes while inactive, and the policy watch interval.
    pub poll: Duration,
    pub readiness: Duration,
    /// Forwarding bounds; the loop ignores the session limit.
    pub forward: forward::Limits,
}

struct Acquired {
    opened: Opened,
    accessory: Accessory,
    groups: Vec<Group>,
    generation: u64,
}

fn load(store: &Store) -> Result<Policy, String> {
    let enrollments = store
        .enrollments()
        .map_err(|error| format!("enrollments:{error:?}"))?;
    store
        .load(&enrollments)
        .map_err(|error| format!("policy:{error:?}"))
}

/// Why the saved policy blocks nothing at all, if so.
fn inactive(policy: &Policy) -> Option<&'static str> {
    let recovery = policy.recovery();
    if !policy.enabled() {
        Some("disabled")
    } else if recovery.paused || recovery.boot_disabled || recovery.latch != RecoveryLatch::Clear {
        Some("recovery_inactive")
    } else {
        None
    }
}

/// One acquisition attempt for the accessory with this ID, or the state to wait in.
fn acquire(ctx: &Context<'_>, id: &str) -> Result<Acquired, String> {
    let policy = load(ctx.store)?;
    if let Some(state) = inactive(&policy) {
        return Err(state.into());
    }
    let (index, accessory) = (0..policy.profile_count())
        .find_map(|index| {
            let accessory = policy.accessory(index)?;
            (accessory.id() == id).then_some((index, accessory))
        })
        .ok_or("profile_missing")?;
    let (sys, dev) = (ctx.root.join("sys"), ctx.root.join("dev"));
    let nodes =
        inventory::scan(&sys, &dev).map_err(|error| format!("inventory:{:?}", error.kind()))?;
    let candidates: Vec<_> = nodes.iter().map(|node| node.candidate()).collect();
    let target = policy
        .target(index, &candidates)
        .map_err(|error| format!("refused:{error:?}"))?
        .ok_or(WAITING)?;
    let node = nodes
        .iter()
        .find(|node| node.instance == target.instance())
        .ok_or("target_vanished")?;
    let groups = policy.blocked_groups(index);
    if groups.len() < accessory.groups().count() && layout::is_named(ctx.root, node) {
        return Err("needs_block_all".into());
    }
    let opened = Opened::open(&dev, node).map_err(|error| format!("open:{:?}", error.kind()))?;
    let fresh =
        inventory::scan(&sys, &dev).map_err(|error| format!("rescan:{:?}", error.kind()))?;
    let fresh: Vec<_> = fresh.iter().map(|node| node.candidate()).collect();
    match policy.revalidate(&target, &opened.candidate(node), &fresh) {
        Ok(true) => {}
        Ok(false) => return Err("revalidate:mismatch".into()),
        Err(error) => return Err(format!("revalidate:{error:?}")),
    }
    let blocked = blocked_keys(accessory.keys(), &groups);
    if opened
        .pressed_keys()
        .map_err(|error| format!("neutral:{:?}", error.kind()))?
        .iter()
        .any(|key| !blocked.contains(key))
    {
        return Err("not_neutral".into());
    }
    Ok(Acquired {
        opened,
        accessory: accessory.clone(),
        groups,
        generation: policy.generation(),
    })
}

/// `worker.status` text: the state and the generation actually in force (0 when none).
pub fn status_text(state: &str) -> String {
    let active = state
        .strip_prefix("active:generation=")
        .and_then(|rest| rest.split(':').next())
        .unwrap_or("0");
    format!("state={state}\nactive_generation={active}\n")
}

/// What one input is doing.
#[derive(Default)]
struct Input {
    id: String,
    state: String,
    /// Generation in force, and presses read and hidden from Android per blocked group.
    active: Option<(u64, Vec<(Group, u64)>)>,
}

/// The combined state of all inputs, as reported to the supervisor's log and `worker.status`.
struct Board<'a> {
    store: &'a Store,
    report: &'a mut (dyn Write + Send),
    inputs: Vec<Input>,
    /// Reported while no input is known.
    idle: String,
    /// The final state; it hides everything else.
    last: Option<String>,
    state: String,
    text: String,
}

impl Board<'_> {
    fn state(&self) -> String {
        if let Some(last) = &self.last {
            return last.clone();
        }
        let active = || self.inputs.iter().filter_map(|input| input.active.as_ref());
        if let Some(generation) = active().map(|(generation, _)| *generation).min() {
            let blocked: Vec<String> = self
                .presses()
                .iter()
                .map(|(group, _)| format!("{group:?}"))
                .collect();
            return format!(
                "active:generation={generation}:blocked={}",
                blocked.join(",")
            );
        }
        self.inputs
            .iter()
            .find(|input| input.state != WAITING)
            .or(self.inputs.first())
            .map_or_else(|| self.idle.clone(), |input| input.state.clone())
    }

    /// Hidden presses per group, over all active inputs.
    fn presses(&self) -> Vec<(Group, u64)> {
        Group::ALL
            .into_iter()
            .filter_map(|group| {
                self.inputs
                    .iter()
                    .filter_map(|input| input.active.as_ref())
                    .flat_map(|(_, presses)| presses)
                    .filter(|(other, _)| *other == group)
                    .map(|(_, count)| *count)
                    .reduce(|a, b| a + b)
                    .map(|count| (group, count))
            })
            .collect()
    }

    fn publish(&mut self) {
        let state = self.state();
        let mut text = status_text(&state);
        if self.last.is_none() {
            if self.inputs.len() > 1 {
                for input in &self.inputs {
                    text += &format!("input={}|{}\n", input.state, input.id);
                }
            }
            let presses: Vec<String> = self
                .presses()
                .iter()
                .map(|(group, count)| format!("{group:?}:{count}"))
                .collect();
            if !presses.is_empty() {
                text += &format!("blocked_presses={}\n", presses.join(","));
            }
        }
        if state != self.state {
            let _ = writeln!(self.report, "worker_state={state}");
            self.state = state;
        }
        if text != self.text {
            let _ = self.store.write_runtime(Runtime::Worker, &text);
            self.text = text;
        }
    }
}

struct Shared<'a> {
    ctx: &'a Context<'a>,
    stop: &'a AtomicBool,
    /// The newest saved generation that was readable.
    saved: AtomicU64,
    board: Mutex<Board<'a>>,
}

impl<'a> Shared<'a> {
    fn board(&self) -> MutexGuard<'_, Board<'a>> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn note(&self, index: usize, state: impl Into<String>) {
        let mut board = self.board();
        let input = &mut board.inputs[index];
        input.state = state.into();
        input.active = None;
        board.publish();
    }

    fn note_active(&self, index: usize, generation: u64, presses: Vec<(Group, u64)>) {
        let mut board = self.board();
        let input = &mut board.inputs[index];
        input.state = "active".into();
        input.active = Some((generation, presses));
        board.publish();
    }

    /// Records the state that ends the worker with failure.
    fn fail(&self, state: String) -> bool {
        let mut board = self.board();
        board.last.get_or_insert(state);
        board.publish();
        false
    }

    /// Waits between passes, still advancing `steps`.
    fn pause(&self, steps: &AtomicU64) {
        let end = Instant::now() + self.ctx.poll;
        while !self.stopping() {
            steps.fetch_add(1, Ordering::SeqCst);
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            thread::sleep(left.min(self.ctx.forward.tick));
        }
    }
}

/// Runs until the stop flag ends it or an input has an unrecoverable fault,
/// which also sets the stop flag to end the other inputs.
pub fn run(
    ctx: &Context<'_>,
    stop: &AtomicBool,
    frames: &mut impl Write,
    report: &mut (impl Write + Send),
) -> bool {
    let shared = Shared {
        ctx,
        stop,
        saved: AtomicU64::new(0),
        board: Mutex::new(Board {
            store: ctx.store,
            report,
            inputs: Vec::new(),
            idle: "discovering".into(),
            last: None,
            state: "discovering".into(),
            text: String::new(),
        }),
    };
    if ctx
        .store
        .write_runtime(Runtime::Worker, &status_text("discovering"))
        .is_err()
        || send(frames, &started_frame()).is_err()
    {
        return false;
    }
    let passed = thread::scope(|scope| {
        let mut threads = Vec::new();
        let mut steps: Vec<(Arc<AtomicU64>, u64)> = Vec::new();
        let mut counter = 0u64;
        let mut checked: Option<Instant> = None;
        let mut sent = true;
        while sent
            && !shared.stopping()
            && !threads.iter().any(thread::ScopedJoinHandle::is_finished)
        {
            if checked.is_none_or(|at| at.elapsed() >= ctx.poll) {
                checked = Some(Instant::now());
                for id in unknown_inputs(&shared) {
                    let index = {
                        let mut board = shared.board();
                        board.inputs.push(Input {
                            id: id.clone(),
                            state: "discovering".into(),
                            active: None,
                        });
                        board.inputs.len() - 1
                    };
                    let step = Arc::new(AtomicU64::new(0));
                    steps.push((step.clone(), 0));
                    let shared = &shared;
                    threads.push(scope.spawn(move || drive(shared, index, &id, &step)));
                }
            }
            if all_advanced(&mut steps) {
                counter += 1;
                sent = send(frames, &progress_frame(counter)).is_ok();
            }
            thread::sleep(ctx.forward.tick);
        }
        shared.stop.store(true, Ordering::SeqCst);
        threads.into_iter().fold(sent, |passed, thread| {
            thread.join().unwrap_or(false) && passed
        })
    });
    let mut board = shared.board();
    board
        .last
        .get_or_insert_with(|| if passed { "stopped" } else { "failed" }.into());
    board.publish();
    passed
}

fn send(frames: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    frames.write_all(frame)?;
    frames.flush()
}

/// True once every thread has advanced since the last time this returned true.
fn all_advanced(steps: &mut [(Arc<AtomicU64>, u64)]) -> bool {
    let now: Vec<u64> = steps
        .iter()
        .map(|(step, _)| step.load(Ordering::SeqCst))
        .collect();
    if steps.iter().zip(&now).any(|((_, seen), now)| seen == now) {
        return false;
    }
    for ((_, seen), now) in steps.iter_mut().zip(now) {
        *seen = now;
    }
    true
}

/// Reads the saved policy, and returns the IDs of accessories without a thread.
fn unknown_inputs(shared: &Shared<'_>) -> Vec<String> {
    let policy = load(shared.ctx.store);
    let mut board = shared.board();
    board.idle = match &policy {
        Ok(policy) => inactive(policy).unwrap_or(WAITING).into(),
        Err(error) => error.clone(),
    };
    board.publish();
    let Ok(policy) = policy else {
        return Vec::new();
    };
    shared.saved.store(policy.generation(), Ordering::SeqCst);
    (0..policy.profile_count())
        .filter_map(|index| policy.accessory(index).map(Accessory::id))
        .filter(|id| board.inputs.iter().all(|input| input.id != *id))
        .collect()
}

/// Presses read and hidden from Android in this session, per blocked group.
fn blocked_presses(accessory: &Accessory, groups: &[Group], read: &Counts) -> Vec<(Group, u64)> {
    groups
        .iter()
        .map(|group| {
            let presses = blocked_keys(accessory.keys(), &[*group])
                .into_iter()
                .map(|key| read.presses(key))
                .sum();
            (*group, presses)
        })
        .collect()
}

/// Acquires and forwards one input until the stop flag is set. Returns false on
/// a fault that waiting cannot resolve.
fn drive(shared: &Shared<'_>, index: usize, id: &str, steps: &AtomicU64) -> bool {
    let ctx = shared.ctx;
    let dev = ctx.root.join("dev");
    loop {
        if shared.stopping() {
            return true;
        }
        steps.fetch_add(1, Ordering::SeqCst);
        let acquired = match acquire(ctx, id) {
            Ok(acquired) => acquired,
            Err(waiting) => {
                shared.note(index, waiting);
                shared.pause(steps);
                continue;
            }
        };
        shared.note(index, "discovering");
        let proxy = match Proxy::create(&dev, acquired.opened.input_id, acquired.accessory.keys()) {
            Ok(proxy) => proxy,
            Err(error) => return shared.fail(format!("proxy:{:?}", error.kind())),
        };
        let since = Instant::now();
        let ready = loop {
            match wait_ready(
                &ctx.root.join("sys"),
                &dev,
                &ctx.root.join("proc"),
                &proxy.sysname,
                Duration::ZERO,
            ) {
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut
                        && since.elapsed() < ctx.readiness
                        && !shared.stopping() =>
                {
                    steps.fetch_add(1, Ordering::SeqCst);
                    thread::sleep(READY_POLL);
                }
                result => break result,
            }
        };
        if shared.stopping() {
            continue;
        }
        if let Err(error) = ready {
            shared.note(index, format!("proxy_ready:{:?}", error.kind()));
            shared.pause(steps);
            continue;
        }
        if !load(ctx.store).is_ok_and(|policy| policy.generation() == acquired.generation) {
            continue;
        }
        let mut tally = Tally::default();
        let mut presses = (Instant::now(), None);
        let end = forward::run(
            &acquired.opened,
            &proxy,
            acquired.accessory.keys(),
            &acquired.groups,
            forward::Limits {
                session: None,
                ..ctx.forward
            },
            shared.stop,
            &mut tally,
            |step, read| {
                steps.fetch_add(1, Ordering::SeqCst);
                if step == 1 || presses.0.elapsed() >= PRESSES_INTERVAL {
                    let counts = blocked_presses(&acquired.accessory, &acquired.groups, read);
                    presses.0 = Instant::now();
                    if presses.1.as_ref() != Some(&counts) {
                        shared.note_active(index, acquired.generation, counts.clone());
                        presses.1 = Some(counts);
                    }
                }
                shared.saved.load(Ordering::SeqCst) > acquired.generation
            },
        );
        drop(proxy);
        let _ = writeln!(
            shared.board().report,
            "worker_session=read:{};forwarded:{};cleanup:{}",
            tally.read.summary(),
            tally.forwarded.summary(),
            tally.cleanup_releases
        );
        match end {
            Ok(End::Stopped | End::SessionLimit) => shared.note(index, "discovering"),
            Ok(End::NotNeutral) => shared.note(index, "not_neutral"),
            Ok(End::Fault(Fault::Disconnected | Fault::Read(_))) => {
                shared.note(index, "disconnected")
            }
            Ok(End::Fault(Fault::SyncLost { .. })) => {
                shared.note(index, "resync");
                shared.pause(steps);
            }
            Ok(End::Fault(fault)) => return shared.fail(format!("fault:{fault:?}")),
            Err(error) if error.kind() == io::ErrorKind::ResourceBusy => {
                shared.note(index, "grab_conflict");
                shared.pause(steps);
            }
            Err(error) => return shared.fail(format!("session_error:{:?}", error.kind())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_needs_every_input_to_advance() {
        let mut steps = vec![
            (Arc::new(AtomicU64::new(1)), 0),
            (Arc::new(AtomicU64::new(1)), 0),
        ];
        assert!(all_advanced(&mut steps));
        for _ in 0..5 {
            steps[0].0.fetch_add(1, Ordering::SeqCst);
            assert!(!all_advanced(&mut steps), "a hung input must stop progress");
        }
        steps[1].0.fetch_add(1, Ordering::SeqCst);
        assert!(all_advanced(&mut steps));
        assert!(all_advanced(&mut []));
    }
}
