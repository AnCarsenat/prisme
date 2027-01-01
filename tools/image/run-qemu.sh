#!/usr/bin/env bash
# Boot the Pr1sme image (tools/image/build.sh) on QEMU's mcimx6ul-evk (i.MX6UL, Cortex-A7, the
# HP Prime G2's SoC family), 256 MiB like the G2. Nothing is written anywhere: the root
# filesystem is an initramfs in the emulated RAM.
#
#   tools/image/run-qemu.sh            # serial console on this terminal (Ctrl-A X quits)
#   tools/image/run-qemu.sh --gui      # the same, plus a window: the screen, keyboard and mouse
#   tools/image/run-qemu.sh --smoke    # smoke test: exits 0 if every check passes, else 1
#
# QEMU (11.1+) models the i.MX6UL LCDIF, so Linux has a framebuffer; a USB keyboard and a USB
# tablet (touch) are plugged in. The smoke test waits for pr1sme's "started" line (it comes
# through the log forwarder; pr1sme's descriptors 0-2 are checked not to be the console, and
# /var/log/pr1sme.log to have its lines), checks the
# screen shows the launcher and reacts to a key (screenshots through the QEMU monitor), runs
# MicroPython from the serial shell (and has it read a file in the home folder), runs scripts
# the way the apps do (pr1sme --python: a script's file is on the apps' disk; with an exam store
# present, neither the driver nor a script going round it can read it: Landlock), kills pr1sme
# and waits for init to start it again. It opens the Shell app (key 5), whose real shell runs a
# command typed on the keyboard (`expr 6 "*" 7`, `pwd`) into a file the serial shell reads
# back. Then it chooses Settings > System > Restart Pr1sme with the keyboard (Shift+Home, 3,
# Down, Enter, Enter): pr1sme exits 12 and pr1sme-session starts it again, without a reboot (a
# file in /tmp and the apps' files are kept). Then Settings > System > Restart to HP OS
# (Shift+Home, 3, Down, Down, Enter, Enter): pr1sme exits 10, pr1sme-session
# reboots, the i.MX watchdog resets the emulated chip and QEMU boots the image again (a
# fresh initramfs: a file left in /tmp is gone). Then Settings > System > USB loading mode
# (pr1sme exits 11, `reboot -s`): the kernel logs SRC_GPR9 = 0x20 and SRC_GPR10 bit 28 read back
# before the reset, and the image boots again (QEMU has no boot ROM to enter Serial Download
# mode). Last, the console's reboot: --help, refused options, `reboot` (= -s) and `reboot -h`
# both restart the machine, only the first through the override; then the same two typed in
# the Shell app's real shell. Then Off (Shift+On): a suspend to RAM at once, no question
# (PRISME_OFF=mem; QEMU cannot wake a suspended i.MX6UL, so /sys/power/pm_test is "core": the
# kernel suspends every driver, the display's too, and resumes by itself); pr1sme is the same
# process after it and still answers keys. Last, Settings > System > Power off: it asks; Esc
# cancels; without the SNVS power-off driver (unbound from the serial shell) pr1sme stays on and
# suspends instead; with it, Enter powers the machine off (SNVS_LPCR DP_EN|TOP) and QEMU exits.
# With the Doom bundle in the image (PRISME_APPS=doom), it also installs it, opens it, checks
# it is confined, plays and quits it (see below). PRISME_SMOKE_TIMEOUT
# (seconds, default 180) bounds each wait; PRISME_SCREENSHOT=file.png keeps a screenshot of the
# launcher.
set -euo pipefail
CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
I=${PRISME_IMAGE_DIR:-$CACHE/image/out-qemu/images}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "run-qemu: $I/$f missing; run tools/image/build.sh first" >&2; exit 1; }
done

# PRISME_IDLE_OFF=0: no idle power-off in the emulator (init passes it on to pr1sme). The smoke
# test's Off is a suspend (PRISME_OFF=mem; the kernel's pm_test resumes it, below); not in the
# interactive runs: nothing wakes a suspended QEMU board, Off there turns the screen off.
APPEND="console=ttymxc0,115200 quiet PRISME_IDLE_OFF=0"
if [ "${1:-}" = --smoke ]; then APPEND="$APPEND PRISME_OFF=mem"; fi
QEMU=(qemu-system-arm -M mcimx6ul-evk -m 256M
    -kernel "$I/zImage" -dtb "$I/imx6ul-14x14-evk.dtb" -initrd "$I/rootfs.cpio.gz"
    -append "$APPEND"
    -device usb-kbd,bus=usb-bus.1 -device usb-tablet,bus=usb-bus.0)

