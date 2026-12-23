//! Production worker loop driven by the durable policy.
//!
//! The loop reports progress on every pass, including while Android has not yet
//! opened the proxy. It waits without failing while the policy is disabled or
//! unreadable, the accessory is absent, its layout only works with every button
//! blocked, an allowed key is down at acquisition, or another program holds a
//! grab. It forwards with the policy's
//! blocked groups, returns to waiting on unplug, and reacquires at the next
//! neutral boundary when the saved generation changes. Only `SIGTERM` (the stop
//! flag) ends it successfully; any other session fault ends it with failure so
//! the supervisor counts it.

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
use std::thread;
use std::time::{Duration, Instant};

const READY_POLL: Duration = Duration::from_millis(50);
/// Shortest time between updates of the blocked-press counts.
const PRESSES_INTERVAL: Duration = Duration::from_secs(5);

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

/// One acquisition attempt, or the state to wait in.
fn acquire(ctx: &Context<'_>) -> Result<Acquired, String> {
    let policy = load(ctx.store)?;
    if !policy.enabled() {
        return Err("disabled".into());
    }
    let recovery = policy.recovery();
    if recovery.paused || recovery.boot_disabled || recovery.latch != RecoveryLatch::Clear {
        return Err("recovery_inactive".into());
    }
    let (sys, dev) = (ctx.root.join("sys"), ctx.root.join("dev"));
    let nodes =
        inventory::scan(&sys, &dev).map_err(|error| format!("inventory:{:?}", error.kind()))?;
    let candidates: Vec<_> = nodes.iter().map(|node| node.candidate()).collect();
    let targets = policy
        .targets(&candidates)
        .map_err(|error| format!("refused:{error:?}"))?;
    // ponytail: the first target only; several enrolled accessories at once is a later case.
    let target = targets
        .first()
        .ok_or_else(|| "waiting_accessory".to_owned())?;
    let index = target.profile_index();
    let accessory = policy
        .accessory(index)
        .ok_or_else(|| "profile_missing".to_owned())?;
    let node = nodes
        .iter()
        .find(|node| node.instance == target.instance())
        .ok_or_else(|| "target_vanished".to_owned())?;
    let groups = policy.blocked_groups(index);
    if groups.len() < accessory.groups().count() && layout::is_named(ctx.root, node) {
        return Err("needs_block_all".into());
    }
    let opened = Opened::open(&dev, node).map_err(|error| format!("open:{:?}", error.kind()))?;
    let fresh =
        inventory::scan(&sys, &dev).map_err(|error| format!("rescan:{:?}", error.kind()))?;
    let fresh: Vec<_> = fresh.iter().map(|node| node.candidate()).collect();
    match policy.revalidate(target, &opened.candidate(node), &fresh) {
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

/// Presses read and hidden from Android in this session, per blocked group.
fn blocked_presses(accessory: &Accessory, groups: &[Group], read: &Counts) -> String {
    let counts: Vec<String> = groups
        .iter()
        .map(|group| {
            let presses: u64 = blocked_keys(accessory.keys(), &[*group])
                .into_iter()
                .map(|key| read.presses(key))
                .sum();
            format!("{group:?}:{presses}")
        })
        .collect();
    format!("blocked_presses={}\n", counts.join(","))
}

/// Runs until the stop flag ends a session or an unrecoverable fault occurs.
pub fn run(
    ctx: &Context<'_>,
    stop: &AtomicBool,
    frames: &mut impl Write,
    report: &mut impl Write,
) -> bool {
    if ctx
        .store
        .write_runtime(Runtime::Worker, &status_text("discovering"))
        .is_err()
        || frames
            .write_all(&started_frame())
            .and_then(|()| frames.flush())
            .is_err()
    {
        return false;
    }
    let active = AtomicU64::new(0);
    let newer_generation = AtomicU64::new(0);
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                thread::sleep(ctx.poll);
                let generation = active.load(Ordering::SeqCst);
                if generation != 0
                    && let Ok(policy) = load(ctx.store)
                    && policy.generation() > generation
                {
                    newer_generation.store(policy.generation(), Ordering::SeqCst);
                }
            }
        });
        let result = pump(ctx, stop, &newer_generation, &active, frames, report);
        done.store(true, Ordering::SeqCst);
        result
    })
}

