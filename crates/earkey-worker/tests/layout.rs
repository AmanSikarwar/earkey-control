use earkey_policy::identity::NodeInstance;
use earkey_worker::inventory::Observation;
use earkey_worker::layout::is_named;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "earkey-layout-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("system/usr/keylayout")).unwrap();
        Self(root)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn observation() -> Observation {
    Observation {
        event: "event9".into(),
        instance: NodeInstance {
            filesystem_device: 0,
            inode: 0,
            character_device: 0,
        },
        usb: None,
        jack: false,
        is_virtual: false,
        input_id: [3, 0x20, 0x0b21, 0x0201],
        name: "Generic Xiaomi Type-C Earphones 1".into(),
        event_types: vec![],
        keys: vec![],
        misc: vec![],
        properties: vec![],
    }
}

fn root_with(files: &[&str]) -> Root {
    let root = Root::new();
    for file in files {
        let path = root.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"").unwrap();
    }
    root
}

#[test]
fn only_a_layout_picked_by_name_stays_behind() {
    const BY_ID: &str = "vendor/usr/keylayout/Vendor_0020_Product_0b21.kl";
    const BY_VERSION: &str = "odm/usr/idc/Vendor_0020_Product_0b21_Version_0201.idc";
    for (files, expected) in [
        (&[][..], false),
        (&[BY_ID], false),
        (&["vendor/usr/keylayout/Vendor_0020_Product_0b22.kl"], false),
        (
            &["product/usr/keylayout/Generic_Xiaomi_Type-C_Earphones_1.kl"],
            true,
        ),
        (
            &["data/system/devices/idc/Generic_Xiaomi_Type-C_Earphones_1.idc"],
            true,
        ),
        (
            &[
                "vendor/usr/keylayout/Generic_Xiaomi_Type-C_Earphones_1.kl",
                BY_ID,
            ],
            false,
        ),
        (
            &[
                "vendor/usr/keylayout/Generic_Xiaomi_Type-C_Earphones_1.kl",
                BY_VERSION,
            ],
            true,
        ),
    ] {
        let root = root_with(files);
        assert_eq!(is_named(&root.0, &observation()), expected, "{files:?}");
    }
    let accented = Observation {
        name: "Écouteurs v1.0".into(),
        ..observation()
    };
    let root = root_with(&["system/usr/keylayout/__couteurs_v1_0.kl"]);
    assert!(is_named(&root.0, &accented));
}
