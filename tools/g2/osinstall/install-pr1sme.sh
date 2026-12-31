#!/usr/bin/env bash
# Pr1sme alone in the calculator's NAND (install-design §10.2): Pr1sme's image (U-Boot, Linux, the
# NAND boot's device tree, the root filesystem, a header with each part's SHA-256) written from
# block 77, every other block of 12..511 ERASED: HP's two firmware images (12..76) and HP OS's
# storage are GONE afterwards (your HP files, apps, settings), so that nothing can start HP while
# Pr1sme owns the chip. Blocks 0..11 (the loader, the DBBT) are not touched. Blocks 512..4095 are
# Pr1sme's storage (its files after a NAND boot, install-design §10.5): kept when they hold it,
# erased when they hold something else (HP OS's storage), see --storage.
# HP OS comes back with tools/g2/restore/restore-hp.sh --backup DIR (proven on your G2).
# UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md ("Pr1sme alone in the NAND").
# Never run by automation (AGENTS.md).
#
#   tools/g2/osinstall/install-pr1sme.sh --backup DIR --os-kit DIR [--kit DIR] [--default pr1sme|menu]
#                                        [--storage auto|keep|wipe] [--dry-run]
#
# --backup: your backup (needed to bring HP OS back; also HP's FCB layout and the bad blocks).
# --os-kit: the G2 RAM-boot kit whose U-Boot, Linux, device tree and root filesystem go into the
#   NAND (tools/image/build.sh g2, from this branch: its U-Boot boots at once after the menu).
# --kit: the Pr1sme install kit that runs on the calculator (tools/image/build.sh g2-osinstall).
# --default: what RESET (or On) with no key does: pr1sme (Pr1sme at once, the default) or menu.
#   Run again with the other value to change it (only the two header blocks are rewritten).
# --storage: Pr1sme's files (blocks 512..4095). auto (the default): kept if they are Pr1sme's
#   (UBI), erased if they are something else (HP OS's storage after restore-hp.sh), a mix refused;
#   keep: kept whatever they hold; wipe: erased (Pr1sme starts with no files).
#
# What it does, in order, stopping at the first problem:
#   1. checks the backup (SHA256SUMS) and both kits (tools/g2/check.sh), builds the image and reads
#      it back with the boot menu's own code on this computer (every part, every SHA-256);
#   2. the RAM boot of the install kit (from the USB loading mode: 2 + RESET);
#   3. the calculator hashes every block of 12..4095 (and, for --storage auto, reads up to 8 used
#      blocks of 512..4095); the plan is printed (write / erase / same / keep-storage / bad per
#      block, with both hashes, in the log next to the backup); nothing written yet;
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
DEFAULT=pr1sme
STORAGE=auto
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --os-kit) OSKIT=$2; shift 2 ;;
        --default) DEFAULT=$2; shift 2 ;;
        --storage) STORAGE=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,34p' "$0"; exit 0 ;;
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
[ -f "$OSKIT/imx6ull-hp-prime-g2-nand.dtb" ] ||
    die "$OSKIT has no NAND boot tree (imx6ull-hp-prime-g2-nand.dtb: Pr1sme's storage). Rebuild it from this branch: tools/image/build.sh g2"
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
case $DEFAULT in pr1sme|menu) ;; *) die "--default $DEFAULT: pr1sme or menu" ;; esac
case $STORAGE in auto|keep|wipe) ;; *) die "--storage $STORAGE: auto, keep or wipe" ;; esac
"$TOOL" images --backup "$BACKUP" --kit "$OSKIT" --default "$DEFAULT" --out "$T/img" || die "the image could not be built or read back (above). Nothing was sent."

NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
LOG=$(dirname "$BACKUP")/$NAME-install-pr1sme-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-install-pr1sme-$STAMP-console.log
cat <<PLAN

== The plan
  The calculator boots the Pr1sme install kit from RAM. Its Linux can write blocks 12..4095 only
  (never 0..11: the loader and the DBBT), never a bad block.
    - the calculator hashes every block of 12..4095; the plan is printed, per block in the log;
    - you type INSTALL PR1SME: Pr1sme's image is written from block 77 and EVERY OTHER BLOCK OF
      12..511 IS ERASED: HP's firmware images and HP OS's storage (your HP files) are gone; nothing
      can start HP until tools/g2/restore/restore-hp.sh --backup $BACKUP puts them back;
    - blocks 512..4095, Pr1sme's files after a NAND boot (--storage $STORAGE): $(case $STORAGE in
        keep) echo "kept" ;; wipe) echo "ERASED (no files afterwards)" ;;
        *) echo "kept if they are Pr1sme's, erased if not (the plan says which)" ;; esac);
    - every block is read back on the calculator, then everything again here.
  With no key at RESET (or On): $([ "$DEFAULT" = menu ] && echo "the boot menu" || echo "Pr1sme at once"), once the loader is this
  branch's, installed with --menu-on-reset srsr:0x80000000:0 (docs/GUIDE.md; without it a start
  with no key tries HP, finds no firmware and gives the USB loading mode). 3 + RESET: the menu.
  2 + RESET: the USB loading mode.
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
"$TOOL" install --backup "$BACKUP" --kit "$OSKIT" --default "$DEFAULT" --storage "$STORAGE" --log "$LOG.plan" ||
    die "not writing (above). Nothing was written. Send $LOG.plan and $CLOG."
echo "  (every block's action and hashes: $LOG.plan)"

echo
echo "== 4. confirm"
printf 'Type INSTALL PR1SME to write Pr1sme and ERASE HP'"'"'s firmware and storage (anything else cancels): '
read -r answer
[ "$answer" = "INSTALL PR1SME" ] || die "cancelled. Nothing was written. Press RESET: the calculator starts as before."

echo "== 5. and 6. the writes, then the check"
set +e
"$TOOL" install --backup "$BACKUP" --kit "$OSKIT" --default "$DEFAULT" --storage "$STORAGE" --confirm "$answer" --log "$LOG" --wait 30
rc=$?
set -e
sleep 2
kill $CPID 2>/dev/null || true
wait $CPID 2>/dev/null || true
echo
echo "Logs: $LOG ($LOG.plan) and $CLOG"
if [ $rc = 0 ]; then
    echo
    echo "Pr1sme is in the NAND. Press RESET: Pr1sme starts (with --default menu: the menu, Enter); 3 + RESET:"
    echo "the menu. HP OS back: 2 + RESET, then tools/g2/restore/restore-hp.sh --backup $BACKUP."
else
    echo >&2
    echo "NOT complete (FAIL or REFUSED above). Blocks 0..11 were not touched: 2 + RESET gives the USB loading" >&2
    echo "mode; run this again (only what still differs is written), or restore-hp.sh to go back to HP OS." >&2
fi
exit $rc
