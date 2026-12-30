#!/usr/bin/env bash
# Pr1sme alone in the calculator's NAND (install-design §10.2): Pr1sme's image (U-Boot, Linux, the
# device tree, the root filesystem, a header with each part's SHA-256) written into blocks
# 77..4095, every other block there ERASED: HP OS's storage is GONE afterwards (your HP files,
# apps, settings). Blocks 0..76 (the loader, the DBBT, HP's two firmware images) are not touched.
# HP OS comes back with tools/g2/restore/restore-hp.sh --backup DIR (proven on your G2).
# UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md ("Pr1sme alone in the NAND").
# Never run by automation (AGENTS.md).
#
#   tools/g2/osinstall/install-pr1sme.sh --backup DIR --os-kit DIR [--kit DIR] [--dry-run]
#
# --backup: your backup (needed to bring HP OS back; also HP's FCB layout and the bad blocks).
# --os-kit: the G2 RAM-boot kit whose U-Boot, Linux, device tree and root filesystem go into the
#   NAND (tools/image/build.sh g2, from this branch: its U-Boot boots at once after the menu).
# --kit: the Pr1sme install kit that runs on the calculator (tools/image/build.sh g2-osinstall).
#
# What it does, in order, stopping at the first problem:
#   1. checks the backup (SHA256SUMS) and both kits (tools/g2/check.sh), builds the image and reads
#      it back with the boot menu's own code on this computer (every part, every SHA-256);
#   2. the RAM boot of the install kit (from the USB loading mode: 2 + RESET);
#   3. the calculator hashes every block of 77..4095; the plan is printed (write / erase / same /
#      bad per block, with both hashes, in the log next to the backup); nothing written yet;
#   4. you read the plan and type INSTALL PR1SME;
#   5. the blocks, ascending: each erased, checked erased, programmed raw, read back, its neighbours
#      hashed; the first failure stops (run again: only what still differs is written);
#   6. this computer hashes the region again and compares every block with its target.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
C=${PRISME_CACHE:-$HOME/.cache/prisme}/image
KIT=$C/out-g2-osinstall/kit
OSKIT=$C/out-g2/kit
BACKUP=
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --os-kit) OSKIT=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "install-pr1sme: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] && [ -d "$BACKUP" ] || die "--backup DIR (your backup folder) is required"
BACKUP=$(cd "$BACKUP" && pwd)

echo "== 1. the backup, the kits, the image"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS: use the other copy"
echo "  ok    the backup matches its SHA256SUMS (HP OS can come back: tools/g2/restore/restore-hp.sh)"
[ -f "$KIT/imx6ull-hp-prime-g2-osinstall.dtb" ] ||
    die "$KIT is not the Pr1sme install kit. Build it: tools/image/build.sh g2-osinstall"
[ -f "$OSKIT/imx6ull-hp-prime-g2.dtb" ] || die "$OSKIT is not the G2 RAM-boot kit. Build it: tools/image/build.sh g2"
"$ROOT/tools/g2/check.sh" "$KIT" > /dev/null || die "the install kit failed its safety check (tools/g2/check.sh $KIT)"
"$ROOT/tools/g2/check.sh" "$OSKIT" > /dev/null || die "the G2 kit failed its safety check (tools/g2/check.sh $OSKIT)"
echo "  ok    both kits pass tools/g2/check.sh"
KIT=$(cd "$KIT" && pwd)
OSKIT=$(cd "$OSKIT" && pwd)
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-osinstall --bin prisme-g2-osinstall) ||
    die "could not build prisme-g2-osinstall"
TOOL=$ROOT/target/release/prisme-g2-osinstall
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
"$TOOL" images --backup "$BACKUP" --kit "$OSKIT" --out "$T/img" || die "the image could not be built or read back (above). Nothing was sent."

NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$(dirname "$BACKUP")/$NAME-install-pr1sme-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-install-pr1sme-$STAMP-console.log
cat <<PLAN

== The plan
  The calculator boots the Pr1sme install kit from RAM. Its Linux can write blocks 77..4095 only
  (never 0..76: the loader, the DBBT, HP's firmware images), never a bad block.
    - the calculator hashes every block of 77..4095; the plan is printed, per block in the log;
    - you type INSTALL PR1SME: Pr1sme's image is written and EVERY OTHER BLOCK OF 77..4095 IS
      ERASED: HP OS's storage (your HP files) is gone; HP OS will not start until
      tools/g2/restore/restore-hp.sh --backup $BACKUP puts it back;
    - every block is read back on the calculator, then the whole region again here.
  BEFORE THIS, the loader must be this branch's, installed with --menu-on-reset srsr:0x80000000:0
  (docs/GUIDE.md): then every RESET and On opens the menu instead of starting HP's firmware,
  which must never run once its storage is gone (HP's storage layer would meet Pr1sme's blocks).
  Afterwards: RESET opens the menu with Pr1sme highlighted; Enter (or 2) starts it from the NAND;
  the menu's HP OS says to restore it from the computer. 2 + RESET stays the USB loading mode.
  Never hold 1 at RESET (the first stage would start HP's firmware).
  Logs: $LOG
PLAN
if [ "$DRY" = 1 ]; then
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "install-pr1sme --dry-run: stopping here; no USB device was touched."
    exit 0
fi

echo "== 2. RAM boot of the install kit (tools/g2/ramboot/ramboot.sh)"
"$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
    die "the RAM boot did not complete (nothing but RAM was loaded). Press RESET: the calculator starts as before."
python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
CPID=$!
trap 'kill $CPID 2>/dev/null || true; rm -rf "$T"' EXIT

echo "== 3. the plan (nothing is written yet)"
"$TOOL" install --backup "$BACKUP" --kit "$OSKIT" --log "$LOG.plan" ||
    die "not writing (above). Nothing was written. Send $LOG.plan and $CLOG."
echo "  (every block's action and hashes: $LOG.plan)"

echo
echo "== 4. confirm"
echo "  (the loader must be installed with --menu-on-reset srsr:0x80000000:0 first: see the plan above)"
printf 'Type INSTALL PR1SME to write Pr1sme and ERASE HP OS'"'"'s storage (anything else cancels): '
read -r answer
[ "$answer" = "INSTALL PR1SME" ] || die "cancelled. Nothing was written. Press RESET: the calculator starts as before."

echo "== 5. and 6. the writes, then the check"
set +e
"$TOOL" install --backup "$BACKUP" --kit "$OSKIT" --confirm "$answer" --log "$LOG" --wait 30
rc=$?
set -e
sleep 2
kill $CPID 2>/dev/null || true
wait $CPID 2>/dev/null || true
echo
echo "Logs: $LOG ($LOG.plan) and $CLOG"
if [ $rc = 0 ]; then
    echo
    echo "Pr1sme is in the NAND. Press RESET: the menu, Pr1sme highlighted; Enter (or 2) starts it from the"
    echo "NAND (3 + RESET also opens the menu). HP OS back: 2 + RESET, then tools/g2/restore/restore-hp.sh --backup $BACKUP."
else
    echo >&2
    echo "NOT complete (FAIL or REFUSED above). Blocks 0..76 were not touched: 2 + RESET gives the USB loading" >&2
    echo "mode; run this again (only what still differs is written), or restore-hp.sh to go back to HP OS." >&2
fi
exit $rc
