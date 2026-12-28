#!/usr/bin/env bash
# Read-only hardware facts for phase 4b (the boot menu), install-design.md §8.2 H1..H7. NOTHING IS
# WRITTEN: the RAM-boot kit is loaded into RAM (as for any RAM boot) and stopped at U-Boot's
# prompt, where only U-Boot's memory display commands (md.l / md.w) are sent (facts.py lists them):
# the reset status (SRC_SRSR), the boot-mode registers (SRC_GPR9/GPR10), the SNVS (HPSR, LPSR, the
# general-purpose registers), the watchdog's reset reason, the KPP, clock gates, and on-chip RAM
# areas (the ROM's, the loader's image and breadcrumb, U-Boot's). A human runs it; never automation.
#
#   tools/g2/facts/facts.sh --label NAME [--kit DIR] [--dry-run]
#
# NAME says how the calculator was started just before (it goes into the log name), one of:
#   on        from off with the On key (BOOT_MODE1 short held, or, once the loader is installed,
#             holding 2)
#   reset     with RESET (short held, or holding 2 once the loader is installed)
#   reset-1   RESET while holding 1 (and the short): is 1 still read as held? (H6)
#   reset-2   RESET while holding 2 (H6; with the loader installed: the USB mode itself)
#   reset-3   RESET while holding 3 (H6; with the 4b loader installed, 3 opens the boot menu: use the short)
#   watchdog  after `reboot -s` in Pr1sme (a watchdog reset into the USB loading mode)
#   after-hp  after HP OS ran for a while, then RESET + short (H7: which SNVS registers HP uses)
# The procedure (H1..H7) and what to send back: docs/GUIDE.md, "Phase 4b facts".
# The log: ~/.local/share/pr1sme/facts/<date>-<NAME>.log (U-Boot's output: register values, no
# HP bytes, no user data).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2/kit
LABEL=
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --label) LABEL=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo "facts: $*" >&2; exit 1; }
[ "$(id -u)" != 0 ] || die "do not run this as root"
case $LABEL in on|reset|reset-1|reset-2|reset-3|watchdog|after-hp) ;; *) die "--label on|reset|reset-1|reset-2|reset-3|watchdog|after-hp (see --help)" ;; esac
[ -f "$KIT/imx6ull-hp-prime-g2.dtb" ] || die "$KIT is not the RAM-boot kit (tools/image/build.sh g2): the facts use the kit without NAND access"
OUT=${PRISME_FACTS:-$HOME/.local/share/pr1sme/facts}
mkdir -p "$OUT"
LOG=$OUT/$(date +%Y%m%d-%H%M%S)-$LABEL.log
echo "== facts '$LABEL': the RAM-boot kit, stopped at U-Boot; only md.l / md.w are sent (reads)"
if [ "$DRY" = 1 ]; then
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "facts --dry-run: stopping here; no USB device was touched. The commands it would send:"
    python3 -I -c "import sys; sys.path.insert(0, sys.argv[1]); import facts; [print('  ' + c) for _, c in facts.COMMANDS]" "$HERE"
    exit 0
fi
"$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console || die "the RAM boot did not complete"
python3 -I "$HERE/facts.py" --log "$LOG"
echo "Log: $LOG (send it back with its label)"
