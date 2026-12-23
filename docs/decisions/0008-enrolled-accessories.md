# Enrolled accessories decision

Date: 23 December 2026. Status: **Accepted.** The maintainer asked for a module that works on all devices and that anyone can install, and approved this change as part of the plan for a public beta. It replaces the fixed profiles of [decision 0005](0005-rom-and-kernel-independent-evidence.md) and the enrollment record of [decision 0003](0003-enrollment-record.md). Acceptance does not authorize device access or installation.

## Context

The worker accepted one phone model on one Android version with one earphone model, all written into the code. Everyone else needed a new release. Matching also used the USB serial number, so a replacement pair of the same earphones needed a new enrollment, and earphones without a serial could never qualify.

## Decision

**Which inputs qualify.** `enroll` stores every connected input that passes all of these checks. `NoCandidate` names the first one that each other input fails.

| Label | Requirement |
| --- | --- |
| `virtual` | A physical device |
| `not_usb`, `input_id` | An interface driven by `usbhid`, whose USB, HID and input IDs agree |
| `no_audio` | The same USB device also has an audio interface |
| `event_types`, `misc`, `properties` | Only key and scan events, and no input properties. Switches, axes, touch and LEDs are refused |
| `no_buttons`, `other_keys` | At least one key, and only keys that belong to a button group |

**Button groups.** One table maps each key that earphones may carry to Center, Volume Up, Volume Down, Tracks, Assistant, Call or Other. A key outside the table, such as a letter, Power, Home, Back or an arrow, refuses the whole input. Block all covers every group the earphones have.

**Matching.** An enrollment holds the vendor, product, input version, USB revision, interface, name and key set. It has no serial number, so it covers every unit of that model. Two matching inputs at once are still refused, and the input is still checked again after opening.

**Phone.** The worker no longer reads or compares the phone model, ROM, kernel or Android version. The installer requires arm64 and Android 12 or later.

**Key layout.** The `Generic.kl` digest check and its `sha2` dependency are gone, because the groups come from Linux key codes. Android gives the virtual device the same `Vendor_*` layout as the earphones, but not a layout chosen by device name. If such a layout exists, the worker runs only when every group is blocked, and otherwise reports `needs_block_all`.

**Scan codes.** The engine passes them on and no longer compares them with a measured HID usage.

**Upgrade.** Schema 1 files are read as schema 2 with the same generation, settings, pause and latch. The three schema 1 evidence names all meant the same earphones, so they become one enrollment. The next save writes schema 2, after copying the old file to `policy.v1.json` or `enrollments.v1.json` in the private directory.

**Removed commands.** `check`, `proxy-check`, `passthrough` and `supervise` served the reference phone measurements and depended on the fixed profile.

## Consequences and residual risk

- The effects listed for each group are what Android normally does with those keys. They were observed only on the reference phone and earphones.
- Earphones whose buttons share an input with a refused key stay untouched. The reported label shows why.
- A headset or USB audio adapter with media keys qualifies even if it is not a pair of earphones. Only an explicit `enroll` selects it.
- An older module cannot read schema 2 and stays inactive. [Rollback](../policy.md#migration-and-rollback) uses the copies.
- Layouts from an APEX named by `input_device.config_file.apex` are not checked.
- No phone or earphones other than the reference pair have been tested.

## Sources

Checked on 23 December 2026: [Android layout lookup](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/input/InputDevice.cpp), [Android `Generic.kl`](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/data/keyboards/Generic.kl), and the Linux 6.12 [HID key mapping](https://github.com/torvalds/linux/blob/v6.12/drivers/hid/hid-input.c) and [generic HID driver](https://github.com/torvalds/linux/blob/v6.12/drivers/hid/hid-generic.c).
