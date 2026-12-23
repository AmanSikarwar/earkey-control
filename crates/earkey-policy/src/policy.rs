use crate::identity::{Accessory, Candidate, Group, NodeInstance};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const MAX_POLICY_BYTES: usize = 16 * 1024;
const SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    BlockAll,
    Custom,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    EvdevUinput,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum UnknownAccessory {
    Ignore,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryLatch {
    Clear,
    RestartLimit,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recovery {
    pub paused: bool,
    pub boot_disabled: bool,
    pub latch: RecoveryLatch,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostics {
    pub enabled: bool,
    pub seconds: u16,
    pub max_bytes: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    accessory: String,
    enabled: bool,
    blocked_groups: Vec<Group>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Data<P> {
    schema_version: u32,
    generation: u64,
    enabled: bool,
    preset: Preset,
    profiles: Vec<P>,
    requested_backend: Backend,
    unknown_accessory: UnknownAccessory,
    diagnostics: Diagnostics,
    recovery: Recovery,
}

/// The three measurements of one accessory that schema 1 could name.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Schema1Evidence {
    XiaomiPixelos20261107,
    XiaomiPixelosReforge20261110,
    XiaomiPixelosReforge20261111,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Schema1Profile {
    evidence: Schema1Evidence,
    usb_serial: String,
    enabled: bool,
    blocked_groups: Vec<Group>,
}

impl From<Data<Schema1Profile>> for Data<Profile> {
    /// Schema 1 named a unit of the one supported model, and schema 2 names the model.
    /// Several units become one profile that blocks what any of them blocked.
    fn from(old: Data<Schema1Profile>) -> Self {
        let mut profiles: Vec<Profile> = Vec::new();
        for profile in old.profiles {
            let Some(merged) = profiles.first_mut() else {
                profiles.push(Profile {
                    accessory: Accessory::schema_1().id(),
                    enabled: profile.enabled,
                    blocked_groups: profile.blocked_groups,
                });
                continue;
            };
            merged.enabled |= profile.enabled;
            for group in profile.blocked_groups {
                if !merged.blocked_groups.contains(&group) {
                    merged.blocked_groups.push(group);
                }
            }
        }
        Self {
            schema_version: SCHEMA_VERSION,
            generation: old.generation,
            enabled: old.enabled,
            preset: old.preset,
            profiles,
            requested_backend: old.requested_backend,
            unknown_accessory: old.unknown_accessory,
            diagnostics: old.diagnostics,
            recovery: old.recovery,
        }
    }
}

/// Decodes the original bytes to reject duplicate fields, then rejects positional struct forms.
pub(crate) fn strict<T: DeserializeOwned + Serialize>(
    bytes: &[u8],
    value: &serde_json::Value,
) -> Option<T> {
    let decoded: T = serde_json::from_slice(bytes).ok()?;
    (serde_json::to_value(&decoded).ok()? == *value).then_some(decoded)
}

#[derive(Debug, Eq, PartialEq)]
pub enum PolicyError {
    Oversized,
    InvalidJson,
    UnsupportedSchema(u64),
    UnverifiedProfile,
    DuplicateProfile,
    TooManyProfiles,
    InvalidGroups,
    InvalidDiagnostics,
    NoEnabledProfile,
}

/// Created only after schema and enrollment validation.
pub struct Policy {
    data: Data<Profile>,
    /// The enrollment behind each profile. Empty for a policy read without enrollments,
    /// so that such a policy cannot select a device.
    accessories: Vec<Accessory>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MatchError {
    Ambiguous,
    ChangedCapabilities,
}

#[derive(Eq, PartialEq)]
pub struct Target {
    generation: u64,
    instance: NodeInstance,
    profile_index: usize,
}

impl Target {
    pub fn instance(&self) -> NodeInstance {
        self.instance
    }

    pub fn profile_index(&self) -> usize {
        self.profile_index
    }
}

impl Policy {
    pub fn inactive() -> Self {
        let data = Data {
            schema_version: SCHEMA_VERSION,
            generation: 0,
            enabled: false,
            preset: Preset::Custom,
            profiles: vec![],
            requested_backend: Backend::EvdevUinput,
            unknown_accessory: UnknownAccessory::Ignore,
            diagnostics: Diagnostics {
                enabled: false,
                seconds: 0,
                max_bytes: 0,
            },
            recovery: Recovery {
                paused: false,
                boot_disabled: false,
                latch: RecoveryLatch::Clear,
            },
        };
        Self {
            data,
            accessories: vec![],
        }
    }

    /// Validates policy bytes against the stored enrollments. Schema 1 is upgraded in memory
    /// and written as schema 2 by the next save.
    /// Successful decoding does not establish that an accessory is currently present.
    pub fn parse(bytes: &[u8], enrollments: &[Accessory]) -> Result<Self, PolicyError> {
        Self::decode(bytes, Some(enrollments))
    }

    /// Applies every check except enrollment matching. The result may only be
    /// used for recovery state; device selection must come from [`Policy::parse`].
    pub(crate) fn parse_unverified(bytes: &[u8]) -> Result<Self, PolicyError> {
        Self::decode(bytes, None)
    }

    fn decode(bytes: &[u8], enrollments: Option<&[Accessory]>) -> Result<Self, PolicyError> {
        if bytes.len() > MAX_POLICY_BYTES {
            return Err(PolicyError::Oversized);
        }

        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| PolicyError::InvalidJson)?;
        let version = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or(PolicyError::InvalidJson)?;
        let policy: Data<Profile> = match version {
            1 => strict::<Data<Schema1Profile>>(bytes, &value).map(Into::into),
            2 => strict(bytes, &value),
            _ => return Err(PolicyError::UnsupportedSchema(version)),
        }
        .ok_or(PolicyError::InvalidJson)?;

        if policy.profiles.len() > 8 {
            return Err(PolicyError::TooManyProfiles);
        }
        let mut accessories = Vec::new();
        for (index, profile) in policy.profiles.iter().enumerate() {
            if let Some(enrollments) = enrollments {
                let accessory = enrollments
                    .iter()
                    .find(|entry| entry.id() == profile.accessory)
                    .ok_or(PolicyError::UnverifiedProfile)?;
                accessories.push(accessory.clone());
            }
            if policy.profiles[..index]
                .iter()
                .any(|earlier| earlier.accessory == profile.accessory)
            {
                return Err(PolicyError::DuplicateProfile);
            }

            let groups = &profile.blocked_groups;
            if (policy.preset == Preset::BlockAll && !groups.is_empty())
                || groups
                    .iter()
                    .enumerate()
                    .any(|(index, group)| groups[..index].contains(group))
            {
                return Err(PolicyError::InvalidGroups);
            }
        }
        if policy.enabled && !policy.profiles.iter().any(|profile| profile.enabled) {
            return Err(PolicyError::NoEnabledProfile);
        }
        let diagnostics = policy.diagnostics;
        if !(if diagnostics.enabled {
            (1..=120).contains(&diagnostics.seconds)
                && (1..=65_536).contains(&diagnostics.max_bytes)
        } else {
            diagnostics.seconds == 0 && diagnostics.max_bytes == 0
        }) {
            return Err(PolicyError::InvalidDiagnostics);
        }
        Ok(Self {
            data: policy,
            accessories,
        })
    }

    pub fn generation(&self) -> u64 {
        self.data.generation
    }

    pub fn enabled(&self) -> bool {
        self.data.enabled
    }

    pub fn profile_count(&self) -> usize {
        self.data.profiles.len()
    }

    pub fn accessory(&self, profile_index: usize) -> Option<&Accessory> {
        self.accessories.get(profile_index)
    }

    pub fn recovery(&self) -> Recovery {
        self.data.recovery
    }

    pub fn diagnostics(&self) -> Diagnostics {
        self.data.diagnostics
    }

    pub fn requested_backend(&self) -> Backend {
        self.data.requested_backend
    }

    pub(crate) fn set_generation(&mut self, generation: u64) {
        self.data.generation = generation;
    }

    pub(crate) fn set_recovery(&mut self, recovery: Recovery) {
        self.data.recovery = recovery;
    }

    /// Serializes private policy data.
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(&self.data).expect("policy only contains JSON data types")
    }

    /// The groups a profile blocks among those its accessory has, including while inactive.
    pub fn blocked_groups(&self, profile_index: usize) -> Vec<Group> {
        let (Some(profile), Some(accessory)) = (
            self.data.profiles.get(profile_index),
            self.accessories.get(profile_index),
        ) else {
            return vec![];
        };
        accessory
            .groups()
            .filter(|group| {
                self.data.preset == Preset::BlockAll || profile.blocked_groups.contains(group)
            })
            .collect()
    }

    /// Selects eligible nodes from a complete inventory before opening them.
    pub fn targets(&self, inventory: &[Candidate<'_>]) -> Result<Vec<Target>, MatchError> {
        let recovery = self.data.recovery;
        if !self.data.enabled
            || recovery.paused
            || recovery.boot_disabled
            || recovery.latch != RecoveryLatch::Clear
        {
            return Ok(vec![]);
        }

        let mut targets = Vec::new();
        for (profile_index, accessory) in self.accessories.iter().enumerate() {
            if !self.data.profiles[profile_index].enabled
                || self.blocked_groups(profile_index).is_empty()
            {
                continue;
            }

            let mut matches = inventory
                .iter()
                .filter(|device| accessory.matches_identity(device));
            if let Some(device) = matches.next() {
                if matches.next().is_some() {
                    return Err(MatchError::Ambiguous);
                }
                if !accessory.matches_capabilities(device) {
                    return Err(MatchError::ChangedCapabilities);
                }
                targets.push(Target {
                    generation: self.generation(),
                    instance: device.instance,
                    profile_index,
                });
            }
        }
        Ok(targets)
    }

    /// Checks observations from the opened descriptor and an independently refreshed inventory.
    /// A reconnect requires a new target from `targets`.
    pub fn revalidate(
        &self,
        target: &Target,
        opened: &Candidate<'_>,
        current_inventory: &[Candidate<'_>],
    ) -> Result<bool, MatchError> {
        let Some(accessory) = self.accessories.get(target.profile_index) else {
            return Ok(false);
        };
        Ok(opened.instance == target.instance
            && accessory.matches_capabilities(opened)
            && self.targets(current_inventory)?.contains(target))
    }
}
