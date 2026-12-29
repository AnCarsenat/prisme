#!/usr/bin/env bash
# Phase 4a of writing Pr1sme to an HP Prime G2: UNINSTALL the NAND chain-loader: put blocks 0..3
# back from the owner's backup, byte for byte. The owner's undo. UNTESTED ON HARDWARE. A human runs
# this, after docs/GUIDE.md ("Phase 4a: installing the loader", "Uninstalling"). Never run by
# automation (AGENTS.md).
#
#   tools/g2/install/uninstall.sh --backup DIR [--kit DIR] [--allow-unknown] [--no-ramboot] [--dry-run]
#
# What it does, in order, stopping at the first problem:
#   1. checks the backup folder (its SHA256SUMS; blocks 0..3 vouched for by blocks.tsv);
#   2. checks the NAND install kit (tools/g2/check.sh) and RAM-boots it (ramboot.sh --no-console),
#      unless --no-ramboot (the install kit is still running, e.g. right after a failed install);
#   3. shows what blocks 0..3 hold now: each must be the backup's, an install of ours made from this
#      backup, or erased (an interrupted write), and at least one recognised (the backup is this
#      calculator's); anything else only with --allow-unknown;
#   4. asks you to type UNINSTALL LOADER;
#   5. the blocks that differ from the backup, in the order 3, 2, 1, 0, each erased, programmed raw
#      from the backup, read back and compared; then this computer reads blocks 0..3 again and
#      compares them with the backup itself. The summary, and a log next to the backup folder.
#
# Needs no loader build: only the backup. --dry-run stops after step 2's kit check (no USB).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-install/kit
BACKUP=
ALLOW=()
RAMBOOT=1
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --allow-unknown) ALLOW=(--allow-unknown); shift ;;
        --no-ramboot) RAMBOOT=0; shift ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,21p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "uninstall: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] || die "--backup DIR is required (see --help)"
[ -d "$BACKUP" ] || die "$BACKUP: no such backup folder"
BACKUP=$(cd "$BACKUP" && pwd)
NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$(dirname "$BACKUP")/$NAME-uninstall-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-uninstall-$STAMP-console.log

echo "== 1. the backup: $BACKUP"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup (SHA256SUMS, nand-raw.bin, blocks.tsv)"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS: use the other copy"
echo "  ok    every file matches SHA256SUMS"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-install) ||
    die "could not build prisme-g2-install"
TOOL=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install

CPID=
if [ "$RAMBOOT" = 1 ]; then
    echo "== 2. safety check of the NAND install kit, RAM boot"
    [ -f "$KIT/imx6ull-hp-prime-g2-install.dtb" ] ||
        die "$KIT is not the NAND install kit. Build it: tools/image/build.sh g2-install"
    "$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing. Nothing was sent."
    KIT=$(cd "$KIT" && pwd)
    if [ "$DRY" = 1 ]; then
        "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
        echo "uninstall --dry-run: stopping here; no USB device was touched."
        exit 0
    fi
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
        die "the RAM boot did not complete (nothing but RAM was loaded)."
    python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
    CPID=$!
    trap 'kill $CPID 2>/dev/null || true' EXIT
else
    echo "== 2. --no-ramboot: talking to the install kit that is running (its data port must be there)"
    [ "$DRY" = 0 ] || { echo "uninstall --dry-run: stopping here; no USB device was touched."; exit 0; }
fi

echo "== 3. blocks 0..3 on the calculator (nothing is written yet)"
"$TOOL" hello --backup "$BACKUP" --log "$LOG.hello" || die "not writing (above). Nothing was written. Send $LOG.hello."

echo
echo "== 4. confirm"
printf 'Type UNINSTALL LOADER to put blocks 0..3 back from the backup (anything else cancels): '
read -r answer
[ "$answer" = "UNINSTALL LOADER" ] || die "cancelled. Nothing was written."

echo "== 5. the uninstall"
set +e
"$TOOL" uninstall --backup "$BACKUP" --confirm "$answer" "${ALLOW[@]}" --log "$LOG"
rc=$?
set -e
if [ -n "$CPID" ]; then
    sleep 2
    kill "$CPID" 2>/dev/null || true
    wait "$CPID" 2>/dev/null || true
    trap - EXIT
fi
echo
echo "Log: $LOG"
[ -z "$CPID" ] || echo "Console: $CLOG"
if [ $rc = 0 ]; then
    cat <<EOF2

Uninstalled: blocks 0..3 hold exactly the backup's bytes again; the NAND is as it was backed up.
Remove the short (if any) and press RESET: HP OS starts exactly as before the install.

To install a loader now, WITHOUT the pads: the install kit is still running, so do not press RESET;
run install.sh with --no-ramboot, e.g. a loader known to start HP on this calculator:
  tools/g2/install/install.sh --backup $BACKUP --no-ramboot --loader-commit 278d97a
(phase 4a; or dc12b17, #90; tools/g2/install/known-good-loaders.tsv). Later, the USB loading mode
without pads: from Pr1sme, Settings > System > USB loading mode (or reboot -s), or 2 held at RESET
with a loader installed.
EOF2
else
    cat <<EOF2 >&2

The uninstall did NOT complete (the lines marked FAIL above). Run it again (with --no-ramboot while
the install kit is still running). If it keeps failing, keep the calculator as it is, keep the
backup safe, and send the log files.
EOF2
fi
exit $rc
