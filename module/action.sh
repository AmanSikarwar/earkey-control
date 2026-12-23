#!/system/bin/sh
# The manager's Action button: sets EarKey up once, then pauses or resumes it.
case "$0" in
    */action.sh) cd "${0%/*}" || exit 1 ;;
    *) exit 1 ;;
esac
worker=./bin/earkey-worker
status=$("$worker" status) || { echo "! EarKey Control is not running. Reboot and try again."; exit 1; }

has() {
    case "
$status
" in
        *"
$1
"*) return 0 ;;
    esac
    return 1
}

if has enrollments=0; then
    if ! "$worker" enroll usb; then
        echo "! No supported Type-C earphones found. Connect them and press Action again."
        echo "  For 3.5 mm earphones, run these as root:"
        echo "  $(pwd)/bin/earkey-worker enroll jack"
        echo "  $(pwd)/bin/earkey-worker apply block-all enable"
        exit 1
    fi
    echo "- Blocking every button on these earphones."
    "$worker" apply block-all enable || exit 1
elif has restart_latch=true; then
    echo "- EarKey stopped after repeated failures. Starting it again."
    "$worker" clear-latch || exit 1
elif has boot_disabled=true || has stay_inactive=true; then
    echo "- Turning EarKey back on."
    "$worker" enable-next-boot || exit 1
elif has paused=true; then
    echo "- Resuming."
    "$worker" resume || exit 1
elif has profiles=0; then
    echo "- Blocking every button on the enrolled earphones."
    "$worker" apply block-all enable || exit 1
elif has enabled=false; then
    echo "- Turning blocking on."
    "$worker" enable || exit 1
else
    echo "- Pausing. Earphone buttons will work normally. Press Action again to resume."
    "$worker" pause || exit 1
fi

sleep 3
echo "- Now:"
"$worker" status | while IFS= read -r line; do
    case "$line" in
        worker=state=*|worker=input=*|supervisor=phase=*) echo "  ${line#*=}" ;;
    esac
done
