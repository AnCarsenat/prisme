#!/usr/bin/env bash
# The NAND chain-loader (platform/g2-loader) on QEMU's mcimx6ul-evk (i.MX6UL, the G2's SoC family),
# without a calculator. QEMU models neither the NAND controller (GPMI) nor the keypad (KPP), so the
# loader's TEST build (feature qemu-test) reads its NAND from a raw chip image in DRAM and its keys
# from a word in DRAM; everything else is the real code: the start-up and exception vectors in the
# on-chip RAM, the configuration block, the self-test, the DBBT, the BCH decoding (with bit errors),
# HP's headers, the DCD under the ROM's rules, the copy across a bad block, the jump in the ROM's CPU
# state, and the SRC/watchdog resets (QEMU models both; -no-reboot turns the reset into a stop, and
# the monitor then reads the SRC's GPR9/GPR10 and the loader's breadcrumb in SRC_GPR3..8). The boot
# menu is the second stage (p1ld-menu): the first stage loads it from the chip into DRAM, runs its
# DCD and checks its hash. The first stage's stack is painted before each run and its high-water
# mark checked to stay inside its range (link.x: below 0x0090f760, as 4a's).
#
# The chips are synthetic (tools/g2/install make-test-chip: HP's documented FCB, DBBT and header
# layout, a pattern, and a stand-in program at HP's entry, firmware/src/fake_hp.rs, which reports
# the CPU state it was entered in and a checksum of the image the loader copied); the install images
# are made by the real installer (prisme-g2-install images), the loader image is what the ROM would
# load (IVT at 0x400, at 0x00907000, entry 0x009074c0). The RAM test's image (loader-ramtest.img,
# try-loader.sh) and the boot menu's image started on its own (as the ROM would over USB) too.
#
# The production build (no qemu-test) is also started: with no NAND or keypad answering it must end
# in the USB loading mode (a warm reset, the breadcrumb kept), touching no register but the KPP pads' (logged by QEMU).
#
#   tools/g2/install/tests/qemu-loader-test.sh
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
FW=$ROOT/platform/g2-loader/firmware
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
command -v qemu-system-arm >/dev/null || { echo "qemu-loader-test: needs qemu-system-arm"; exit 2; }
D=$(mktemp -d)
trap 'rm -rf "$D"' EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }

echo "== building the loader (test and production builds), the fake HP and the installer"
FWT=${CARGO_TARGET_DIR:-$FW/target}
FWT_FW=${PRISME_FW_TARGET_DIR:-$FWT-fw}
(cd "$FW" && CARGO_TARGET_DIR=$FWT_FW cargo build -q --release --locked --features qemu-test) || exit 1
cp "$FWT_FW/armv7a-none-eabi/release/p1ld" "$D/p1ld-test.elf"
cp "$FWT_FW/armv7a-none-eabi/release/p1ld-menu" "$D/menu-test.elf"
cp "$FWT_FW/armv7a-none-eabi/release/fake-hp" "$D/fake-hp.elf"
(cd "$FW" && CARGO_TARGET_DIR=$FWT_FW cargo build -q --release --locked) || exit 1
cp "$FWT_FW/armv7a-none-eabi/release/p1ld" "$D/p1ld-hw.elf"
cp "$FWT_FW/armv7a-none-eabi/release/p1ld-menu" "$D/menu-hw.elf"
# The RAM-test build (feature ramtest, what try-loader.sh sends), and the same with the QEMU
# stand-ins (qemu-test, ramtest): their exception vectors record where (install-design §9.7).
(cd "$FW" && CARGO_TARGET_DIR=$FWT_FW-rt cargo build -q --release --locked --features ramtest --bin p1ld) || exit 1
cp "$FWT_FW-rt/armv7a-none-eabi/release/p1ld" "$D/p1ld-rt.elf"
(cd "$FW" && CARGO_TARGET_DIR=$FWT_FW-rtq cargo build -q --release --locked --features qemu-test,ramtest --bin p1ld) || exit 1
cp "$FWT_FW-rtq/armv7a-none-eabi/release/p1ld" "$D/p1ld-rtq.elf"
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-install) || exit 1
T=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install

chip() { # name, extra make-test-chip args...
    local n=$1
    shift
    "$T" make-test-chip --out "$D/$n" --fake-hp "$D/fake-hp.elf" "$@" > "$D/$n.expected" || { bad "make-test-chip $n"; return 1; }
}
images() { # chip, out, loader, extra...
    local c=$1 o=$2 l=$3
    shift 3
    "$T" images --backup "$D/$c" --loader "$l" --out "$D/$o" --chip-blocks 80 --allow-test-loader \
        --write-chip "$D/$o.chip" "$@" > "$D/$o.images.txt" 2>&1 || { bad "images $o"; cat "$D/$o.images.txt"; return 1; }
}
chip A || exit 1
chip B --bad-dcd-fw1 || exit 1
chip C --bad-dcd-fw1 --bad-dcd-fw2 || exit 1
M=(--menu "$D/menu-test.elf")
images A iA "$D/p1ld-test.elf" "${M[@]}" || exit 1
images B iB "$D/p1ld-test.elf" "${M[@]}" || exit 1
images C iC "$D/p1ld-test.elf" "${M[@]}" || exit 1
images A iR "$D/p1ld-test.elf" "${M[@]}" --hp-start rom || exit 1
# --menu-on-reset: QEMU's SRC_SRSR reads 0x1 after its reset (ipp_reset_b, as a power-on): a rule
# that matches it stands for "RESET was pressed", one that does not for "On".
images A iM "$D/p1ld-test.elf" "${M[@]}" --menu-on-reset srsr:1:1 || exit 1
images A iN "$D/p1ld-test.elf" "${M[@]}" --menu-on-reset srsr:1:0 || exit 1
images A iZ "$D/p1ld-test.elf" || exit 1
images A iH "$D/p1ld-hw.elf" --menu "$D/menu-hw.elf" --allow-test-loader || exit 1
images A iT "$D/p1ld-hw.elf" --menu "$D/menu-hw.elf" --allow-test-loader --ramtest-loader "$D/p1ld-rt.elf" || exit 1
grep -q "loader: 9 pages\|loader: [1-8] pages" "$D/iH.images.txt" &&
    ok "the production first stage: $(grep -o 'loader: [0-9]* pages' "$D/iH.images.txt") (at most 9: one 18 KiB unit of the ROM's NAND load)" ||
    bad "the production first stage is over 9 pages: $(grep 'loader:' "$D/iH.images.txt")"
grep -q "the boot menu's image as the first stage loads it, from each of blocks 0..3" "$D/iA.images.txt" &&
    ok "the installer loads the boot menu's image from each block as the first stage would (headers, Pr1sme's DCD, hash)" ||
    bad "installer: the menu image"
