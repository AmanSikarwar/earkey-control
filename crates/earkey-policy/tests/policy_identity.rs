use earkey_policy::identity::{Accessory, Candidate, Group, LinuxKey, NodeInstance, UsbHid};
use earkey_policy::policy::{MAX_POLICY_BYTES, MatchError, Policy, PolicyError};
use serde_json::{Value, json};

const REQUEST: &str = include_str!("../../../tests/fixtures/identity/reference-policy.json");
const SCHEMA_1: &str = include_str!("../../../tests/fixtures/identity/schema-1-policy.json");
const USB: UsbHid = UsbHid {
    vendor: 0x20,
    product: 0x0b21,
    revision: 0x0100,
    interface: 3,
    audio: true,
};

fn earphones(inode: u64) -> Candidate<'static> {
    Candidate {
        instance: NodeInstance {
            filesystem_device: 1,
            inode,
            character_device: 200,
        },
        usb: Some(USB),
        is_virtual: false,
        input_id: [3, 0x20, 0x0b21, 0x0201],
        name: "Generic Xiaomi Type-C Earphones 1",
        event_types: &[0, 1, 4],
        keys: &[
            LinuxKey(0x71),
            LinuxKey(0x72),
            LinuxKey(0x73),
            LinuxKey(0x8b),
            LinuxKey(0xa3),
            LinuxKey(0xa4),
            LinuxKey(0xa5),
            LinuxKey(0x246),
        ],
        misc: &[4],
        properties: &[],
    }
}

fn enrolled() -> Accessory {
    Accessory::from_candidate(&earphones(1)).unwrap()
}

fn parse(bytes: &[u8]) -> Result<Policy, PolicyError> {
    Policy::parse(bytes, &[enrolled()])
}

