#!/usr/bin/env bash
# install.sh and uninstall.sh refuse, before touching any USB device: a missing or wrong backup
# folder, a backup that no longer matches its SHA256SUMS, a kit that is not the NAND install kit
# (or that fails its check); install.sh refuses a QEMU test build of the loader. With the built
# install kit, their --dry-run prints the plan and stops. Never uses a real backup: the backup here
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
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked) || exit 1
[ "$fails" = 0 ] && echo "install-test: all passed" || { echo "install-test: $fails failed"; exit 1; }
