#!/system/bin/sh
# Sourced by the root manager's boot-mode installer. Fresh installs stay inactive.

[ "${BOOTMODE:-}" = true ] || abort "! Install from the root manager while Android is running."
case "${KSU:-}:${APATCH:-}:${MAGISK_VER_CODE:-}" in
    true:true:*) abort "! Both KernelSU and APatch were detected. Keep only one root manager." ;;
    true:*) ;;
    *:true:*) ui_print "- APatch is untested with this module. Please report how it works." ;;
    *:*:[1-9]*) ui_print "- Magisk is untested with this module. Please report how it works." ;;
    *) abort "! Unknown root manager. EarKey Control needs KernelSU, Magisk or APatch." ;;
esac
[ "${ARCH:-}" = arm64 ] || abort "! EarKey Control needs an arm64 device."
case "${API:-}" in
    ''|*[!0-9]*) abort "! Unknown Android API level." ;;
esac
[ "$API" -ge 31 ] || abort "! EarKey Control needs Android 12 (API 31) or later."

set_perm "$MODPATH/bin/earkey-worker" 0 0 0500 || abort "! Unable to set worker permissions."
set_perm "$MODPATH/service.sh" 0 0 0755 || abort "! Unable to set service permissions."
set_perm "$MODPATH/action.sh" 0 0 0755 || abort "! Unable to set action permissions."
set_perm "$MODPATH/uninstall.sh" 0 0 0755 || abort "! Unable to set uninstall permissions."

storage=/data/adb/earkey_control
[ -L "$storage" ] && abort "! $storage must not be a symlink."
if [ ! -d "$storage" ]; then
    mkdir "$storage" || abort "! Unable to create $storage."
fi
if ! chown 0:0 "$storage" || ! chmod 0700 "$storage"; then
    abort "! Unable to secure $storage."
fi

ui_print "- EarKey Control is staged. Reboot to apply it."
ui_print "- Updates keep your saved settings. Fresh installs start inactive."
ui_print "- For a fresh setup after reboot, connect Type-C earphones and press Action"
ui_print "-   on this module. It blocks every button. Press it again to pause."
ui_print "- KernelSU and APatch can also open the settings page."
ui_print "- For 3.5 mm earphones without the page, run as root:"
ui_print "-   /data/adb/modules/earkey_control/bin/earkey-worker enroll jack"
ui_print "-   /data/adb/modules/earkey_control/bin/earkey-worker apply block-all enable"
