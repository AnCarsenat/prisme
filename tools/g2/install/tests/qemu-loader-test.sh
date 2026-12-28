#!/usr/bin/env bash
# The NAND chain-loader (platform/g2-loader) on QEMU's mcimx6ul-evk (i.MX6UL, the G2's SoC family),
# without a calculator. QEMU models neither the NAND controller (GPMI) nor the keypad (KPP), so the
# loader's TEST build (feature qemu-test) reads its NAND from a raw chip image in DRAM and its keys
# from a word in DRAM; everything else is the real code: the start-up and exception vectors in the
# on-chip RAM, the configuration block, the self-test, the DBBT, the BCH decoding (with bit errors),
# HP's headers, the DCD under the ROM's rules, the copy across a bad block, the jump in the ROM's CPU
# state, and the SRC/watchdog resets (QEMU models both; -no-reboot turns the reset into a stop, and
# the monitor then reads the SRC's GPR9/GPR10 and the loader's breadcrumb).
#
# The chips are synthetic (tools/g2/install make-test-chip: HP's documented FCB, DBBT and header
# layout, a pattern, and a stand-in program at HP's entry, firmware/src/fake_hp.rs, which reports
# the CPU state it was entered in and a checksum of the image the loader copied); the install images
# are made by the real installer (prisme-g2-install images), the loader image is what the ROM would
# load (IVT at 0x400, at 0x00907000).
#
# The production build (no qemu-test) is also started: with no NAND or keypad answering it must end
# in the ROM's secondary boot (a reset), touching no register but the KPP pads' (logged by QEMU).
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
cp "$FWT_FW/armv7a-none-eabi/release/fake-hp" "$D/fake-hp.elf"
(cd "$FW" && CARGO_TARGET_DIR=$FWT_FW cargo build -q --release --locked) || exit 1
cp "$FWT_FW/armv7a-none-eabi/release/p1ld" "$D/p1ld-hw.elf"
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
images A iA "$D/p1ld-test.elf" || exit 1
images B iB "$D/p1ld-test.elf" || exit 1
images C iC "$D/p1ld-test.elf" || exit 1
images A iR "$D/p1ld-test.elf" --hp-start rom || exit 1
images A iH "$D/p1ld-hw.elf" --allow-test-loader || exit 1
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