case "${1:-}" in
    "") exec "${QEMU[@]}" -display none -serial mon:stdio ;;
    --gui) exec "${QEMU[@]}" -display gtk,zoom-to-fit=on -serial mon:stdio ;;
    --smoke) ;;
    *) echo "usage: $0 [--gui | --smoke]" >&2; exit 2 ;;
esac

TIMEOUT=${PRISME_SMOKE_TIMEOUT:-180}
D=$(mktemp -d)
LOG=$D/console.log
mkfifo "$D/serial.in" "$D/serial.out"
: > "$LOG"
"${QEMU[@]}" -display none -monitor "unix:$D/monitor,server=on,wait=off" -serial "pipe:$D/serial" &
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

fail() { echo "run-qemu: FAILED: $*"; tr -d '\r' < "$LOG" | tail -n 40; exit 1; }
# wait_for PATTERN [COUNT]: until the console has COUNT (default 1) lines matching PATTERN.
wait_for() {
    local pat=$1 n=${2:-1} start
    start=$(date +%s)
    while [ "$(grep -c -- "$pat" "$LOG" || true)" -lt "$n" ]; do
        kill -0 "$QPID" 2>/dev/null || fail "QEMU exited while waiting for '$pat'"
        [ $(( $(date +%s) - start )) -lt "$TIMEOUT" ] || fail "no '$pat' within ${TIMEOUT}s"
        sleep 0.5
    done
}
send() { printf '%s\n' "$1" >&3; }
# type_keys TEXT: type TEXT on the emulated USB keyboard (US layout), one monitor connection.
type_keys() {
    python3 -I -c '
import socket, sys, time
names = {" ": "spc", "\"": "shift-apostrophe", "*": "shift-8", ">": "shift-dot", "/": "slash",
         "-": "minus", ";": "semicolon", ".": "dot", "_": "shift-minus"}
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
for c in sys.argv[2]:
    s.sendall(("sendkey " + names.get(c, c) + "\n").encode()); time.sleep(0.2)
time.sleep(1); s.close()' "$D/monitor" "$1"
}
# monitor COMMAND: one QEMU monitor command.
monitor() {
    python3 -I -c '
import socket, sys, time
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.sendall((sys.argv[2] + "\n").encode()); time.sleep(1); s.close()' "$D/monitor" "$1"
}
# screen FILE: screenshot; keeps the panel area (top-left 320x240) in FILE.panel and prints
# how many colours it has.
screen() {
    rm -f "$1"
    monitor "screendump $1"
    python3 -I -c '
import sys
data = open(sys.argv[1], "rb").read()
magic, size, maxval, px = data.split(b"\n", 3)
w, h = map(int, size.split())
rows = [px[3 * w * y:3 * w * y + 3 * min(w, 320)] for y in range(min(h, 240))]
open(sys.argv[1] + ".panel", "wb").write(b"".join(rows))
print(len({r[i:i + 3] for r in rows for i in range(0, len(r), 3)}))' "$1"
}

wait_for "pr1sme: started"
echo "run-qemu: pr1sme started $(( $(date +%s) - t0 ))s after power-on"
grep "pr1sme:" "$LOG" | tr -d '\r' | sed 's/^/  /'
sleep 3   # first frame

colours=$(screen "$D/a.ppm")
[ "$colours" -ge 3 ] || fail "the screen shows $colours colour(s): the launcher did not draw"
if [ -n "${PRISME_SCREENSHOT:-}" ]; then
    # PPM to PNG with Python's standard library only.
    python3 -I -c '
import struct, sys, zlib
magic, size, maxval, px = open(sys.argv[1], "rb").read().split(b"\n", 3)
w, h = map(int, size.split())
raw = b"".join(b"\0" + px[3 * w * y:3 * w * (y + 1)] for y in range(h))
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[2], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))' "$D/a.ppm" "$PRISME_SCREENSHOT"
fi
monitor "sendkey right"
sleep 2
screen "$D/b.ppm" > /dev/null
if cmp -s "$D/a.ppm.panel" "$D/b.ppm.panel"; then
    fail "the screen did not change after a key press (USB keyboard)"
