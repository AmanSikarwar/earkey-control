//! A text report that a user can read and then share.
//!
//! It holds no serial numbers and no key history. Inputs that cannot be wired
//! earphones are only counted, because a Bluetooth name can identify a person.

use crate::control;
use crate::inventory::{self, Observation};
use earkey_policy::identity::{Accessory, BUS_USB, Kind};
use earkey_policy::store::Store;
use std::fs;
use std::path::Path;

const PROPERTIES: [(&str, &str); 6] = [
    ("maker", "ro.product.manufacturer"),
    ("model", "ro.product.model"),
    ("device", "ro.product.device"),
    ("android", "ro.build.version.release"),
    ("api", "ro.build.version.sdk"),
    ("rom", "ro.build.display.id"),
];
const MANAGERS: [(&str, &str); 3] = [("KernelSU", "ksu"), ("APatch", "ap"), ("Magisk", "magisk")];

/// Describes the phone, the inputs that may be wired earphones, and the saved and running state.
pub fn lines(
    store: &Store,
    root: &Path,
    property: impl Fn(&str) -> Option<String>,
) -> Vec<(&'static str, String)> {
    let adb = root.join("data/adb");
    let module = fs::read_to_string(adb.join("modules/earkey_control/module.prop"));
    let version = module
        .iter()
        .flat_map(|text| text.lines())
        .find_map(|line| line.strip_prefix("version="));
    let managers: Vec<&str> = MANAGERS
        .iter()
        .filter(|(_, directory)| adb.join(directory).is_dir())
        .map(|(name, _)| *name)
        .collect();
    let kernel = fs::read_to_string(root.join("proc/sys/kernel/osrelease"));
    let mut lines = vec![
        ("earkey", version.unwrap_or("unknown").to_owned()),
        ("root", managers.join(",")),
        ("kernel", kernel.unwrap_or_default().trim().to_owned()),
    ];
    lines.extend(
        PROPERTIES
            .iter()
            .map(|(key, name)| (*key, property(name).unwrap_or_default())),
    );
    match inventory::scan(&root.join("sys"), &root.join("dev")) {
        Ok(nodes) => {
            let (shown, other): (Vec<_>, Vec<_>) = nodes.iter().partition(|node| wired(node));
            lines.extend(shown.into_iter().map(|node| ("input", describe(node))));
            lines.push(("other_inputs", other.len().to_string()));
        }
        Err(error) => lines.push(("inputs", format!("error:{:?}", error.kind()))),
    }
    lines.extend(control::status(store));
    lines
}

fn wired(node: &Observation) -> bool {
    let name = node.name.to_ascii_lowercase();
    if node.is_virtual {
        return name == "accdet";
    }
    node.jack || node.input_id[0] == BUS_USB || name.contains("jack") || name.contains("headset")
}

fn describe(node: &Observation) -> String {
    let [bus, vendor, product, version] = node.input_id;
    let list = |values: &[u16]| {
        let values: Vec<String> = values.iter().map(u16::to_string).collect();
        values.join(",")
    };
    let keys: Vec<u16> = node.keys.iter().map(|key| key.0).collect();
    let check = |kind| match Accessory::from_candidate(kind, &node.candidate()) {
        Ok(_) => "ok",
        Err(reason) => reason,
    };
    format!(
        "{}|{bus:04x}:{vendor:04x}:{product:04x}:{version:04x}|types={}|keys={}|usb={}|jack={}",
        node.name,
        list(&node.event_types),
        list(&keys),
        check(Kind::Usb),
        check(Kind::Jack),
    )
}
