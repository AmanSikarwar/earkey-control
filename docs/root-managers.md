# Root managers

One ZIP installs on KernelSU, Magisk and APatch. Only the ReSukiSU fork of KernelSU has been tried on a phone. The installer says that Magisk and APatch are untested. [Compatibility](compatibility.md), [Stage 6 evidence](stage-6-plan.md)

| Manager | How the installer recognizes it | Ways to control EarKey |
| --- | --- | --- |
| KernelSU and forks | `KSU=true` | Settings page, Action button, root commands |
| APatch | `APATCH=true` | Settings page, Action button, root commands |
| Magisk | A nonzero `MAGISK_VER_CODE` with neither marker above | Action button from Magisk 28.0, root commands. Magisk has no built-in settings page |

KernelSU and APatch also set `MAGISK_VER_CODE`, so it counts only when their own markers are absent. The installer stops if both `KSU` and `APATCH` are true, or if it recognizes nothing.

Older Magisk versions, 28.0 among them, check the ZIP for `META-INF/com/google/android/updater-script` and run the `update-binary` next to it. The package has both files. The current version no longer needs them, and KernelSU and APatch do not use them. An install from recovery stops before it changes anything.

The Action button does one thing at a time, depending on the saved state:
1. Nothing enrolled: enroll the connected Type-C earphones and block every button. It never enrolls the 3.5 mm jack by itself.
2. Stopped after repeated failures: clear the failure stop.
3. Kept off after reboot: allow blocking again.
4. Paused: resume.
5. Enrolled but never set up: block every button.
6. Turned off: turn blocking on.
7. Otherwise: pause.

It then shows the current state after three seconds.

Installation must check API ≥31, packaged/measured ABI, executable loading, manager support and access prerequisites. Distinguish installable-inactive from supported-active. Keep `module.prop` at ZIP root and use documented `customize.sh`, `service.sh`, `uninstall.sh`, optional `action.sh`, and `skip_mount` as appropriate. No installation in custom recovery. Preserve the manager's WebUI permissions and contexts; do not chmod broadly.

Run long-lived work only from a non-blocking service stage, resolving the hook's own location. No accessory wait/event loop in post-fs-data, preinit/init injection or global service directories. Handle single-instance locking, paused updates and cleanup of verified module-owned processes only. Late loading and instant manager disable are unsupported until tested; document reboot requirements honestly.

Checked on 23 December 2026 in the managers' sources: [Magisk guide](https://github.com/topjohnwu/Magisk/blob/master/docs/guides.md), [Magisk 28.0 installer](https://github.com/topjohnwu/Magisk/blob/v28.0/app/core/src/main/java/com/topjohnwu/magisk/core/tasks/FlashZip.kt), [Magisk changelog](https://github.com/topjohnwu/Magisk/blob/master/docs/changes.md), [KernelSU module guide](https://github.com/tiann/KernelSU/blob/main/website/docs/guide/module.md), [APatch module environment](https://github.com/bmax121/APatch/blob/main/apd/src/module.rs), and [APatch page bridge](https://github.com/bmax121/APatch/blob/main/app/src/main/java/me/bmax/apatch/ui/WebUIActivity.kt).

Earlier sources: [KernelSU module guide](https://kernelsu.org/guide/module.html), [KernelSU WebUI](https://kernelsu.org/guide/module-webui.html), [Magisk development guide](https://topjohnwu.github.io/Magisk/guides.html), [APatch APM guide](https://apatch.dev/apm-guide.html). Research date and APatch documentation ambiguity are in [research](research.md). Do not install or replace a metamodule or infer a common mounting policy from these overlapping layouts.
