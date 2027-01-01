#!/usr/bin/env bash
# install.sh and uninstall.sh refuse, before touching any USB device: a missing or wrong backup
# folder, a backup that no longer matches its SHA256SUMS, a kit that is not the NAND install kit
# (or that fails its check); install.sh refuses a QEMU test build of the loader, and loader images
# that were never RAM-tested on this calculator (try-loader.sh's record; --untested-loader warns).
# try-loader.sh --dry-run builds the images and prints its plan; read-crumbs.sh --dry-run prints
# only reads and --decode decodes a breadcrumb. With the built install kit, the --dry-runs print the
# plan and stop. Never uses a real backup: the backup here
# is synthetic (tools/g2/install make-test-chip, a whole 4096-block chip, about 0.55 GB, in a
# temporary folder). Touches no USB device.
#
#   tools/g2/install/tests/install-test.sh [INSTALL_KIT_DIR [RESTORE_KIT_DIR]]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
C=${PRISME_CACHE:-$HOME/.cache/prisme}/image
KIT=${1:-$C/out-g2-install/kit}
RKIT=${2:-$C/out-g2-restore/kit}
IS=$ROOT/tools/g2/install/install.sh
US=$ROOT/tools/g2/install/uninstall.sh
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
expect() { # expect NAME WANT_STATUS NEEDLE -- command...
    local name=$1 want=$2 needle=$3; shift 4
    local out st
    out=$("$@" < /dev/null 2>&1); st=$?
    if [ "$st" = "$want" ] && grep -qF -- "$needle" <<<"$out" && ! grep -q '== 4\. RAM boot\|== 3\. blocks 0..3 on the calculator' <<<"$out"; then
        echo "ok    $name"
    else
        echo "FAIL  $name (status $st, want $want, looking for: $needle)"; echo "$out" | tail -15
        fails=$((fails + 1))
    fi
}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-install) || exit 1
TOOL=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install
"$TOOL" make-test-chip --out "$T/good" --blocks 4096 > /dev/null || exit 1
TS=$ROOT/tools/g2/install/try-loader.sh
RC=$ROOT/tools/g2/install/read-crumbs.sh
# The RAM-test record of these tests (never the owner's).
export PRISME_LOADER_TESTED=$T/loader-tested.txt

# The RAM test (try-loader.sh) and the record install.sh requires.
expect "try-loader: no --backup: refused" 1 "--backup DIR is required" -- "$TS" --dry-run
mkdir -p "$T/notabackup0"
expect "try-loader: not a backup folder: refused" 1 "is not a backup folder" -- "$TS" --backup "$T/notabackup0" --dry-run
expect "try-loader --dry-run: the images and the plan, no USB" 0 "try-loader --dry-run: stopping here" -- "$TS" --backup "$T/good" --dry-run
out=$("$TS" --backup "$T/good" --dry-run 2>&1)
L=$(sha256sum "$T/good-loader-images/loader.img" | cut -d' ' -f1)
MN=$(sha256sum "$T/good-loader-images/menu.img" | cut -d' ' -f1)
grep -q "loader.img          $L" <<<"$out" && grep -q "menu.img            $MN" <<<"$out" && grep -q "loader-ramtest.img" <<<"$out" &&
    [ ! -e "$PRISME_LOADER_TESTED" ] &&
    echo "ok    try-loader --dry-run names the exact images install.sh writes, records nothing" ||
    { echo "FAIL  try-loader plan"; echo "$out" | tail -20; fails=$((fails + 1)); }
