# Shorted and noisy button decision

Date: 23 December 2026. Status: **Accepted.** The maintainer stated that EarKey exists to stop unwanted presses from a damaged earphone wire, and approved this change as part of the plan for a public beta. Acceptance does not authorize device access or installation.

## Context

A damaged wire can hold a button down, or press it many times a second. The worker handled both badly:

- It started a session only with every key up. A button that was shorted when the earphones connected kept it in `not_neutral`, so nothing was blocked.
- It applied saved changes only with every key up, so a stuck blocked button held them up.
- When the input queue overflowed (`SYN_DROPPED`), the session ended as a fault. Three such failures set the restart latch and stopped blocking.
- A press or release that arrived alone was a malformed frame, also a fault. A key-state query (`EVIOCGKEY`) discards queued key records, so the worker could cause this itself.

## Decision

- **Taking over a held key.** If every held key is in a blocked group, the worker writes a release for each to the physical node before the grab, so Android sees the button let go. It then grabs and checks the queue. A press in the queue may have reached Android, so the worker releases the grab and tries again, up to 16 times. If an allowed key is held, it waits as before. If another program holds the grab, the worker reports it before writing anything.
- **Handoff.** A saved change waits only for keys Android can see as down.
- **Overflow.** If no forwarded key is down, the engine takes the current key state as its new starting point and continues. A key found down there stays hidden until it is released. If a forwarded key is down, the session ends, releases it on the proxy, and starts again after the normal poll delay. Neither case counts as a failure.
- **Half pairs.** A release or repeat without a press, a second press without a release, and a scan code without a key are ignored.
- **Counts.** While active, `worker.status` lists the presses read and hidden per blocked control in the current session, updated at most every five seconds. It holds no times or order.

## Consequences and residual risk

- When earphones connect with a shorted button, Android has already seen that press. One action, such as play or pause, can still happen.
- An allowed press that is lost in an overflow does nothing. It is never left held down.
- Writing to the physical node is new. The worker writes only releases of keys that the kernel reports as down on that node, only for blocked groups, and only without a grab.
- The host tests cover this with virtual input devices in a Linux kernel. No damaged earphones have been measured.
