# Failure count reset decision

Date: 23 December 2026. Status: **Accepted.** The maintainer chose this on 23 December 2026 after being told that it changes the specification's rule. Acceptance does not authorize device access, installation or a reboot.

## Context

The specification's failure handling section and [ADR-005](0001-initial-design.md) latch the module inactive after three worker failures in one boot. The supervisor followed that rule: its failure count was reset only by clearing the latch or restarting the daemon, so three unrelated faults latched it however far apart they were.

On 23 December 2026 the reference phone was found with the latch set since 21 December, and nothing had been blocked since then. The cause is unknown, because the logs were gone. It is not established that spread-out failures caused it.

## Decision

- The supervisor resets its failure count once a worker has reported uninterrupted progress for 10 minutes (`HEALTHY`).
- Three failures without such a run between them still set the durable latch, which still needs explicit recovery.
- The last fault stays in the status after a reset.
- Restart spacing, the progress, pause and kill deadlines, the pause and boot escapes and the `Unsafe` state are unchanged.
- The original specification file is unchanged. This record amends its three-failures-per-boot rule.

## Consequences and residual risk

- Isolated faults no longer switch blocking off for good.
- A fault that keeps returning more than 10 minutes apart never sets the latch. Each time, the supervisor stops the worker, the earphones are released and blocking resumes after the restart delay. Presses in that gap reach Android.
- A worker waiting for the earphones also counts as healthy, because it reports progress.
- The 10 minutes is a chosen value, not a measured one.