python3 -I - "$T/good-loader-images" <<'EOF2' && echo "ok    loader-ramtest.img: the RAM-test build (marked), the install's configuration with the RAM-test word (24) set, 9 pages at most" || { echo "FAIL  ramtest image"; fails=$((fails + 1)); }
import sys
d = sys.argv[1]
a = open(d + '/loader.img', 'rb').read(); b = open(d + '/loader-ramtest.img', 'rb').read()
assert b'P1LD-RAMTEST!!!!' in b and b'P1LD-RAMTEST!!!!' not in a
ca, cb = bytearray(a[0x440:0x4c0]), bytearray(b[0x440:0x4c0])
assert cb[96] == 1 and ca[96] == 0, (ca[96], cb[96])
# The same configuration but the RAM-test word, its own pages (word 18), each image's own bytes at
# the marker swap's position (25..29, install-design 9.8) and the checksum (31).
diff = [w for w in range(32) if ca[4 * w:4 * w + 4] != cb[4 * w:4 * w + 4]]
assert set(diff) <= {18, 24, 25, 26, 27, 28, 29, 31}, diff
for img, c in ((a, ca), (b, cb)):
    if c[40 + 3] & 0x80:
        byte = c[40] | c[41] << 8
        assert c[120:124] == b'SWFX' and all(c[100 + 2 * k + j] == img[2048 * k + byte + j] for k in range(9) for j in range(2))
assert len(b) <= 9 * 2048 and len(a) <= 9 * 2048, (len(a), len(b))
EOF2
expect "install: images never RAM-tested on this calculator: refused before any USB" 1 "were never RAM-tested OK on this calculator" -- "$IS" --backup "$T/good" --kit "$T/nokit"
expect "install --dry-run: says it would refuse the untested images (then: no kit here)" 1 "install.sh (without --dry-run) will refuse these images" -- "$IS" --backup "$T/good" --dry-run --kit "$T/nokit"
expect "install --untested-loader: a warning, then on (here: to the kit check)" 1 "WARNING: --untested-loader" -- "$IS" --backup "$T/good" --untested-loader --kit "$T/nokit"
echo "$L $MN 2026-01-01T00:00:00Z ok test" > "$PRISME_LOADER_TESTED"
expect "install: the RAM-tested images: accepted (here: on to the kit check)" 1 "were RAM-tested OK on this calculator" -- "$IS" --backup "$T/good" --kit "$T/nokit"
echo "$L 0000 2026-01-01T00:00:00Z ok test" > "$PRISME_LOADER_TESTED"
expect "install: a record for another menu image: refused" 1 "were never RAM-tested OK" -- "$IS" --backup "$T/good" --kit "$T/nokit"
echo "$L $MN 2026-01-01T00:00:00Z failed test" > "$PRISME_LOADER_TESTED"
expect "install: a record that is not \"ok\": refused" 1 "were never RAM-tested OK" -- "$IS" --backup "$T/good" --kit "$T/nokit"
rm -f "$PRISME_LOADER_TESTED"
# install.sh --no-ramboot: the console logger's pid is used only when it was started (the
# "CPID: unbound variable" at the end of an install with --no-ramboot).
grep -nE '(kill|wait) \$CPID|kill \$\{?CPID' "$IS" && { echo "FAIL  install.sh uses \$CPID unguarded"; fails=$((fails + 1)); } ||
    echo "ok    install.sh: \$CPID used only when the console logger was started (--no-ramboot)"
bash -c 'set -euo pipefail; CPID=; trap "[ -z \"\$CPID\" ] || kill \"\$CPID\" 2>/dev/null || true" EXIT; if [ -n "$CPID" ]; then kill "$CPID"; fi' &&
    echo "ok    the guarded trap and kill run under set -u with no logger" || { echo "FAIL  guarded trap"; fails=$((fails + 1)); }

# The breadcrumb (read-crumbs.sh): reads only; decoding.
expect "read-crumbs --dry-run: SDP reads only, no USB" 0 "read-crumbs --dry-run: stopping here" -- "$RC" --dry-run
"$RC" --dry-run | grep -v '^#\|^uuu_version\|^read-crumbs\|^SDP: done$' |
    grep -qv '^SDP: rdmem -addr \(0x020D80[0-4][0-9A-F]\|0x020C40[67]8\|0x020C402C\|0x020C8030\|0x020C8100\) -format 32$' &&
    { echo "FAIL  read-crumbs: a line that is not a read"; fails=$((fails + 1)); } ||
    echo "ok    read-crumbs: every uuu line is an SDP read of an SRC register or of the GPMI's clocks (CCM), never the GPMI"