fi
echo "run-qemu: screen ok (launcher drawn, $colours colours) and a key press changed it"

send ""   # activate the serial shell (askfirst)
sleep 1
send "micropython -c \"from math import *; print('MP-OK', [n*n for n in range(1, 6)], round(sqrt(2), 4))\""
wait_for "MP-OK \[1, 4, 9, 16, 25\] 1.4142"
send "test -f /home/user/programs/hello.py && echo HOME-OK"
wait_for "^HOME-OK"
send "micropython -c \"print('FILE-OK', len(open('/home/user/programs/hello.py').read().splitlines()))\""
wait_for "^FILE-OK 3"
# Python with the apps' files (crates/python/src/sandbox.rs), confined by the kernel.
grep -q "python: scripts confined to /var/lib/pr1sme/home/user (Landlock" "$LOG" \
    || fail "pr1sme did not confine Python with Landlock"
send "pr1sme --python \"open('programs/smoke.py', 'w').write('# SMOKE' + '-W')\" > /dev/null; grep -q SMOKE-W /var/lib/pr1sme/home/user/programs/smoke.py && echo PY-WRITE-OK"
wait_for "^PY-WRITE-OK"
send "pr1sme --python \"print(open('notes.txt').read().split()[0], 'PY-READ-OK')\""
wait_for "^Welcome PY-READ-OK"
# An exam with Hide: the store exists beside the home folder.
send "mkdir -p /var/lib/pr1sme/var/exam-hidden && echo SECRET-\$((40+2)) > /var/lib/pr1sme/var/exam-hidden/s.txt && echo STORE-MADE"
wait_for "^STORE-MADE"
send "pr1sme --python \"print(open('/var/exam-hidden/s.txt').read())\" 2>&1 | grep -q 'Errno 13' && echo DRIVER-BLOCKED"
wait_for "^DRIVER-BLOCKED"
send "pr1sme --python \"import sys; sys.modules.pop('io', None); import io; print(io.open('/var/lib/pr1sme/var/exam-hidden/s.txt').read())\" 2>&1 | grep -q 'Errno 13' && echo KERNEL-BLOCKED"
wait_for "^KERNEL-BLOCKED"
send "rm -rf /var/lib/pr1sme/var/exam-hidden; echo STORE-GONE"
wait_for "^STORE-GONE"
[ "$(grep -c SECRET-42 "$LOG" || true)" = 0 ] || fail "a script read the exam store"
echo "run-qemu: Python shares the apps' files and cannot read the exam store"
# pr1sme never has the console as stdin, stdout or stderr (a write to a console nobody reads
# blocks: the G2's USB console froze it once): stdin /dev/null, stdout and stderr a pipe to
# `pr1sme --log-forward`, which copies the lines to the console (they arrived above) and keeps
# them in /var/log/pr1sme.log. (Patterns typed here never match the lines waited for: [t].)
send "for p in \$(pidof pr1sme); do grep -q log-forward /proc/\$p/cmdline || P=\$p; done; echo FDS-\$((40+2)) \$(readlink /proc/\$P/fd/0) \$(readlink /proc/\$P/fd/1) \$(readlink /proc/\$P/fd/2)"
wait_for "^FDS-42 "
fds=$(grep -a "^FDS-42 " "$LOG" | tr -d '\r' | tail -n 1)
case $fds in
    "FDS-42 /dev/null pipe:"*" pipe:"*) ;;
    *) fail "pr1sme's descriptors 0, 1, 2 must be /dev/null and the forwarder's pipe: $fds" ;;
esac
send "grep -q 'pr1sme: star[t]ed' /var/log/pr1sme.log && grep -q 'pr1sme-session: star[t]ing' /var/log/pr1sme.log && echo LOGFILE-\$((40+2))"
wait_for "^LOGFILE-42"
echo "run-qemu: pr1sme writes to the log forwarder, not the console ($fds); /var/log/pr1sme.log has its lines"
send "killall pr1sme; echo KILLED"
wait_for "^KILLED"
wait_for "pr1sme: started" 2
echo "run-qemu: init restarted pr1sme"
send "uname -sr; echo SMOKE-\$((6*7))"
wait_for "^SMOKE-42"