# run NAME CHIP LOADER_IMG MATRIX_HEX STAYS FLAGS: QEMU, its console, then the monitor reads GPR9,
# GPR10 and the breadcrumb (if the guest reset instead of exiting).
run() {
    local name=$1 chipf=$2 img=$3 matrix=$4 stays=$5 flags=$6
    python3 -I - "$D" "$name" "$chipf" "$img" "$matrix" "$stays" "$flags" <<'EOF'
import os, re, socket, struct, subprocess, sys, time
d, name, chipf, img, matrix, stays, flags = sys.argv[1:8]
mb = os.path.join(d, name + '.mb')
open(mb, 'wb').write(b'KEYS' + bytes.fromhex(matrix) + struct.pack('<III', int(stays), int(flags), 80 * 64))
mon = os.path.join(d, name + '.mon')
log = open(os.path.join(d, name + '.console'), 'wb')
args = ['qemu-system-arm', '-M', 'mcimx6ul-evk', '-m', '512M', '-display', 'none', '-serial', 'stdio',
        '-no-reboot', '-no-shutdown', '-monitor', 'unix:%s,server=on,wait=off' % mon,
        '-semihosting-config', 'enable=on,target=native',
        '-d', 'unimp,guest_errors', '-D', os.path.join(d, name + '.unimp'),
        '-device', 'loader,file=%s,addr=0x00907000,force-raw=on' % img,
        '-device', 'loader,file=%s,addr=0x87f00000,force-raw=on' % mb]
if chipf != '-':
    args += ['-device', 'loader,file=%s,addr=0x88000000,force-raw=on' % chipf]
args += ['-device', 'loader,addr=0x00907800,cpu-num=0']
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
while time.time() - t0 < 30:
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
    out = monitor(['xp /1wx 0x020d8040', 'xp /1wx 0x020d8044', 'xp /8wx 0x00918000'])
    words = []
    for line in re.sub(r'\x1b\[[0-9;]*[A-Za-z]', '', out).splitlines():
        if re.match(r'^[0-9a-f]{8,16}: 0x', line):
            words += line.split(':', 1)[1].split()
    res.write('words=%s\n' % ' '.join(words))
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
word() { res "$1" words | awk -v i="$2" '{print $i}'; } # 1: GPR9, 2: GPR10, 3..10: breadcrumb
console() { tr -d '\r' < "$D/$1.console"; }

# Matrices: per column (0..7), the rows down. 1 = row 5 col 5, 2 = row 6 col 7, 3 = row 6 col 6.
K23=$(python3 -I -c "m=[0]*8; m[7]|=1<<6; m[6]|=1<<6; print(bytes(m).hex())")
K1=$(python3 -I -c "m=[0]*8; m[5]|=1<<5; print(bytes(m).hex())")
K2=$(python3 -I -c "m=[0]*8; m[7]|=1<<6; print(bytes(m).hex())")
K3=$(python3 -I -c "m=[0]*8; m[6]|=1<<6; print(bytes(m).hex())")
SYMB=$(python3 -I -c "m=[0]*8; m[2]|=1<<4; print(bytes(m).hex())")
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
for k in 2 3; do
    m=$K2; [ $k = 3 ] && m=$K3
    run "u$k" "$D/iA.chip" "$D/iA/loader.img" "$m" 0 0
    g9=$(word "u$k" 1); g10=$(word "u$k" 2); step=$(word "u$k" 4); choice=$(word "u$k" 5)
    [ "$(res "u$k" state)" = reset ] && [ "$g9" = 0x00000020 ] && [ $((g10 & (1 << 28))) != 0 ] && [ $((g10 & (1 << 30))) = 0 ] &&
        ok "key $k: warm reset with SRC_GPR9 = $g9, SRC_GPR10 = $g10 (bit 28: the ROM's serial downloader)" ||
        { bad "key $k: state $(res "u$k" state) GPR9 $g9 GPR10 $g10"; console "u$k"; }
    [ "$step" = 0x00000003 ] && ! console "u$k" | grep -q "self-test" && ok "key $k: no NAND read before the USB mode (breadcrumb step $step, choice $choice)" || bad "key $k breadcrumb $step"
done

echo "== fallbacks"
run f1 "$D/iB.chip" "$D/iB/loader.img" $NONE 0 0
console f1 | grep -q "HP firmware 1 refused" && console f1 | grep -q "FAKE-HP: .* sum=$(sum B fw2)" &&
    ok "firmware 1's DCD writes the SRC: refused before any of it runs; HP's firmware 2 started (checksum $(sum B fw2))" ||
    { bad "fw1 DCD fallback"; console f1; }
secondary() { # name, what
    local n=$1 what=$2
    local g10; g10=$(word "$n" 2)
    [ "$(res "$n" state)" = reset ] && [ $((g10 & (1 << 30))) != 0 ] && [ $((g10 & (1 << 28))) = 0 ] &&
        ok "$what: the ROM's secondary boot (warm reset, SRC_GPR10 = $g10, bit 30)" ||
        { bad "$what: state $(res "$n" state) GPR10 $g10"; console "$n"; }
}
run f2 "$D/iC.chip" "$D/iC/loader.img" $NONE 0 0
secondary f2 "both of HP's images refused"
run f3 "$D/iC.chip" "$D/iC/loader.img" $NONE 0 1
g10=$(word f3 2)
[ "$(res f3 state)" = reset ] && [ $((g10 & (1 << 28))) != 0 ] && [ $((g10 & (1 << 30))) = 0 ] &&
    ok "both refused and the secondary boot already came back: USB loading mode, never a reset loop (GPR10 $g10)" ||
    { bad "no loop: GPR10 $g10"; console f3; }
run f4 "$D/iA.chip" "$D/iA/loader.img" $NONE 0 4
secondary f4 "a NAND controller that does not answer"
run f5 "$D/iX.chip" "$D/iA/loader.img" $NONE 0 0
console f5 | grep -q "self-test failed" && secondary f5 "the loader's own pages unreadable (self-test)" || bad "self-test failure"
run f6 "$D/iA.chip" "$D/iA/loader.img" $NONE 0 2
console f6 | grep -q "CPU exception" && [ "$(word f6 6)" = 0x000000e0 ] && secondary f6 "a CPU exception (undefined instruction)" ||
    { bad "exception"; console f6; }
run f7 "$D/iR.chip" "$D/iR/loader.img" $NONE 0 0
console f7 | grep -q "configured for the ROM's start" && ! console f7 | grep -q "self-test" &&
    secondary f7 "--hp-start rom: straight to the ROM's secondary boot, no NAND read" || bad "hp-start rom"
run f8 "$D/iR.chip" "$D/iR/loader.img" $NONE 0 1
console f8 | grep -q "FAKE-HP: .* sum=$(sum A fw1)" && ok "--hp-start rom, the secondary boot came back: the loader reads HP itself" ||
    { bad "rom + came back"; console f8; }

echo "== the production build (QEMU maps no KPP: its first keypad access faults)"
run h1 - "$D/iH/loader.img" $NONE 0 0
secondary h1 "production build: the fault caught by the loader's vectors"
[ "$(word h1 3)" = 0x444c3150 ] && [ "$(word h1 4)" = 0x0000000a ] && [ "$(word h1 6)" = 0x000000e0 ] &&
    ok "its breadcrumb at 0x00918000: P1LD, step 10 (secondary boot), error 0xe0 (CPU exception)" || bad "breadcrumb $(res h1 words)"
offs=$(sed -n 's/^iomuxc: unimplemented device \(read \|write\) *(size 4, offset 0x\([0-9a-f]*\).*/\2/p' "$D/h1.unimp" | sort -u | tr '\n' ' ')
want=$(python3 -I -c "print(' '.join(sorted({'%03x' % o for p in [(0xc8,0x354,0x5c4),(0xcc,0x358,0x5d4),(0xd0,0x35c,0x5c8),(0xd4,0x360,0x5d8),(0xd8,0x364,0x5cc)] + [(0xdc+4*i,0x368+4*i,0) for i in range(10)] for o in p if o})) + ' ')")
other=$(grep -vc "^iomuxc: unimplemented device" "$D/h1.unimp" || true)
[ "$offs" = "$want" ] && [ "$other" = 0 ] &&
    ok "QEMU's log of unmodelled registers: only the 35 KPP pad registers of regs::KPP_PADS" ||
    { bad "unmodelled register accesses: offsets [$offs], want [$want], $other others"; head -20 "$D/h1.unimp"; }

[ "$fails" = 0 ] && echo "qemu-loader-test: all passed" || { echo "qemu-loader-test: $fails failed"; exit 1; }