"$RC" --dry-run | grep -q '0x0180' && { echo "FAIL  read-crumbs reads the GPMI/BCH (may be clock-gated)"; fails=$((fails + 1)); }
python3 -I "$ROOT/tools/g2/install/crumbs.py" --self-test | grep -q "self-test: ok" &&
    echo "ok    crumbs.py decodes the evidence words as platform/g2-loader/src/evidence.rs packs them" ||
    { echo "FAIL  crumbs.py --self-test"; fails=$((fails + 1)); }
printf 'Value of address 0x020D8028: 0x50312005\nValue of address 0x020D802C: 0x3ff14701\nValue of address 0x020D8030: 0x00010235\nValue of address 0x020D8034: 0x412000d1\nValue of address 0x020D8038: 0x05000c00\nValue of address 0x020D803C: 0xa1000109\n' > "$T/crumbs-ready.txt"
expect "read-crumbs --decode: RAM test, the page not decodable, the GPMI evidence, an older loader's previous start" 0 "read, but does not decode" -- "$RC" --decode "$T/crumbs-ready.txt"
"$RC" --decode "$T/crumbs-ready.txt" | grep -q "the loader itself started HP's firmware 1" && "$RC" --decode "$T/crumbs-ready.txt" | grep -q "GPMI start-up ran" &&
    echo "ok    read-crumbs --decode: the previous start's record and the start-up flag" ||
    { echo "FAIL  read-crumbs --decode: record/flags"; fails=$((fails + 1)); }
# RAM test 2's case with this loader: no data, the controller stuck: the bytes got, DEBUG2/DEBUG3.
printf 'Value of address 0x020D8028: 0x50312005\nValue of address 0x020D802C: 0x3ff14701\nValue of address 0x020D8030: 0x00000133\nValue of address 0x020D8034: 0x00230000\nValue of address 0x020D8038: 0x05ff2100\nValue of address 0x020D803C: 0x00000000\n' > "$T/crumbs-stall.txt"
expect "read-crumbs --decode: a read stuck in the controller (the DMA descriptor it stopped on, its state machines)" 0 "stopped at descriptor 0 (READ0 and the five address bytes)" -- "$RC" --decode "$T/crumbs-stall.txt"
"$RC" --decode "$T/crumbs-stall.txt" | grep -q "main state WAITFR" && ! "$RC" --decode "$T/crumbs-stall.txt" | grep -q "raw page:" &&
    echo "ok    read-crumbs --decode: no raw-page line for a read that stopped (the page was not read again)" ||
    { echo "FAIL  read-crumbs --decode: stall"; fails=$((fails + 1)); }
