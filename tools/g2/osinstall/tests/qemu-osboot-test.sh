#!/usr/bin/env bash
# Pr1sme's boot from the NAND (install-design §10.3) on QEMU's mcimx6ul-evk, without a calculator:
# the loader's TEST build (feature qemu-test: the NAND a raw image in DRAM, the keys a mailbox) runs
# the real first stage, which hands a start with no key held to the boot menu (the --menu-on-reset
# rule of a Pr1sme-only calculator, osimage::MENU_ALWAYS); the real menu image finds Pr1sme in the
# region (blocks 77..; here its pages at 0x90000000, above the G2's DRAM) and, its header's default
# being Pr1sme, starts it at once (with the default "menu", or 3 held at RESET: the menu, Pr1sme
# highlighted, Enter): it reads the header and every part with the loader's reader code, checks each SHA-256, puts the
# hand-over words in SRC_GPR7/GPR8 and jumps to U-Boot. U-Boot is a stand-in (fake_uboot.rs) that
# reports the CPU state and the hand-over; the monitor then reads the kernel, the device tree and
# the root filesystem out of DRAM and they must be the kit's files byte for byte. Also: the menu's
# HP OS refused while Pr1sme owns the NAND; a damaged part refused (USB loading mode, error 0x83);
# no Pr1sme in the region: USB loading mode (error 0x80); HP's firmware images erased (as the
# install leaves them): 1 held at RESET gives the USB loading mode, HP never started.
#
#   tools/g2/osinstall/tests/qemu-osboot-test.sh
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
FW=$ROOT/platform/g2-loader/firmware
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
command -v qemu-system-arm >/dev/null || { echo "qemu-osboot-test: needs qemu-system-arm"; exit 2; }
D=$(mktemp -d)
trap 'rm -rf "$D"' EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }
FWT=${PRISME_FW_TARGET_DIR:-$FW/target}-osboot
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked --features qemu-test) || exit 1
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --profile menu --locked --features qemu-test --bin p1ld-menu) || exit 1
R=$FWT/armv7a-none-eabi/release
MENU=$FWT/armv7a-none-eabi/menu/p1ld-menu
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-install --bin prisme-g2-install -p prisme-g2-osinstall --bin prisme-g2-osinstall) || exit 1
T=${CARGO_TARGET_DIR:-$ROOT/target}/release
OBJCOPY=$(command -v llvm-objcopy || command -v arm-none-eabi-objcopy || command -v rust-objcopy) || { echo "needs an objcopy"; exit 2; }
"$OBJCOPY" -O binary "$R/fake-uboot" "$D/fake-uboot.bin"
"$T/prisme-g2-install" make-test-chip --out "$D/A" > /dev/null || { bad "make-test-chip A"; exit 1; }
"$T/prisme-g2-install" make-test-chip --out "$D/B" --blocks 1024 > /dev/null || { bad "make-test-chip B"; exit 1; }
"$T/prisme-g2-install" images --backup "$D/A" --loader "$R/p1ld" --menu "$MENU" --out "$D/iA" --chip-blocks 80 \
    --allow-test-loader --menu-on-reset srsr:0x80000000:0 --write-chip "$D/chip" > "$D/iA.txt" 2>&1 || { bad "images"; cat "$D/iA.txt"; exit 1; }
"$T/prisme-g2-osinstall" make-test-kit --out "$D/kit" --code "$D/fake-uboot.bin" --rootfs-bytes 3000000 || exit 1
"$T/prisme-g2-osinstall" images --backup "$D/B" --kit "$D/kit" --out "$D/os" --chip-blocks 1024 > "$D/os.txt" 2>&1 || { bad "os images"; cat "$D/os.txt"; exit 1; }
"$T/prisme-g2-osinstall" images --backup "$D/B" --kit "$D/kit" --out "$D/osm" --chip-blocks 1024 --default menu > "$D/osm.txt" 2>&1 || { bad "os images (menu)"; cat "$D/osm.txt"; exit 1; }
ok "the first stage (--menu-on-reset srsr:0x80000000:0), the menu and Pr1sme's image built by the installers"
# The region's pages from block 77 on, as the menu reads them (blocks the image leaves erased: 0xFF).
python3 -I - "$D/os" "$D/region" "$D/region-bad" "$D/osm" "$D/region-menu" <<'EOF'
import os, sys
def region(d):
    blocks = {int(f[5:-4]): open(os.path.join(d, f), 'rb').read() for f in os.listdir(d) if f.startswith('block') and f.endswith('.bin')}
    out = bytearray()
    for b in range(77, max(blocks) + 1):
        out += blocks.get(b, b'\xff' * 135168)
    return out
