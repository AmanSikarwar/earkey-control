//! Device-specific Android key layouts.
//!
//! The proxy copies the vendor, product and version of the earphones, so Android
//! gives it the same `Vendor_*` layout. A layout chosen by the device name does
//! not reach the proxy, whose allowed buttons could then act differently.

use crate::inventory::Observation;
use std::path::Path;

/// Android's search path, except for an APEX named by a system property.
const PREFIXES: [&str; 6] = [
    "product/usr",
    "system_ext/usr",
    "odm/usr",
    "vendor/usr",
    "system/usr",
    "data/system/devices",
];

/// True if Android picks a layout or input configuration for this node by its name.
pub fn is_named(root: &Path, observed: &Observation) -> bool {
    let [_, vendor, product, version] = observed.input_id;
    let canonical: String = observed
        .name
        .bytes()
        .map(|byte| match byte {
            b'-' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => char::from(byte),
            _ => '_',
        })
        .collect();
    let by_id = [
        format!("Vendor_{vendor:04x}_Product_{product:04x}_Version_{version:04x}"),
        format!("Vendor_{vendor:04x}_Product_{product:04x}"),
    ];
    [("keylayout", "kl"), ("idc", "idc")]
        .iter()
        .any(|(directory, extension)| {
            let exists = |stem: &String| {
                PREFIXES.iter().any(|prefix| {
                    root.join(prefix)
                        .join(directory)
                        .join(format!("{stem}.{extension}"))
                        .symlink_metadata()
                        .is_ok()
                })
            };
            exists(&canonical) && !by_id.iter().any(exists)
        })
}
