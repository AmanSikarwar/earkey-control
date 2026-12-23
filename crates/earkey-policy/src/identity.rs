use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct LinuxKey(pub u16);

/// Buttons that are blocked together.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Center,
    VolumeUp,
    VolumeDown,
    Tracks,
    Assistant,
    Call,
    Other,
}

mod key {
    pub const BTN_0: u16 = 0x100;
    pub const BTN_5: u16 = 0x105;
    pub const MUTE: u16 = 113;
    pub const VOLUMEDOWN: u16 = 114;
    pub const VOLUMEUP: u16 = 115;
    pub const PAUSE: u16 = 119;
    pub const MENU: u16 = 139;
    pub const EJECTCD: u16 = 161;
    pub const NEXTSONG: u16 = 163;
    pub const PLAYPAUSE: u16 = 164;
    pub const PREVIOUSSONG: u16 = 165;
    pub const STOPCD: u16 = 166;
    pub const RECORD: u16 = 167;
    pub const REWIND: u16 = 168;
    pub const PHONE: u16 = 169;
    pub const PLAYCD: u16 = 200;
    pub const PAUSECD: u16 = 201;
    pub const PLAY: u16 = 207;
    pub const FASTFORWARD: u16 = 208;
    pub const BASSBOOST: u16 = 209;
    pub const MEDIA: u16 = 226;
    pub const UNKNOWN: u16 = 240;
    pub const MICMUTE: u16 = 248;
    pub const SLOW: u16 = 409;
    pub const SHUFFLE: u16 = 410;
    pub const MEDIA_REPEAT: u16 = 439;
    pub const PICKUP_PHONE: u16 = 445;
    pub const HANGUP_PHONE: u16 = 446;
    pub const VOICECOMMAND: u16 = 582;
    pub const ASSISTANT: u16 = 583;
}

impl Group {
    pub const ALL: [Self; 7] = [
        Self::Center,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Tracks,
        Self::Assistant,
        Self::Call,
        Self::Other,
    ];

    /// The group of a key that earphones may carry. Any other key marks a device to leave alone.
    pub fn of(key: LinuxKey) -> Option<Self> {
        Some(match key.0 {
            key::PLAYPAUSE
            | key::MEDIA
            | key::PLAY
            | key::PLAYCD
            | key::PAUSE
            | key::PAUSECD
            | key::STOPCD => Self::Center,
            key::VOLUMEUP => Self::VolumeUp,
            key::VOLUMEDOWN => Self::VolumeDown,
            key::NEXTSONG | key::PREVIOUSSONG | key::FASTFORWARD | key::REWIND => Self::Tracks,
            key::VOICECOMMAND | key::ASSISTANT => Self::Assistant,
            key::PHONE | key::PICKUP_PHONE | key::HANGUP_PHONE | key::MICMUTE => Self::Call,
            key::MUTE
            | key::MENU
            | key::EJECTCD
            | key::RECORD
            | key::BASSBOOST
            | key::UNKNOWN
            | key::SLOW
            | key::SHUFFLE
            | key::MEDIA_REPEAT
            | key::BTN_0..=key::BTN_5 => Self::Other,
            _ => return None,
        })
    }

    /// Name used by commands and status output.
    pub fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::VolumeUp => "volume-up",
            Self::VolumeDown => "volume-down",
            Self::Tracks => "tracks",
            Self::Assistant => "assistant",
            Self::Call => "call",
            Self::Other => "other",
        }
    }

    /// What Android can do with these buttons, and therefore what blocking them stops.
    pub fn effects(self) -> &'static [&'static str] {
        match self {
            Self::Center => &[
                "Play or pause",
                "Change track",
                "Open assistant and wake screen",
                "Answer or end cellular call",
                "Mute or unmute an ongoing call",
                "Reject an incoming call",
            ],
            Self::VolumeUp => &[
                "Raise volume",
                "Show volume panel",
                "Silence an incoming ringtone",
            ],
            Self::VolumeDown => &[
                "Lower volume",
                "Show volume panel",
                "Silence an incoming ringtone",
            ],
            Self::Tracks => &["Next or previous track", "Fast forward or rewind"],
            Self::Assistant => &["Open assistant and wake screen"],
            Self::Call => &["Answer or end a call", "Mute the microphone"],
            Self::Other => &["Mute, menu and any other button on these earphones"],
        }
    }
}

/// USB identity of a node driven by `usbhid`, from its ancestors in sysfs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsbHid {
    pub vendor: u16,
    pub product: u16,
    pub revision: u16,
    pub interface: u8,
    /// The same USB device also has an audio interface.
    pub audio: bool,
}

/// How the earphones connect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Usb,
    Jack,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NodeInstance {
    pub filesystem_device: u64,
    pub inode: u64,
    pub character_device: u64,
}

