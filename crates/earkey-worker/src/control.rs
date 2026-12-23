//! Root command operations over the private store.
//!
//! Enrollment comes only from live observations of eligible earphone inputs.
//! Policy writes keep the saved generation and recovery state, and report only
//! the saved generation; the worker acknowledges the active one. Status lists
//! the controls of the enrolled accessories with what blocking each one stops.

use crate::inventory;
use crate::selection::Selection;
use earkey_policy::identity::{Accessory, Group, Kind};
use earkey_policy::policy::{Policy, RecoveryLatch};
use earkey_policy::store::{RecoveryOperation, Runtime, Store, StoreError};
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum ControlError {
    Store(StoreError),
    Inventory(io::ErrorKind),
    /// Each scanned node with the first check it failed.
    NoCandidate(String),
    /// Two connected inputs that EarKey cannot tell apart.
    AmbiguousCandidates,
    NotEnrolled,
    Json,
}

impl From<StoreError> for ControlError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// Enrolls every connected input of this kind that qualifies, and returns their IDs.
pub fn enroll(store: &Store, root: &Path, kind: Kind) -> Result<Vec<String>, ControlError> {
    let nodes = inventory::scan(&root.join("sys"), &root.join("dev"))
        .map_err(|error| ControlError::Inventory(error.kind()))?;
    let mut found: Vec<Accessory> = Vec::new();
    let mut refused = Vec::new();
    for node in &nodes {
        match Accessory::from_candidate(kind, &node.candidate()) {
            Ok(accessory) if found.iter().any(|other| other.id() == accessory.id()) => {
                return Err(ControlError::AmbiguousCandidates);
            }
            Ok(accessory) => found.push(accessory),
            Err(reason) => refused.push(format!("{}={reason}", node.event)),
        }
    }
    if found.is_empty() {
        return Err(ControlError::NoCandidate(refused.join(",")));
    }
    for accessory in &found {
        store.enroll(accessory)?;
    }
    Ok(found.iter().map(Accessory::id).collect())
}

/// Saves a policy blocking `selection` for every enrolled accessory, and returns the saved generation.
/// `enabled` of `None` keeps the saved master switch.
pub fn apply(
    store: &Store,
    selection: &Selection,
    enabled: Option<bool>,
) -> Result<u64, ControlError> {
    let enrollments = store.enrollments()?;
    if enrollments.is_empty() {
        return Err(ControlError::NotEnrolled);
    }
    let current = store.load(&enrollments)?;
    let groups = match selection {
        Selection::Groups(groups) => groups.as_slice(),
        Selection::BlockAll | Selection::Passthrough => &[],
    };
    let profiles: Vec<serde_json::Value> = enrollments
        .iter()
        .map(|accessory| {
            serde_json::json!({
                "accessory": accessory.id(),
                "enabled": true,
                "blocked_groups": groups,
            })
        })
        .collect();
    let request = serde_json::json!({
        "schema_version": 2,
        "generation": current.generation(),
        "enabled": enabled.unwrap_or(current.enabled()),
        "preset": if *selection == Selection::BlockAll { "block_all" } else { "custom" },
        "profiles": profiles,
        "requested_backend": "evdev_uinput",
        "unknown_accessory": "ignore",
        "diagnostics": {"enabled": false, "seconds": 0, "max_bytes": 0},
        "recovery": current.recovery(),
    });
    let bytes = serde_json::to_vec(&request).map_err(|_| ControlError::Json)?;
    Ok(store.save(&bytes, &enrollments)?.generation())
}

/// Changes only the master enabled state, and returns the saved generation.
pub fn set_enabled(store: &Store, enabled: bool) -> Result<u64, ControlError> {
    let enrollments = store.enrollments()?;
    let current = store.load(&enrollments)?;
    let mut value: serde_json::Value =
        serde_json::from_slice(&current.to_json()).map_err(|_| ControlError::Json)?;
    value["enabled"] = enabled.into();
    let bytes = serde_json::to_vec(&value).map_err(|_| ControlError::Json)?;
    Ok(store.save(&bytes, &enrollments)?.generation())
}

/// Applies a dedicated recovery operation at the current generation.
pub fn recovery(store: &Store, operation: RecoveryOperation) -> Result<u64, ControlError> {
    let enrollments = store.enrollments()?;
    let generation = store.load(&enrollments)?.generation();
    Ok(store
        .apply_recovery(generation, operation, &enrollments)?
        .generation())
}

/// Saved state, then runtime reports, as `key=value` pairs.
pub fn status(store: &Store) -> Vec<(&'static str, String)> {
    let mut lines = saved(store);
    for (key, file) in [
        ("worker", Runtime::Worker),
        ("supervisor", Runtime::Supervisor),
        ("last_failure", Runtime::Failure),
    ] {
        match store.read_runtime(file) {
            Ok(Some(text)) => lines.extend(text.lines().map(|line| (key, line.to_owned()))),
            Ok(None) => lines.push((key, "none".into())),
            Err(error) => lines.push((key, format!("error:{error:?}"))),
        }
    }
    lines
}

fn saved(store: &Store) -> Vec<(&'static str, String)> {
    let mut lines = Vec::new();
    let enrollments = match store.enrollments() {
        Ok(enrollments) => enrollments,
        Err(error) => {
            lines.push(("enrollments", format!("error:{error:?}")));
            return lines;
        }
    };
    lines.push(("enrollments", enrollments.len().to_string()));
    lines.extend(enrollments.iter().map(|entry| ("accessory", entry.id())));
    for group in Group::ALL {
        if enrollments
            .iter()
            .any(|entry| entry.groups().any(|other| other == group))
        {
            lines.push((
                "control",
                format!("{}:{}", group.name(), group.effects().join("|")),
            ));
        }
    }
    lines.push((
        "stay_inactive",
        store.has_inactive_marker().map_or_else(
            |error| format!("error:{error:?}"),
            |marker| marker.to_string(),
        ),
    ));
    let policy: Policy = match store.load(&enrollments) {
        Ok(policy) => policy,
        Err(error) => {
            lines.push(("policy", format!("error:{error:?}")));
            return lines;
        }
    };
    let recovery = policy.recovery();
    lines.push(("saved_generation", policy.generation().to_string()));
    lines.push(("enabled", policy.enabled().to_string()));
    lines.push(("paused", recovery.paused.to_string()));
    lines.push(("boot_disabled", recovery.boot_disabled.to_string()));
    lines.push((
        "restart_latch",
        (recovery.latch == RecoveryLatch::RestartLimit).to_string(),
    ));
    lines.push(("profiles", policy.profile_count().to_string()));
    for index in 0..policy.profile_count() {
        let groups: Vec<String> = policy
            .blocked_groups(index)
            .iter()
            .map(|group| format!("{group:?}"))
            .collect();
        lines.push((
            "profile_blocked_groups",
            if groups.is_empty() {
                "none".into()
            } else {
                groups.join(",")
            },
        ));
    }
    lines
}
