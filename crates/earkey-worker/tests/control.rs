use earkey_policy::identity::{Accessory, Candidate, Group, Kind, LinuxKey, NodeInstance, UsbHid};
use earkey_policy::store::{RecoveryOperation, Store};
use earkey_worker::control::{ControlError, apply, recovery, set_enabled, status};
use earkey_worker::selection::{Selection, blocked_keys};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "earkey-control-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn get<'a>(lines: &'a [(&'static str, String)], key: &str) -> Vec<&'a str> {
    lines
        .iter()
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| v.as_str())
        .collect()
}

fn accessory(name: &str, keys: &[u16]) -> Accessory {
    let keys: Vec<LinuxKey> = keys.iter().copied().map(LinuxKey).collect();
    Accessory::from_candidate(
        Kind::Usb,
        &Candidate {
            instance: NodeInstance {
                filesystem_device: 0,
                inode: 0,
                character_device: 0,
            },
            usb: Some(UsbHid {
                vendor: 0x20,
                product: 0x0b21,
                revision: 0x0100,
                interface: 3,
                audio: true,
            }),
            jack: false,
            is_virtual: false,
            input_id: [3, 0x20, 0x0b21, 0x0201],
            name,
            event_types: &[0, 1, 4],
            keys: &keys,
            misc: &[4],
            properties: &[],
        },
    )
    .unwrap()
}

#[test]
fn apply_enable_and_recovery_keep_generations_and_recovery_state() {
    let dir = Dir::new();
    let store = Store::open_dir(&dir.0).unwrap();
    let empty = status(&store);
    assert_eq!(get(&empty, "enrollments"), ["0"]);
    assert_eq!(get(&empty, "saved_generation"), ["0"]);
    assert_eq!(get(&empty, "enabled"), ["false"]);
    assert!(get(&empty, "control").is_empty());
    assert!(matches!(
        apply(&store, &Selection::BlockAll, Some(true)),
        Err(ControlError::NotEnrolled)
    ));

    store
        .enroll(&accessory("Volume", &[0x72, 0x73, 0xa4]))
        .unwrap();
    assert_eq!(apply(&store, &Selection::BlockAll, Some(false)).unwrap(), 1);
    let lines = status(&store);
    assert_eq!(
        get(&lines, "accessory"),
        ["usb:0020:0b21:0201:0100:3:Volume"]
    );
    assert_eq!(get(&lines, "enabled"), ["false"]);
    assert_eq!(
        get(&lines, "profile_blocked_groups"),
        ["Center,VolumeUp,VolumeDown"]
    );
    let controls = get(&lines, "control");
    assert_eq!(controls.len(), 3);
    assert!(controls[0].starts_with("center:Play or pause|"));
    assert!(controls[0].ends_with("|Reject an incoming call"));
    assert!(controls[1].starts_with("volume-up:Raise volume|"));
    assert!(controls[2].starts_with("volume-down:Lower volume|"));
    for control in controls {
        let name = control.split_once(':').unwrap().0;
        assert!(Selection::parse(name).is_some(), "{name}");
    }

    assert_eq!(set_enabled(&store, true).unwrap(), 2);
    assert_eq!(get(&status(&store), "enabled"), ["true"]);
    let center = Selection::parse("center").unwrap();
    assert_eq!(apply(&store, &center, None).unwrap(), 3);
    let lines = status(&store);
    assert_eq!(get(&lines, "profile_blocked_groups"), ["Center"]);
    assert_eq!(get(&lines, "enabled"), ["true"]);

    assert_eq!(recovery(&store, RecoveryOperation::Pause).unwrap(), 4);
    assert_eq!(apply(&store, &Selection::BlockAll, Some(true)).unwrap(), 5);
    let lines = status(&store);
    assert_eq!(get(&lines, "paused"), ["true"]);
    assert_eq!(get(&lines, "saved_generation"), ["5"]);

    assert_eq!(
        recovery(&store, RecoveryOperation::DisableNextBoot).unwrap(),
        6
    );
    let lines = status(&store);
    assert_eq!(get(&lines, "stay_inactive"), ["true"]);
    assert_eq!(get(&lines, "boot_disabled"), ["true"]);
    assert_eq!(
        recovery(&store, RecoveryOperation::EnableNextBoot).unwrap(),
        7
    );
    assert_eq!(recovery(&store, RecoveryOperation::Resume).unwrap(), 8);

    store.enroll(&accessory("Hook", &[0xe2, 0x246])).unwrap();
    let hook_and_volume = Selection::parse("center,volume-up").unwrap();
    assert_eq!(apply(&store, &hook_and_volume, None).unwrap(), 9);
    let lines = status(&store);
    assert_eq!(get(&lines, "enrollments"), ["2"]);
    assert_eq!(get(&lines, "profiles"), ["2"]);
    assert_eq!(
        get(&lines, "profile_blocked_groups"),
        ["Center,VolumeUp", "Center"],
        "each accessory blocks the selected groups that it has"
    );
    let names: Vec<_> = get(&lines, "control")
        .into_iter()
        .map(|control| control.split_once(':').unwrap().0)
        .collect();
    assert_eq!(names, ["center", "volume-up", "volume-down", "assistant"]);

    let lines = status(&store);
    assert_eq!(get(&lines, "stay_inactive"), ["false"]);
    assert_eq!(get(&lines, "paused"), ["false"]);
    assert_eq!(get(&lines, "worker"), ["none"]);
    assert_eq!(get(&lines, "last_failure"), ["none"]);
    store
        .write_runtime(
            earkey_policy::store::Runtime::Worker,
            "state=waiting_accessory\nactive_generation=0\n",
        )
        .unwrap();
    store
        .write_runtime(
            earkey_policy::store::Runtime::Supervisor,
            "phase=Running\nfailures=0\nlast_fault=none\n",
        )
        .unwrap();
    store
        .write_runtime(
            earkey_policy::store::Runtime::Failure,
            "time=1797834083\nfault=ProgressStalled\n",
        )
        .unwrap();
    let lines = status(&store);
    assert_eq!(
        get(&lines, "worker"),
        ["state=waiting_accessory", "active_generation=0"]
    );
    assert_eq!(
        get(&lines, "supervisor"),
        ["phase=Running", "failures=0", "last_fault=none"]
    );
    assert_eq!(
        get(&lines, "last_failure"),
        ["time=1797834083", "fault=ProgressStalled"]
    );
}