/// A complete observation of one input node. A missing observation cannot match.
pub struct Candidate<'a> {
    pub instance: NodeInstance,
    pub usb: Option<UsbHid>,
    /// A sound card registered this node for its headphone jack.
    pub jack: bool,
    pub is_virtual: bool,
    pub input_id: [u16; 4],
    pub name: &'a str,
    pub event_types: &'a [u16],
    pub keys: &'a [LinuxKey],
    pub misc: &'a [u16],
    pub properties: &'a [u16],
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Transport {
    Usb { revision: u16, interface: u8 },
    Jack,
}

pub const BUS_USB: u16 = 3;
const MAX_NAME: usize = 256;

impl Transport {
    fn kind(self) -> Kind {
        match self {
            Self::Usb { .. } => Kind::Usb,
            Self::Jack => Kind::Jack,
        }
    }

    fn of(kind: Kind, device: &Candidate<'_>) -> Result<Self, &'static str> {
        if device.is_virtual {
            return Err("virtual");
        }
        if kind == Kind::Jack {
            return if device.jack {
                Ok(Self::Jack)
            } else {
                Err("not_jack")
            };
        }
        let usb = device.usb.ok_or("not_usb")?;
        if device.input_id[..3] != [BUS_USB, usb.vendor, usb.product] {
            return Err("input_id");
        }
        if !usb.audio {
            return Err("no_audio");
        }
        Ok(Self::Usb {
            revision: usb.revision,
            interface: usb.interface,
        })
    }
}

/// One enrolled earphone input: which node it is and which buttons it has.
///
/// It is created only from a live observation or read back from the enrollment
/// store, so policy JSON cannot introduce one. It identifies a model, not a unit.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Accessory {
    transport: Transport,
    input_id: [u16; 4],
    name: String,
    keys: Vec<LinuxKey>,
}

impl Accessory {
    /// Accepts a wired earphone input that carries only earphone buttons.
    /// The error names the first check that failed.
    pub fn from_candidate(kind: Kind, device: &Candidate<'_>) -> Result<Self, &'static str> {
        let accessory = Self {
            transport: Transport::of(kind, device)?,
            input_id: device.input_id,
            name: device.name.to_owned(),
            keys: device.keys.to_vec(),
        };
        if !matches!(device.event_types, [0, 1] | [0, 1, 4]) {
            return Err("event_types");
        }
        if !matches!(device.misc, [] | [4]) {
            return Err("misc");
        }
        if !device.properties.is_empty() {
            return Err("properties");
        }
        accessory.check()?;
        Ok(accessory)
    }

    /// The accessory that schema 1 enrollments measured.
    pub(crate) fn schema_1() -> Self {
        Self {
            transport: Transport::Usb {
                revision: 0x0100,
                interface: 3,
            },
            input_id: [BUS_USB, 0x0020, 0x0b21, 0x0201],
            name: "Generic Xiaomi Type-C Earphones 1".into(),
            keys: [0x71, 0x72, 0x73, 0x8b, 0xa3, 0xa4, 0xa5, 0x246]
                .map(LinuxKey)
                .to_vec(),
        }
    }

    pub(crate) fn check(&self) -> Result<(), &'static str> {
        if self.name.len() > MAX_NAME || self.name.chars().any(char::is_control) {
            return Err("name");
        }
        if self.keys.is_empty() {
            return Err("no_buttons");
        }
        if !self.keys.is_sorted_by(|a, b| a < b)
            || self.keys.iter().any(|&key| {
                let numbered = (key::BTN_0..=key::BTN_5).contains(&key.0);
                Group::of(key).is_none() || numbered && self.transport != Transport::Jack
            })
        {
            return Err("other_keys");
        }
        Ok(())
    }

    /// Names this input in policy and status output. It holds no serial number.
    pub fn id(&self) -> String {
        let [_, vendor, product, version] = self.input_id;
        match self.transport {
            Transport::Usb {
                revision,
                interface,
            } => format!(
                "usb:{vendor:04x}:{product:04x}:{version:04x}:{revision:04x}:{interface}:{}",
                self.name
            ),
            Transport::Jack => {
                format!(
                    "jack:{vendor:04x}:{product:04x}:{version:04x}:{}",
                    self.name
                )
            }
        }
    }

    pub fn keys(&self) -> &[LinuxKey] {
        &self.keys
    }

    /// The groups that have at least one button on this input.
    pub fn groups(&self) -> impl Iterator<Item = Group> {
        Group::ALL
            .into_iter()
            .filter(|group| self.keys.iter().any(|&key| Group::of(key) == Some(*group)))
    }

    pub(crate) fn matches_identity(&self, device: &Candidate<'_>) -> bool {
        Transport::of(self.transport.kind(), device) == Ok(self.transport)
            && device.input_id == self.input_id
            && device.name == self.name
    }

    pub(crate) fn matches_capabilities(&self, device: &Candidate<'_>) -> bool {
        Self::from_candidate(self.transport.kind(), device).as_ref() == Ok(self)
    }
}