# A chip whose menu pages are another build's (the production menu in place of the test one): the
# first stage must refuse it (its hash, or its size) and give the USB loading mode.
python3 -I - "$D/iA.chip" "$D/iH.chip" "$D/iD.chip" <<'EOF2'
import sys
a = bytearray(open(sys.argv[1], 'rb').read())
h = open(sys.argv[2], 'rb').read()
for k in range(4):
    for p in range(16, 64):
        at = (k * 64 + p) * 2112
        a[at:at + 2112] = h[at:at + 2112]
open(sys.argv[3], 'wb').write(a)
EOF2
grep -q "the loader's own logic over that chip.*= tools/g2/layout's reading: yes" "$D/iA.images.txt" &&
    ok "the installer's checks of the installed chip pass (and the loader's logic, on the host, reads HP's image as the layout crate)" ||
    bad "installer checks"
sum() { grep "^$2_sum=" "$D/$1.expected" | cut -d= -f2; }
# A copy of chip A whose loader pages (page 1 of blocks 0..3) are damaged beyond correction: the
# self-test must refuse the NAND reader.
python3 -I - "$D/iA.chip" "$D/iX.chip" <<'EOF'
import sys
b = bytearray(open(sys.argv[1], 'rb').read())
for k in range(4):
    at = (k * 64 + 1) * 2112
    for i in range(0, 600, 60):
        b[at + i] ^= 0xff
open(sys.argv[2], 'wb').write(b)
EOF
# A copy of chip A with bit errors (up to 4 per 512-byte ECC block) in the loader's own page and in
# many of HP's pages: the loader's BCH must correct them all.
python3 -I - "$D/iA.chip" "$D/iE.chip" <<'EOF'
import sys
b = bytearray(open(sys.argv[1], 'rb').read())
pages = [1, 65] + list(range(768, 768 + 64)) + list(range(14 * 64, 14 * 64 + 6))
for n, p in enumerate(pages):
    at = p * 2112
    for k, off in enumerate((10 + n, 600 + n, 1150 + n, 1700 + n, 2100)):
        b[at + off] ^= 1 << ((n + k) % 8)
open(sys.argv[2], 'wb').write(b)
EOF