#[test]
fn selections_parse_strictly() {
    assert_eq!(
        Selection::parse("passthrough"),
        Some(Selection::Passthrough)
    );
    assert_eq!(Selection::parse("block-all"), Some(Selection::BlockAll));
    assert_eq!(
        Selection::parse("volume-up,center"),
        Some(Selection::Groups(vec![Group::VolumeUp, Group::Center]))
    );
    for bad in [
        "",
        "center,",
        "center,center",
        "Center",
        "volume_up",
        "all",
        "center volume-up",
    ] {
        assert_eq!(Selection::parse(bad), None, "{bad:?}");
    }
    let keys = [
        LinuxKey(0x73),
        LinuxKey(0xa3),
        LinuxKey(0xa4),
        LinuxKey(0xa5),
    ];
    assert_eq!(
        blocked_keys(&keys, &[Group::Tracks, Group::Call]),
        [LinuxKey(0xa3), LinuxKey(0xa5)]
    );
    assert!(blocked_keys(&keys, &[]).is_empty());
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod live {
    use super::*;
    use earkey_worker::control::enroll;
    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    const KEY_BITMAP: &str = "40 0 0 0 0 0 0 3800000800 e000000000000 0";
    const NAME: &str = "Generic Xiaomi Type-C Earphones 1";

    struct Root(PathBuf);

    impl Root {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "earkey-check-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("sys/class/input")).unwrap();
            fs::create_dir_all(root.join("sys/devices/virtual")).unwrap();
            fs::create_dir_all(root.join("dev/input")).unwrap();
            Self(root)
        }

        fn write(&self, path: &Path, text: &str) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{text}\n")).unwrap();
        }

        fn earphones(&self, usb: &str, event: &str, minor: u32) {
            let device = self.0.join("sys/devices/platform/soc").join(usb);
            let interface = device.join(format!("{usb}:1.3"));
            let input = interface.join("0003:0020:0B21.0001/input/input10");
            self.write(&input.join("name"), NAME);
            for (field, value) in [
                ("bustype", "0003"),
                ("vendor", "0020"),
                ("product", "0b21"),
                ("version", "0201"),
            ] {
                self.write(&input.join("id").join(field), value);
            }
            self.write(&input.join("capabilities/ev"), "13");
            self.write(&input.join("capabilities/key"), KEY_BITMAP);
            self.write(&input.join("capabilities/msc"), "10");
            self.write(&input.join("properties"), "0");
            self.write(&input.join(event).join("dev"), &format!("13:{minor}"));
            symlink(
                input.join(event),
                self.0.join("sys/class/input").join(event),
            )
            .unwrap();
            for (field, value) in [("bInterfaceNumber", "03"), ("bInterfaceClass", "03")] {
                self.write(&interface.join(field), value);
            }
            for (field, value) in [
                ("idVendor", "0020"),
                ("idProduct", "0b21"),
                ("bcdDevice", "0100"),
            ] {
                self.write(&device.join(field), value);
            }
            self.write(&device.join(format!("{usb}:1.0/bInterfaceClass")), "01");
            let driver = self.0.join("sys/bus/usb/drivers/usbhid");
            fs::create_dir_all(&driver).unwrap();
            symlink(driver, interface.join("driver")).unwrap();

            let path =
                CString::new(self.0.join("dev/input").join(event).as_os_str().as_bytes()).unwrap();
            // SAFETY: The path is NUL-terminated and valid for the call.
            let result = unsafe {
                libc::mknod(
                    path.as_ptr(),
                    libc::S_IFCHR | 0o600,
                    libc::makedev(13, minor),
                )
            };
            assert_eq!(
                result,
                0,
                "mknod requires CAP_MKNOD: {}",
                io::Error::last_os_error()
            );
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn enrollment_takes_every_eligible_input_and_reports_refusals() {
        let dir = Dir::new();
        let store = Store::open_dir(&dir.0).unwrap();
        let root = Root::new();
        assert!(matches!(
            enroll(&store, &root.0, Kind::Usb),
            Err(ControlError::NoCandidate(reasons)) if reasons.is_empty()
        ));
        root.earphones("1-1", "event9", 73);
        let audio = root
            .0
            .join("sys/devices/platform/soc/1-1/1-1:1.0/bInterfaceClass");
        fs::remove_file(&audio).unwrap();
        assert!(matches!(
            enroll(&store, &root.0, Kind::Usb),
            Err(ControlError::NoCandidate(reasons)) if reasons == "event9=no_audio"
        ));
        assert!(store.enrollments().unwrap().is_empty());
        root.write(&audio, "01");
        let ids = enroll(&store, &root.0, Kind::Usb).unwrap();
        assert_eq!(
            ids,
            ["usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1"]
        );
        assert_eq!(enroll(&store, &root.0, Kind::Usb).unwrap(), ids);
        assert_eq!(store.enrollments().unwrap().len(), 1);
        root.earphones("1-2", "event10", 74);
        assert!(matches!(
            enroll(&store, &root.0, Kind::Usb),
            Err(ControlError::AmbiguousCandidates)
        ));
    }

    #[test]
    fn a_report_shows_wired_inputs_and_only_counts_the_rest() {
        let dir = Dir::new();
        let store = Store::open_dir(&dir.0).unwrap();
        let root = Root::new();
        root.earphones("1-1", "event9", 73);
        root.earphones("1-2", "event10", 74);
        let other = root
            .0
            .join("sys/devices/platform/soc/1-2/1-2:1.3/0003:0020:0B21.0001/input/input10");
        root.write(&other.join("name"), "Private Person's Keyboard");
        root.write(&other.join("id/bustype"), "0005");
        root.write(
            &root.0.join("data/adb/modules/earkey_control/module.prop"),
            "id=earkey_control\nversion=9.9.9",
        );
        fs::create_dir_all(root.0.join("data/adb/ap")).unwrap();
        let lines = earkey_worker::report::lines(&store, &root.0, |name| {
            (name == "ro.product.model").then(|| "Phone".to_owned())
        });
        for (key, value) in [
            ("earkey", "9.9.9"),
            ("root", "APatch"),
            ("model", "Phone"),
            ("other_inputs", "1"),
            ("enrollments", "0"),
            (
                "input",
                "Generic Xiaomi Type-C Earphones 1|0003:0020:0b21:0201|types=0,1,4|keys=113,114,115,139,163,164,165,582|usb=ok|jack=not_jack",
            ),
        ] {
            assert_eq!(get(&lines, key), [value], "{key}");
        }
        assert!(!format!("{lines:?}").contains("Private"));
    }
}