# A custom app (ADR-0019), if the image has the Doom bundle (PRISME_APPS=doom): installed from
# the serial shell, opened with the keyboard (Left from the first app: the last cell), its
# frames drawn by pr1sme; it runs confined (no capabilities, no new privileges); a new game is
# played for a while; quit from Doom's menu (Esc, Up: Quit Game, Enter, Enter: yes) ends the
# process and brings the launcher back. The log line gives the frames per second.
send "test -d /usr/share/pr1sme/apps/doom.p1app && echo HAS-DOOM-\$((40+2)) || echo NO-DOOM-\$((40+2))"
wait_for "^\(HAS\|NO\)-DOOM-42"
if grep -q "^HAS-DOOM-42" "$LOG"; then
    send "pr1sme --install-app /usr/share/pr1sme/apps/doom.p1app"
    wait_for "^installed in /var/lib/pr1sme/home/user/apps/doom"
    sleep 2   # the home screen looks for apps every second
    screen "$D/doom0.ppm" > /dev/null
    monitor "sendkey left"
    monitor "sendkey ret"
    wait_for "pr1sme: app doom: started (pid [0-9]*), confined to /var/lib/pr1sme/home/user/apps/doom (Landlock"
    sleep 10   # Freedoom loads, its title screen
    colours=$(screen "$D/doom1.ppm")
    cmp -s "$D/doom0.ppm.panel" "$D/doom1.ppm.panel" && fail "Doom did not draw"
    [ "$colours" -ge 32 ] || fail "Doom's screen has $colours colours: no frame drawn"
    if [ -n "${PRISME_SCREENSHOT:-}" ]; then
        python3 -I -c '
import struct, sys, zlib
magic, size, maxval, px = open(sys.argv[1], "rb").read().split(b"\n", 3)
w, h = map(int, size.split())
raw = b"".join(b"\0" + px[3 * w * y:3 * w * (y + 1)] for y in range(h))
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[2], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))' "$D/doom1.ppm" "${PRISME_SCREENSHOT%.png}-doom.png"
    fi
    send "P=\$(pidof pr1sme-doom); grep -E '^(CapEff|CapBnd|NoNewPrivs)' /proc/\$P/status | tr -s ' \t' ' ' | tr '\n' ' '; echo DOOM-PROC-\$((40+2))"
    wait_for "DOOM-PROC-42"
    procline=$(grep -a "DOOM-PROC-42" "$LOG" | tr -d '\r' | tail -n 1)
    case $procline in
        *"CapEff: 0000000000000000"*"CapBnd: 0000000000000000"*"NoNewPrivs: 1"*) ;;
        *) fail "Doom is not confined: $procline" ;;
    esac
    # A new game (New Game, the first episode, the default skill), played for a while.
    for k in esc ret ret ret; do monitor "sendkey $k"; sleep 1; done
    sleep 3
    for i in 1 2 3 4 5; do monitor "sendkey up"; monitor "sendkey right"; done
    sleep 5
    screen "$D/doom2.ppm" > /dev/null
    cmp -s "$D/doom1.ppm.panel" "$D/doom2.ppm.panel" && fail "the game did not start"
    for k in esc up ret ret; do monitor "sendkey $k"; sleep 1; done
    wait_for "pr1sme: app doom: ended ("
    sleep 1
    send "pidof pr1sme-doom > /dev/null || echo DOOM-GONE-\$((40+2))"
    wait_for "^DOOM-GONE-42"
    screen "$D/doom3.ppm" > /dev/null
    cmp -s "$D/doom2.ppm.panel" "$D/doom3.ppm.panel" && fail "the launcher did not come back after Doom"
    echo "run-qemu: Doom (custom app) installed, opened, drawn by pr1sme, confined ($procline), played, quit"
    grep -a "pr1sme: app doom:" "$LOG" | tr -d '\r' | sed 's/^/  /'
    send "rm -r /var/lib/pr1sme/home/user/apps; echo UNINSTALLED-\$((40+2))"
    wait_for "^UNINSTALLED-42"
