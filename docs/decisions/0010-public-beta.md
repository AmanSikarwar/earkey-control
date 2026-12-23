# Public beta decision

Date: 23 December 2026. Status: **Accepted.** The maintainer asked to publish the module so that anyone can use it, and chose to publish a beta as soon as it is built. Each publication still needs the maintainer's explicit approval.

## Context

Decision D03 of the [project contract](../project-contract.md) allows a release only when everything is implemented and accepted on real hardware. The maintainer has one phone, and the buttons on the only earphones are damaged. Waiting for that evidence would keep the module from the people who could provide it.

## Decision

- A GitHub pre-release may be published once the host tests pass, two clean builds match, and the exact package installs and runs on the reference phone without failures.
- It does not need a real button press, a second phone, Magisk or APatch. The release notes must say at the top what was not tested.
- Nothing becomes Verified through a beta. Support levels still follow [compatibility](../compatibility.md).
- D03 still applies to a stable release.

This knowingly departs from D03 and from the specification's order of implementation, acceptance and publication. The specification's bytes are unchanged.

## Consequences and residual risk

- Some users will meet untested combinations. The limits are the checks before any input is taken, an inactive first start, Pause, the failure stop, and the refusal of mixed inputs.
- Later packages reach users through `update.json`, so a faulty release needs a corrected version. Published files are never replaced.
