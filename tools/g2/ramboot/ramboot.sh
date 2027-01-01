#!/usr/bin/env bash
# The first test on an HP Prime G2: boot Pr1sme from the calculator's RAM over USB.
# UNTESTED ON HARDWARE. A human runs this, after following docs/GUIDE.md ("First test on a G2").
#
#   tools/g2/ramboot/ramboot.sh [--kit DIR] [--dry-run] [--no-console]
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
# --no-console stops after step 6, U-Boot up (tools/g2/backup/backup.sh opens the console and
# the data port itself). The kit may be the read-only NAND backup kit (tools/g2/backup): the
# same RAM boot, its Linux reads the NAND (and writes nothing); or the NAND restore kit (phase 3,
# tools/g2/restore): its Linux can write block 3 alone, when restore.sh asks; or the NAND install
# kit (phase 4a, tools/g2/install): blocks 0..3, when install.sh or uninstall.sh asks; or the HP
# restore kit (tools/g2/restore/restore-hp.sh): blocks 4..4095, when restore-hp.sh asks; the plan
# says so.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2/kit
DRY=0
CONSOLE=1
while [ $# -gt 0 ]; do
    case $1 in
        --kit) KIT=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        --no-console) CONSOLE=0; shift ;;
        -h|--help) sed -n '2,24p' "$0"; exit 0 ;;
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
DTB=imx6ull-hp-prime-g2.dtb
DTB_WHAT="device tree (NAND controller disabled)"
LINUX_WHAT="Linux then gives a root shell on the same USB cable, and the Pr1sme launcher appears on the
  screen. Nothing is written to the NAND, the fuses or the PMIC."