open(sys.argv[5], 'wb').write(region(sys.argv[4]))
d = sys.argv[1]
blocks = {int(f[5:-4]): open(os.path.join(d, f), 'rb').read() for f in os.listdir(d) if f.startswith('block') and f.endswith('.bin')}
last = max(blocks)
out = bytearray()
for b in range(77, last + 1):
    out += blocks.get(b, b'\xff' * 135168)
open(sys.argv[2], 'wb').write(out)
# A copy with one bit of the root filesystem's last page changed and the page re-encoded? No: a
# changed raw byte in many places of one page is uncorrectable; a single-bit change is corrected.
# The part's hash is tested on the host (osimage tests): here a page made uncorrectable.
bad = bytearray(out)
at = len(bad) - 135168 + 10 * 2112
for i in range(0, 600, 60):
    bad[at + i] ^= 0xff
open(sys.argv[3], 'wb').write(bad)
EOF
run() { # name region(-) keyscript [matrix at RESET, hex]
    python3 -I - "$D" "$1" "$2" "$3" "${4:-0000000000000000}" <<'EOF'
import os, re, socket, struct, subprocess, sys, time
d, name, region, script, matrix = sys.argv[1:6]
keys = [int(k, 0) for k in script.split(',') if k]
mb = bytearray(b'KEYS' + bytes.fromhex(matrix) + struct.pack('<III', 4, 0, 80 * 64) + struct.pack('<I', len(keys)) + b''.join(struct.pack('<I', k) for k in keys))
mb += bytes(160 - len(mb))
rpages = os.path.getsize(region) // 2112 if region != '-' else 0
mb += b'REGN' + struct.pack('<I', rpages)
open(os.path.join(d, name + '.mb'), 'wb').write(mb)
mon = os.path.join(d, name + '.mon')
log = open(os.path.join(d, name + '.console'), 'wb')
args = ['qemu-system-arm', '-M', 'mcimx6ul-evk', '-m', '512M', '-display', 'none', '-serial', 'stdio',
        '-no-reboot', '-no-shutdown', '-monitor', 'unix:%s,server=on,wait=off' % mon,
        '-device', 'loader,file=%s,addr=0x00907000,force-raw=on' % os.path.join(d, 'iA', 'loader.img'),
        '-device', 'loader,file=%s,addr=0x87f00000,force-raw=on' % os.path.join(d, name + '.mb'),
        '-device', 'loader,file=%s,addr=0x88000000,force-raw=on' % os.path.join(d, os.environ.get('CHIP', 'chip'))]
if region != '-':
    args += ['-device', 'loader,file=%s,addr=0x90000000,force-raw=on' % region]
args += ['-device', 'loader,addr=0x009074c0,cpu-num=0']
p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
def monitor(cmds):
    s = socket.socket(socket.AF_UNIX)
    s.connect(mon)
    s.settimeout(2)
    out = b''
    for c in cmds:
        s.sendall(c.encode() + b'\n')
        time.sleep(0.4)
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
while time.time() - t0 < 300:
    log.flush()
    if b'FAKE-UBOOT' in open(os.path.join(d, name + '.console'), 'rb').read():
        time.sleep(0.5)
        monitor(['stop', 'pmemsave 0x80800000 300000 "%s"' % os.path.join(d, name + '.kernel'),
                 'pmemsave 0x83000000 26000 "%s"' % os.path.join(d, name + '.dtb'),
                 'pmemsave 0x88000000 3000000 "%s"' % os.path.join(d, name + '.rootfs')])
        time.sleep(1)
        state = 'uboot'
        break
    if os.path.exists(mon):
        try:
            if 'shutdown' in monitor(['info status']):
                state = 'reset'
                break
        except OSError:
            pass
    time.sleep(0.5)
res = open(os.path.join(d, name + '.result'), 'w')
res.write('state=%s\n' % state)
if state == 'reset':
    out = monitor(['xp /1wx 0x020d8040', 'xp /6wx 0x020d8028'])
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
word() { res "$1" words | awk -v i="$2" '{print $i}'; } # 1: GPR9, 2..7: breadcrumb
con() { tr -d '\r' < "$D/$1.console"; }
S_ENTER=0x700; S_1=0x505; S_3=0x606; S_2=0x607

K3=0000000000004000
echo "== no key: Pr1sme at once (the header's default)"
run boot "$D/region" ""
con boot | sed 's/^/  | /'
con boot | grep -q "RESET pressed (--menu-on-reset): the boot menu" && ok "no key held: the first stage hands over to the menu image (srsr:0x80000000:0)" || bad "the menu image did not start"
con boot | grep -q "no key, the default: Pr1sme" && ! con boot | grep -q "menu shown" && ok "the default Pr1sme: started at once, the menu never shown" || bad "not started at once"
line=$(con boot | grep FAKE-UBOOT)
[ -n "$line" ] && ok "U-Boot started from the NAND image" || bad "U-Boot not reached"
grep -q "gpr7=424e3150 gpr8=bdb1ceaf" <<<"$line" && ok "the hand-over: SRC_GPR7/GPR8 = \"P1NB\" and its complement" || bad "hand-over: $line"
cpsr=$(sed 's/.*cpsr=\([0-9a-f]*\).*/\1/' <<<"$line"); sctlr=$(sed 's/.*sctlr=\([0-9a-f]*\).*/\1/' <<<"$line")
[ $((0x$cpsr & 0xdf)) = $((0xd3)) ] && [ $((0x$sctlr & 0x5)) = 0 ] && grep -q "r0-r3=00000000" <<<"$line" &&
    ok "entered in SVC, IRQ/FIQ masked, MMU and data cache off, r0..r3 zero" || bad "CPU state: $line"
for p in kernel:zImage dtb:imx6ull-hp-prime-g2-nand.dtb rootfs:rootfs.cpio.uboot; do
    n=${p%%:*}; f=${p#*:}
    sz=$(stat -c %s "$D/kit/$f")
    cmp -s -n "$sz" "$D/boot.$n" "$D/kit/$f" && ok "the $n in DRAM is the kit's $f, byte for byte ($sz bytes)" || bad "the $n in DRAM differs from $f"
done

echo "== the default \"menu\"; 3 held at RESET"
run dm "$D/region-menu" "$S_ENTER"
con dm | grep -q "menu shown" && con dm | grep -q FAKE-UBOOT && ok "default menu: the menu shown, Pr1sme highlighted, Enter starts it" || { bad "default menu"; con dm; }
run k3 "$D/region" "$S_ENTER" "$K3"
con k3 | grep -q "key 3: the boot menu" && con k3 | grep -q "menu shown" && con k3 | grep -q FAKE-UBOOT &&
    ok "3 held at RESET: the menu even with the default Pr1sme; Enter starts it" || { bad "3 held"; con k3; }

echo "== the menu's HP OS while Pr1sme owns the NAND"
run hp "$D/region-menu" "$S_1,$S_3"
con hp | grep -q "HP OS refused: Pr1sme owns the NAND" && ! con hp | grep -q "HP once" &&
    ok "1 (HP OS): refused, no HP once marker, no reset" || { bad "HP OS not refused"; con hp; }
[ "$(res hp state)" = reset ] && [ "$(word hp 1)" = 0x00000020 ] && ok "then 3: the USB loading mode" || bad "hp: $(res hp state) $(res hp words)"

echo "== a damaged image, no image"
run dmg "$D/region-bad" ""
[ "$(res dmg state)" = reset ] && [ "$(word dmg 1)" = 0x00000020 ] && [ $(( $(word dmg 4) & 0xff )) = $((0x83)) ] &&
    ok "an uncorrectable page in the root filesystem: refused before any jump, the USB loading mode (error 0x83)" || bad "dmg: $(res dmg state) $(res dmg words)"
! con dmg | grep -q FAKE-UBOOT && ok "  U-Boot never started" || bad "U-Boot started from a damaged image"
run none - "$S_2"
[ "$(res none state)" = reset ] && [ "$(word none 1)" = 0x00000020 ] && [ "$(word none 4)" = 0x00000080 ] &&
    ok "no Pr1sme in the region, 2: the USB loading mode (error 0x80), as before" || bad "none: $(res none state) $(res none words)"
echo "== HP's firmware images erased (blocks 12..76, as the install leaves them): 1 held at RESET"
python3 -I -c "
import sys
c = bytearray(open(sys.argv[1], 'rb').read())
c[12 * 135168:77 * 135168] = b'\\xff' * (65 * 135168)
open(sys.argv[2], 'wb').write(c)" "$D/chip" "$D/chip-nofw"
CHIP=chip-nofw run k1 "$D/region" "" 0000000000200000
[ "$(res k1 state)" = reset ] && [ "$(word k1 1)" = 0x00000020 ] && ! con k1 | grep -q "FAKE-HP\|jumping" &&
    ok "1 held: the loader's HP start finds no firmware (error $(word k1 4)): the USB loading mode, HP never started" ||
    { bad "k1: $(res k1 state) $(res k1 words)"; con k1; }
[ "$fails" = 0 ] && echo "qemu-osboot-test: all passed" || { echo "qemu-osboot-test: $fails failed"; exit 1; }
