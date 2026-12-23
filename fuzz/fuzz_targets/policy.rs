#![no_main]

use earkey_policy::identity::{Accessory, Candidate, Kind, LinuxKey, NodeInstance, UsbHid};
use earkey_policy::policy::Policy;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let enrollments = [Accessory::from_candidate(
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
            name: "Generic Xiaomi Type-C Earphones 1",
            event_types: &[0, 1, 4],
            keys: &[LinuxKey(0x72), LinuxKey(0x73), LinuxKey(0xa4)],
            misc: &[4],
            properties: &[],
        },
    )
    .unwrap()];
    if let Ok(policy) = Policy::parse(bytes, &enrollments) {
        let canonical = policy.to_json();
        assert_eq!(
            Policy::parse(&canonical, &enrollments).unwrap().to_json(),
            canonical,
        );
    }
});
