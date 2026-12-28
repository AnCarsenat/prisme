#!/usr/bin/env bash
# Phase 3 of writing Pr1sme to an HP Prime G2: prove a restore, on block 3 alone (the fourth copy
# of the boot ROM's FCB, which the ROM reads only if copies 0, 1 and 2 all fail). THE FIRST NAND
# WRITE. UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md ("Phase 3: proving a restore
# (block 3 only)"). Never run by automation (AGENTS.md).
#
#   tools/g2/restore/restore.sh --backup DIR --block 3 [--kit DIR] [--dry-run]
#
# What it does, in order, stopping at the first problem:
#   1. refuses any block but 3; checks the backup folder (its SHA256SUMS, then block 3 against
#      blocks.tsv: both passes read it without error and agree, nand-raw.bin hashes to that);
#   2. checks the NAND restore kit (tools/g2/check.sh: the write window is block 3 alone in the
#      device tree, the kernel configuration and the kernel patch) and refuses any other kit;
#   3. runs the RAM boot (tools/g2/ramboot/ramboot.sh --no-console: exactly one 15a2:0080,
#      typed RAM BOOT, uuu; nothing but RAM is written) and logs the USB console;
#   4. asks the calculator what blocks 0..3 hold now: all four must equal the backup's, or it
#      stops (nothing written);
#   5. asks you to type WRITE BLOCK 3;
#   6. the restore: block 3 sent with its SHA-256, checked by the calculator, erased (verified
#      erased), its written pages programmed raw (the erased ones left erased), read back and
#      compared; blocks 0..2 hashed before and after;
#   7. on this computer, independently: blocks 0..3 read again and block 3 read back raw,
#      compared with the backup; the summary, and a log next to the backup folder.
#
# Block 3 already holds exactly the backup's bytes, so the visible effect is none: the
# calculator is exactly as before. --dry-run stops after step 2 and touches no USB device.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-restore/kit
BACKUP=
BLOCK=
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --block) BLOCK=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,27p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "restore: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] && [ -n "$BLOCK" ] || die "--backup DIR and --block 3 are required (see --help)"
[ "$BLOCK" = 3 ] || die "block $BLOCK refused: phase 3 restores block 3 only (the fourth FCB copy). Nothing was sent."
[ -d "$BACKUP" ] || die "$BACKUP: no such backup folder"
BACKUP=$(cd "$BACKUP" && pwd)

# 1. The backup.
echo "== 1. the backup: $BACKUP"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup (SHA256SUMS, nand-raw.bin, blocks.tsv)"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS: use the other copy"
echo "  ok    every file matches SHA256SUMS"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-restore --bin prisme-g2-restore) ||
    die "could not build prisme-g2-restore"
TOOL=$ROOT/target/release/prisme-g2-restore
"$TOOL" check-backup --backup "$BACKUP" --block 3 || die "block 3 of the backup is not usable (above). Nothing was sent."

# 2. The kit.
echo "== 2. safety check of the NAND restore kit"
[ -f "$KIT/imx6ull-hp-prime-g2-restore.dtb" ] ||
    die "$KIT is not the NAND restore kit (no imx6ull-hp-prime-g2-restore.dtb). Build it: tools/image/build.sh g2-restore"
"$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing. Nothing was sent to the calculator."
KIT=$(cd "$KIT" && pwd)

NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$(dirname "$BACKUP")/$NAME-restore-block3-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-restore-block3-$STAMP-console.log
cat <<EOF

== The plan
  The calculator boots the NAND restore kit from RAM (the same RAM boot as before). Its Linux reads
  the NAND and can write ONE block: block 3, the fourth copy of the boot ROM's FCB. The ROM reads
  that copy only if copies 0, 1 and 2 all fail, so HP OS boots from copy 0 whatever happens to it.
  The kernel refuses every other erase, write and bad-block mark (checked above).
  Then:
    - the calculator reports what blocks 0..3 hold now; they must equal the backup, or nothing is
      written;
    - you type WRITE BLOCK 3;
    - block 3 is sent from the backup, erased, programmed raw (data and spare exactly as backed
      up), read back and compared; blocks 0..2 are checked unchanged;
    - this computer reads blocks 0..3 again and compares them with the backup itself.
  Block 3 already holds exactly these bytes: if all goes well, the calculator is EXACTLY as before.
  Time: a minute for the RAM boot and Linux, a few seconds for the restore.
  The log goes next to the backup:
    $LOG
EOF
if [ "$DRY" = 1 ]; then
    echo
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "restore --dry-run: stopping here; no USB device was touched."
    exit 0
fi

# 3. The RAM boot, and the console log.
echo
echo "== 3. RAM boot (tools/g2/ramboot/ramboot.sh)"
"$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
    die "the RAM boot did not complete (nothing but RAM was loaded). Remove the short, press RESET: HP OS starts as before."
python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
CPID=$!
trap 'kill $CPID 2>/dev/null || true' EXIT

# 4. What the calculator holds now.
echo "== 4. blocks 0..3 on the calculator, against the backup (nothing is written yet)"
"$TOOL" hello --backup "$BACKUP" --block 3 --log "$LOG" ||
    die "not writing (above). Nothing was written to the calculator. Remove the short, press RESET: HP OS
starts as before. Send $LOG and $CLOG."

# 5. Typed confirmation.
echo
echo "== 5. confirm"
printf 'Type WRITE BLOCK 3 to erase block 3 and write it back from the backup (anything else cancels): '
read -r answer
[ "$answer" = "WRITE BLOCK 3" ] || die "cancelled. Nothing was written to the calculator. Press RESET (without the short): HP OS starts as before."

# 6. and 7. The restore and the checks.
echo "== 6. the restore"
set +e
"$TOOL" restore --backup "$BACKUP" --block 3 --confirm "$answer" --log "$LOG"
rc=$?
set -e
sleep 2
kill $CPID 2>/dev/null || true
wait $CPID 2>/dev/null || true
trap - EXIT
echo
echo "Log: $LOG"
echo "Console: $CLOG"
if [ $rc = 0 ]; then
    cat <<EOF

Phase 3 done: the restore is proven on block 3. Now remove the short (if any) and press RESET:
HP OS starts as before (nothing it reads has changed).

Send back (an issue on the Pr1sme repository): the two log files above. They hold block hashes
and the kernel's messages, none of HP's bytes or your data. NOT the backup itself.
EOF
else
    cat <<EOF >&2

The restore is NOT proven (the lines marked FAIL above). HP OS still boots from FCB copy 0, which
was not touched (checked above, if the check ran). Do not go on to phase 4. Press RESET without the
short: HP OS should start as before. Send back the two log files; keep the calculator as it is.
EOF
fi
exit $rc
