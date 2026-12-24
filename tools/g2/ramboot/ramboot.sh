#!/usr/bin/env bash
# The first test on an HP Prime G2: boot Pr1sme from the calculator's RAM over USB.
# UNTESTED ON HARDWARE. A human runs this, after following docs/GUIDE.md ("First test on a G2").
#
#   tools/g2/ramboot/ramboot.sh [--kit DIR] [--dry-run]
#
# What it does, in order, stopping at the first problem:
#   1. runs the kit's safety check (tools/g2/check.sh): refuses a kit that fails it;
#   2. builds NXP's uuu into ~/.cache/prisme/uuu if it is not there (build-uuu.sh);
#   3. prints exactly what will happen;
#   4. refuses unless exactly one USB device 15a2:0080 is present: an i.MX6ULL whose ROM is in
#      Serial Download mode (the calculator, opened, BOOT_MODE1 shorted while pressing RESET);
#   5. asks you to type RAM BOOT;
#   6. runs uuu on ramboot.uu: four files copied into RAM, then U-Boot started. Nothing else;
#   7. opens the calculator's USB console (console.py) and logs everything to a file.
#
# Nothing is written to the calculator's NAND, fuses or PMIC. Power-off or RESET (without the
# short) and it is a stock HP Prime again. --dry-run stops after step 3 and touches no USB.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2/kit
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --kit) KIT=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,19p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "ramboot: $*" >&2; echo "Nothing was sent to the calculator." >&2; exit 1; }

if [ "$(id -u)" = 0 ]; then
    die "do not run this as root. Give your user access to the calculator's ROM with a udev rule
instead (docs/GUIDE.md):
  SUBSYSTEM==\"usb\", ATTR{idVendor}==\"15a2\", ATTR{idProduct}==\"0080\", MODE=\"0660\", TAG+=\"uaccess\""
fi

# 1. The safety check.
echo "== 1. safety check of the kit"
"$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing."
KIT=$(cd "$KIT" && pwd)

# 2. uuu.
echo "== 2. uuu (NXP mfgtools, BSD-3-Clause)"
UUU=$("$HERE/build-uuu.sh")
echo "  $UUU: $("$UUU" -h 2>&1 | head -1)"

# 3. The plan.
size() { printf '%7d KiB' $(( $(stat -c %s "$KIT/$1") / 1024 )); }
cat <<EOF

== 3. What will happen
  The calculator's boot ROM (in Serial Download mode) receives, over USB, into RAM only:
    u-boot-dtb.imx           $(size u-boot-dtb.imx)  ROM runs its DRAM set-up (DCD), copies U-Boot to RAM
    zImage                   $(size zImage)  -> RAM 0x80800000   Linux
    imx6ull-hp-prime-g2.dtb  $(size imx6ull-hp-prime-g2.dtb)  -> RAM 0x83000000   device tree (NAND controller disabled)
    rootfs.cpio.uboot        $(size rootfs.cpio.uboot)  -> RAM 0x88000000   root filesystem (pr1sme, MicroPython, Giac)
  then starts U-Boot, which:
    - waits until this computer opens its USB console (step 7 does that);
    - prints the read-only diagnostics: hab_status, fuse shadow registers (read), boot mode,
      I2C probe, PMIC id and charger status (read), keypad registers (read);
    - after 5 s (press a key to stop at its prompt instead) boots Linux from RAM.
  Linux then gives a root shell on the same USB cable. The screen stays dark (no display driver
  yet: milestone 1). Nothing is written to the NAND, the fuses or the PMIC.
  To go back to HP OS: unplug, remove the short, press RESET (or power off).
  The console log is written to: $PWD/g2-ramboot-$(date +%Y%m%d)-*.log
EOF
[ "$DRY" = 1 ] && { echo; echo "--dry-run: stopping here; no USB device was touched."; exit 0; }

# 4. Exactly one i.MX6ULL in Serial Download mode.
echo
echo "== 4. looking for the calculator's ROM (USB 15a2:0080)"
found=()
for d in /sys/bus/usb/devices/*; do
    [ -f "$d/idVendor" ] || continue
    if [ "$(cat "$d/idVendor")" = 15a2 ] && [ "$(cat "$d/idProduct")" = 0080 ]; then
        found+=("$d")
    fi
done
[ ${#found[@]} -gt 0 ] || die "no USB device 15a2:0080. Is the calculator in Serial Download mode
(BOOT_MODE1 shorted while pressing RESET, docs/GUIDE.md), connected with a data cable?"
[ ${#found[@]} -eq 1 ] || die "${#found[@]} devices 15a2:0080 are connected: connect only the calculator."
dev=${found[0]}
node=$(printf '/dev/bus/usb/%03d/%03d' "$(cat "$dev/busnum")" "$(cat "$dev/devnum")")
echo "  found $(cat "$dev/product" 2>/dev/null || echo "i.MX6ULL") at $(basename "$dev") ($node)"
[ -r "$node" ] && [ -w "$node" ] || die "no permission on $node. Add the udev rule from docs/GUIDE.md, replug."

# 5. Typed confirmation.
echo
echo "== 5. confirm"
printf 'Type RAM BOOT to load Pr1sme into the calculator'"'"'s RAM (anything else cancels): '
read -r answer
[ "$answer" = "RAM BOOT" ] || die "cancelled."

# 6. uuu: RAM loads and the jump, nothing else (the script passed the check above).
LOG="$PWD/g2-ramboot-$(date +%Y%m%d-%H%M%S).log"
echo "== 6. uuu ramboot.uu"
{ echo "== ramboot $(date -u +%FT%TZ)"; cat "$KIT/KIT-INFO"; } >> "$LOG"
if ! (cd "$KIT" && "$UUU" ramboot.uu) 2>&1 | tee -a "$LOG"; then
    echo "ramboot: uuu failed (log: $LOG). Only RAM was loaded: unplug, remove the short and" >&2
    echo "press RESET: HP OS starts as before." >&2
    exit 1
fi

# 7. The console.
echo "== 7. USB console (Ctrl-] quits). Log: $LOG"
exec python3 -I "$HERE/console.py" --log "$LOG"
