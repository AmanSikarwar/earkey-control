# Stage 6 plan — KernelSU integration

Date: 11 November 2026. Stage 6 turns the Stage 4 and 5 diagnostics into the installable `earkey_control` module. The backlog exit criterion is unchanged: an experimental release candidate with complete reference-phone evidence. It covers boot with and without the accessory, reconnect, live change, update, disable, uninstall and rescue, and mountless operation without a metamodule where supported.

| Increment | Scope | State |
| --- | --- | --- |
| 6.1 Root control commands | `enroll`, `status`, `apply <selection> [enable|disable]` (without either, the saved master switch is kept), `enable`, `disable`, `pause`, `resume`, `disable-next-boot`, `enable-next-boot` over the private store. Enrollment only from a unique live observation, policy writes that keep recovery state, and status without serials | implemented, host-tested |
| 6.2 Production worker loop | `earkey-worker run`: load enrollments and the verified policy each pass. Wait without failing while disabled, recovery-inactive, unreadable, accessory-absent, not neutral or grab-conflicted. Forward with the policy's blocked groups, reacquire on a new saved generation, and return to waiting on unplug | implemented, end-to-end container test |
| 6.3 Supervisor daemon | `earkey-worker daemon`: unbounded supervision of `run` with the real persisted restart latch, `clear-latch` to resume, `worker.status`/`supervisor.status` runtime files, and `status` reporting saved and active generations separately | implemented, container-tested |
| 6.4 Module package | `module/` plus `tools/package-module.py`: KernelSU boot-mode, arm64 and API 31 installer checks; a 0700 private store created or kept; `service.sh` starts the daemon only for the pinned digest; `uninstall.sh` stops only this module's processes and removes the store; runtime license files bundled; inactive after a fresh install | 0.1.0-alpha.1 install plan passed on the reference phone; 0.1.0-alpha.2 (readiness-progress fix) passed its boot check on the reference phone |
| 6.5 Offline WebUI | `webui/` (TypeScript 6.0.3): state, recovery, Pause now, master switch, Block all and measured Custom groups. Fixed operations use the synchronous `ksu.exec` bridge under a self-only CSP | Alpha.3 status displayed the saved latch in the installed manager. Alpha.4 has host evidence for confirmed policy and pause status |
| 6.6 Reference evidence | Validate the upgrade, settings retention, a held-key policy change and immediate pause | Upgrades alpha.3→4→5→6 kept settings. Alpha.6 on kernel `g1137338f9583` and ROM `20261111-0405` blocked all controls with the existing enrollment. Pause during a hold, next-boot disable, boot with the earphones connected and a policy change during a hold passed; the change leaked one repeat pair while ungrabbed. [Alpha.6 install](#alpha6-install-on-an-updated-kernel-and-rom-13-november-2026), [rescue and held-key checks](#alpha6-rescue-boot-and-held-key-checks-13-november-2026) |

Each increment goes through its own PR. Phone runs need separate maintainer authorization.

## Module package 0.1.0-alpha.3

The package is built by `tools/package-module.py` from the pinned worker. Two clean builds from `47f7e58` gave identical 928,408-byte ELFs, SHA-256 `284ecfeb0405598a254f018d2ee17ad6ce79f873a58f73d5bc5ceb509bbd2b21`. They pass the NDK pins and ELF checks: API 31, four `LOAD` segments aligned to `0x4000`, only `libc`/`libdl`, all 93 imports in API 31, and no host paths. The ELF is kept at `target/stage6/47f7e58/earkey-worker-arm64-api31`. The ZIP has `module.prop` at its root, the scripts, `skip_mount`, `bin/earkey-worker` with its digest, the compiled WebUI under `webroot/`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `licenses/<crate>-<version>/` for every crate in the Android dependency tree. Two builds of `earkey-control-0.1.0-alpha.3.zip` were byte-identical: 535,352 bytes, SHA-256 `cf29c568f950059593098bba47b1c18005073a6d8e0ed6f81431ba7f4c8a4f50`.

Alpha.3 adds the WebUI. `status` now also prints one `control=<name>:<effect>|...` line for each measured control of each enrolled accessory, and the WebUI offers only those controls. Alpha.2 (`05371b5e…41ad`, worker `2179496b…4dca`) is the build that passed the boot check below.

Alpha.2 differs from alpha.1 in two ways. The worker now sends progress frames while it waits for `system_server` to open the proxy, so a slow early boot no longer trips the 1 s progress deadline. The installer now prints the installed worker path, not the `modules_update` staging path.

**Install behavior:**
- `customize.sh` requires the boot-mode KernelSU installer (`BOOTMODE=true`, `KSU=true`), arm64 and API 31 or later.
- It creates `/data/adb/earkey_control` as `0:0` `0700`, or keeps an existing one, so updates preserve settings. It refuses a symlinked store.
- With no policy, the policy is inactive and disabled, so the daemon starts and the worker waits as `disabled` without opening any device.

**Service and uninstall:**
- `service.sh` starts `earkey-worker daemon` in the background, only if the binary matches its digest and the store is a real directory.
- `uninstall.sh` runs when the manager prunes the module (before the services stage at boot), or during a full KernelSU uninstall. It stops only processes whose executable is this module's binary (`daemon` with SIGTERM, a 5 s bound, then SIGKILL; then any `run`). It then **removes the private store, including the policy, the enrollment serial and the runtime status**. Keeping settings across an uninstall is not offered yet.

**WebUI:** open the module in the KernelSU manager. The page runs only the fixed `earkey-worker` operations: `status`, `enroll`, `enable`, `disable`, `pause`, `resume`, `disable-next-boot`, `enable-next-boot`, `clear-latch`, and `apply` with `block-all`, `passthrough` or a list of measured group names. It calls the manager's synchronous `ksu.exec(command)` bridge with a 15 s `timeout`. Status refreshes every 3 s while the page is visible. Device text is rendered only as text, and the CSP allows only the page's own scripts and styles. The bridge comes from the KernelSU manager source (`WebViewInterface.kt`, `exec(cmd)`). That ReSukiSU exposes the same interface is unverified until the phone run.

**Use, as root, with `M=/data/adb/modules/earkey_control/bin/earkey-worker`:**
1. `$M enroll` with the earphones connected.
2. `$M apply block-all enable`, or `$M apply center enable`, and so on.
3. `$M status` reports the saved and active generations.

Stopping without the earphone buttons: `$M pause` or `$M disable-next-boot`. After repeated faults: `$M clear-latch`.

**Install plan (each run needs authorization):**
1. Install the ZIP with `ksud module install`.
2. Reboot and confirm the daemon runs, with `worker.status` showing `disabled`.
3. `enroll`, then `apply block-all enable`. Confirm `active_generation` matches and that the maintainer sees the earphone buttons blocked and the phone keys working.
4. `apply center enable` live; confirm only Center is blocked.
5. `pause`, then `resume`.
6. Unplug, then replug.
7. Reboot with the earphones connected and confirm blocking resumes.
8. Mark the module for removal, reboot, and confirm the store and processes are gone.

## First install results (0.1.0-alpha.1, 11 November 2026)

This was an authorized run on the reference phone with the reforge kernel `4.14.357-reforge-g9b21e3df6c0a`, using ZIP `4d515ea2bd4d9b5a7a49a5aa40478ea9408e546bdf222c394ef1869970300955` and worker `3327239e45c7179e302fda9023cd784348277006c9537daec9002631f441d26c`. The maintainer reported the button results; the phone reported the states. Raw logs stay private.

| Step | Result |
| --- | --- |
| 1. Install | Staged correctly with the pinned digest |
| 2. Reboot | `daemon` and `run` running; `worker.status` `disabled`; inactive |
| 3. Enroll, block all | `enrolled:xiaomi_pixelos_reforge20261110`; generation 1 active with all three groups; the maintainer pressed every control and none acted |
| 4. Center live | Generation 2 active without a restart; the maintainer confirmed only Center was blocked |
| 5. Pause, resume | The proxy was gone 0.66 s after `pause` (`Inactive(Paused)`) and Center worked while paused; `resume` activated generation 4 |
| 6. Unplug, replug | The worker returned to waiting and reacquired the earphones; the maintainer confirmed the expected behavior |
| 7. Reboot connected | Generation 4 active, Center blocked and Volume Up working, as confirmed by the maintainer. The supervisor recorded one `ProgressStalled` failure (see below) |
| 8. Remove | After marking for removal and rebooting: module directory, staged update, private store, all `earkey-worker` processes and the proxy are gone. The other six modules, the `ksud` digest, the metamodule link and enforcing SELinux are unchanged |

The first removal attempt did not run because wireless ADB was offline; the retry ran and passed.

Step 7's failure came from the worker loop sending no progress frames while it waited for `system_server` to open the proxy. Early in boot that wait can exceed the 1 s progress deadline. One such failure only restarts the worker, but three in a row would latch blocking off. Alpha.2 fixes this, and the run test now holds Android back for 1.6 s and requires progress throughout.

## Alpha.2 boot check (11 November 2026)

This was an authorized run with the same phone and kernel, using ZIP `05371b5eb6a8fbb4d9f3db8415e527d4fe7d42ce2060830ff91db3fc26ec41ad` and worker `2179496b26d866d9b73c824658db45ee2961b9db58276aca81b83ac9f8f74dca`. The store was empty, because the alpha.1 removal had deleted it.

| Step | Result |
| --- | --- |
| Install | Staged with the pinned digest; the installer printed `/data/adb/modules/earkey_control/bin/earkey-worker` |
| Reboot | Inactive: `worker.status` `disabled`; supervisor `failures=0` |
| Enroll, Center | `enrolled:xiaomi_pixelos_reforge20261110`; generation 1 active with Center blocked |
| Reboot, earphones absent | The maintainer plugged them in only after boot. The worker waited as `waiting_accessory` and acquired them on plug-in without restarting; `failures=0` |
| Reboot, earphones connected | Generation 1 active at 87 s uptime with the original `run` process; supervisor `failures=0`, `last_fault=none`. The maintainer confirmed that Center did nothing and Volume Up worked. SELinux is enforcing |

The `ProgressStalled` failure seen with alpha.1 did not recur on that boot. At the end of the run, alpha.2 remained installed with Center blocked.

## Alpha.4 upgrade and WebUI check — 11 November 2026

The alpha.3 review found that the worker wrote `active_generation` before the exclusive grab and that a settings change could end a forwarded press before its physical release. The WebUI also displayed a generic success on save and showed Pause as complete before the worker stopped. Alpha.4 preserves the old policy through the held press, waits for neutral keys and a complete frame before reacquiring, and publishes the new generation after forwarding starts. Pause still requests immediate stop. The WebUI displays the last request, saved and reported active generations and waits for the supervisor to confirm release. The installer leaves the WebUI permissions set by the manager.

The measured ReSukiSU userspace revision is `516d3e87fbc986ccefdde2c2765f1700612441a9`. Source reviewed on 11 November exposes `ksu.exec(cmd)` and serves the bundled page through `WebViewAssetLoader`. The installed manager APK and Android WebView still need the device check. [Bridge source](https://github.com/Baka-SU/BakaSU/blob/516d3e87fbc986ccefdde2c2765f1700612441a9/manager/app/src/main/java/org/bakasu/bakasu/ui/webui/WebViewInterface.kt#L23-L33), [WebView setup](https://github.com/Baka-SU/BakaSU/blob/516d3e87fbc986ccefdde2c2765f1700612441a9/manager/app/src/main/java/org/bakasu/bakasu/ui/webui/WebViewHelper.kt#L97-L141), [installer source](https://github.com/Baka-SU/BakaSU/blob/516d3e87fbc986ccefdde2c2765f1700612441a9/userspace/ksud/src/android/module/installer.sh#L415-L430), [KernelSU WebUI guide](https://kernelsu.org/guide/module-webui.html)

| Artifact | Source | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| Alpha.4 worker (`target/stage6/9bda4e8/earkey-worker-arm64-api31`) | `9bda4e85bdb6252ad61e219c772699ff68f3fe3c` | 932,288 | `f49b14645a0984e200b4d531d0672a11b953447234bdd68fa539eabe3462b571` |
| `earkey-control-0.1.0-alpha.4.zip` (`target/stage6/f2fc013/`) | `f2fc01375dd5ab46bc09c95b86a3a414338c0119` | 537,472 | `be8ddda5a07db37b5b4e9e9627d7412a5c8d9c73e29393c59317423833147f9c` |
| Reproduced alpha.2 ZIP for rollback (`target/stage6/dbd3db0/`) | `22d03c13080635abb344325575f69f7d1a7f5512` | 526,994 | `05371b5eb6a8fbb4d9f3db8415e527d4fe7d42ce2060830ff91db3fc26ec41ad` |

Two clean builds matched for the alpha.4 ELF and ZIP. Rust 1.99.1 and NDK r28c produced an AArch64 API 31 PIE with four 16 KiB aligned load segments and 93 imports present in the API 31 stubs. TypeScript 6.0.3, Node 26.13.0, npm 11.20.0 and Python 3.15.2 produced the ZIP. Its 53 entries passed CRC, inventory, version, mode, line-ending and digest checks. See the [build recipe](build.md#stage-6-module-package).

Host checks passed on the pinned arm64 LinuxKit `7.0.14-linuxkit` container (125 Rust tests, including synthetic uinput grab conflict, held-key reload and immediate stop), and on macOS (5 WebUI tests and 8 installer/package tests, Rust formatting, Android-target Clippy, dash syntax and BusyBox ShellCheck). Chrome `157.0.8103.39` exercised the exact packaged page with a simulated bridge in a 360 px viewport. After loading the bundled assets it passed the save and pause transitions in offline mode, reflowed at 200% root text size, and exposed labeled controls and visible Tab focus. Actual bridge execution, TalkBack and Android text scaling are pending.

### Original reference run plan

Use the measured [reforge environment](discovery/reforge-revalidation-2026-11-10.md). The last recorded phone state has alpha.2 installed with Center blocked. Confirm that state before proceeding. This scope covers one alpha.4 update using the normal ReSukiSU installer and its previously reviewed delegation, one reboot, bounded module status reads, and the checks below ending paused. Record UTC time, the exact environment and ZIP/ELF digests, expected and observed outcomes, and evidence location. Keep policy contents, serials, and any audio private.

| Case | Expected evidence |
| --- | --- |
| T23 preflight and stage | Check the installed alpha.2 digest, manager/hook digests, SELinux, and absence of pending module operations. Pause alpha.2 and verify release before staging. Record private policy/enrollment hashes and the saved generation after pausing. Verify the alpha.4 ZIP digest before installation and the staged metadata and worker digest before reboot. Remove the temporary ZIP upload |
| T23 reboot and retention | After one reboot, the installed worker digest, `versionCode=4`, policy/enrollment hashes, and saved pause state match. One daemon waits in `Inactive(Paused)`, with no worker grab or proxy |
| T27 actual WebUI | Open EarKey Control in the installed manager. Read the measured profile, saved generation and paused state. Check the group labels and linked Center effects, keyboard focus, TalkBack and 200% Android text scaling. Test with Internet unavailable if the independent recovery route remains available |
| T05/T15 activation and held key | Resume the retained Center-only selection and confirm playback, volume and the phone keys. While an allowed inline volume press is held, save Block all. The old generation stays active through release. The new generation appears only after reacquisition. Confirm the newly blocked key has no action on its next press |
| T24 immediate pause | Pause from the WebUI and check the supervisor confirms inactivity, the proxy is gone, and the inline controls work normally. Record time from request to observed release. Restore the original selection while paused and leave the module paused |

Stop the experiment on an identity or digest mismatch, an unexpected module operation, or a preservation failure. Use the already available root `pause` command if the page fails, then `disable-next-boot` if the service cannot confirm release. For a rollback, use the digest-verified alpha.2 ZIP with the same v1 store, after review of the observed failure and the rollback installation and reboot scope. The rollback ZIP was reproduced on the host. An actual downgrade remains pending. [Recovery](recovery.md)

Record the release and reacquisition interval because physical actions can pass through between sessions. Confirm live process and proxy state alongside the UI. A sudden daemon exit can leave a status file behind, which is a Stage 7 fault case.

This run covers the update and UI increment. The outstanding physical gates include call and microphone preservation, unrelated input, manager disable and independent rescue, a mountless run without a metamodule where supported, and separate upstream KernelSU evidence. Retain the earlier reconnect evidence and the reference repetition waiver. [Validation matrix](validation-plan.md#physical-t01t28-matrix)

### Preflight result after kernel update

The phone now runs reforge `gc216b1fe2466` with driver 35205 and has alpha.3 installed. The approved alpha.4 run stopped before policy change, staging or reboot. The installed worker refused the updated kernel in its read-only `check`. The maintainer confirmed that the real alpha.3 WebUI showed Fault and the restart-latch reason, and the policy and enrollment digests were unchanged afterwards. The next device plan must bind the new kernel and preserve the observed alpha.3 recovery state. [Measured revalidation and case outcomes](discovery/reforge-revalidation-2026-11-11.md)

### Alpha.4 install on the updated kernel

This was an authorized run on 11 November 2026, on reforge `gc216b1fe2466` with SELinux enforcing. The preflight found alpha.3 installed (`284ecfeb…2b21`) with saved generation 8, the latch clear, enabled, and all three groups selected. That differs from the earlier record (generation 5, latched): the settings changed between the two runs. The worker reported `waiting_accessory` and had no grab or proxy. The ZIP `be8ddda5…f9c` was rebuilt byte-identically from `main` before installation.

| Case | Result |
| --- | --- |
| T23 update | The update staged with worker `f49b1464…b571` and `versionCode=4`. After one reboot, the policy and enrollment hashes, saved generation 8, the enabled state and the selected groups all matched the values from before the update. One daemon and one `run` were running, with supervisor `failures=0` |
| T25 changed kernel | No profile matches, so the worker waits without opening any device. Alpha.4 reports this as `waiting_accessory`. The next worker reports `unsupported_environment` instead |
| T27 WebUI | The installed page loaded through the ReSukiSU bridge. The maintainer saw "Waiting for earphones", as the worker reported. The `webroot` files are `0644` `system_file`, as set by the manager |

Blocking is not available on this kernel until an exact profile passes the updated-kernel passthrough plan.

## Updated-kernel passthrough plan

The opt-in `reforge-passthrough` build adds an in-memory profile for the exact 11 November ROM and kernel build. The stored enrollment from the previous reforge build supplies the reference serial privately. Acquisition requires a unique match with the measured USB HID collection, driver, full capability set and layout. It rechecks identity on the opened descriptor against a refreshed inventory and requires neutral input. The new evidence is rejected by the persistent policy and enrollment paths. The alpha.4 package retains its existing worker pin. [Measured environment](discovery/reforge-revalidation-2026-11-11.md#measured-environment)

The temporary root-shell executable uses the existing worker and supervisor. It requires the observed enforcing `u:r:ksu:s0` context, 4 KiB pages and the installed module's latched state. The installed policy, enrollment and runtime files are read only. The diagnostic accepts `check`, `proxy-check` and `supervise`. The internal worker requires the same executable as its parent. The session forwards every measured control, with one acquisition attempt and a 120-second deadline before the stop and kill deadlines apply. It checks its stop gate again after proxy readiness and reports readiness only after a successful grab and event-loop step. [Build and host checks](build.md#stage-6-updated-kernel-passthrough-executable)

After specific approval for the ELF and temporary ADB execution:

1. Confirm the exact environment from the 11 November record, including driver, manager, ABI, page size and `ksud` digest. Confirm the installed alpha.3 worker digest, saved generation 5, latch set, active generation 0, no pending module operations and no live input worker or proxy. Keep policy and enrollment hashes in the private evidence directory. Stop if any preflight field differs.
2. Create the private, root-owned mode `0700` directory `/data/adb/earkey_control_reforge_check`. Stage and hash the reviewed ELF in it. Run `check` first. Require one target, successful open and revalidation, and neutral input. Run `proxy-check` next, with the physical buttons idle. Require Android's `KEYBOARD | EXTERNAL` classification, the same `Generic.kl` and `Generic.kcm` paths, no configuration override, proxy exclusion and confirmed teardown. Both commands leave the physical input ungrabbed.
3. With the earphones already connected, start music at a comfortable volume. Run `supervise` once and wait for `worker_forwarding=ready` before the maintainer presses the inline controls. Check one short Center, Volume Up and Volume Down press, then check the phone's own volume controls and ongoing audio. Record the expected and observed action for each. Require `worker_blocked_groups=none`, equal nonempty physical and forwarded press and release counts for each tested control, orderly stop and zero supervisor failures. Use the post-stop Center and volume checks to confirm direct physical input returns. D09 still waives repeated reconnect cycles.
4. On request or any unexpected action, signal the verified diagnostic supervisor with `SIGTERM` or create its private mode `0600` `stay-inactive` marker. Its gate closes and the supervisor requests stop, with kill escalation on timeout. The worker also has parent-death protection. The supervisor may remain idle until the session deadline after an early stop. Confirm worker exit, proxy removal and restored physical controls before removing the temporary executable, marker, lock and directory. Recheck the installed module's latch, worker state and before/after policy and enrollment digests. Retain only reviewed summaries in Git.

The first session covers short presses and basic audio and phone controls in the root-shell context. Updated-kernel service-hook, call, microphone, wake, failure and broader preservation checks remain pending. Passing this session allows a revised upgrade plan for review. Suppression requires its own approved artifact and device test.

### Updated-kernel passthrough result (11 November 2026)

This was an authorized root-shell run of ELF `98a2ac4b…793e` from `65e5160`. The diagnostic originally required the installed module to be latched, the state recorded when it was written. At this run the installed alpha.4 was enabled with the latch clear, so `65e5160` accepts a latch, pause or boot escape. It still requires the installed supervisor to report `Latched`, `Inactive(Paused)` or `Inactive(BootDisabled)`.

| Step | Result |
| --- | --- |
| Preflight | `/proc/version` `4.14.357-reforge-gc216b1fe2466`, build `#2 SMP PREEMPT Tue Nov 10 05:21:32 UTC 2026`. Driver 35205, `PixelOS_sweet-17.0-20261030-2116` / `1793394994`, 4 KiB pages, enforcing, `ksud` digest unchanged. Alpha.4 worker `f49b1464…b571`; saved generation 10, enabled, all three groups; earphones connected |
| Pause installed | `pause` saved generation 11; the supervisor reported `Inactive(Paused)` with no worker process |
| `check` | Evidence `xiaomi_pixelos_reforge20261111`: one target, open, revalidation and neutral passed |
| `proxy-check` | Ready in 50 ms. `KEYBOARD | EXTERNAL`, `Generic.kl` / `Generic.kcm`, no configuration override, excluded from enrollment, torn down |
| `supervise` (120 s, nothing blocked) | Proxy ready in 12 ms. Read and forwarded were identical: Volume Down 3/3, Volume Up 7/7 and Center 4/4 presses and releases, with no repeats and no cleanup releases. `[Start, Stop(Paused)]`; orderly stop in 413 ms; `failures=0` |
| Maintainer | With music playing, the maintainer pressed each control, some several times. Every press acted normally |
| Cleanup | The diagnostic directory was removed, no diagnostic process remained, the proxy was gone, the enrollment hash was unchanged and SELinux was enforcing. At the maintainer's request the installed module stays paused (generation 11) |

Physical passthrough is proven on this kernel for short presses in the root-shell context. Before suppression, the next step is a release that adds this kernel's evidence as a normal profile, followed by the Stage 5 suppression checks.

### Alpha.5 install on the updated kernel (11 November 2026)

Alpha.5 adds `xiaomi_pixelos_reforge20261111` as a normal profile and removes the opt-in diagnostic. `apply` now writes one profile per accessory from its latest enrollment, so re-enrolling under new evidence does not break the distinct-serial rule. It also includes the `unsupported_environment` state. Worker `a3b57a6f01aa6ca5cfc8f9ce5a996031d3137a7b6b6a9aa66a8c29c7c2fc8ac5` (935,712 bytes, two identical builds from `a7ae2ce`, ELF checks passed). ZIP `earkey-control-0.1.0-alpha.5.zip` is 539,832 bytes, SHA-256 `5a19093747b4e99fda29427e4979b93d66585a3826ddfa99ff599d672450c260`, with two byte-identical builds.

| Step | Result |
| --- | --- |
| Update | Staged over alpha.4 (paused, generation 11) with the pinned digest; `versionCode=5` after reboot; enforcing |
| After reboot | The saved settings were at generation 12 and not paused, so someone resumed the module after the reboot. The worker reported `unsupported_environment` for the earlier enrollment, as intended |
| Enroll | The first `enroll`, about 2 minutes after boot, returned `NoCandidate`, although the earphone node was present. A read-only `check` then passed, and a retry at 145 s enrolled `xiaomi_pixelos_reforge20261111`. The cause is unexplained: `enroll` and `check` use the same scan and matching, and the error recorded no per-node reason. Later workers report the failed check for each node |
| Block all | `apply block-all enable` saved generation 14. The worker reported `active:generation=14:blocked=Center,VolumeUp,VolumeDown`, the proxy was present, and `failures=0`. With music playing, the maintainer pressed every earphone button several times and none acted. The phone keys worked |

The module remains installed and active with Block all.

### Alpha.6 package (13 November 2026)

Alpha.6 adds per-node reasons to `enroll`'s `NoCandidate` error, so a repeat of the alpha.5 enroll failure shows which check each input node failed. It also matches evidence on the device model, codename and API level only, so a ROM or kernel update does not disable blocking by itself ([decision 0005](decisions/0005-rom-and-kernel-independent-evidence.md)). Every live accessory check is unchanged. Two clean builds from `cb437ed` produced identical 937,320-byte workers, SHA-256 `37e48bccb91cd26a75ea8bbfbed8a3488983f789bd11f04a8a7ccf61946be599`. The NDK revision and the three tool hashes matched the pins. The ELF is an AArch64 PIE with `/system/bin/linker64`, the API 31 note, four `LOAD` segments aligned to `0x4000`, `BIND_NOW`, and only `libc.so` and `libdl.so`. All 93 imports are in the API 31 stubs, and no host paths were found. The ZIP `earkey-control-0.1.0-alpha.6.zip` is 541,839 bytes, SHA-256 `39c4c70410a0f50808a9c30b331157f810abfa0706752091d968398e23f185a8`, with two byte-identical builds. Module tests (8) and WebUI tests (5) pass. An earlier alpha.6 build from `c3c2f3f` (worker `641c7304…ed3d`, ZIP `a2f39627…d280`) was never installed and is superseded. Not installed on the phone.

### Alpha.6 install on an updated kernel and ROM (13 November 2026)

The maintainer had already updated the phone to reforge `4.14.357-reforge-g1137338f9583` and ROM `PixelOS_sweet-17.0-20261111-0405` (build ID `CP2A.260605.016`, incremental `1794369917`, API 37). Neither has a measured profile. `Generic.kl` still has the measured digest `4d28d904…f773`.

| Step | Result |
| --- | --- |
| Before | Alpha.5 reported `unsupported_environment` on the new kernel and ROM. Saved settings were at generation 19, Block all, enabled and not paused, with two enrollments |
| Update | Staged alpha.6 over alpha.5 with the pinned ZIP and worker digests; `versionCode=6` after reboot; enforcing. The policy and enrollment hashes were unchanged |
| Boot without earphones | The daemon and worker were running, the worker reported `waiting_accessory`, and `failures=0` |
| Plug in | Without re-enrolling, the worker reported `active:generation=19:blocked=Center,VolumeUp,VolumeDown`, with the proxy present and `failures=0` |
| Block all | With music playing, the maintainer pressed every earphone button several times and none acted. The phone keys worked |

This is the first run of the ROM- and kernel-independent matching. It is one physical blocking check on one unmeasured kernel and ROM; preservation, held keys, calls, boot with the earphones connected and rescue are untested on this combination. The module remains installed and active with Block all.

### Alpha.6 rescue, boot and held-key checks (13 November 2026)

Authorized run on the same combination as the alpha.6 install: kernel `g1137338f9583`, ROM `PixelOS_sweet-17.0-20261111-0405`, worker `37e48bcc…e599`. The earphones' held Volume Up arrives as a press/release pair every 176 ms, not as one long press, so every hold has a neutral gap between pairs.

| Step | Result |
| --- | --- |
| 1. Pause during a hold | Block all at generation 19. The maintainer held Volume Up and tapped Pause now in the WebUI. The first physical event reached readers at 1978.010 s, the supervisor reported `Stopping { cause: Paused }` at the next 0.5 s poll and `Inactive(Paused)` by 1978.62 s. The proxy emitted no key, so nothing could stick. The remaining Volume Up pairs and a Center press reached Android directly, and the maintainer confirmed that the buttons worked |
| 2. Next-boot disable | The maintainer tapped Pause again during the step (generation 24, confirmed with them). Pause was then cleared so that only `boot_disabled` remained (generation 26). After a reboot the daemon ran without a worker or proxy, held no input descriptor, and reported `Inactive(BootDisabled)` with `failures=0`. The maintainer confirmed that all three earphone buttons acted normally. `enable-next-boot` (generation 27) restored Block all without a reboot |
| 3. Boot with the earphones connected | After a reboot, Block all was active at generation 27 with `failures=0`. The maintainer confirmed that no earphone button acted and the phone keys worked |
| 4. Policy change during a hold | The first attempt was invalid: the test script ran `apply center` without `enable`, which saved generation 28 disabled, and the module released the earphones about 0.6 s later. The maintainer confirmed that Center then acted. Block all was restored at generation 29. In the corrected run, `apply center enable` saved generation 30 at 581.79 s while the maintainer held Volume Up. The worker still reported generation 29 at 582.33 s and generation 30 with only Center blocked at 582.83 s. One Volume Up pair (582.350 s) reached readers on the ungrabbed physical node during the switch, and later pairs went through the new proxy. The maintainer confirmed that the volume began rising during the hold, nothing stuck after release, and Center did nothing |

The switch is not seamless: for about one 176 ms repeat cycle the earphones were ungrabbed between the old and new sessions. Here the leaked pair was a newly allowed key; a change that starts blocking a held key could leak the same way. The proxy capture after the switch was lost because the new proxy reused `event9`, so forwarding counts after the switch were not recorded. Calls and the microphone remain untested on this combination. The module remains installed with Center blocked.

### Alpha.7 package (13 November 2026)

Alpha.7 contains the `apply` fix: `apply <selection>` keeps the saved master switch, and `enable` or `disable` sets it. The WebUI always passes one of the two. Nothing else changed since alpha.6. Two clean builds from `5bc9571` produced identical 937,384-byte workers, SHA-256 `c42f7ae775d0321a2ca234662b0b25e5eff39f161e7f5cd80164c987fd4c4eed`. The NDK revision and the three tool hashes matched the pins. The ELF is an AArch64 PIE with `/system/bin/linker64`, the API 31 note, four `LOAD` segments aligned to `0x4000`, `BIND_NOW`, and only `libc.so` and `libdl.so`. All 93 imports are in the API 31 stubs, and no host paths were found. The ZIP `earkey-control-0.1.0-alpha.7.zip` is 541,881 bytes, SHA-256 `37d631f63551e61de164da103a653901d77cffe5214a5bee7a8f67696acd0168`, with two byte-identical builds. Module tests (8) and WebUI tests (5) pass. Not installed on the phone.

### Alpha.8 package (23 December 2026)

Alpha.8 removes the 15-minute limit from live sessions and includes the alpha.7 `apply` fix. It replaces alpha.7, which was never installed. Two clean builds from `2865744` produced identical 937,576-byte workers, SHA-256 `d874b402e8ecaa5950785ef629063be956740ae523ca881b54089e7857d0b2b3`. The NDK revision and the three tool hashes matched the pins. The ELF is an AArch64 PIE with `/system/bin/linker64`, the API 31 note, four `LOAD` segments aligned to `0x4000`, `BIND_NOW`, and only `libc.so` and `libdl.so`. All 93 imports are in the API 31 stubs, and no host paths were found. The ZIP `earkey-control-0.1.0-alpha.8.zip` is 541,984 bytes, SHA-256 `e1e21a2694bf1ef22b9ff6e8ae8bc4280f3943197515dad9b57f99836d4b43f4`, with two byte-identical builds from package commit `fe9efc5` and the same file list as alpha.7.

The packaging host had Node 26.15.1, npm 11.21.3 and Python 3.14.6 instead of the recorded Node 26.13.0, npm 11.20.0 and Python 3.15.2. Rebuilding alpha.7 with them reproduced its recorded ZIP digest. Module tests (8), preflight tests (16 and 23), WebUI tests (5) and the macOS Rust workspace (74) pass.

Not installed on the phone. The phone run still has to show one active session lasting longer than 15 minutes.

### Alpha.8 install and long session (23 December 2026)

Authorized run on a combination without a measured profile: ROM `PixelOS_sweet-17.0-20261208-1732` (build ID `CP2A.260605.016`, incremental `1796751174`, API 37). `/proc/version` reports `4.14.357-reforge-g8ad4a0adf65f`, while `uname -r` in a shell reports `4.14.357-openela-VantomKernel`. `Generic.kl` still has the measured digest `4d28d904…f773`. A logger on the phone sampled the worker and supervisor status, the proxy's input device and the worker PID about once a second. It read no input events.

| Step | Result |
| --- | --- |
| Before | Alpha.6 was installed with Block all enabled at generation 66, but the restart latch was set, so nothing was blocked. The latch was saved on 21 December at 11:51 |
| Update | Staged alpha.8 over alpha.6 with the pinned ZIP and worker digests; `versionCode=8` after reboot; enforcing. The policy and enrollment hashes were unchanged, and the latch stayed set |
| Clear the latch | `clear-latch` saved generation 67. The daemon started the worker, which reported `waiting_accessory` with `failures=0` |
| Long session | Plugged in at 16:01:47, the worker reported `active:generation=67:blocked=Center,VolumeUp,VolumeDown` until 16:49:47, 48 minutes later. Every sample showed the same proxy (`input11`/`event10`) and worker process, with `failures=0`. The worker then returned to `waiting_accessory` |
| Buttons | The maintainer confirmed that no earphone button acted before or after the old 15-minute reset point |

This confirms the session limit fix in one session on one phone. The phone's own volume keys, calls, the microphone, held keys, boot with the earphones connected and rescue were not checked on this combination.

The cause of the 21 December latch is unknown, because the logs from that time were gone. `worker.status` was last written as `stopped` about one second before the latch was saved, which fits a stop requested by the supervisor but does not prove which fault caused it. The supervisor's failure count is reset only when the latch is cleared, so three separate faults within one daemon run set the latch however far apart they are. Alpha.8 still behaves this way. The module remains installed with Block all.

### Alpha.9 package (23 December 2026)

Alpha.9 resets the failure count after a 10-minute healthy run ([decision 0006](decisions/0006-failure-count-reset.md)) and keeps the last failure across restarts, in `status` and in the WebUI. Two clean builds from `00c400b` produced identical 939,776-byte workers, SHA-256 `27abf5a94a3161de30717e46693e4855edcd0d8997a5ba57e9346a871f500711`. The NDK revision and the three tool hashes matched the pins. The ELF is an AArch64 PIE with `/system/bin/linker64`, the API 31 note, four `LOAD` segments aligned to `0x4000`, `BIND_NOW`, and only `libc.so` and `libdl.so`. All 93 imports are in the API 31 stubs, and no host paths were found. The ZIP `earkey-control-0.1.0-alpha.9.zip` is 543,321 bytes, SHA-256 `36a181b5b5e4cc35f31ff1d0bb296311da91256d1da2abe16c1ffbeda2b33f8f`, with two byte-identical builds from package commit `8d6bf99` and the same file list as alpha.8.

The packaging host had the same Node 26.15.1, npm 11.21.3 and Python 3.14.6 as for alpha.8. Module tests (8), preflight tests (16 and 23), WebUI tests (6) and the macOS Rust workspace (76) pass. The page was viewed in a desktop browser at 375 pixels wide with sample status data, and the last failure wrapped without overflow.

Not installed on the phone. The phone run still has to show that the update keeps the settings and that blocking works. Neither the count reset nor the saved failure has been seen on the phone.

### Alpha.9 install and button signal check (23 December 2026)

Authorized run on ROM `PixelOS_sweet-17.0-20261208-1732` and kernel `g8ad4a0adf65f`. Alpha.9 was installed over alpha.8 with the pinned ZIP. After a reboot the settings and enrollment were unchanged, and Block all was active with no failures and a clear latch.

The maintainer first reported that no button acted, then that the buttons on these earphones are physically damaged. With EarKey paused, a 154-second recording of the earphone input held no events after the maintainer pressed the buttons. The recording method passed a control check. The "no action" reports for alpha.8 and alpha.9 are therefore **inconclusive**: nothing shows that a press reached EarKey. When the buttons failed is unknown. The settings were restored at generation 69 with Block all active.

### 0.2.0-beta.1 package (23 December 2026)

The beta contains decisions [0007](decisions/0007-shorted-and-noisy-buttons.md) to [0010](decisions/0010-public-beta.md). Five packages with this version were built, and only the last was published:

| Worker commit | ZIP SHA-256 | Fate |
| --- | --- | --- |
| `83b8ab3` | `0038c1a7…3e31` | Never installed. Suspend could make a healthy worker look stalled |
| `dc1f19d` | `939d76bd1a16b76100a2d79639bfd9868c1bdb925835c7968d7df45638d4a616` | Installed for the run below. Records a false failure at reboot |
| `f11b4be` | `985dd9265f609b503964d0701e0be5f73ff939ea413f415f00a83db218b037ef` | Installed, see below. Still records a false failure at reboot |
| `9098e44` | `4b500486c665103d4c239d3f8e807d70f680c9b9bdfe7a05d8e7a87fb639fba7` | Installed, see below. Still records a false failure at reboot |
| `7baff73` | `2d012198ad3840bda051637a1c63ed214c15ff0c6e71c9997b43a466ce279883` | **Published.** Installed, all checks below passed |

Two clean builds from `7baff73` produced identical 883,144-byte workers, SHA-256 `05be9006c0a3c831b3e4ea037c699125a36fc716c8dd03c5f5fea6aca8862a3c`. The ELF is an AArch64 PIE with `/system/bin/linker64`, four `LOAD` segments aligned to `0x4000`, `BIND_NOW`, and only `libc.so` and `libdl.so`. All 91 imports are in the API 31 stubs, and no host paths were found. The ZIP `earkey-control-0.2.0-beta.1.zip` is 475,726 bytes, with two byte-identical builds from package commit `95efadc`. The packaging host had Node 26.15.1, npm 11.21.3 and Python 3.14.6.

### 0.2.0-beta.1 install (23 December 2026)

Authorized run with the `dc1f19d` package on ROM `PixelOS_sweet-17.0-20261208-1732` and kernel `g8ad4a0adf65f`. No Type-C earphones were connected.

| Step | Result |
| --- | --- |
| Before | Alpha.9 had recorded one `ProgressStalled` failure at 21:14:45 while the phone was dozing with no earphones connected. In the kernel log from later that evening, suspend froze all processes for up to 0.49 s at a time and for up to 88% of one second. The log no longer covered 21:14, so suspend is the likely cause, not a proven one |
| Update | Installed over alpha.9 with the pinned ZIP and worker digests, then one reboot. Generation 69, Block all and the enrollment were kept, and the worker waited for the earphones with no failures |
| Reboot record | Alpha.9 saved an `UnexpectedExit` failure one second after the reboot began, which overwrote the `ProgressStalled` record. See the restart below |
| Pause and settings format | Pause stopped the worker and wrote schema 2, with the schema 1 file kept as `policy.v1.json`. Resume restored Block all |
| Report | Named the three jack inputs with their reasons, counted six other inputs, and contained no serial number |
| Jack | `enroll jack` accepted the `Button Jack` input. After `apply block-all enable` it was active next to the waiting Type-C entry |
| Simulated presses | Five Volume Down presses were written to the jack input with `sendevent` in each state. Android's input dispatcher received 10 of 10 events while paused and 0 of 10 while blocking, before and after. EarKey counted all five |

The simulated presses show that Android is cut off from the input while EarKey blocks. They are not real button presses.

The `f11b4be` package was then installed over the `dc1f19d` build with one more reboot, again with the pinned ZIP and worker digests. The four settings files were byte-identical afterwards. The jack was active at generation 78 when read 36 seconds after the kernel started, with no failures. The simulated press test gave the same result: 0 of 10 events while blocking, 10 of 10 while paused, and 0 of 10 after resume.

The maintainer then unplugged the phone, restarted it from the power menu and used it normally:

| Check | Result |
| --- | --- |
| Phone's own keys | The maintainer reported that volume up, volume down and power all worked while the jack was being blocked |
| Suspend | 314 completed suspends in the 12 minutes before the next install, with no failure. Freezes again reached 0.49 s and 88% of one second. Alpha.9 had one failure in 74 minutes, so this supports the fix without proving it |
| Shutdown | **Failed.** `f11b4be` handled this restart and still saved `UnexpectedExit`. The `sys.powerctl` check alone does not help, because the worker is ended before the supervisor sees the shutdown. Which process ends it is unknown |

The `9098e44` worker kept a failure record until the restart 5 seconds later and dropped it if the phone was shutting down by then. It was installed over `f11b4be`, followed by two restarts:

| Check | Result |
| --- | --- |
| Install | Pinned ZIP and worker digests matched. Settings were kept and the jack was active again after each restart |
| Real crash | The worker was killed. The failure was saved with its time and the state `active`, and blocking resumed within 15 seconds |
| Simulated presses | 0 of 10 events while blocking, before and after. 9 of 10 while paused; Android's list holds only its last ten entries, so one was probably pushed out |
| Shutdown | **Failed again.** The second restart, handled by `9098e44`, still saved `UnexpectedExit` |

All false records had the state `stopped`, which the worker writes only when it is asked to stop. Sending the worker a termination signal produced the same record without a restart. The `7baff73` worker does not save that case unless it trips the restart latch, and both earlier attempts are removed. It still counts as a failure. A host test covers the rule.

The current package, worker `7baff73`, was then installed over `9098e44`, followed by two restarts:

| Check | Result |
| --- | --- |
| Install | Pinned ZIP and worker digests matched. Settings, enrollments and Block all were kept through both restarts, and the jack was active again each time |
| Real crash | The worker was killed. The failure was saved with the state `active`, and blocking resumed within 15 seconds |
| Simulated presses | 0 of 10 events while blocking, 10 of 10 while paused, 0 of 10 after resume |
| Shutdown | **Passed.** The second restart, handled by `7baff73`, left the crash record byte-identical |
| Requested stop | A termination signal to the worker also left the record unchanged, and blocking resumed |

A shutdown still counts as a failure in the running supervisor. Two real failures followed by a restart within 10 minutes therefore set the restart latch, and blocking stays off until it is cleared.

Still open: a longer suspend run, calls, the microphone, and Type-C earphones with real button presses. The phone's own keys were checked with the `f11b4be` build only.

### 0.2.0-beta.1 publication (23 December 2026)

After the maintainer's explicit approval, PRs #66 to #71 were merged, the annotated tag `v0.2.0-beta.1` was set on `2f5ce9d`, and the [pre-release](https://github.com/AmanSikarwar/earkey-control/releases/tag/v0.2.0-beta.1) was published at 16:51:39 UTC with the ZIP and `SHA256SUMS`. A ZIP rebuilt from `main` was byte-identical to the tested one. The public ZIP, downloaded without signing in through the address in `update.json`, was also identical. The tag is not signed. No root manager has yet offered an update from this descriptor.
