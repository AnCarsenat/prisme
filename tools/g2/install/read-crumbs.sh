#!/usr/bin/env bash
# Read the NAND chain-loader's breadcrumb over USB, after a hang or a failed start: the six words
# it keeps in SRC_GPR3..GPR8 (platform/g2-loader/firmware/src/hw.rs), plus SRC_GPR9/GPR10, SRC_SRSR
# and SRC_SBMR2, read by the i.MX ROM's serial downloader (uuu `SDP: rdmem`, the protocol's
# READ_REGISTER command). ONLY READS: nothing is written to the calculator's memory, NAND, fuses or
# PMIC, nothing is started. A human runs this (docs/GUIDE.md, "After a hang: the breadcrumb").
#
#   tools/g2/install/read-crumbs.sh [--dry-run] [--decode FILE]
#
# Before: the calculator in Serial Download mode (USB 15a2:0080): after a hang, the BOOT_MODE1 pad
# short while pressing RESET; or after the loader's own USB loading mode (2 held, or try-loader.sh).
# Whether RESET keeps the SRC's registers is hardware fact H1 (install-design §8.2): if it is a
# power-on reset, they read zero and the breadcrumb is lost (the script says so).
# --dry-run prints the uuu script and stops (no USB). --decode FILE decodes uuu output saved
# earlier (no USB).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
DRY=0
DECODE=
while [ $# -gt 0 ]; do
    case $1 in
        --dry-run) DRY=1; shift ;;
        --decode) DECODE=$2; shift 2 ;;
        -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo "read-crumbs: $*" >&2; exit 1; }
[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
if [ -n "$DECODE" ]; then
    exec python3 -I "$HERE/crumbs.py" "$DECODE"
fi

T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
{
    echo "uuu_version 1.5.0"
    echo "# Reads only (READ_REGISTER): SRC_GPR3..GPR10, SRC_SRSR, SRC_SBMR2; and the clocks the GPMI"
    echo "# needs as the ROM's serial downloader leaves them (CCM_CCGR0, CCGR4, CS2CDR, PLL2, its PFDs:"
    echo "# always clocked; the GPMI itself is never read from here, it may be clock-gated)."
    for a in 0x020D8028 0x020D802C 0x020D8030 0x020D8034 0x020D8038 0x020D803C 0x020D8040 0x020D8044 \
        0x020D8008 0x020D801C 0x020C4068 0x020C4078 0x020C402C 0x020C8030 0x020C8100; do
        echo "SDP: rdmem -addr $a -format 32"
    done
} > "$T/crumbs.uu"
if grep -v '^#\|^uuu_version\|^SDP: rdmem -addr \(0x020D80[0-4][0-9A-F]\|0x020C40[67]8\|0x020C402C\|0x020C8030\|0x020C8100\) -format 32$' \
    "$T/crumbs.uu" | grep -q .; then
    die "internal: the uuu script holds a line that is not a read"
fi
if [ "$DRY" = 1 ]; then
    cat "$T/crumbs.uu"
    echo "read-crumbs --dry-run: stopping here; no USB device was touched."
    exit 0
fi

found=()
for d in /sys/bus/usb/devices/*; do
    [ -f "$d/idVendor" ] || continue
    if [ "$(cat "$d/idVendor")" = 15a2 ] && [ "$(cat "$d/idProduct")" = 0080 ]; then
        found+=("$d")
    fi
done
[ ${#found[@]} -gt 0 ] || die "no USB device 15a2:0080: the calculator is not in Serial Download mode (BOOT_MODE1
shorted while pressing RESET, docs/GUIDE.md), or not connected with a data cable."
[ ${#found[@]} -eq 1 ] || die "${#found[@]} devices 15a2:0080 are connected: connect only the calculator."
node=$(printf '/dev/bus/usb/%03d/%03d' "$(cat "${found[0]}/busnum")" "$(cat "${found[0]}/devnum")")
[ -r "$node" ] && [ -w "$node" ] || die "no permission on $node. Add the udev rule from docs/GUIDE.md, replug."

UUU=$("$ROOT/tools/g2/ramboot/build-uuu.sh")
echo "== reading SRC_GPR3..GPR10, SRC_SRSR, SRC_SBMR2 and the GPMI's clocks (uuu SDP: rdmem; nothing is written)"
(cd "$T" && timeout 60 "$UUU" crumbs.uu) > "$T/out.txt" 2>&1 || true
python3 -I "$HERE/crumbs.py" "$T/out.txt" || {
    st=$?
    [ $st = 3 ] && exit 0
    cat "$T/out.txt" >&2
    exit $st
}