fn with_edit(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value = serde_json::from_str(REQUEST).unwrap();
    edit(&mut value);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn strict_schema_rejects_malformed_or_ambiguous_json() {
    let mutations = [
        REQUEST.replace(
            "\"enabled\": true,",
            "\"enabled\": true, \"enabled\": false,",
        ),
        REQUEST.replace("\"seconds\": 0", "\"seconds\": 0, \"seconds\": 5"),
        REQUEST.replace("\"enabled\": true,", "\"enabled\": true, \"enable\": true,"),
        REQUEST.replace("\"enabled\": true,", ""),
        REQUEST.replace("\"ignore\"", "\"activate\""),
        REQUEST.replace("\"evdev_uinput\"", "\"framework\""),
        REQUEST.replace(
            "{\"enabled\": false, \"seconds\": 0, \"max_bytes\": 0}",
            "[false, 0, 0]",
        ),
        format!("{REQUEST} true"),
        format!("{}0{}", "[".repeat(200), "]".repeat(200)),
    ];
    for bytes in mutations {
        assert_eq!(
            parse(bytes.as_bytes()).err(),
            Some(PolicyError::InvalidJson)
        );
    }
    assert_eq!(parse(&[0xff]).err(), Some(PolicyError::InvalidJson));
    assert_eq!(
        parse(&vec![b' '; MAX_POLICY_BYTES + 1]).err(),
        Some(PolicyError::Oversized)
    );
    assert_eq!(
        parse(&with_edit(|p| p["schema_version"] = json!(3))).err(),
        Some(PolicyError::UnsupportedSchema(3)),
    );
}

#[test]
fn policy_cannot_create_or_widen_an_enrollment() {
    assert_eq!(
        Policy::parse(REQUEST.as_bytes(), &[]).err(),
        Some(PolicyError::UnverifiedProfile)
    );
    assert_eq!(
        parse(&with_edit(
            |p| p["profiles"][0]["accessory"] = json!("usb:0020:0b21:0201:0100:3:Other")
        ))
        .err(),
        Some(PolicyError::UnverifiedProfile),
    );
    assert_eq!(
        parse(&with_edit(
            |p| p["profiles"] = json!([p["profiles"][0], p["profiles"][0]])
        ))
        .err(),
        Some(PolicyError::DuplicateProfile),
    );
    for selection in [
        json!(["everything"]),
        json!(["call_mute"]),
        json!([164]),
        json!([786637]),
    ] {
        assert_eq!(
            parse(&with_edit(
                |p| p["profiles"][0]["blocked_groups"] = selection
            ))
            .err(),
            Some(PolicyError::InvalidJson),
        );
    }
    for edit in [
        with_edit(|p| p["preset"] = json!("block_all")),
        with_edit(|p| p["profiles"][0]["blocked_groups"] = json!(["center", "center"])),
    ] {
        assert_eq!(parse(&edit).err(), Some(PolicyError::InvalidGroups));
    }
    assert_eq!(
        parse(&with_edit(|p| p["profiles"][0]["enabled"] = json!(false))).err(),
        Some(PolicyError::NoEnabledProfile),
    );
    assert_eq!(
        parse(&with_edit(
            |p| p["diagnostics"] = json!({"enabled": true, "seconds": 121, "max_bytes": 4})
        ))
        .err(),
        Some(PolicyError::InvalidDiagnostics),
    );
}

#[test]
fn schema_1_policies_keep_their_settings_for_the_measured_model() {
    let upgraded = parse(SCHEMA_1.as_bytes()).unwrap();
    assert_eq!(
        upgraded.to_json(),
        parse(REQUEST.as_bytes()).unwrap().to_json()
    );

    let mut value: Value = serde_json::from_str(SCHEMA_1).unwrap();
    value["generation"] = json!(69);
    value["preset"] = json!("block_all");
    value["profiles"][0]["evidence"] = json!("xiaomi_pixelos_reforge20261111");
    value["profiles"][0]["blocked_groups"] = json!([]);
    value["recovery"]["paused"] = json!(true);
    value["recovery"]["latch"] = json!("restart_limit");
    let upgraded = parse(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(upgraded.generation(), 69);
    assert!(upgraded.enabled() && upgraded.recovery().paused);
    assert_eq!(
        upgraded.blocked_groups(0),
        enrolled().groups().collect::<Vec<_>>()
    );
    let saved: Value = serde_json::from_slice(&upgraded.to_json()).unwrap();
    assert_eq!(saved["schema_version"], json!(2));
    assert_eq!(saved["recovery"], value["recovery"]);

    let mut two: Value = serde_json::from_str(SCHEMA_1).unwrap();
    let mut second = two["profiles"][0].clone();
    second["usb_serial"] = json!("ANOTHER-UNIT");
    second["blocked_groups"] = json!(["center", "volume_up"]);
    two["profiles"].as_array_mut().unwrap().push(second);
    let merged = parse(&serde_json::to_vec(&two).unwrap()).unwrap();
    assert_eq!(merged.profile_count(), 1);
    assert_eq!(merged.blocked_groups(0), [Group::Center, Group::VolumeUp]);

    two["profiles"][0]["evidence"] = json!("some_other_phone");
    assert!(parse(&serde_json::to_vec(&two).unwrap()).is_err());
}

#[test]
fn blocked_groups_are_those_the_accessory_has() {
    let policy = parse(REQUEST.as_bytes()).unwrap();
    assert_eq!(policy.blocked_groups(0), [Group::Center]);
    let absent = parse(&with_edit(|p| {
        p["profiles"][0]["blocked_groups"] = json!(["call", "tracks"])
    }))
    .unwrap();
    assert_eq!(absent.blocked_groups(0), [Group::Tracks]);
    let all = parse(&with_edit(|p| {
        p["preset"] = json!("block_all");
        p["profiles"][0]["blocked_groups"] = json!([]);
    }))
    .unwrap();
    assert_eq!(
        all.blocked_groups(0),
        [
            Group::Center,
            Group::VolumeUp,
            Group::VolumeDown,
            Group::Tracks,
            Group::Assistant,
            Group::Other,
        ]
    );
    assert!(
        Group::Center
            .effects()
            .contains(&"Answer or end cellular call")
    );
}

#[test]
fn only_wired_earphone_inputs_qualify() {
    assert_eq!(
        enrolled().id(),
        "usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1"
    );
    let no_scan = Candidate {
        event_types: &[0, 1],
        misc: &[],
        keys: &[LinuxKey(0xe2)],
        ..earphones(1)
    };
    let hook = Accessory::from_candidate(&no_scan).unwrap();
    assert_eq!(hook.groups().collect::<Vec<_>>(), [Group::Center]);

    let keys = |keys: &'static [LinuxKey]| Candidate {
        keys,
        ..earphones(1)
    };
    let refused = [
        (
            "virtual",
            Candidate {
                is_virtual: true,
                ..earphones(1)
            },
        ),
        (
            "not_usb",
            Candidate {
                usb: None,
                ..earphones(1)
            },
        ),
        (
            "input_id",
            Candidate {
                input_id: [5, 0x20, 0x0b21, 0x0201],
                ..earphones(1)
            },
        ),
        (
            "input_id",
            Candidate {
                input_id: [3, 0x20, 0x0b22, 0x0201],
                ..earphones(1)
            },
        ),
        (
            "no_audio",
            Candidate {
                usb: Some(UsbHid {
                    audio: false,
                    ..USB
                }),
                ..earphones(1)
            },
        ),
        (
            "event_types",
            Candidate {
                event_types: &[0, 1, 4, 5],
                ..earphones(1)
            },
        ),
        (
            "event_types",
            Candidate {
                event_types: &[0, 1, 2, 4],
                ..earphones(1)
            },
        ),
        (
            "event_types",
            Candidate {
                event_types: &[0, 1, 3, 4],
                ..earphones(1)
            },
        ),
        (
            "misc",
            Candidate {
                misc: &[3, 4],
                ..earphones(1)
            },
        ),
        (
            "properties",
            Candidate {
                properties: &[1],
                ..earphones(1)
            },
        ),
        (
            "name",
            Candidate {
                name: "a\u{7}",
                ..earphones(1)
            },
        ),
        ("no_buttons", keys(&[])),
        ("other_keys", keys(&[LinuxKey(30), LinuxKey(0xa4)])),
        ("other_keys", keys(&[LinuxKey(102), LinuxKey(0xa4)])),
        (
            "other_keys",
            keys(&[LinuxKey(0x72), LinuxKey(0x73), LinuxKey(116)]),
        ),
        ("other_keys", keys(&[LinuxKey(0xa4), LinuxKey(158)])),
        ("other_keys", keys(&[LinuxKey(0xa4), LinuxKey(172)])),
        ("other_keys", keys(&[LinuxKey(0xa4), LinuxKey(0x110)])),
        ("other_keys", keys(&[LinuxKey(0xa4), LinuxKey(0x130)])),
    ];
    for (reason, device) in refused {
        assert_eq!(Accessory::from_candidate(&device), Err(reason));
    }
}

#[test]
fn a_model_matches_exactly_and_other_input_is_untouched() {
    let policy = parse(REQUEST.as_bytes()).unwrap();
    let others = [
        Candidate {
            is_virtual: true,
            ..earphones(2)
        },
        Candidate {
            usb: None,
            ..earphones(3)
        },
        Candidate {
            name: "Generic Xiaomi Type-C Earphones 2",
            ..earphones(4)
        },
        Candidate {
            input_id: [3, 0x20, 0x0b21, 0x0202],
            ..earphones(5)
        },
        Candidate {
            usb: Some(UsbHid {
                revision: 0x0101,
                ..USB
            }),
            ..earphones(6)
        },
        Candidate {
            usb: Some(UsbHid {
                interface: 4,
                ..USB
            }),
            ..earphones(7)
        },
    ];
    assert!(policy.targets(&others).unwrap().is_empty());

    for changed in [
        Candidate {
            event_types: &[0, 1, 4, 5],
            ..earphones(8)
        },
        Candidate {
            keys: &[LinuxKey(0xa4)],
            ..earphones(9)
        },
        Candidate {
            properties: &[1],
            ..earphones(10)
        },
    ] {
        assert_eq!(
            policy.targets(&[changed]).err(),
            Some(MatchError::ChangedCapabilities)
        );
    }
    assert_eq!(
        policy.targets(&[earphones(1), earphones(2)]).err(),
        Some(MatchError::Ambiguous),
    );
}

#[test]
fn revalidation_requires_the_same_live_node_and_a_unique_fresh_inventory() {
    let policy = parse(REQUEST.as_bytes()).unwrap();
    let target = policy.targets(&[earphones(1)]).unwrap().pop().unwrap();
    assert_eq!(target.instance().inode, 1);
    assert_eq!(
        policy.revalidate(&target, &earphones(1), &[earphones(1)]),
        Ok(true)
    );
    let renamed = Candidate {
        name: "Replacement",
        ..earphones(1)
    };
    let with_switch = Candidate {
        event_types: &[0, 1, 4, 5],
        ..earphones(1)
    };
    for opened in [renamed, with_switch] {
        assert_eq!(
            policy.revalidate(&target, &opened, &[earphones(1)]),
            Ok(false)
        );
    }
    assert_eq!(
        policy.revalidate(&target, &earphones(2), &[earphones(2)]),
        Ok(false)
    );
    assert_eq!(policy.revalidate(&target, &earphones(1), &[]), Ok(false));
    assert_eq!(
        policy.revalidate(&target, &earphones(1), &[earphones(1), earphones(2)]),
        Err(MatchError::Ambiguous),
    );
    let newer = parse(&with_edit(|p| p["generation"] = json!(1))).unwrap();
    assert_eq!(
        newer.revalidate(&target, &earphones(1), &[earphones(1)]),
        Ok(false)
    );
}

#[test]
fn inactive_policy_and_recovery_inhibit_targets() {
    assert!(
        Policy::inactive()
            .targets(&[earphones(1)])
            .unwrap()
            .is_empty()
    );
    for (field, value) in [
        ("paused", json!(true)),
        ("boot_disabled", json!(true)),
        ("latch", json!("restart_limit")),
    ] {
        let policy = parse(&with_edit(|p| p["recovery"][field] = value)).unwrap();
        assert!(policy.targets(&[earphones(1)]).unwrap().is_empty());
    }
    let no_groups = parse(&with_edit(|p| {
        p["profiles"][0]["blocked_groups"] = json!([])
    }))
    .unwrap();
    assert!(no_groups.targets(&[earphones(1)]).unwrap().is_empty());
}