# 4 + RESET: the GPMI facts.
printf 'Value of address 0x020D8028: 0x00800000\nValue of address 0x020D802C: 0x010c0004\nValue of address 0x020D8030: 0x00010203\nValue of address 0x020D8034: 0x05000000\nValue of address 0x020D8038: 0x30000001\nValue of address 0x020D803C: 0x00a9b6c1\n' > "$T/facts.txt"
expect "read-crumbs --gpmi-facts --decode: the ROM's GPMI set-up and the regs.rs lines" 0 "pub const ROM_GPMI_CTRL1: Option<u32> = Some(0x010c0004);" -- "$RC" --gpmi-facts --decode "$T/facts.txt"
expect "read-crumbs --gpmi-facts on a breadcrumb: refused" 1 "these are not the GPMI facts" -- "$RC" --gpmi-facts --decode "$T/crumbs-stall.txt"
printf 'Value of address 0x020D8028: 0x50310003\nValue of address 0x020D802C: 0x00000003\nValue of address 0x020D8030: 0x00000000\nValue of address 0x020D8034: 0x40000000\nValue of address 0x020D8038: 0x00000000\nValue of address 0x020D803C: 0x00c50078\n' > "$T/crumbs-usb.txt"
expect "read-crumbs --decode: step 3 (USB loading mode) from key 2" 0 "last step:  3, USB loading mode" -- "$RC" --decode "$T/crumbs-usb.txt"
printf 'Value of address 0x020D8028: 0x5031000a\nValue of address 0x020D802C: 0x00000001\nValue of address 0x020D8030: 0x00000056\n' > "$T/crumbs-dcd.txt"
expect "read-crumbs --decode: HP's firmware 1 refused (its DCD), secondary boot" 0 "HP's firmware 1 refused: DCD" -- "$RC" --decode "$T/crumbs-dcd.txt"
# install-design §9.8: --swap-check / --image, the 9 words at the marker swap's position read
# from the on-chip RAM after a failed NAND boot: a ROM that does not swap (bits 4..11 all set).
python3 -I - "$T/good-loader-images/loader.img" > "$T/crumbs-swap.txt" <<'EOF5'
import sys
img = open(sys.argv[1], 'rb').read()
print("Value of address 0x020D8028: 0x50310003\nValue of address 0x020D802C: 0x00013104\nValue of address 0x020D8030: 0x00000010")
for k in range(9):
    a = 0x7c8 + 2048 * k
    w = bytearray(img[a:a + 4]); w[0] |= 0xf0; w[1] |= 0x0f
    print("Value of address 0x%08X: 0x%08x" % (0x907000 + a, int.from_bytes(w, 'little')))
EOF5
expect "read-crumbs --image: a ROM that does not swap the marker byte back" 0 "the ROM does NOT swap the marker byte back" -- "$RC" --image "$T/good-loader-images/loader.img" --decode "$T/crumbs-swap.txt"
grep -q "^SDP: rdmem -addr 0x0090B7C8 -format 32$" <<<"$("$RC" --swap-check --dry-run)" &&
    echo "ok    read-crumbs --swap-check --dry-run: the 9 on-chip RAM reads, reads only" ||
    { echo "FAIL  read-crumbs --swap-check --dry-run"; fails=$((fails + 1)); }
printf 'Value of address 0x020D8028: 0x00000000\nValue of address 0x020D802C: 0x00000000\n' > "$T/crumbs-zero.txt"
expect "read-crumbs --decode: all zero (a power-on reset, H1)" 3 "power-on reset" -- "$RC" --decode "$T/crumbs-zero.txt"

# --loader-commit: only the known-good loaders (known-good-loaders.tsv).
expect "install --loader-commit: a commit not in known-good-loaders.tsv: refused" 1 "not in tools/g2/install/known-good-loaders.tsv" -- "$IS" --backup "$T/good" --loader-commit f9c9631 --kit "$T/nokit"
expect "install --loader-commit: --menu-on-reset with a pinned loader: refused" 1 "not for a pinned older loader" -- "$IS" --backup "$T/good" --loader-commit 278d97a --menu-on-reset srsr:1:1 --kit "$T/nokit"
if git -C "$ROOT" cat-file -e '278d97a^{commit}' 2>/dev/null; then
    # Phase 4a built from its own commit with its own tools; on this synthetic backup its images are
    # not the listed ones (they depend on the backup): the RAM-test rule then applies.
    out=$("$IS" --backup "$T/good" --loader-commit 278d97a --dry-run --kit "$T/nokit" 2>&1)
    grep -q "pinned loader: phase 4a (#85), commit 278d97a" <<<"$out" && grep -q "install.sh (without --dry-run) will refuse these images" <<<"$out" &&
        [ -f "$T/good-loader-images/loader.img" ] && [ ! -f "$T/good-loader-images/menu.img" ] &&
        echo "ok    install --loader-commit 278d97a: 4a built and its images made by its own tools (no menu image); not the listed bytes on another backup: the RAM-test rule" ||
        { echo "FAIL  --loader-commit 278d97a"; echo "$out" | tail -20; fails=$((fails + 1)); }
