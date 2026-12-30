#!/usr/bin/env bash
# Back to HP OS, fast: blocks 4..4095 of the calculator's NAND put back from the owner's backup
# (the DBBT, HP's firmware images and all of HP's storage), only the blocks that differ. Blocks 0..3
# are not touched: the loader stays (its menu's "HP OS", or RESET with no key, starts HP); for the
# stock calculator run tools/g2/install/uninstall.sh afterwards (it puts blocks 0..3 back).
# UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md ("Back to HP OS"). Never run by
# automation (AGENTS.md).
#
#   tools/g2/restore/restore-hp.sh --backup DIR --prove FIRST..LAST [--kit DIR] [--dry-run]
#   tools/g2/restore/restore-hp.sh --backup DIR [--kit DIR] [--allow-unknown] [--dry-run]
#
# --prove FIRST..LAST: THE PROOF, safe with HP OS in place: rewrites blocks FIRST..LAST, all of
#   which must ALREADY hold the backup's bytes (checked on the calculator first; refused otherwise),
#   so nothing visible changes; then everything is read again and compared. You type PROVE RESTORE.
# without --prove: THE RESTORE: every block of 4..4095 that differs from the backup is erased (the
#   backup's is erased) or written raw from the backup; the bad blocks are never written. You type
#   RESTORE HP OS.
#
# What it does, in order, stopping at the first problem:
#   1. checks the backup folder (SHA256SUMS, blocks.tsv, nand-raw.bin);
#   2. checks the HP restore kit (tools/g2/check.sh: the write window is blocks 4..4095 in the device
#      tree, the kernel configuration and the kernel patches) and refuses any other kit;
#   3. the RAM boot (tools/g2/ramboot/ramboot.sh --no-console, from the USB loading mode: 2 + RESET
#      with the loader installed, or the BOOT_MODE short) and the USB console's log;
#   4. the calculator hashes every block of 4..4095 (only hashes cross the cable); blocks 4..7 (the
#      DBBT) must be the backup's (this calculator's backup); the plan is printed (nothing written);
#   5. you type the confirmation;
#   6. the blocks, ascending: each erased, checked erased, programmed raw, read back and compared on
#      the calculator, its neighbours hashed before and after; the first failure stops;
#   7. this computer reads the hashes again and compares every good block with the backup.
# Logs next to the backup folder. --dry-run stops after step 2 and touches no USB device.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-hprestore/kit
BACKUP=
PROVE=
DRY=0
ALLOW=()
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --prove) PROVE=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --allow-unknown) ALLOW=(--allow-unknown); shift ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,33p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "restore-hp: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] || die "--backup DIR is required (see --help)"
[ -d "$BACKUP" ] || die "$BACKUP: no such backup folder"
BACKUP=$(cd "$BACKUP" && pwd)
if [ -n "$PROVE" ]; then
    [[ $PROVE =~ ^[0-9]+\.\.[0-9]+$ ]] || die "--prove FIRST..LAST (e.g. 1170..1190)"
    MODE=(prove --range "$PROVE")
    CONFIRM="PROVE RESTORE"
    WHAT="the proof on blocks $PROVE"
    TAG=prove-$PROVE
else
    MODE=(restore)
    CONFIRM="RESTORE HP OS"
    WHAT="the restore of HP OS (blocks 4..4095)"
    TAG=restore-hp
fi

echo "== 1. the backup: $BACKUP"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup (SHA256SUMS, nand-raw.bin, blocks.tsv)"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS: use the other copy"
echo "  ok    every file matches SHA256SUMS"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-hprestore --bin prisme-g2-hprestore) ||
    die "could not build prisme-g2-hprestore"
TOOL=$ROOT/target/release/prisme-g2-hprestore

echo "== 2. safety check of the HP restore kit"
[ -f "$KIT/imx6ull-hp-prime-g2-hprestore.dtb" ] ||
    die "$KIT is not the HP restore kit (no imx6ull-hp-prime-g2-hprestore.dtb). Build it: tools/image/build.sh g2-hprestore"
"$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing. Nothing was sent to the calculator."
KIT=$(cd "$KIT" && pwd)

NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$(dirname "$BACKUP")/$NAME-$TAG-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-$TAG-$STAMP-console.log
cat <<EOF

== The plan: $WHAT
  The calculator boots the HP restore kit from RAM. Its Linux reads the NAND and can write blocks
  4..4095 only: never blocks 0..3 (the loader stays), never a bad block, never a bad-block mark
  (the kernel refuses them; checked above).
  Then:
    - the calculator hashes every block of 4..4095; this computer compares them with the backup
      and prints what it would do (nothing is written yet);
    - you type $CONFIRM;
    - the blocks are written from the backup, each read back and compared on the calculator;
    - this computer reads all the hashes again and compares them with the backup itself.
  Time: a minute for the RAM boot, about two for the hashes, then about a second per block written.
  The log goes next to the backup:
    $LOG
EOF
if [ "$DRY" = 1 ]; then
    echo
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "restore-hp --dry-run: stopping here; no USB device was touched."
    exit 0
fi

echo
echo "== 3. RAM boot (tools/g2/ramboot/ramboot.sh)"
"$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
    die "the RAM boot did not complete (nothing but RAM was loaded). Press RESET: the calculator starts as before."
python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
CPID=$!
trap 'kill $CPID 2>/dev/null || true' EXIT

echo "== 4. the calculator's blocks 4..4095 against the backup (nothing is written yet)"
"$TOOL" "${MODE[@]}" --backup "$BACKUP" "${ALLOW[@]}" --log "$LOG.plan" ||
    die "not writing (above). Nothing was written. Send $LOG.plan and $CLOG."

echo
echo "== 5. confirm"
printf 'Type %s to write the blocks above from the backup (anything else cancels): ' "$CONFIRM"
read -r answer
[ "$answer" = "$CONFIRM" ] || die "cancelled. Nothing was written. Press RESET: the calculator starts as before."

echo "== 6. and 7. the writes, then the check"
set +e
"$TOOL" "${MODE[@]}" --backup "$BACKUP" "${ALLOW[@]}" --confirm "$answer" --log "$LOG" --wait 30
rc=$?
set -e
sleep 2
kill $CPID 2>/dev/null || true
wait $CPID 2>/dev/null || true
trap - EXIT
echo
echo "Logs: $LOG ($LOG.plan) and $CLOG"
if [ $rc = 0 ] && [ -n "$PROVE" ]; then
    echo
    echo "The proof passed: blocks $PROVE rewritten from the backup and read back identical; nothing visible"
    echo "changed. Press RESET (no key): HP OS starts as before. Send the log files (block hashes and the"
    echo "kernel's messages, none of HP's bytes or your data)."
elif [ $rc = 0 ]; then
    echo
    echo "HP OS is back as backed up (blocks 4..4095). Press RESET with no key: the loader starts HP OS (or"
    echo "3 + RESET, then 1 in the menu). For the stock calculator (no loader): tools/g2/install/uninstall.sh."
else
    echo >&2
    echo "NOT complete (the lines marked FAIL or REFUSED above). Blocks 0..3 were not touched: the loader" >&2
    echo "still starts, 2 + RESET gives the USB loading mode, and running this again continues where it" >&2
    echo "stopped (only the blocks that still differ are written). Send the log files." >&2
fi
exit $rc