if [ -f "$KIT/imx6ull-hp-prime-g2-osinstall.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-osinstall.dtb
    DTB_WHAT="device tree (NAND read-only but blocks 12..4095)"
    LINUX_WHAT="THE PR1SME INSTALL KIT: Linux reads the calculator's NAND and can write blocks 12..4095 (HP's firmware
  images, which the install erases, and Pr1sme's region), and only when tools/g2/osinstall/install-pr1sme.sh sends
  Pr1sme's image after you type INSTALL PR1SME. The kernel refuses every write and erase of blocks
  0..11, every bad-block mark and the erase of a bad block (tools/g2/check). Nothing is written to
  the fuses or the PMIC."
elif [ -f "$KIT/imx6ull-hp-prime-g2-hprestore.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-hprestore.dtb
    DTB_WHAT="device tree (NAND read-only but blocks 4..4095)"
    LINUX_WHAT="THE HP RESTORE KIT: Linux reads the calculator's NAND and can write blocks 4..4095 (all but
  the boot ROM's four FCB blocks), and only when tools/g2/restore/restore-hp.sh sends your backup's
  blocks after you type RESTORE HP OS or PROVE RESTORE. The kernel refuses every write and erase of
  blocks 0..3, every bad-block mark and the erase of a bad block (tools/g2/check). Nothing is
  written to the fuses or the PMIC."
elif [ -f "$KIT/imx6ull-hp-prime-g2-install.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-install.dtb
    DTB_WHAT="device tree (NAND read-only but blocks 0..3)"
    LINUX_WHAT="THE NAND INSTALL KIT (phase 4a): Linux reads the calculator's NAND and can write FOUR blocks,
  0..3 (the boot ROM's four FCB copies), and only when tools/g2/install/install.sh or uninstall.sh
  sends them after you type INSTALL LOADER or UNINSTALL LOADER. The kernel refuses every other
  write, erase and bad-block mark (tools/g2/check). Nothing is written to the fuses or the PMIC."
elif [ -f "$KIT/imx6ull-hp-prime-g2-restore.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-restore.dtb
    DTB_WHAT="device tree (NAND read-only but block 3)"
    LINUX_WHAT="THE NAND RESTORE KIT (phase 3): Linux reads the calculator's NAND and can write ONE block,
  block 3 (the fourth copy of the boot ROM's FCB), and only when tools/g2/restore/restore.sh sends
  it from your backup after you type WRITE BLOCK 3. The kernel refuses every other write, erase
  and bad-block mark (tools/g2/check). Nothing is written to the fuses or the PMIC."
elif [ -f "$KIT/imx6ull-hp-prime-g2-backup.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-backup.dtb
    DTB_WHAT="device tree (NAND READ-ONLY)"
    LINUX_WHAT="THE NAND BACKUP KIT: Linux READS the calculator's NAND (a read-only partition; the kernel
  refuses every write, erase and bad-block mark: tools/g2/check) and sends it to this computer on
  a second USB serial port (tools/g2/backup/backup.sh receives it). Nothing is written to the
  NAND, the fuses or the PMIC."
fi
cat <<EOF

== 3. What will happen
  The calculator's boot ROM (in Serial Download mode) receives, over USB, into RAM only:
    u-boot-dtb.imx           $(size u-boot-dtb.imx)  ROM runs its DRAM set-up (DCD), copies U-Boot to RAM
    zImage                   $(size zImage)  -> RAM 0x80800000   Linux
    $(printf '%-24s' $DTB) $(size $DTB)  -> RAM 0x83000000   $DTB_WHAT
    rootfs.cpio.uboot        $(size rootfs.cpio.uboot)  -> RAM 0x88000000   root filesystem (pr1sme, MicroPython, Giac)
  then starts U-Boot, which:
    - waits until this computer opens its USB console (step 7 does that);
    - prints the read-only diagnostics: hab_status, fuse shadow registers (read), boot mode,
      I2C probe, PMIC id and charger status (read), keypad registers (read);
    - after 5 s (press a key to stop at its prompt instead) boots Linux from RAM.
  $LINUX_WHAT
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
# uuu does not always return after the final jump (it keeps waiting for the ROM device that
# just left). U-Boot showing its console (0525:a4a7) is the proof the jump worked: then stop
# uuu and open the console at once, before U-Boot's countdown ends.
console_up() {
    local d
    for d in /sys/bus/usb/devices/*; do
        [ "$(cat "$d/idVendor" 2>/dev/null)" = 0525 ] && [ "$(cat "$d/idProduct" 2>/dev/null)" = a4a7 ] && return 0
    done
    return 1
}
(cd "$KIT" && exec "$UUU" ramboot.uu) > >(tee -a "$LOG") 2>&1 &
UUU_PID=$!
up=no
for _ in $(seq 1 240); do                     # up to 120 s
    if console_up; then up=yes; break; fi
    kill -0 "$UUU_PID" 2>/dev/null || break   # uuu ended on its own
    sleep 0.5
done
if [ $up = no ] && ! kill -0 "$UUU_PID" 2>/dev/null; then
    # uuu ended: success if the console comes up within a few seconds.
    for _ in $(seq 1 20); do console_up && { up=yes; break; }; sleep 0.5; done
fi
# uuu is stopped on purpose here: its exit status (143, terminated) is not an error, and with
# `set -e` an unguarded `wait` would end this script before the console opens.
kill "$UUU_PID" 2>/dev/null || true
wait "$UUU_PID" 2>/dev/null || true
if [ $up = no ]; then
    echo "ramboot: U-Boot's USB console did not appear (log: $LOG). Only RAM was loaded: unplug," >&2
    echo "remove the short and press RESET: HP OS starts as before." >&2
    exit 1
fi
echo "ramboot: U-Boot is up (USB console 0525:a4a7)." | tee -a "$LOG"
if [ "$CONSOLE" = 0 ]; then
    echo "ramboot: --no-console: stopping here (log: $LOG)."
    exit 0
fi

# 7. The console.
echo "== 7. USB console (Ctrl-] quits). Log: $LOG"
exec python3 -I "$HERE/console.py" --log "$LOG"