else
    echo "note  commit 278d97a not in this clone (shallow?): the pinned build was skipped"
fi

expect "install: no --backup: refused" 1 "--backup DIR is required" -- "$IS" --dry-run --kit "$KIT"
expect "install: no such backup: refused" 1 "no such backup folder" -- "$IS" --backup "$T/none" --dry-run --kit "$KIT"
mkdir -p "$T/notabackup"
expect "install: not a backup folder: refused" 1 "is not a backup folder" -- "$IS" --backup "$T/notabackup" --dry-run --kit "$KIT"
expect "uninstall: not a backup folder: refused" 1 "is not a backup folder" -- "$US" --backup "$T/notabackup" --dry-run --kit "$KIT"
expect "install: --hp-start other: refused" 1 "--hp-start loader or rom" -- "$IS" --backup "$T/good" --hp-start x --dry-run --kit "$KIT"
expect "install: --menu-on-reset with a bad rule: refused" 1 "REG:MASK:VALUE" -- "$IS" --backup "$T/good" --menu-on-reset pmic:1:1 --dry-run --kit "$KIT"
cp -r "$T/good" "$T/tampered"
python3 -I -c "import sys; f=open(sys.argv[1],'r+b'); f.seek(135168+7); b=f.read(1); f.seek(135168+7); f.write(bytes([b[0]^1]))" "$T/tampered/nand-raw.bin"
expect "install: a backup changed since it was taken: refused (SHA256SUMS)" 1 "does not match its SHA256SUMS" -- "$IS" --backup "$T/tampered" --dry-run --kit "$KIT"
expect "uninstall: a backup changed since it was taken: refused (SHA256SUMS)" 1 "does not match its SHA256SUMS" -- "$US" --backup "$T/tampered" --dry-run --kit "$KIT"
rm -rf "$T/tampered"
if [ -f "$RKIT/SHA256SUMS" ]; then
    expect "install: the restore kit: refused (not the install kit)" 1 "is not the NAND install kit" -- "$IS" --backup "$T/good" --dry-run --kit "$RKIT"
    expect "uninstall: the restore kit: refused (not the install kit)" 1 "is not the NAND install kit" -- "$US" --backup "$T/good" --dry-run --kit "$RKIT"
fi
if [ -f "$KIT/SHA256SUMS" ]; then
    expect "install: good kit and backup, --dry-run: plan, no USB" 0 "install --dry-run: stopping here" -- "$IS" --backup "$T/good" --dry-run --kit "$KIT"
    out=$("$IS" --backup "$T/good" --dry-run --kit "$KIT" 2>&1)
    grep -q "NAND read-only but blocks 0..3" <<<"$out" && grep -q "= tools/g2/layout's reading: yes" <<<"$out" &&
        echo "ok    the plan names the blocks 0..3 tree; the images pass their checks" || { echo "FAIL  plan text"; fails=$((fails + 1)); }
    out=$("$IS" --backup "$T/good" --dry-run --kit "$KIT" --menu-on-reset srsr:0x18:0x8 2>&1)
    grep -q "a plain RESET: the boot menu when (srsr & 0x18) == 0x8" <<<"$out" && grep -q "install --dry-run: stopping here" <<<"$out" &&
        echo "ok    --menu-on-reset srsr:0x18:0x8: the plan prints the rule" || { echo "FAIL  menu-on-reset plan"; fails=$((fails + 1)); }
    grep -q "a plain RESET: as On" <<<"$("$IS" --backup "$T/good" --dry-run --kit "$KIT" 2>&1)" &&
        echo "ok    without it: a plain RESET as On (the 4a behaviour)" || { echo "FAIL  plain RESET text"; fails=$((fails + 1)); }
    expect "uninstall: good kit and backup, --dry-run: no USB" 0 "uninstall --dry-run: stopping here" -- "$US" --backup "$T/good" --dry-run --kit "$KIT"
    rm -rf "$T/kit"; cp -r "$KIT" "$T/kit"
    sed -i 's/CONFIG_PR1SME_NAND_WINDOW_LAST=3/CONFIG_PR1SME_NAND_WINDOW_LAST=4/' "$T/kit/linux.config"
    (cd "$T/kit" && rm -f SHA256SUMS && sha256sum -- * > SHA256SUMS)
    expect "install: a kit whose window is blocks 0..4: refused" 1 "the kit failed its safety check" -- "$IS" --backup "$T/good" --dry-run --kit "$T/kit"
    expect "uninstall: a kit whose window is blocks 0..4: refused" 1 "the kit failed its safety check" -- "$US" --backup "$T/good" --dry-run --kit "$T/kit"
    rm -rf "$T/kit"
