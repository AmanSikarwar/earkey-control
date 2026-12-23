# Policy and migration contract

Stage 2 implements the initial schema and host-side storage and identity checks in [earkey-policy](../crates/earkey-policy). ADR-006 selects `/data/adb/earkey_control/policy.json` for all managers. The installer will provision the root-owned directory at mode 0700. The library checks that directory and requires regular, single-link root-owned policy files at mode 0600.

## Schema v2

Every field is required. The top level, profiles, diagnostics and recovery are JSON objects. Lists are ordered JSON arrays. The parser rejects unknown and duplicate members, malformed UTF-8, extra JSON values, unsupported versions and positional arrays in place of objects.

| Field | Allowed values and behavior |
| --- | --- |
| `schema_version` | Integer `2` |
| `generation` | Unsigned 64-bit integer. Zero identifies missing storage or the first write request. Saved generations start at one |
| `enabled` | Boolean master enable. An enabled policy requires an enabled enrolled profile |
| `preset` | `block_all` or `custom` |
| `profiles` | Zero to eight profiles for distinct enrolled accessories |
| `requested_backend` | `evdev_uinput`, the candidate backend |
| `unknown_accessory` | `ignore` |
| `diagnostics` | `enabled` boolean, `seconds` and `max_bytes` integers. Disabled requires both limits to be zero. Enabled allows 1–120 seconds and 1–65,536 bytes |
| `recovery` | `paused` and `boot_disabled` booleans, `latch` either `clear` or `restart_limit` |

Each profile requires `accessory`, `enabled` and `blocked_groups`. `accessory` is the ID of an enrollment, such as `usb:0020:0b21:0201:0100:3:Generic Xiaomi Type-C Earphones 1`: transport, vendor, product, input version, USB revision, interface and name. A jack's ID has no revision or interface. A policy that names an accessory without an enrollment is rejected, so policy data cannot add a device.

`blocked_groups` is empty for Block all, which covers every group the accessory has. Custom accepts a unique list of `center`, `volume_up`, `volume_down`, `tracks`, `assistant`, `call` and `other`. A group that the accessory lacks has no effect. An empty Custom selection yields no target. Input is limited to 16 KiB, including whitespace. Fresh storage has no profiles, generation zero, master enable off and diagnostics off. [Synthetic example](../tests/fixtures/identity/reference-policy.json)

| Group | Linux keys |
| --- | --- |
| Center | `PLAYPAUSE`, `MEDIA`, `PLAY`, `PLAYCD`, `PAUSE`, `PAUSECD`, `STOPCD` |
| Volume Up, Volume Down | `VOLUMEUP`, `VOLUMEDOWN` |
| Tracks | `NEXTSONG`, `PREVIOUSSONG`, `FASTFORWARD`, `REWIND` |
| Assistant | `VOICECOMMAND`, `ASSISTANT` |
| Call | `PHONE`, `PICKUP_PHONE`, `HANGUP_PHONE`, `MICMUTE` |
| Other | `MUTE`, `MENU`, `EJECTCD`, `RECORD`, `BASSBOOST`, `UNKNOWN`, `SLOW`, `SHUFFLE`, `MEDIA_REPEAT`, and `BTN_0` to `BTN_5` on a jack |

A group is one button signal or a set of closely related ones. Android decides what a signal does, so Center covers playback, track changes, the assistant and calls together. On the reference earphones these all use one key, and they cannot be blocked separately. [Discovery evidence](discovery/reference-2026-11-04.md)

## Identity and target selection

[Decision 0008](decisions/0008-enrolled-accessories.md) and, for a jack, [decision 0009](decisions/0009-jack-and-several-inputs.md) list the checks an input must pass to be enrolled. To be selected later, a candidate must match the enrollment's transport, IDs and name, and then its complete event, key, scan and property sets. A candidate that matches the identity but not the capabilities is refused as `ChangedCapabilities`; enrolling again replaces the record. Two matching candidates are refused as `Ambiguous`. Event numbers never establish identity.

The returned target carries the policy generation and a transient node instance. Post-open validation compares observations from the opened descriptor with a fresh inventory that still resolves the same unique target. A reconnect requires a new selection and post-open validation.

## Transactions and updates

A save takes the generation the caller edited. Updates lock the private directory, validate existing and requested policies, reject stale writers, preserve recovery fields, and assign the next generation. The store writes an exclusive same-directory temporary file, synchronizes its contents, atomically replaces the old file, then synchronizes the directory. If that last sync fails, the API reports uncertain durability and identifies the replacement generation so the caller can reload and reconcile. Ordinary edits cannot clear pause or recovery latches. Dedicated generation-checked operations handle pause, resume, next-boot disable/enable and the restart latch; the supervised lifecycle and root interface own when those operations are invoked. The host supervisor exposes explicit latch clear but does not persist state itself; the adapter must write the durable latch before considering any future start.

Boot disable creates and synchronizes the private `stay-inactive` marker before replacing the policy. Boot enable validates the marker, replaces the policy, then removes and synchronizes the marker. If removal fails after the save, the API reports the saved generation and an incomplete recovery, and the marker still inhibits pre-open access. A failed boot disable leaves the marker in place rather than failing open.

The supervisor never opens input devices, so it has no verified enrollments. `Store::recovery` applies every storage and policy check except matching profiles to enrollments, and returns only the recovery state. `Store::latch_restart_limit` uses the same check to persist the restart latch at the current generation, preserving the rest of the policy; it changes nothing if the latch is already set. Parsing without enrollments is crate-private, so device selection still comes only from `Store::load` with verified enrollments. A gate built from this read can only allow the worker to start; the worker must load the full policy before opening any candidate. The `stay-inactive` marker is still checked separately.

Enrollments live in a separate root-owned `0600` `enrollments.json`, schema version 2, holding at most eight accessories with distinct IDs. Each holds the transport, input ID, name and key set, and no serial number. Only `Store::enroll` writes it, with an `Accessory` from `Accessory::from_candidate`. Records read from the file are validated again. Ordinary policy saves cannot change it. The worker reads `Store::enrollments` to verify the policy before selecting devices.

A successful save reports a saved generation only. The worker must independently acknowledge the exact generation before the UI reports active policy. The model refuses new targets when inactive or when recovery inhibits activation. Live application must preserve the current press sequence and honor the separate future-boot and pause controls. Corrupt storage yields an error and requires the consumer to remain inactive. A rejected update leaves the last good policy intact.

## Migration and rollback

Schema 1 policies and enrollments are validated, then read as schema 2 with the generation, master enable, blocked groups, pause, boot disable and latch unchanged. The next save writes schema 2. Before the first replacement, the store copies the old file unchanged to `policy.v1.json` or `enrollments.v1.json` in the same private directory. Each copy is made only when its file is replaced, so one may exist without the other. A schema 1 enrollment copy contains the serial number of the enrolled earphones. Uninstalling removes both copies.

The store refuses to overwrite an unreadable, corrupt or future-version policy, including with factory defaults. A module that knows only schema 1 rejects schema 2 and stays inactive. To go back to one, install it, then as root replace `policy.json` and `enrollments.json` with the copies that exist, keeping owner `0:0` and mode `0600`, and reboot. Settings saved after the upgrade are lost. This rollback has not been run on a phone. [Validation T23](validation-plan.md#physical-t01t28-matrix)
