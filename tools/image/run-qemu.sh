#!/usr/bin/env bash
# Boot the Pr1sme image (tools/image/build.sh) on QEMU's mcimx6ul-evk (i.MX6UL, Cortex-A7),
# headless, the serial console on this terminal. Nothing is written anywhere: the root
# filesystem is an initramfs in the emulated RAM.
#
#   tools/image/run-qemu.sh            # interactive: the console here; Ctrl-A X quits
#   tools/image/run-qemu.sh --smoke    # smoke test: exits 0 if all checks pass, else 1
#
# The smoke test waits for "Pr1sme up" (the pr1sme binary started by init), then uses the serial
# shell to check MicroPython runs hello-style code, kills pr1sme and waits for init to restart it.
# If pr1sme found a framebuffer, the screen is checked too (QEMU's LCDIF model). PRISME_SMOKE_TIMEOUT
# (seconds, default 180) bounds each wait; PRISME_SCREENSHOT=file.ppm keeps the screenshot.
set -euo pipefail
CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
I=${PRISME_IMAGE_DIR:-$CACHE/image/out-qemu/images}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "run-qemu: $I/$f missing; run tools/image/build.sh first" >&2; exit 1; }
done

# 256 MiB: the G2's RAM.
QEMU=(qemu-system-arm -M mcimx6ul-evk -m 256M -display none
    -kernel "$I/zImage" -dtb "$I/imx6ul-14x14-evk.dtb" -initrd "$I/rootfs.cpio.gz"
    -append "console=ttymxc0,115200 quiet")

if [ "${1:-}" != "--smoke" ]; then
    exec "${QEMU[@]}" -serial mon:stdio
fi

TIMEOUT=${PRISME_SMOKE_TIMEOUT:-180}
D=$(mktemp -d)
LOG=$D/console.log
mkfifo "$D/serial.in" "$D/serial.out"
: > "$LOG"
"${QEMU[@]}" -monitor "unix:$D/monitor,server=on,wait=off" -serial "pipe:$D/serial" &
QPID=$!
cat "$D/serial.out" >> "$LOG" &
CPID=$!
exec 3> "$D/serial.in"
cleanup() {
    exec 3>&- || true
    kill "$QPID" "$CPID" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$D"
}
trap cleanup EXIT
t0=$(date +%s)

# wait_for PATTERN [COUNT]: until the console has COUNT (default 1) lines matching PATTERN.
wait_for() {
    local pat=$1 n=${2:-1} start
    start=$(date +%s)
    while [ "$(grep -c -- "$pat" "$LOG" || true)" -lt "$n" ]; do
        if ! kill -0 "$QPID" 2>/dev/null; then
            echo "run-qemu: FAILED: QEMU exited while waiting for '$pat'"; tail -n 40 "$LOG"; exit 1
        fi
        if [ $(( $(date +%s) - start )) -ge "$TIMEOUT" ]; then
            echo "run-qemu: FAILED: no '$pat' within ${TIMEOUT}s"; tail -n 40 "$LOG"; exit 1
        fi
        sleep 0.5
    done
}
send() { printf '%s\n' "$1" >&3; }

wait_for "Pr1sme up"
echo "run-qemu: pr1sme started $(( $(date +%s) - t0 ))s after power-on"
wait_for "pr1sme: ready"
# The display: QEMU 11.1+ models the i.MX6UL LCDIF. If pr1sme filled /dev/fb0, take a screenshot
# through the QEMU monitor and check it shows Pr1sme's blue.
if grep -q "pr1sme: framebuffer .* filled" "$LOG"; then
    python3 -I - "$D/monitor" "$D/screen.ppm" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.sendall(("screendump " + sys.argv[2] + "\n").encode()); time.sleep(2); s.close()
PY
    if python3 -I - "$D/screen.ppm" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
parts = data.split(b"\n", 3)  # P6, "w h", maxval, pixels
w, h = map(int, parts[1].split())
px = parts[3]
mid = px[3 * (w * (h // 2) + w // 2):][:3]
print(f"run-qemu: screen {w}x{h}, centre pixel #{mid.hex()}")
r, g, b = mid
sys.exit(0 if b > 0x90 and r < 0x40 and 0x40 <= g <= 0x80 else 1)
PY
    then
        SCREEN="display ok (/dev/fb0 filled, seen in QEMU's LCDIF)"
        [ -n "${PRISME_SCREENSHOT:-}" ] && cp "$D/screen.ppm" "$PRISME_SCREENSHOT"
    else
        echo "run-qemu: FAILED: the screen does not show what pr1sme drew"; exit 1
    fi
else
    SCREEN="no framebuffer in this machine/kernel: display not tested"
fi
echo "run-qemu: $SCREEN"
send ""   # activate the serial shell (askfirst)
sleep 1
send "micropython -c \"from math import *; print('MP-OK', [n*n for n in range(1, 6)], round(sqrt(2), 4))\""
wait_for "MP-OK \[1, 4, 9, 16, 25\] 1.4142"
send "ls /home/user/programs && echo HOME-OK"
wait_for "^HOME-OK"
send "killall pr1sme; echo KILLED"
wait_for "^KILLED"
wait_for "Pr1sme up" 2
echo "run-qemu: init restarted pr1sme"
send "uname -sr; echo SMOKE-\$((6*7))"
wait_for "^SMOKE-42"
echo "----- console (tail) -----"
tr -d '\r' < "$LOG" | tail -n 25
echo "--------------------------"
echo "run-qemu: smoke ok ($(( $(date +%s) - t0 ))s)"