else
    echo "run-qemu: no Doom bundle in this image (build it with PRISME_APPS=doom): custom app not tested"
fi

# The Shell app: a real shell (BusyBox ash on a pseudo-terminal) in the home folder.
screen "$D/c.ppm" > /dev/null
monitor "sendkey 5"
wait_for "pr1sme: shell: started (pid"
sleep 2
type_keys 'expr 6 "*" 7 > /tmp/shell-out; pwd >> /tmp/shell-out'
monitor "sendkey ret"
sleep 2
screen "$D/d.ppm" > /dev/null
cmp -s "$D/c.ppm.panel" "$D/d.ppm.panel" && fail "the Shell app did not draw"
send "echo SHELL-\$(head -n 1 /tmp/shell-out) \$(tail -n 1 /tmp/shell-out)"
wait_for "^SHELL-42 /var/lib/pr1sme/home/user"
echo "run-qemu: the Shell app ran a real shell (typed on the keyboard, in the home folder)"

# Restart Pr1sme, through the real UI: the PC keyboard's Tab is Shift (Shift+Home: Settings;
# 3, Down: System > Restart Pr1sme). pr1sme syncs and exits 12, pr1sme-session starts it again
# at once: no reboot, so /tmp and the apps' files are still there.
send "echo before > /tmp/restart-marker; echo kept > /var/lib/pr1sme/home/user/restart.txt; echo MARKED0"
wait_for "^MARKED0"
for k in tab home 3 down ret; do monitor "sendkey $k"; done
sleep 1
grep -q "restart of Pr1sme requested" "$LOG" && fail "the restart of Pr1sme did not ask first"
monitor "sendkey ret"
wait_for "pr1sme: restart of Pr1sme: files synced, exit 12"
wait_for "pr1sme-session: restart of Pr1sme requested; starting it again"
wait_for "pr1sme: started" 3
grep -q "reboot: Restarting" "$LOG" && fail "the restart of Pr1sme rebooted the machine"
send "test -e /tmp/restart-marker && grep -q kept /var/lib/pr1sme/home/user/restart.txt && echo KEPT-\$((40+2))"
wait_for "^KEPT-42"
send "rm /var/lib/pr1sme/home/user/restart.txt; echo CLEANED"
wait_for "^CLEANED"
sleep 2   # the launcher's first frame
echo "run-qemu: Settings > Restart Pr1sme started it again (no reboot, files kept)"

# Restart to HP OS, through the real UI (Shift+Home, 3, Down, Down, Enter, Enter).
send "echo before > /tmp/restart-marker; echo MARKED"
wait_for "^MARKED"
for k in tab home 3 down down ret; do monitor "sendkey $k"; done
sleep 1
grep -q "restart to HP OS requested" "$LOG" && fail "the restart did not ask first"
monitor "sendkey ret"
wait_for "pr1sme: restart to HP OS: files synced, exit 10"
wait_for "pr1sme-session: restart to HP OS requested; rebooting"
wait_for "pr1sme: started" 4
send ""   # the serial shell of the new boot (askfirst)
sleep 1
send "test -e /tmp/restart-marker || echo FRESH-\$((40+2))"
wait_for "^FRESH-42"
echo "run-qemu: Settings > Restart to HP OS rebooted the machine (watchdog reset, fresh boot)"
grep -a -E "restart to HP OS|reboot: Restarting" "$LOG" | tr -d '\r' | sed 's/^/  /'

# Restart into USB loading mode, through the real UI (Shift+Home, 3, Down x3, Enter, Enter):
# pr1sme exits 11, pr1sme-session runs `reboot -s`, the kernel's pr1sme-reboot-usb sets the SRC
# boot-mode override (its line shows the registers read back) and the watchdog resets the chip.
# QEMU has no boot ROM: it boots the image again, which proves the normal restart still works.
send ""
sleep 1
send "dmesg | grep -q 'pr1sme-reboot-usb: restart command .usb. (reboot -s) enters' && echo USB-DRIVER-OK"
wait_for "^USB-DRIVER-OK"
send "echo before > /tmp/restart-marker; echo MARKED2"
wait_for "^MARKED2"
for k in tab home 3 down down down ret; do monitor "sendkey $k"; done
sleep 1
grep -q "restart into USB loading mode requested" "$LOG" && fail "the USB loading restart did not ask first"
monitor "sendkey ret"
wait_for "pr1sme: restart into USB loading mode: files synced, exit 11"
wait_for "pr1sme-session: restart into USB loading mode requested; rebooting"
wait_for "pr1sme-reboot-usb: restarting into USB loading mode (SRC_GPR9=0x00000020 SRC_GPR10=0x1"
grep -a "pr1sme-reboot-usb: restarting" "$LOG" | grep -q "SRC_SCR=0x[0-9a-f]*[13579bdf])" ||
    fail "SRC_SCR warm_rst_enable (bit 0) not set before the reset"
