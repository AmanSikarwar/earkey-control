# Headphone jack and several inputs decision

Date: 23 December 2026. Status: **Accepted.** The maintainer approved 3.5 mm jack support and several inputs at once as part of the plan for a public beta. Acceptance does not authorize device access or installation.

## Context

The worker used only the first enrolled input it found. Some USB earphones have more than one input, and a jack input exists all the time, even with nothing plugged in. With a jack enrolled, USB earphones might never have been blocked.

The [specification](../requirements/Wired_Earphone_Module_Agent_Specification.md) (section on device selection) says that shared analog headset nodes need a separate preservation design, and that a USB profile must not be generalized to a phone's internal headset node. This record is that design.

## Decision

**Jack inputs.** `enroll jack` accepts an input only if all of these hold:
- A sound card registered it. Linux places such an input directly under `sound/cardN`. The name alone is never enough.
- It has only key and scan events. An input that also reports plug switches is refused, because grabbing it would hide headset detection from Android.
- It carries only keys from the button table of [decision 0008](0008-enrolled-accessories.md), or the numbered buttons `BTN_0` to `BTN_5` that sound cards use for unassigned resistor values. The numbered buttons belong to Other, and remain refused on USB.

**Separate commands.** `enroll usb` and `enroll jack` replace `enroll`, so nobody takes over the jack without asking for it. A jack enrollment applies to whatever is plugged into the jack.

**One thread, proxy and grab per input.** Each input waits, starts, stops and applies settings by itself. An unplugged, refused or held input does not delay another one. A refused accessory no longer blocks the others.

**Progress.** The worker sends progress only after every input's thread has advanced since the last report. One hung input therefore still makes the supervisor restart the worker. A fault that waiting cannot resolve in one input ends all of them, and counts as one failure.

**Status.** `state` and `active_generation` summarize all inputs. The generation is the oldest one in force, so a saved change stays pending until every active input uses it. With more than one input, `input=<state>|<id>` lists each. `blocked_presses` adds them up.

## Consequences and residual risk

- Phones that report jack buttons and plug switches on one input are refused. That includes the MediaTek `ACCDET` driver, whose input also has no sound-card parent, so 3.5 mm earphones are unsupported there.
- While a jack is enrolled and blocking is on, its input stays grabbed with nothing plugged in.
- Many phones have a key layout named after the sound card. There the jack works only with Block all, as decision 0008 explains.
- The reference phone's jack input has the required shape, but it has not been grabbed. This design is tested only with synthetic Linux inputs.

## Sources

Checked on 23 December 2026: Linux 6.12 [`sound/core/jack.c`](https://github.com/torvalds/linux/blob/v6.12/sound/core/jack.c) and Xiaomi's published [MediaTek `accdet.c`](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/begonia-r-oss/drivers/misc/mediatek/accdet/mt6359/accdet.c).
