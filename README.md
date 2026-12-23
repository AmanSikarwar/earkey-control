# EarKey Control

Stops wired earphones from pressing their own buttons.

A damaged cable or button can pause your music, change the volume, open the assistant or answer calls by itself. EarKey is a root module that hides those presses from Android. EarKey only takes over the buttons, not the sound or the microphone.

**This is a beta.** It has been tested on one phone with one pair of earphones, and the newest version has not been tested with real button presses. Read [what is tested](#what-is-tested) first, and please [report how it works for you](https://github.com/AmanSikarwar/earkey-control/issues/new/choose).

## What you need

- A rooted phone with KernelSU, Magisk or APatch
- Android 12 or later on arm64
- Wired earphones: Type-C, or 3.5 mm on phones that give the jack's buttons their own input

EarKey cannot help with:
- Bluetooth earphones
- Music that pauses because a bad cable briefly disconnects. No button is pressed then
- 3.5 mm jacks that report buttons and plug detection together, which includes most MediaTek phones. EarKey refuses these, because blocking them would break headset detection

## Install

1. Download `earkey-control-<version>.zip` from [Releases](https://github.com/AmanSikarwar/earkey-control/releases). GitHub's "Source code" files do not install.
2. Install it in your root manager and reboot. EarKey blocks nothing yet.
3. Connect your earphones.
4. Set it up:
   - **KernelSU or APatch:** open EarKey Control's page, choose **Add Type-C earphones** or **Add 3.5 mm jack**, choose what to block, and press **Save**.
   - **Magisk 28 or later:** press **Action** on the module. It adds the connected Type-C earphones and blocks every button.
   - **Terminal**, as root. For the jack, use `jack` instead of `usb`:

```sh
/data/adb/modules/earkey_control/bin/earkey-worker enroll usb
/data/adb/modules/earkey_control/bin/earkey-worker apply block-all enable
```

**Block all** blocks every button on the earphones. **Custom** blocks only the ones you choose. The center button usually sends one signal for play, calls and the assistant, so those can only be blocked together.

The page shows how many presses were blocked since you connected. If that number rises while nothing happens on the phone, EarKey is working.

## Pause, update, remove

- **Pause:** press **Pause now** on the page, or **Action** in the manager, or run `earkey-worker pause` with the full path above. The buttons work normally again.
- **Keep it off after reboot:** press **Keep off, including after reboot** on the page, or run `earkey-worker disable-next-boot`.
- **Update:** install the newer ZIP over the old one and reboot. Your settings are kept. Root managers that support update links can offer new versions.
- **Remove:** remove the module in the manager and reboot. This also deletes EarKey's settings.

If EarKey fails three times without running well for 10 minutes in between, it turns itself off. The page then offers **Clear and restart**. One press can still get through when you connect the earphones or change settings. More in [recovery](docs/recovery.md) and [troubleshooting](docs/troubleshooting.md).

## What is tested

| Setup | Status |
| --- | --- |
| Redmi Note 10 Pro, Android 17, ReSukiSU, Xiaomi Type-C earphones | Experimental. Earlier versions blocked real, counted presses in November 2026. The buttons on that pair have since failed, so newer versions have not been tested with real presses |
| Other phones and Type-C earphones | Untested |
| 3.5 mm jack | Simulated presses were blocked on the Redmi Note 10 Pro. Untested with real earphones |
| Magisk and APatch | Untested |
| Calls and the microphone while blocking | Untested on this version |

[Full compatibility record](docs/compatibility.md)

## Privacy

EarKey works offline and sends nothing. Your root manager may contact GitHub to look for updates. It counts blocked presses for the current connection and keeps no history of them. A report is made only when you ask for one, and you decide whether to share it. [Privacy](docs/privacy.md)

## For developers

- [Architecture](docs/architecture.md), [settings format](docs/policy.md) and [enrollment](docs/enrollment.md)
- [Root managers](docs/root-managers.md), [threat model](docs/threat-model.md) and [decisions](docs/decisions)
- [Build](docs/build.md), [release process](docs/releasing.md), [validation plan](docs/validation-plan.md) and [contributing](CONTRIBUTING.md)
- [Requirements v1.1](docs/requirements/Wired_Earphone_Module_Agent_Specification.md), [project contract](docs/project-contract.md), [Stage 0 review](docs/stage-0-review.md), [Stage 6 record](docs/stage-6-plan.md), [backlog](docs/backlog.md) and [research](docs/research.md)

The core is Rust, the module scripts are ash, and the page is TypeScript. Report security problems [privately](SECURITY.md). Licensed under [MIT](LICENSE).