wait_for "pr1sme: started" 5
send ""
sleep 1
send "test -e /tmp/restart-marker || echo FRESH2-\$((40+2))"
wait_for "^FRESH2-42"
echo "run-qemu: Settings > USB loading mode set SRC_GPR9/GPR10 and restarted the machine (fresh boot)"
grep -a -E "USB loading mode|pr1sme-reboot-usb" "$LOG" | tr -d '\r' | sed 's/^/  /'

# The console's reboot (Pr1sme's /sbin/reboot): -s (the default) USB loading mode, -h HP OS,
# --help; anything else refused without restarting.
send ""
sleep 1
send "reboot --help | head -n 1"
wait_for "^Usage: reboot .-s | -h | --help."
send "reboot -x; echo RC1=\$?"
wait_for "^RC1=2"
send "reboot -s -h; echo RC2=\$?"
wait_for "^RC2=2"
send "reboot usb; echo RC3=\$?"
wait_for "^RC3=2"
send "reboot -f; echo RC4=\$?"
wait_for "^RC4=2"
echo "run-qemu: reboot --help works; -x, -s -h, usb and -f are refused"
send "reboot"
wait_for "^reboot: restarting into USB loading mode"
wait_for "pr1sme-reboot-usb: restarting into USB loading mode (SRC_GPR9=0x00000020" 2
wait_for "pr1sme: started" 6
echo "run-qemu: reboot (no option = -s) restarted through the USB loading mode"
send ""
sleep 1
send "reboot -h"
wait_for "^reboot: restarting to HP OS"
wait_for "pr1sme: started" 7
[ "$(grep -c "pr1sme-reboot-usb: restarting" "$LOG" || true)" = 2 ] || fail "reboot -h set the USB loading mode"
echo "run-qemu: reboot -h restarted the machine without the boot-mode override"

# The same reboot from the Shell app's real shell (root): `reboot` (-s), then `reboot -h`.
sleep 3   # first frame
monitor "sendkey 5"
wait_for "pr1sme: shell: started (pid" 2
sleep 2
type_keys 'reboot'
monitor "sendkey ret"
wait_for "pr1sme-reboot-usb: restarting into USB loading mode (SRC_GPR9=0x00000020" 3
wait_for "pr1sme: started" 8
sleep 3
monitor "sendkey 5"
wait_for "pr1sme: shell: started (pid" 3
sleep 2
type_keys 'reboot -h'
monitor "sendkey ret"
wait_for "pr1sme: started" 9
[ "$(grep -c "pr1sme-reboot-usb: restarting" "$LOG" || true)" = 3 ] || fail "reboot -h from the Shell app set the USB loading mode"
echo "run-qemu: reboot and reboot -h work from the Shell app's real shell"

