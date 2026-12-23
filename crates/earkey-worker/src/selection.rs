//! Blocked-group selections.

use earkey_policy::identity::{Group, LinuxKey};

/// Which control groups to block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    Passthrough,
    BlockAll,
    Groups(Vec<Group>),
}

impl Selection {
    /// Parses `passthrough`, `block-all`, or a comma list of distinct group names.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "passthrough" => return Some(Self::Passthrough),
            "block-all" => return Some(Self::BlockAll),
            _ => {}
        }
        let mut groups = Vec::new();
        for name in text.split(',') {
            let group = Group::ALL.into_iter().find(|group| group.name() == name)?;
            if groups.contains(&group) {
                return None;
            }
            groups.push(group);
        }
        Some(Self::Groups(groups))
    }
}

/// The keys among `keys` that blocking `groups` hides from Android.
pub fn blocked_keys(keys: &[LinuxKey], groups: &[Group]) -> Vec<LinuxKey> {
    keys.iter()
        .copied()
        .filter(|&key| Group::of(key).is_some_and(|group| groups.contains(&group)))
        .collect()
}
