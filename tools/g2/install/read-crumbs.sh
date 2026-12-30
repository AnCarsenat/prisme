#!/usr/bin/env bash
# Read the NAND chain-loader's breadcrumb over USB, after a hang or a failed start: the six words
# it keeps in SRC_GPR3..GPR8 (platform/g2-loader/firmware/src/hw.rs), plus SRC_GPR9/GPR10, SRC_SRSR
# and SRC_SBMR2, read by the i.MX ROM's serial downloader (uuu `SDP: rdmem`, the protocol's
# READ_REGISTER command). ONLY READS: nothing is written to the calculator's memory, NAND, fuses or
# PMIC, nothing is started. A human runs this (docs/GUIDE.md, "After a hang: the breadcrumb").
#
#   tools/g2/install/read-crumbs.sh [--trail] [--gpmi-facts] [--swap-check [--image LOADER_IMG]] [--elf ELF] [--dry-run] [--decode FILE]
#
# Before: the calculator in Serial Download mode (USB 15a2:0080) BY THE LOADER ITSELF: every failure
# of its HP start ends there now, as do 2 held, 4 held (the GPMI facts) and 5 held (the dry run),
# and try-loader.sh. These are warm resets, which keep SRC_GPR3..8. RESET on the owner's G2 is a
# power-on reset (H1, install-design §9.6): it clears them, so read before pressing it.
# --gpmi-facts: decode the six words as the ROM's GPMI set-up that 4 + RESET records (with the
# lines to paste into platform/g2-loader/src/regs.rs for the RAM-test build).
# --dry-run prints the uuu script and stops (no USB). --decode FILE decodes uuu output saved
# earlier (no USB). --swap-check also reads the first stage's 9 words at the marker swap's position
# (0x009077C8 + 2048·k, on-chip RAM, as the ROM's NAND boot left them: the loader never writes
# there) and says whether the ROM swapped the marker byte back (install-design §9.8); with --image
# (the loader.img that is installed) it compares them with the image.
# --elf ELF: the RAM-test ELF sent, to name the function of a CPU exception.
# --trail: also reads the trail (install-design §9.9, platform/g2-loader/src/trail.rs): 2 x 36 words of
# on-chip RAM at 0x0090F800 (the start that put the calculator in this USB mode) and 0x0090F900 (the
# start before it: after a stall, a black screen, and 2 + RESET, the stalled start's), and decodes
# where each start was, last event first named. Reads only.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
DRY=0
DECODE=
FACTS=()
SWAP=()
ELF=()
TRAIL=0
while [ $# -gt 0 ]; do
    case $1 in
        --trail) TRAIL=1; shift ;;
        --gpmi-facts) FACTS=(--gpmi-facts); shift ;;
        --dry-run) DRY=1; shift ;;
        --decode) DECODE=$2; shift 2 ;;
        --swap-check) [ ${#SWAP[@]} -gt 0 ] || SWAP=(--swap-check -); shift ;;
        --image) SWAP=(--swap-check "$2"); shift 2 ;;
        --elf) ELF=(--elf "$2"); shift 2 ;;
        -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo "read-crumbs: $*" >&2; exit 1; }
[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
if [ -n "$DECODE" ]; then
    exec python3 -I "$HERE/crumbs.py" "${ELF[@]}" "${SWAP[@]}" "${FACTS[@]}" "$DECODE"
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
    if [ ${#SWAP[@]} -gt 0 ]; then
        echo "# The first stage's words at the marker swap's position (on-chip RAM; install-design 9.8)."
        for k in 0 1 2 3 4 5 6 7 8; do
            printf 'SDP: rdmem -addr 0x%08X -format 32\n' $((0x009077C8 + 2048 * k))
        done
    fi
    if [ "$TRAIL" = 1 ]; then
        echo "# The trail: this start's (0x0090F800) and the previous start's (0x0090F900), 36 words each."
        for base in 0x0090F800 0x0090F900; do
            for k in $(seq 0 35); do
                printf 'SDP: rdmem -addr 0x%08X -format 32\n' $((base + 4 * k))
            done
        done
    fi
    # Ends the script: without it uuu waits for more devices after the reads (until `timeout`).
    echo "SDP: done"
} > "$T/crumbs.uu"
if grep -v '^#\|^uuu_version\|^SDP: done$\|^SDP: rdmem -addr \(0x020D80[0-4][0-9A-F]\|0x020C40[67]8\|0x020C402C\|0x020C8030\|0x020C8100\|0x0090[7-9AB][7F]C8\|0x0090F[89][0-9A-F][048C]\) -format 32$' \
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
python3 -I "$HERE/crumbs.py" "${ELF[@]}" "${SWAP[@]}" "${FACTS[@]}" "$T/out.txt" || {
    st=$?
    [ $st = 3 ] && exit 0
    cat "$T/out.txt" >&2
    exit $st
}