fn pump(
    ctx: &Context<'_>,
    stop: &AtomicBool,
    newer_generation: &AtomicU64,
    active: &AtomicU64,
    frames: &mut impl Write,
    report: &mut impl Write,
) -> bool {
    let mut counter = 0u64;
    let mut state = "discovering".to_owned();
    let mut note = |report: &mut dyn Write, value: String| {
        if value != state {
            let _ = writeln!(report, "worker_state={value}");
            let _ = ctx
                .store
                .write_runtime(Runtime::Worker, &status_text(&value));
            state = value;
        }
    };
    loop {
        if stop.load(Ordering::SeqCst) {
            note(report, "stopped".into());
            return true;
        }
        counter += 1;
        if frames
            .write_all(&progress_frame(counter))
            .and_then(|()| frames.flush())
            .is_err()
        {
            return false;
        }
        let acquired = match acquire(ctx) {
            Ok(acquired) => acquired,
            Err(waiting) => {
                note(report, waiting);
                thread::sleep(ctx.poll);
                continue;
            }
        };
        note(report, "discovering".into());
        let dev = ctx.root.join("dev");
        let proxy = match Proxy::create(&dev, acquired.opened.input_id, acquired.accessory.keys()) {
            Ok(proxy) => proxy,
            Err(error) => {
                note(report, format!("proxy:{:?}", error.kind()));
                return false;
            }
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
                        && !stop.load(Ordering::SeqCst) =>
                {
                    counter += 1;
                    if frames
                        .write_all(&progress_frame(counter))
                        .and_then(|()| frames.flush())
                        .is_err()
                    {
                        return false;
                    }
                    thread::sleep(READY_POLL);
                }
                result => break result,
            }
        };
        if stop.load(Ordering::SeqCst) {
            continue;
        }
        if let Err(error) = ready {
            note(report, format!("proxy_ready:{:?}", error.kind()));
            thread::sleep(ctx.poll);
            continue;
        }
        if !load(ctx.store).is_ok_and(|policy| policy.generation() == acquired.generation) {
            continue;
        }
        let mut tally = Tally::default();
        let mut in_force = String::new();
        let mut presses = (Instant::now(), String::new());
        let end = forward::run(
            &acquired.opened,
            &proxy,
            acquired.accessory.keys(),
            &acquired.groups,
            forward::Limits {
                session: None,
                ..ctx.forward
            },
            stop,
            &mut tally,
            |step, read| {
                counter += 1;
                let _ = frames
                    .write_all(&progress_frame(counter))
                    .and_then(|()| frames.flush());
                if step == 1 {
                    let groups: Vec<String> =
                        acquired.groups.iter().map(|g| format!("{g:?}")).collect();
                    active.store(acquired.generation, Ordering::SeqCst);
                    in_force = format!(
                        "active:generation={}:blocked={}",
                        acquired.generation,
                        groups.join(",")
                    );
                    note(report, in_force.clone());
                }
                if step == 1 || presses.0.elapsed() >= PRESSES_INTERVAL {
                    presses.0 = Instant::now();
                    let text = blocked_presses(&acquired.accessory, &acquired.groups, read);
                    if text != presses.1 {
                        let _ = ctx
                            .store
                            .write_runtime(Runtime::Worker, &(status_text(&in_force) + &text));
                        presses.1 = text;
                    }
                }
                newer_generation.load(Ordering::SeqCst) > acquired.generation
            },
        );
        active.store(0, Ordering::SeqCst);
        drop(proxy);
        let _ = writeln!(
            report,
            "worker_session=read:{};forwarded:{};cleanup:{}",
            tally.read.summary(),
            tally.forwarded.summary(),
            tally.cleanup_releases
        );
        match end {
            Ok(End::Stopped | End::SessionLimit) => note(report, "discovering".into()),
            Ok(End::NotNeutral) => note(report, "not_neutral".into()),
            Ok(End::Fault(Fault::Disconnected | Fault::Read(_))) => {
                note(report, "disconnected".into())
            }
            Ok(End::Fault(Fault::SyncLost { .. })) => {
                note(report, "resync".into());
                thread::sleep(ctx.poll);
            }
            Ok(End::Fault(fault)) => {
                note(report, format!("fault:{fault:?}"));
                return false;
            }
            Err(error) if error.kind() == io::ErrorKind::ResourceBusy => {
                note(report, "grab_conflict".into());
                thread::sleep(ctx.poll);
            }
            Err(error) => {
                note(report, format!("session_error:{:?}", error.kind()));
                return false;
            }
        }
    }
}