else
    echo "note  no install kit at $KIT: the kit cases were skipped (tools/image/build.sh g2-install)"
fi
# A QEMU test build of the loader is never made into install images.
FW=$ROOT/platform/g2-loader/firmware
FWT=${PRISME_FW_TARGET_DIR:-$FW/target}
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked --features qemu-test) || exit 1
cp "$FWT/armv7a-none-eabi/release/p1ld" "$T/test.elf"
expect "images: a QEMU test build of the loader: refused" 1 "QEMU TEST build" -- "$TOOL" images --backup "$T/good" --loader "$T/test.elf" --out "$T/img"
# Nor is the RAM-test build (feature ramtest): only its RAM test's image is made, never installed.
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked --features ramtest --bin p1ld) || exit 1
cp "$FWT/armv7a-none-eabi/release/p1ld" "$T/ramtest.elf"
expect "images: the RAM-test build as the loader: refused" 1 "RAM-TEST build" -- "$TOOL" images --backup "$T/good" --loader "$T/ramtest.elf" --out "$T/img"
expect "images: the RAM-test build as the loader, even for tests: refused" 1 "RAM-TEST build" -- "$TOOL" images --backup "$T/good" --loader "$T/ramtest.elf" --allow-test-loader --out "$T/img"
# RAM test 3's kind of record with this loader (install-design §9.7): a CPU exception, a data abort
# on a write to #96's APBH-DMA address; --elf names the function (the RAM-test build built above).
printf 'Value of address 0x020D8028: 0x50313003\nValue of address 0x020D802C: 0x00003001\nValue of address 0x020D8030: 0x080817e0\nValue of address 0x020D8034: 0x%08x\nValue of address 0x020D8038: 0x01800008\nValue of address 0x020D803C: 0x00000000\n' \
    "$(( $(llvm-nm "$T/ramtest.elf" 2>/dev/null | awk '/gpmi_start/ {print "0x" $1; exit}') + 0x10 + 8 ))" > "$T/crumbs-exc.txt"
expect "read-crumbs --decode: a CPU exception in the RAM-test build: data abort, where" 0 "fault address: 0x01800008 (NOTHING on the i.MX6ULL" -- "$RC" --decode "$T/crumbs-exc.txt"
if command -v llvm-nm >/dev/null; then
    "$RC" --elf "$T/ramtest.elf" --decode "$T/crumbs-exc.txt" | grep -q "= p1ld::hw::gpmi_start + 0x10" &&
        echo "ok    read-crumbs --elf: the faulting instruction named from the RAM-test ELF (p1ld::hw::gpmi_start + 0x10)" ||
        { echo "FAIL  read-crumbs --elf"; "$RC" --elf "$T/ramtest.elf" --decode "$T/crumbs-exc.txt"; fails=$((fails + 1)); }
fi
"$ROOT/tools/g2/install/build-loader.sh" --out "$T/good-p1ld.elf" > /dev/null || exit 1
expect "images: a production build given as the RAM-test build: refused" 1 "not the RAM-test build" -- "$TOOL" images --backup "$T/good" --loader "$T/good-p1ld.elf" --ramtest-loader "$T/good-p1ld.elf" --out "$T/img"
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked) || exit 1
[ "$fails" = 0 ] && echo "install-test: all passed" || { echo "install-test: $fails failed"; exit 1; }
