# Troubleshooting

If the phone or its sound misbehaves, pause EarKey first. [Recovery](recovery.md) lists every way to do that.

| What you see | What to do |
| --- | --- |
| Inactive after a fresh install | Expected. Add your earphones, choose what to block and save |
| "No Type-C earphones with buttons were found" | Reconnect the earphones and try again. Some Type-C earphones are analog and use the phone's jack input, so try **Add 3.5 mm jack** |
| "These earphones mix their buttons with other controls" | EarKey leaves them alone, because it cannot block only the buttons. Send a report |
| "This phone reports the 3.5 mm buttons together with plug detection", or has no separate input | The jack on this phone is not supported |
| "This phone has a special button layout for these earphones" | Choose Block all |
| "Release the earphone buttons you allow" | A button that you did not block is held or shorted. Release it, or block it too |
| Active, but the unwanted presses still happen | Look at the presses blocked since connecting. If the number stays at 0, the fault may be a brief disconnection instead of a button press. Send a report either way |
| "Another app is holding the earphones" | Turn off other button remapping apps or modules. EarKey does not take over from them |
| "The restart limit was reached" | EarKey failed three times in a row and turned itself off. Note the Last failure under Details, then choose **Clear and restart** |
| The page does not open on Magisk | Magisk has no module pages. Use the Action button or the [root commands](../README.md#install) |
| Turning the module off in the manager seems to do nothing | That takes effect after a reboot. Use Pause now for an immediate stop |

To report a problem, choose **Create report** on the page or run `/data/adb/modules/earkey_control/bin/earkey-worker report` as root. Read it, then paste it into an [issue](https://github.com/AmanSikarwar/earkey-control/issues/new/choose). Send security problems [privately](../SECURITY.md).

Do not replace the kernel, change Android's shared key layouts or turn off audio interfaces to work around a problem.