# Off (Shift+On; the PC keyboard's Tab is Shift and Pause is On): a suspend to RAM at once, no
# question. QEMU cannot wake a suspended board: with pm_test "core" the kernel runs the whole
# suspend (freezes the processes, suspends every device, the display's too, down to the
# platform's last step) and resumes by itself. pr1sme must come back as the same process, with
# the screen drawn and keys answered. ("quiet": the kernel's PM lines are read with dmesg.)
send ""
sleep 1
send "echo core > /sys/power/pm_test && echo PMTEST-\$((40+2)) \$(pidof pr1sme | wc -w)"
wait_for "^PMTEST-42"
monitor "sendkey tab"
monitor "sendkey pause"
wait_for "pr1sme: off: suspend (Shift+On)"
wait_for "pr1sme: off: suspending (mem)"
wait_for "pr1sme: off: awake after"
grep -q "pr1sme: off: suspend refused" "$LOG" && fail "the kernel refused the suspend"
send "dmesg | grep -q 'PM: suspend exit' && echo RESUMED-\$((40+2))"
wait_for "^RESUMED-42"
sleep 2
screen "$D/g.ppm" > /dev/null
colours=$(screen "$D/g.ppm")
[ "$colours" -ge 3 ] || fail "the screen shows $colours colour(s) after the wake"
monitor "sendkey right"
sleep 2
screen "$D/h.ppm" > /dev/null
cmp -s "$D/g.ppm.panel" "$D/h.ppm.panel" && fail "pr1sme does not answer keys after the wake"
[ "$(grep -c "pr1sme: started" "$LOG" || true)" = 9 ] || fail "pr1sme restarted across the suspend"
echo "run-qemu: Shift+On suspends at once (pm_test core) and pr1sme wakes as it was"

# Power off: Settings > System > Power off (Shift+Home, 3, Up: the last row, Enter), then the
# question (Enter: off, Esc: keep on). First without a power-off driver: the serial shell unbinds
# the SNVS power-off, pr1sme-poweroff finds none and exits 3, and pr1sme stays on and suspends
# instead (pm_test still "core": it resumes). Then with it: the kernel sets SNVS_LPCR
# DP_EN|TOP, QEMU's SNVS model powers the machine off and QEMU exits.
send "cd /sys/bus/platform/drivers/syscon-poweroff && ls | grep poweroff > /tmp/po && cat /tmp/po > unbind && ! ls | grep -q poweroff && echo UNBOUND-\$(cat /tmp/po | wc -l); cd /"
wait_for "^UNBOUND-1"
sleep 1
screen "$D/e.ppm" > /dev/null
for k in tab home 3 up ret; do monitor "sendkey $k"; done
sleep 2
screen "$D/f.ppm" > /dev/null
cmp -s "$D/e.ppm.panel" "$D/f.ppm.panel" && fail "Settings > Power off did not ask"
grep -q "pr1sme: off: power-off requested" "$LOG" && fail "Power off turned off without asking"
monitor "sendkey esc"
sleep 1
grep -q "pr1sme: off: power-off requested" "$LOG" && fail "Esc did not cancel the power-off"
monitor "sendkey ret"
monitor "sendkey ret"
wait_for "pr1sme: off: power-off requested"
wait_for "pr1sme-poweroff: no power-off driver"
wait_for "pr1sme: off: the calculator is still on; Off (suspend) instead"
wait_for "pr1sme: off: awake after" 2
sleep 2
[ "$(grep -c "pr1sme: started" "$LOG" || true)" = 9 ] || fail "pr1sme restarted after the failed power-off"
send "pidof pr1sme > /dev/null && echo STILL-ON-\$((40+2))"
wait_for "^STILL-ON-42"
echo "run-qemu: Power off asks first; without a power-off driver pr1sme stays on and suspends instead"
send "cat /tmp/po > /sys/bus/platform/drivers/syscon-poweroff/bind && echo BOUND-\$((40+2))"
wait_for "^BOUND-42"
monitor "sendkey ret"
monitor "sendkey ret"
wait_for "pr1sme-poweroff: files synced; powering off"
start=$(date +%s)
while kill -0 "$QPID" 2>/dev/null; do
    [ $(( $(date +%s) - start )) -lt "$TIMEOUT" ] || fail "QEMU still running ${TIMEOUT}s after Power off, Enter"
    sleep 0.5
done
grep -a -q "reboot: Power down" "$LOG" || fail "QEMU exited without the kernel's power-off"
grep -a -q "pr1sme-poweroff: still running" "$LOG" && fail "the power-off did not cut the power"
echo "run-qemu: Power off, Enter: the SNVS power-off turned the machine off (QEMU exited)"
grep -a -E "pr1sme: off:|pr1sme-poweroff:|reboot: Power down" "$LOG" | tr -d '\r' | sed 's/^/  /'

echo "----- console (tail) -----"
tr -d '\r' < "$LOG" | tail -n 25
echo "--------------------------"
echo "run-qemu: smoke ok ($(( $(date +%s) - t0 ))s)"