# run NAME CHIP LOADER_IMG MATRIX_HEX STAYS FLAGS [SCRIPT [DUMP]]: QEMU, its console, then
# the monitor reads GPR9, GPR10, the breadcrumb (SRC_GPR3..8), SNVS_LPCR and SRC_SCR, and saves the
# first stage's stack (painted 0xa5 before the start) to NAME.stack (if the guest reset or powered
# off instead of exiting). IMG_AT / ENTRY (environment): where the image goes and where the CPU
# starts (default: the first stage, 0x00907000 / 0x009074c0). SCRIPT: the boot menu's keys after the first matrix (comma-separated words,
# column | row << 8). DUMP=1: once the menu is shown, the monitor saves the framebuffer (DRAM
# 0x8f000000, 300 KiB) to NAME.fb and QEMU's own screen to NAME.ppm, and the run ends there.
run() {
    local name=$1 chipf=$2 img=$3 matrix=$4 stays=$5 flags=$6 script=${7:-} dump=${8:-0}
    python3 -I - "$D" "$name" "$chipf" "$img" "$matrix" "$stays" "$flags" "$script" "$dump" "${IMG_AT:-0x00907000}" "${ENTRY:-0x009074c0}" "${QEMU_WAIT:-60}" "${TRAIL_IN:-}" <<'EOF'
import os, re, socket, struct, subprocess, sys, time
d, name, chipf, img, matrix, stays, flags, script, dump, img_at, entry, wait, trail_in = sys.argv[1:14]
wait = float(wait)
paint = os.path.join(d, 'stack-paint.bin')
if not os.path.exists(paint):
    open(paint, 'wb').write(b'\xa5' * (0x0090f760 - 0x0090b800))
mb = os.path.join(d, name + '.mb')
keys = [int(k, 0) for k in script.split(',') if k]
open(mb, 'wb').write(b'KEYS' + bytes.fromhex(matrix) + struct.pack('<III', int(stays), int(flags), 80 * 64)
                     + struct.pack('<I', len(keys)) + b''.join(struct.pack('<I', k) for k in keys))
mon = os.path.join(d, name + '.mon')
log = open(os.path.join(d, name + '.console'), 'wb')
args = ['qemu-system-arm', '-M', 'mcimx6ul-evk', '-m', '512M', '-display', 'none', '-serial', 'stdio',
        '-no-reboot', '-no-shutdown', '-monitor', 'unix:%s,server=on,wait=off' % mon,
        '-semihosting-config', 'enable=on,target=native',
        '-d', 'unimp,guest_errors', '-D', os.path.join(d, name + '.unimp'),
        '-device', 'loader,file=%s,addr=0x0090b800,force-raw=on' % paint,
        '-device', 'loader,file=%s,addr=%s,force-raw=on' % (img, img_at),
        '-device', 'loader,file=%s,addr=0x87f00000,force-raw=on' % mb]
if chipf != '-':
    args += ['-device', 'loader,file=%s,addr=0x88000000,force-raw=on' % chipf]
if trail_in:
    # The on-chip RAM's trail as a previous start left it (the RESET after a stall keeps it).
    args += ['-device', 'loader,file=%s,addr=0x0090f800,force-raw=on' % trail_in]
args += ['-device', 'loader,addr=%s,cpu-num=0' % entry]
p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
def monitor(cmds):
    s = socket.socket(socket.AF_UNIX)
    s.connect(mon)
    s.settimeout(2)
    out = b''
    for c in cmds:
        s.sendall(c.encode() + b'\n')
        time.sleep(0.3)
        try:
            while True:
                chunk = s.recv(65536)
                if not chunk:
                    break
                out += chunk
        except socket.timeout:
            pass
    s.close()
    return out.decode(errors='replace')
t0 = time.time()
state = 'timeout'
if dump == '1':
    while time.time() - t0 < 60 and p.poll() is None:
        log.flush()
        if b'menu shown' in open(os.path.join(d, name + '.console'), 'rb').read():
            time.sleep(1)
            monitor(['pmemsave 0x8f000000 307200 "%s"' % os.path.join(d, name + '.fb'),
                     'screendump "%s"' % os.path.join(d, name + '.ppm')])
            time.sleep(0.5)
            state = 'dumped'
            break
        time.sleep(0.3)
while state == 'timeout' and time.time() - t0 < wait:
    if p.poll() is not None:
        state = 'exited'
        break
    if os.path.exists(mon):
        try:
            st = monitor(['info status'])
            if 'shutdown' in st:
                state = 'reset'
                break
        except OSError:
            pass
    time.sleep(0.3)
res = open(os.path.join(d, name + '.result'), 'w')
res.write('state=%s\n' % state)
if state == 'reset':
    out = monitor(['xp /1wx 0x020d8040', 'xp /1wx 0x020d8044', 'xp /6wx 0x020d8028', 'xp /1wx 0x020cc038',
                   'xp /1wx 0x020d8000',
                   'pmemsave 0x0090b800 %d "%s"' % (0x0090f760 - 0x0090b800, os.path.join(d, name + '.stack')),
                   'pmemsave 0x0090f800 400 "%s"' % os.path.join(d, name + '.trail')])
    time.sleep(0.5)
    words = []
    for line in re.sub(r'\x1b\[[0-9;]*[A-Za-z]', '', out).splitlines():
        if re.match(r'^[0-9a-f]{8,16}: 0x', line):
            words += line.split(':', 1)[1].split()
    res.write('words=%s\n' % ' '.join(words))
if state == 'timeout':
    # Still running (a stall): the trail as it is now, what the RESET that follows would keep.
    try:
        monitor(['stop', 'pmemsave 0x0090f800 400 "%s"' % os.path.join(d, name + '.trail')])
        time.sleep(0.5)
    except OSError:
        pass
if state in ('reset', 'dumped', 'timeout'):
    try:
        monitor(['quit'])
    except OSError:
        pass
if p.poll() is None:
    p.kill()
p.wait()
EOF
}
res() { grep "^$2=" "$D/$1.result" | cut -d= -f2-; }
word() { res "$1" words | awk -v i="$2" '{print $i}'; } # 1: GPR9, 2: GPR10, 3..8: breadcrumb (step, choice, error, keys, GPR10 at entry, SCTLR), 9: SNVS_LPCR, 10: SRC_SCR
# The first stage's stack: bytes used (from its top, 0x0090f760, down to the lowest byte that is
# no longer the paint), of the 16224 bytes from 0x0090b800.
stack_used() { python3 -I -c "
import sys
b = open(sys.argv[1], 'rb').read()
i = next((k for k, x in enumerate(b) if x != 0xa5), len(b))
print(len(b) - i)" "$D/$1.stack"; }
stack_ok() { # name: the stack stayed inside its range, at least 1 KiB never touched
    local u; u=$(stack_used "$1")
    [ "$u" -le $((0x0090f760 - 0x0090b800 - 1024)) ] && ok "  the first stage's stack: $u bytes used, inside 0x0090b800..0x0090f760" ||
        bad "  the first stage's stack: $u bytes, past its range"
}
step() { printf '0x5031%04x' "$1"; }
# The trail (NAME.trail: 0x0090f800.., 400 bytes): word K of this start's (K) or of the previous
# start's (36 + K... at 0x0090f900: offset 64 words); its last event.
tw() { python3 -I -c "
import struct, sys
b = open(sys.argv[1], 'rb').read()
print('0x%08x' % struct.unpack_from('<I', b, 4 * int(sys.argv[2]))[0])" "$D/$1.trail" "$2"; }
tlast() { python3 -I -c "
import struct, sys
b = open(sys.argv[1], 'rb').read()
w = struct.unpack_from('<36I', b, 0)
print('0x%08x' % w[4 + (w[1] - 1 - int(sys.argv[2])) % 32])" "$D/$1.trail" "${2:-0}"; }
tpages() { python3 -I -c "
import struct, sys
b = open(sys.argv[1], 'rb').read()
w = struct.unpack_from('<36I', b, 0)
print(sum(1 for k in range(max(0, w[1] - 32), w[1]) if w[4 + k % 32] >> 28 == 0xA))" "$D/$1.trail"; }
usb() { # name, what: the USB loading mode (a warm reset, the breadcrumb kept), step 3
    local n=$1 what=$2
    local g9 g10; g9=$(word "$n" 1); g10=$(word "$n" 2)
    [ "$(res "$n" state)" = reset ] && [ "$g9" = 0x00000020 ] && [ $((g10 & (1 << 28))) != 0 ] && [ $((g10 & (1 << 30))) = 0 ] &&
        [ "$(word "$n" 3)" = "$(step 3)" ] &&
        ok "$what: the USB loading mode, the breadcrumb kept (GPR9 $g9, GPR10 $g10, step 3)" ||
        { bad "$what: state $(res "$n" state) words $(res "$n" words)"; console "$n"; }
}
secondary() { # name, what
    local n=$1 what=$2
    local g10; g10=$(word "$n" 2)
    [ "$(res "$n" state)" = reset ] && [ $((g10 & (1 << 30))) != 0 ] && [ $((g10 & (1 << 28))) = 0 ] &&
        ok "$what: the ROM's secondary boot (warm reset, SRC_GPR10 = $g10, bit 30)" ||
        { bad "$what: state $(res "$n" state) GPR10 $g10"; console "$n"; }
}
console() { tr -d '\r' < "$D/$1.console"; }

# Matrices: per column (0..7), the rows down. 1 = row 5 col 5, 2 = row 6 col 7, 3 = row 6 col 6,
# 4 = row 6 col 5, 5 = row 6 col 4.
K23=$(python3 -I -c "m=[0]*8; m[7]|=1<<6; m[6]|=1<<6; print(bytes(m).hex())")
K1=$(python3 -I -c "m=[0]*8; m[5]|=1<<5; print(bytes(m).hex())")
K2=$(python3 -I -c "m=[0]*8; m[7]|=1<<6; print(bytes(m).hex())")
K3=$(python3 -I -c "m=[0]*8; m[6]|=1<<6; print(bytes(m).hex())")
K4=$(python3 -I -c "m=[0]*8; m[5]|=1<<6; print(bytes(m).hex())")
K5=$(python3 -I -c "m=[0]*8; m[4]|=1<<6; print(bytes(m).hex())")
SYMB=$(python3 -I -c "m=[0]*8; m[2]|=1<<4; print(bytes(m).hex())")
# The menu's keys, as script words (column | row << 8).
S_UP=0x504; S_DOWN=0x405; S_ENTER=0x700; S_1=0x505; S_2=0x607; S_3=0x606; S_4=0x605
NONE=0000000000000000

echo "== HP's start"
run t1 "$D/iA.chip" "$D/iA/loader.img" $NONE 0 0
console t1 | sed 's/^/  | /'
console t1 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ok "no key: HP's firmware 1 loaded across the bad block, bit for bit (checksum $(sum A fw1))" || bad "no key: HP's firmware 1"
line=$(console t1 | grep FAKE-HP)
cpsr=$(sed 's/.*cpsr=\([0-9a-f]*\).*/\1/' <<<"$line"); sctlr=$(sed 's/.*sctlr=\([0-9a-f]*\).*/\1/' <<<"$line")
[ $((0x$cpsr & 0xdf)) = $((0xd3)) ] && ok "entered in SVC mode, IRQ and FIQ masked (cpsr $cpsr)" || bad "cpsr $cpsr"
[ $((0x$sctlr & 0x5)) = 0 ] && ok "MMU and data cache off (sctlr $sctlr)" || bad "sctlr $sctlr"
grep -q "r0-r3=00000000" <<<"$line" && ok "r0..r3 zero" || bad "r0..r3"
# What HP finds in SRC_GPR3..8: all zero, as #90's loader (which started HP on the calculator)
# left them; #92 left a record in GPR8 (install-design §9.6).
gprs=$(sed 's/.*gpr3-8=//' <<<"$line")
[ "$gprs" = "00000000,00000000,00000000,00000000,00000000,00000000" ] &&
    ok "HP finds SRC_GPR3..8 all zero (as at power-on, as #90's loader left them)" ||
    bad "SRC_GPR3..8 at HP's entry: $gprs"
console t1 | grep -q "self-test ok" && ok "the self-test read the loader's own page back from the NAND first" || bad "self-test"

run t1e "$D/iE.chip" "$D/iA/loader.img" $NONE 0 0
console t1e | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && console t1e | grep -q "self-test ok" &&
    ok "bit errors in the loader's page and in 70 of HP's pages: all corrected, HP's image bit for bit" || { bad "bit errors"; console t1e; }

run t2 "$D/iA.chip" "$D/iA/loader.img" "$K1" 4 0
console t2 | grep -q "key 1: HP once it is up" && console t2 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" &&
    ok "key 1 held: HP once the key is up" || { bad "key 1"; console t2; }
run t5 "$D/iA.chip" "$D/iA/loader.img" "$K23" 0 0
console t5 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ok "keys 2 and 3 together: HP (two keys never leave HP)" || bad "keys 2+3"
run t6 "$D/iA.chip" "$D/iA/loader.img" "$SYMB" 0 0
console t6 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ok "another key (Symb, HP's recovery key): HP at once, the key still down" || bad "Symb"

echo "== USB loading mode"
for k in 2; do
    m=$K2
    run "u$k" "$D/iA.chip" "$D/iA/loader.img" "$m" 0 0
    g9=$(word "u$k" 1); g10=$(word "u$k" 2); step=$(word "u$k" 3); choice=$(word "u$k" 4)
    [ "$(res "u$k" state)" = reset ] && [ "$g9" = 0x00000020 ] && [ $((g10 & (1 << 28))) != 0 ] && [ $((g10 & (1 << 30))) = 0 ] &&
        ok "key $k: warm reset with SRC_GPR9 = $g9, SRC_GPR10 = $g10 (bit 28: the ROM's serial downloader)" ||
        { bad "key $k: state $(res "u$k" state) GPR9 $g9 GPR10 $g10"; console "u$k"; }
    [ "$step" = "$(step 3)" ] && [ $((choice & 0xfff)) = $((0x103)) ] && ! console "u$k" | grep -q "self-test" &&
        ok "key $k: no NAND read before the USB mode (breadcrumb in SRC_GPR3/4: step $step, choice $choice)" || bad "key $k breadcrumb $step $choice"
    stack_ok "u$k"
done

echo "== 4 + RESET: the USB loading mode, the choice recorded (the facts gave room to the DMA reader, install-design §9.10)"
run k4 "$D/iA.chip" "$D/iA/loader.img" "$K4" 0 0
[ "$(res k4 state)" = reset ] && [ "$(word k4 1)" = 0x00000020 ] && [ "$(word k4 3)" = "$(step 3)" ] &&
    [ $(( $(word k4 4) & 0xff )) = 7 ] && ! console k4 | grep -q "self-test\|CPU exception" &&
    ok "key 4: the USB loading mode, choice 7 in the breadcrumb, nothing of the GPMI read" ||
    { bad "key 4: $(res k4 words)"; console k4; }
stack_ok k4

echo "== 5 + RESET: the dry run of HP's start (install-design §9.6)"
run k5 "$D/iA.chip" "$D/iA/loader.img" "$K5" 0 0
[ "$(res k5 state)" = reset ] && [ "$(word k5 1)" = 0x00000020 ] && [ "$(word k5 3)" = "$(step 18)" ] &&
    [ "$(word k5 6)" = 0x00000001 ] && [ $(( $(word k5 5) & 0x100 )) != 0 ] &&
    console k5 | grep -q "HP firmware 1 loaded" && console k5 | grep -q "dry run" && ! console k5 | grep -q "FAKE-HP" &&
    ok "key 5: the self-test, DBBT, HP's firmware 1 loaded (its DCD run, the copy done), then the USB loading mode instead of the jump: step 18, firmware 1, error $(word k5 5)" ||
    { bad "key 5: $(res k5 words)"; console k5; }
stack_ok k5
run k5c "$D/iC.chip" "$D/iC/loader.img" "$K5" 0 0
usb k5c "key 5, both of HP's images refused"
[ "$(word k5c 5)" = 0x00000066 ] && ok "  error 0x66 (firmware 2's DCD), the breadcrumb readable at once" || bad "k5c error $(word k5c 5)"

echo "== the boot menu (phase 4b)"
GOLDEN=$ROOT/platform/g2-loader/tests/golden/menu.png
run mshow "$D/iA.chip" "$D/iA/loader.img" "$K3" 4 0 "" 1
[ "$(res mshow state)" = dumped ] && console mshow | grep -q "key 3: the boot menu" && console mshow | grep -q "self-test ok" &&
    console mshow | grep -q "menu image loaded, starting it" && console mshow | grep -q "menu image running" &&
    ! console mshow | grep -q "HP firmware" &&
    ok "key 3: the first stage proves its reader, loads the boot menu's image (its DCD, Pr1sme's DRAM set-up) into DRAM, checks it, starts it; the menu shown; none of HP's images read" ||
    { bad "menu shown: $(res mshow state)"; console mshow; }
d=$(python3 -I "$ROOT/tools/g2/install/tests/fb-vs-png.py" "$D/mshow.fb" "$GOLDEN") &&
    ok "the framebuffer the loader drew on QEMU is the golden image, pixel for pixel (platform/g2-loader/tests/golden/menu.png)" ||
    bad "framebuffer vs golden: $d"
[ -s "$D/mshow.ppm" ] && ok "QEMU's screen dump taken ($(head -c 15 "$D/mshow.ppm" | tr '\n' ' '))" || echo "note  no QEMU screen dump"

run mhp "$D/iA.chip" "$D/iA/loader.img" "$K3" 4 0 "$S_1"
g9=$(word mhp 1); g10=$(word mhp 2); scr=$(word mhp 10)
[ "$(res mhp state)" = reset ] && [ "$g9" = 0x50483150 ] && [ $((g10 & (5 << 28))) = 0 ] && [ $((scr & 1)) = 1 ] &&
    ok "menu, 1 (the 3 held at RESET ignored): HP once in SRC_GPR9 ($g9), GPR10 bits 28/30 clear, a warm reset (SRC_SCR $scr; install-design §9.10)" ||
    { bad "menu 1: state $(res mhp state) GPR9 $g9 GPR10 $g10 SCR $scr"; console mhp; }
console mhp | grep -q "menu: HP OS" && ! console mhp | grep -q "HP firmware" && ok "  none of HP's images read, no HP DCD before that reset" || bad "menu 1 console"
run mhp2 "$D/iA.chip" "$D/iA/loader.img" "$K3" 0 8
console mhp2 | grep -q "HP once (chosen in the menu)" && console mhp2 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ! console mhp2 | grep -q "boot menu" &&
    ok "after that reset (\"HP once\" in GPR9, 3 still held): HP at once, the keys and the menu not consulted" || { bad "HP once"; console mhp2; }
run mu "$D/iA.chip" "$D/iA/loader.img" "$K3" 4 0 "$S_DOWN,$S_DOWN,$S_ENTER"
g9=$(word mu 1); g10=$(word mu 2)
[ "$(res mu state)" = reset ] && [ "$g9" = 0x00000020 ] && [ $((g10 & (1 << 28))) != 0 ] && console mu | grep -q "menu: USB loading mode" &&
    ok "menu, Down Down Enter: USB loading mode (GPR9 $g9, GPR10 $g10)" || { bad "menu USB: $(res mu state) $g9 $g10"; console mu; }
stack_ok mu
run mp "$D/iA.chip" "$D/iA/loader.img" "$K3" 4 0 "$S_UP,$S_UP,$S_DOWN,$S_2"
[ "$(res mp state)" = reset ] && [ "$(word mp 1)" = 0x00000020 ] && ok "menu, Up Up Down then 2 (Pr1sme): USB loading mode, Pr1sme comes from the computer" ||
    { bad "menu Pr1sme"; console mp; }
run moff "$D/iA.chip" "$D/iA/loader.img" "$K3" 4 0 "$S_4"
lpcr=$(word moff 9)
console moff | grep -q "menu: power off" && [ $((lpcr & 0x60)) = $((0x60)) ] &&
    ok "menu, 4: power off, SNVS_LPCR = $lpcr (DP_EN | TOP), QEMU state $(res moff state)" || { bad "power off: LPCR $lpcr state $(res moff state)"; console moff; }
run mo "$D/iM.chip" "$D/iM/loader.img" $NONE 1 0 "$S_ENTER"
console mo | grep -q "RESET pressed (--menu-on-reset)" && [ "$(word mo 1)" = 0x50483150 ] &&
    ok "--menu-on-reset srsr:1:1 (the rule matches): no key opens the menu; Enter chooses HP OS" || { bad "menu on reset"; console mo; }
run mn "$D/iN.chip" "$D/iN/loader.img" $NONE 0 0
console mn | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ! console mn | grep -q "menu" &&
    ok "--menu-on-reset srsr:1:0 (the rule does not match): HP as in 4a" || { bad "menu on reset, no match"; console mn; }
run ms "$D/iM.chip" "$D/iM/loader.img" "$SYMB" 0 0
console ms | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ! console ms | grep -q "menu" &&
    ok "--menu-on-reset, Symb held (HP's own key): HP at once, never the menu" || { bad "menu on reset, Symb"; console ms; }

run mz "$D/iZ.chip" "$D/iZ/loader.img" "$K3" 0 0
[ "$(res mz state)" = reset ] && [ "$(word mz 1)" = 0x00000020 ] && [ "$(word mz 5)" = 0x00000011 ] && ! console mz | grep -q "self-test" &&
    ok "installed without a menu image: 3 gives the USB loading mode at once, as in 4a (error 0x11), no NAND read" ||
    { bad "no menu image: $(res mz words)"; console mz; }
run md "$D/iD.chip" "$D/iA/loader.img" "$K3" 0 0
e=$(word md 5)
[ "$(res md state)" = reset ] && [ "$(word md 1)" = 0x00000020 ] && { [ "$e" = 0x00000077 ] || [ "$e" = 0x00000075 ]; } &&
    console md | grep -q "menu image refused" && ! console md | grep -q "menu image running" &&
    ok "another build's menu image in the chip: refused (not the one the configuration names: its size 0x75 or its hash 0x77), never started: USB loading mode ($e)" ||
    { bad "foreign menu image: $(res md words)"; console md; }

echo "== the boot menu's image on its own (as try-loader.sh sends it: the ROM starts it at its entry)"
IMG_AT=0x8e000000 ENTRY=0x8e000800 run mram - "$D/iA/menu.img" "$K3" 4 0 "" 1
[ "$(res mram state)" = dumped ] && console mram | grep -q "menu image running" &&
    d=$(python3 -I "$ROOT/tools/g2/install/tests/fb-vs-png.py" "$D/mram.fb" "$GOLDEN") &&
    ok "started on its own, the menu draws the golden image too" || { bad "menu on its own: $(res mram state) $d"; console mram; }
IMG_AT=0x8e000000 ENTRY=0x8e000800 run mram2 - "$D/iA/menu.img" "$K3" 4 0 "$S_DOWN,$S_DOWN,$S_ENTER"
[ "$(res mram2 state)" = reset ] && [ "$(word mram2 1)" = 0x00000020 ] && ok "  and its USB loading mode" || { bad "menu on its own, USB"; console mram2; }

echo "== the RAM test's image (try-loader.sh: the first stage over USB, the NAND as HP left it)"
run r1 "$D/A/nand-raw.bin" "$D/iA/loader-ramtest.img" $NONE 0 0
console r1 | grep -q "self-test ok" && console r1 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" &&
    ok "no key: the reader proven on HP's firmware 1 (the loader is not in that NAND), HP started" || { bad "RAM test, HP"; console r1; }
run r3 "$D/A/nand-raw.bin" "$D/iA/loader-ramtest.img" "$K3" 0 0
[ "$(res r3 state)" = reset ] && [ "$(word r3 1)" = 0x00000020 ] && [ "$(word r3 5)" = 0x00000012 ] &&
    ok "3 held: no menu image in that NAND: USB loading mode (error 0x12); the menu is tested on its own" || { bad "RAM test, 3"; console r3; }
run rc "$D/C/nand-raw.bin" "$D/iC/loader-ramtest.img" $NONE 0 0
[ "$(res rc state)" = reset ] && [ "$(word rc 1)" = 0x00000020 ] && [ "$(word rc 3)" = "$(step 3)" ] &&
    console rc | grep -q "HP firmware 2 refused" &&
    ok "both of HP's images refused in a RAM test: the USB loading mode, not the ROM's secondary boot (which would start HP and hide the breadcrumb)" ||
    { bad "RAM test fallback: $(res rc words)"; console rc; }
run r0 "$D/A/nand-raw.bin" "$D/iA/loader.img" $NONE 0 0
console r0 | grep -q "self-test failed" && usb r0 "the install image (no RAM-test flag) over a NAND without it: the self-test fails" ||
    { bad "install image in RAM"; console r0; }
e=$(word r0 5)
[ $((e & 0xf0)) = $((0x30)) ] && [ $((e & 0xff)) -ge $((0x35)) ] &&
    ok "  its sub-code $e: the pages were read (0x35..0x37), so the reader is not at fault" || bad "r0 sub-code $e"
# The NAND reader's sub-codes (boot::outcome), the stand-in's faults (qemu.rs flags 4..128), in
# a RAM test and on a NAND boot (both: the USB loading mode).
for c in "4 0x31 busy" "16 0x32 never-ready" "32 0x33 no-data" "64 0x35 wrong-bytes" "128 0x36 all-ones"; do
    set -- $c
    run "s$1" "$D/A/nand-raw.bin" "$D/iA/loader-ramtest.img" $NONE 0 "$1"
    [ "$(res "s$1" state)" = reset ] && [ "$(word "s$1" 1)" = 0x00000020 ] && [ "$(word "s$1" 5)" = "$(printf '0x%08x' "$2")" ] &&
        ok "RAM test, NAND $3: USB loading mode, error $2" ||
        { bad "RAM test $3: $(res "s$1" words)"; console "s$1"; }
done
run s1n "$D/iA.chip" "$D/iA/loader.img" $NONE 0 16
[ "$(word s1n 5)" = 0x00000032 ] && usb s1n "NAND boot, the chip never ready: error 0x32, then" || bad "s1n $(res s1n words)"

echo "== fallbacks"
run f1 "$D/iB.chip" "$D/iB/loader.img" $NONE 0 0
console f1 | grep -q "HP firmware 1 refused" && console f1 | grep -q "FAKE-HP: .* sum=$(sum B fw2)" &&
    ok "firmware 1's DCD writes the SRC: refused before any of it runs; HP's firmware 2 started (checksum $(sum B fw2))" ||
    { bad "fw1 DCD fallback"; console f1; }
run f2 "$D/iC.chip" "$D/iC/loader.img" $NONE 0 0
usb f2 "both of HP's images refused (no longer the ROM's secondary boot, whose start hid the breadcrumb)"
stack_ok f2
run f3 "$D/iC.chip" "$D/iC/loader.img" $NONE 0 1
g10=$(word f3 2)
[ "$(res f3 state)" = reset ] && [ $((g10 & (1 << 28))) != 0 ] && [ $((g10 & (1 << 30))) = 0 ] &&
    ok "both refused and the secondary boot already came back: USB loading mode, never a reset loop (GPR10 $g10)" ||
    { bad "no loop: GPR10 $g10"; console f3; }
run f4 "$D/iA.chip" "$D/iA/loader.img" $NONE 0 4
usb f4 "a NAND controller that does not answer"
[ "$(word f4 5)" = 0x00000031 ] && ok "  error 0x31 (the controller busy)" || bad "f4 sub-code $(word f4 5)"
run f5 "$D/iX.chip" "$D/iA/loader.img" $NONE 0 0
console f5 | grep -q "self-test failed" && usb f5 "the loader's own pages unreadable (self-test)" || bad "self-test failure"
[ "$(word f5 5)" = 0x00000035 ] && ok "  error 0x35 (read, does not decode)" || bad "f5 sub-code $(word f5 5)"
run f6 "$D/iA.chip" "$D/iA/loader.img" $NONE 0 2
console f6 | grep -q "CPU exception" && [ "$(word f6 5)" = 0x000000e0 ] && usb f6 "a CPU exception (undefined instruction)" ||
    { bad "exception"; console f6; }
run f7 "$D/iR.chip" "$D/iR/loader.img" $NONE 0 0
console f7 | grep -q "configured for the ROM's start" && ! console f7 | grep -q "self-test" && [ "$(tpages f7)" = 0 ] &&
    secondary f7 "--hp-start rom: straight to the ROM's secondary boot, no NAND read (no page in the trail)" || bad "hp-start rom"
run f8 "$D/iR.chip" "$D/iR/loader.img" $NONE 0 1
console f8 | grep -q "secondary boot came back" && ! console f8 | grep -q "self-test\|FAKE-HP" && [ "$(word f8 5)" = 0x00000013 ] &&
    [ "$(tpages f8)" = 0 ] && usb f8 "--hp-start rom, the secondary boot came back: error 0x13, never the loader's NAND reader;" ||
    { bad "rom + came back: $(res f8 words)"; console f8; }

echo "== a warm reset with the DRAM controller still set up (Linux's restart; install-design §9.10)"
# qemu.rs flag 0x400 stands for MMDC_MDCTL SDE_0 set (QEMU models no MMDC). #99 did a cold reset
# first; a cold reset does not restart the owner's G2: no reset now, only the entry event says it.
run wA "$D/iA.chip" "$D/iA/loader.img" $NONE 0 1024
console wA | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ! console wA | grep -q "HP once" &&
    ok "no key, the DRAM controller set up: HP at once, no extra reset" || { bad "warm, HP: $(res wA words)"; console wA; }
run wR "$D/iR.chip" "$D/iR/loader.img" $NONE 0 1024
g9=$(word wR 1)
secondary wR "--hp-start rom, the DRAM controller set up:" && [ "$g9" = 0x00000000 ] && [ "$(tw wR 4)" = 0xb0040001 ] &&
    ok "  SRC_GPR9 cleared for the ROM's secondary boot; the trail's entry event $(tw wR 4) (SRSR 1, the DRAM controller set up)" ||
    bad "wR: GPR9 $g9, entry event $(tw wR 4)"

echo "== reboot -s that the ROM did not give: its request still in SRC_GPR9/GPR10 at a NAND boot"
# qemu.rs flag 0x800 stands for SRC_GPR9 = 0x20 and SRC_GPR10 bit 28 at entry (pr1sme-reboot-usb's
# request; QEMU's reset clears them), 0x400 for the DRAM controller Linux left set up. Until this
# version the loader went on to HP (no key) over that DRAM set-up: a hang, nothing on USB.
run uA "$D/iA.chip" "$D/iA/loader.img" $NONE 0 $((0x800 | 0x400))
usb uA "no key, a USB loading mode asked for before the reset" &&
    [ "$(tlast uA 1)" = "$(step 19)" ] && [ "$(tpages uA)" = 0 ] && ! console uA | grep -q "FAKE-HP\|self-test" &&
    ok "  answered at once (the trail: step 19, then the USB loading mode's step), no NAND read, never HP" ||
    { bad "uA: trail $(tlast uA 1) $(tlast uA) pages $(tpages uA)"; console uA; }
run uR "$D/iR.chip" "$D/iR/loader.img" $NONE 0 $((0x800 | 0x400))
usb uR "--hp-start rom, a USB loading mode asked for before the reset (not the ROM's secondary boot)"
run uK "$D/iA.chip" "$D/iA/loader.img" "$K3" 0 $((0x800))
usb uK "3 held, a USB loading mode asked for before the reset (the request first, not the menu)" &&
    [ "$(tlast uK 1)" = "$(step 19)" ] && ok "  step 19 before the USB loading mode" || bad "uK: trail $(tlast uK 1)"
# Only the two together: GPR9 0x20 alone (bit 28 clear) is not a request; the "HP once" marker
# (flag 8) with bit 28 clear still gives HP.
run uH "$D/iA.chip" "$D/iA/loader.img" $NONE 0 8
console uH | grep -q "HP once" && console uH | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ! console uH | grep -q "asked for before" &&
    ok "the \"HP once\" marker in SRC_GPR9 (bit 28 clear): HP, no USB loading mode" || { bad "uH"; console uH; }

echo "== the trail in the on-chip RAM (install-design §9.9)"
# f2 ended in the USB loading mode: its trail holds the magic, its pages, and the step last.
[ "$(tw f2 0)" = 0x52543150 ] && [ "$(tlast f2)" = "$(step 3)" ] && [ "$(tpages f2)" -ge 1 ] && [ "$(tw f2 4)" = 0xb0000001 ] &&
    ok "a start that ended (f2): the trail at 0x0090F800 holds \"P1TR\", the entry event first (written by _start: SRSR 1), its page reads, the USB loading mode's step last" ||
    { bad "trail of f2: $(tw f2 0) last $(tlast f2) pages $(tpages f2)"; }
# A stall as on the calculator (#97): the first page read never returns (qemu.rs flag 0x200).
QEMU_WAIT=8 run st "$D/iA.chip" "$D/iA/loader.img" $NONE 0 512
[ "$(res st state)" = timeout ] && [ "$(tw st 0)" = 0x52543150 ] && [ "$(tlast st)" = 0x01804010 ] &&
    [ "$(tlast st 1)" = 0xa0000001 ] && [ "$(tw st 2)" = 0x00000420 ] &&
    ok "a stall in a page read: no reset, the trail's last event APBH_CTRL1 (0x01804010), after page 1's start, 1056 bytes come" ||
    { bad "stall trail: state $(res st state) last $(tlast st) $(tlast st 1) progress $(tw st 2)"; console st; }
python3 -I "$ROOT/tools/g2/install/crumbs.py" --trail-file "$D/st.trail" > "$D/st.decoded" 2>&1
grep -q "0x01804010 about to access APBH_CTRL1.*<- the LAST" "$D/st.decoded" && grep -q "reading NAND page 1 (block 0" "$D/st.decoded" &&
    ok "  crumbs.py --trail names it: $(grep -m1 'LAST' "$D/st.decoded" | sed 's/^ *//')" || { bad "crumbs.py on the stall's trail"; cat "$D/st.decoded"; }
# Then 2 + RESET with the on-chip RAM as the stall left it: the previous trail in words 3..5.
TRAIL_IN=$D/st.trail run st2 "$D/iA.chip" "$D/iA/loader.img" "$K2" 0 0
usb st2 "2 + RESET after the stall:"
s5=$(word st2 8)
[ "$(word st2 6)" = 0x01804010 ] && [ "$(word st2 7)" = 0xa0000001 ] && [ $((s5 >> 16)) = $((0x5452)) ] && [ $((s5 & 0xfff)) = 1056 ] &&
    [ "$(tw st2 64)" = 0x53543150 ] && [ "$(tlast st2)" = "$(step 3)" ] &&
    ok "  the stalled start's last events in SRC_GPR6/7 ($(word st2 6), $(word st2 7)), \"TR\" and its progress in GPR8 ($s5); its copy at 0x0090F900 marked shown" ||
    { bad "2 + RESET after the stall: $(res st2 words) prev magic $(tw st2 64)"; console st2; }
python3 -I "$ROOT/tools/g2/install/crumbs.py" --words $(res st2 words | awk '{print $3,$4,$5,$6,$7,$8}') > "$D/st2.decoded" 2>&1
grep -q "LAST event: 0x01804010 about to access APBH_CTRL1" "$D/st2.decoded" &&
    ok "  crumbs.py decodes the breadcrumb: $(grep -m1 'LAST event' "$D/st2.decoded" | sed 's/^ *//')" || { bad "crumbs.py on st2"; cat "$D/st2.decoded"; }

echo "== a ROM that does not swap the marker byte back (install-design §9.8)"
# The loader image as such a ROM loads it from the chip: the payload bits at the swap position of
# every page are the spare area's first byte (0xFF): the 8 bits from the swap's byte and bit
# (on the G2 bits 4..7 of byte 1992 and 0..3 of byte 1993) set. _start (p1ld_swap_fix) must write the recorded bytes back: HP starts as with the image itself.
python3 -I - "$D/iA/loader.img" "$D/iA-noswap.img" <<'EOF4'
import struct, sys
b = bytearray(open(sys.argv[1], 'rb').read())
w10, tag = struct.unpack_from('<I', b, 0x440 + 40)[0], struct.unpack_from('<I', b, 0x440 + 120)[0]
assert w10 >> 31 == 1 and tag == 0x58465753, (hex(w10), hex(tag))
byte, sbit = w10 & 0xffff, w10 >> 16 & 7
for k in range(9):
    for i in range(8):
        at = (2048 * k + byte) * 8 + sbit + i
        b[at >> 3] |= 1 << (at & 7)
open(sys.argv[2], 'wb').write(b)
EOF4
cmp -s "$D/iA/loader.img" "$D/iA-noswap.img" && bad "the no-swap image is the image" || true
run ns "$D/iA.chip" "$D/iA-noswap.img" $NONE 0 0
console ns | grep -q "self-test ok" && console ns | grep -q "FAKE-HP: .* sum=$(sum A fw1)" &&
    ok "the image with the swap position of all 9 pages as a non-swapping ROM loads it: written back by _start, the self-test passes, HP started" ||
    { bad "no-swap ROM: $(res ns words)"; console ns; }

# A configuration block that is not as installed (its magic changed in memory): error 0x10, and
# the block as found: word 3 its magic, word 4 its version, word 5 stored XOR computed checksum.
python3 -I - "$D/iA/loader.img" "$D/iA-badcfg.img" <<'EOF6'
import sys
b = bytearray(open(sys.argv[1], 'rb').read())
b[0x440] ^= 0x01
open(sys.argv[2], 'wb').write(b)
EOF6
run bc "$D/iA.chip" "$D/iA-badcfg.img" $NONE 0 0
[ "$(word bc 5)" = 0x00000010 ] && [ "$(word bc 6)" = 0x444c3151 ] && [ "$(word bc 7)" = 0x00000002 ] &&
    [ "$(word bc 8)" != 0x00000000 ] && usb bc "a configuration block changed in memory: error 0x10, its magic 0x444c3151, version 2, checksum XOR $(word bc 8)" ||
    { bad "config refused record: $(res bc words)"; console bc; }

echo "== the production build (QEMU maps no KPP: its first keypad access faults)"
run h1 - "$D/iH/loader.img" $NONE 0 0
usb h1 "production build: the fault caught by the loader's vectors"
[ "$(word h1 5)" = 0x000000e0 ] && [ "$(word h1 8)" = 0x00000000 ] &&
    ok "its breadcrumb in SRC_GPR3..8: \"P1\" step 3 (USB loading mode), error 0xe0 (CPU exception)" || bad "breadcrumb $(res h1 words)"
offs=$(sed -n 's/^iomuxc: unimplemented device \(read \|write\) *(size 4, offset 0x\([0-9a-f]*\).*/\2/p' "$D/h1.unimp" | sort -u | tr '\n' ' ')
want=$(python3 -I -c "print(' '.join(sorted({'%03x' % o for p in [(0xc8,0x354,0x5c4),(0xcc,0x358,0x5d4),(0xd0,0x35c,0x5c8),(0xd4,0x360,0x5d8),(0xd8,0x364,0x5cc)] + [(0xdc+4*i,0x368+4*i,0) for i in range(10)] for o in p if o})) + ' ')")
# (And the entry event's one read of MMDC_MDCTL, install-design §9.10: QEMU logs it, reads 0.)
other=$(grep -v "^iomuxc: unimplemented device" "$D/h1.unimp" | grep -vc "^a7mpcore-mmdc: unimplemented device read  (size 4, offset 0x000)$" || true)
mmdc=$(grep -c "^a7mpcore-mmdc: unimplemented device read" "$D/h1.unimp" || true)
[ "$offs" = "$want" ] && [ "$other" = 0 ] && [ "$mmdc" -le 1 ] &&
    ok "QEMU's log of unmodelled registers: only the 35 KPP pad registers of regs::KPP_PADS (and MMDC_MDCTL read once)" ||
    { bad "unmodelled register accesses: offsets [$offs], want [$want], $other others"; head -20 "$D/h1.unimp"; }

echo "== the RAM-test build's exception record (install-design §9.7: RAM test 3's 0xE0)"
# The real RAM-test build (what try-loader.sh sends): QEMU maps no KPP, so its first keypad
# access is a data abort; the breadcrumb must say so and where: word 2 = 0xE0 | the abort mode
# (0x17) << 8 | DFSR << 16 (not a prefetch abort), word 3 the return address (the faulting
# instruction + 8, in the loader's code), word 4 DFAR (the KPP register's address).
run t1 - "$D/iT/loader-ramtest.img" $NONE 0 0
e=$(word t1 5) lr=$(word t1 6) far=$(word t1 7)
usb t1 "the RAM-test build, a data abort (QEMU's missing KPP)"
[ $((e & 0xff)) = $((0xe0)) ] && [ $((e >> 8 & 0x1f)) = $((0x17)) ] && [ $((e >> 29 & 1)) = 0 ] &&
    [ $((e >> 16 & 0x1fff)) != 0 ] && [ $((far >> 14)) = $((0x020b8000 >> 14)) ] &&
    [ $((lr - 8)) -ge $((0x009074c0)) ] && [ $((lr - 8)) -lt $((0x00907000 + 18432)) ] &&
    ok "  error $e: data abort, DFSR $(printf '0x%x' $((e >> 16 & 0x1fff))), at $far (the KPP), from $(printf '0x%08x' $((lr - 8))) (the loader's code)" ||
    { bad "RAM-test exception record: $(res t1 words)"; console t1; }
python3 -I "$ROOT/tools/g2/install/crumbs.py" --words $(res t1 words | awk '{print $3,$4,$5,$6,$7,$8}') > "$D/t1.decoded" 2>&1
grep -q "data abort" "$D/t1.decoded" && grep -q "fault address: $far" "$D/t1.decoded" &&
    ok "  crumbs.py decodes it: $(grep -m1 'exception:' "$D/t1.decoded" | sed 's/^ *//')" || { bad "crumbs.py on t1"; cat "$D/t1.decoded"; }
offs=$(sed -n 's/^iomuxc: unimplemented device \(read \|write\) *(size 4, offset 0x\([0-9a-f]*\).*/\2/p' "$D/t1.unimp" | sort -u | tr '\n' ' ')
# (And the entry event's one read of MMDC_MDCTL, install-design §9.10: QEMU logs it, reads 0.)
other=$(grep -v "^iomuxc: unimplemented device" "$D/t1.unimp" | grep -vc "^a7mpcore-mmdc: unimplemented device read  (size 4, offset 0x000)$" || true)
mmdc=$(grep -c "^a7mpcore-mmdc: unimplemented device read" "$D/t1.unimp" || true)
[ "$offs" = "$want" ] && [ "$other" = 0 ] && [ "$mmdc" -le 1 ] &&
    ok "  and QEMU's log of unmodelled registers: only the KPP pads (and MMDC_MDCTL once), as the production build's" ||
    { bad "t1 unmodelled register accesses: [$offs], $other others"; head -20 "$D/t1.unimp"; }
# The same vectors with the QEMU stand-ins (qemu-test and ramtest; the installer makes no image of
# such a build, so its bytes go at 0x009074c0 behind a zeroed header: the trap comes before the
# configuration is read): an undefined instruction (mode 0x1b; the return address the udf + 4).
python3 -I - "$D/p1ld-rtq.elf" "$D/rtq.img" <<'EOF3'
import struct, sys
b = open(sys.argv[1], 'rb').read()
phoff, = struct.unpack_from('<I', b, 0x1c)
phentsize, phnum = struct.unpack_from('<HH', b, 0x2a)
img = bytearray(0x4c0)
for i in range(phnum):
    typ, off, vaddr, paddr, filesz = struct.unpack_from('<IIIII', b, phoff + i * phentsize)
    if typ == 1 and filesz and paddr == 0x009074c0:
        img += b[off:off + filesz]
open(sys.argv[2], 'wb').write(img)
EOF3
run t2 "$D/A/nand-raw.bin" "$D/rtq.img" $NONE 0 2
e=$(word t2 5) lr=$(word t2 6)
udf=$(llvm-objdump -d --no-show-raw-insn "$D/p1ld-rtq.elf" 2>/dev/null | awk '/\tudf\t/ {sub(":", "", $1); print "0x" $1; exit}')
console t2 | grep -q "CPU exception" && [ $((e & 0xff)) = $((0xe0)) ] && [ $((e >> 8 & 0x1f)) = $((0x1b)) ] &&
    { [ -z "$udf" ] || [ $((lr - 4)) = $((udf)) ]; } &&
    ok "an undefined instruction in the RAM-test vectors: error $e (mode 0x1b), return address $lr${udf:+ = the udf at $udf + 4}" ||
    { bad "RAM-test undefined instruction: $(res t2 words) (udf at $udf)"; console t2; }

[ "$fails" = 0 ] && echo "qemu-loader-test: all passed" || { echo "qemu-loader-test: $fails failed"; exit 1; }
