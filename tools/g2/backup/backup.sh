#!/usr/bin/env bash
# Phase 1 of writing Pr1sme to an HP Prime G2: a full, read-only copy of the calculator's NAND
# to this computer. UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md ("Backing up the
# calculator's storage"). Never run by automation (AGENTS.md).
#
#   tools/g2/backup/backup.sh [--kit DIR] [--serial ABCD] [--dest DIR] [--copy DIR]
#                             [--ecc-blocks N] [--dry-run]
#
# What it does, in order, stopping at the first problem:
#   1. checks the NAND backup kit (tools/g2/check.sh: every read-only layer) and refuses
#      anything else, the RAM-boot kit included;
#   2. builds the receiver (prisme-g2-backup) and the layout tool (prisme-g2-layout), and
#      prepares two folders: the backup, and a copy;
#   3. runs the RAM boot (tools/g2/ramboot/ramboot.sh --no-console: exactly one 15a2:0080,
#      typed RAM BOOT, uuu; nothing but RAM is written);
#   4. logs the USB console (console.py) while the receiver reads the NAND through the second
#      USB serial port: every block raw (data and spare areas, as stored), the boot area
#      through ECC, then every block again, compared;
#   5. writes the backup folder (image, per-block SHA-256, manifest, summary), copies it to the
#      second place and checks the copy;
#   6. writes layout.txt next to it (tools/g2/layout, on this computer: the boot ROM's FCB,
#      DBBT, boot image headers, bad blocks, used/erased map; read-only, not fatal).
#
# Nothing is written to the calculator. Afterwards, remove the short and press RESET: HP OS
# starts as before. --dry-run stops after the plan and touches no USB device.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-backup/kit
SERIAL=
DEST=${XDG_DATA_HOME:-$HOME/.local/share}/pr1sme/backups
COPY=$HOME/Pr1sme-backups
ECC_BLOCKS=32
DRY=0
while [ $# -gt 0 ]; do
    case $1 in
        --kit) KIT=$2; shift 2 ;;
        --serial) SERIAL=$2; shift 2 ;;
        --dest) DEST=$2; shift 2 ;;
        --copy) COPY=$2; shift 2 ;;
        --ecc-blocks) ECC_BLOCKS=$2; shift 2 ;;
        --dry-run) DRY=1; shift ;;
        -h|--help) sed -n '2,24p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "backup: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[[ $ECC_BLOCKS =~ ^[0-9]{1,4}$ ]] || die "--ecc-blocks: a number of blocks"

# 1. The kit: the NAND backup kit, and it passes its check.
echo "== 1. safety check of the NAND backup kit"
[ -f "$KIT/imx6ull-hp-prime-g2-backup.dtb" ] ||
    die "$KIT is not the NAND backup kit (no imx6ull-hp-prime-g2-backup.dtb). Build it: tools/image/build.sh g2-backup"
"$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing. Nothing was sent to the calculator."
KIT=$(cd "$KIT" && pwd)

# 2. The receiver and the two folders.
echo "== 2. the receiver (prisme-g2-backup) and the folders"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-backup --bin prisme-g2-backup -p prisme-g2-layout --bin prisme-g2-layout) ||
    die "could not build prisme-g2-backup and prisme-g2-layout"
RECV=$ROOT/target/release/prisme-g2-backup
LAYOUT=$ROOT/target/release/prisme-g2-layout
if [ -z "$SERIAL" ] && [ "$DRY" = 0 ] && [ -t 0 ]; then
    printf 'A short name for this calculator, e.g. the last 4 characters of the serial number on its\nback label (letters and digits; Enter for "G2"): '
    read -r SERIAL
fi
SERIAL=${SERIAL:-G2}
[[ $SERIAL =~ ^[A-Za-z0-9]{1,12}$ ]] || die "--serial: 1 to 12 letters or digits"
NAME=$SERIAL-$(date +%Y%m%d-%H%M)
mkdir -p "$DEST" "$COPY"
DEST=$(cd "$DEST" && pwd)
COPY=$(cd "$COPY" && pwd)
[ "$DEST" != "$COPY" ] || die "--dest and --copy are the same folder: the copy must be somewhere else"
for d in "$DEST" "$COPY"; do
    [ ! -e "$d/$NAME" ] || die "$d/$NAME already exists"
    free=$(df -Pk "$d" | awk 'NR==2 {print $4}')
    [ "$free" -gt $((1200 * 1024)) ] || die "$d: less than 1.2 GB free (the backup is about 0.6 GB)"
done
same_disk=no
[ "$(df -P "$DEST" | awk 'NR==2 {print $1}')" != "$(df -P "$COPY" | awk 'NR==2 {print $1}')" ] || same_disk=yes

cat <<EOF

== The plan
  The calculator boots the NAND backup kit from RAM (the same RAM boot as the first test). Its
  Linux READS the NAND, which holds HP's bootloader, HP OS and your data, and writes nothing to it:
  the whole chip is a read-only partition, and the kernel refuses every write, erase and
  bad-block mark (CONFIG_PR1SME_NAND_READONLY; checked above). This computer receives, over the
  same USB cable (a second serial port):
    - every block raw, as stored (data and spare areas): 4096 blocks, about 554 MB;
    - the boot area ($ECC_BLOCKS blocks) through Linux's ECC, for the analysis (phase 2);
    - every block read a second time, compared with the first; blocks that differ are read twice
      more and reported.
  Expected time: 5 to 15 minutes for the first read (the USB serial port's speed, about 1 to 3
  MB/s), 2 to 4 for the second. Keep the cable still and the calculator on its charge (> 50 %).
  The backup goes to TWO places (it is what makes every later phase reversible):
    1. $DEST/$NAME
    2. $COPY/$NAME   (a checked copy)
EOF
[ "$same_disk" = no ] || echo "  Both are on the same disk: copy the folder to a USB stick or another computer too."
if [ "$DRY" = 1 ]; then
    echo
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "backup --dry-run: stopping here; no USB device was touched."
    exit 0
fi

# 3. The RAM boot (ramboot.sh checks the kit again, finds the ROM, asks for RAM BOOT).
WORK=$DEST/.$NAME.partial
mkdir -p "$WORK"
echo
echo "== 3. RAM boot (tools/g2/ramboot/ramboot.sh)"
"$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
    die "the RAM boot did not complete (nothing but RAM was loaded). $WORK can be deleted."

# 4. The console (logged, in the background) and the receiver.
CLOG=$WORK/console.log
python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
CPID=$!
trap 'kill $CPID 2>/dev/null || true' EXIT
echo "== 4. receiving the NAND (the console is logged to $CLOG)"
set +e
"$RECV" receive --out "$WORK/backup" --label "$NAME" --kit-info "$KIT/KIT-INFO" --ecc-blocks "$ECC_BLOCKS"
rc=$?
set -e
sleep 2
kill $CPID 2>/dev/null || true
wait $CPID 2>/dev/null || true
trap - EXIT
if [ $rc != 0 ] && [ $rc != 3 ]; then
    echo
    echo "backup: the backup FAILED (above). Nothing was written to the calculator. What was received" >&2
    echo "and the console log are in $WORK (not a backup: incomplete). Remove the short, press RESET:" >&2
    echo "HP OS starts as before. Report the messages above and $CLOG." >&2
    exit 1
fi

# 5. Seal, move into place, copy, check the copy.
mv "$CLOG" "$WORK/backup/console.log"
"$RECV" seal "$WORK/backup"
mv "$WORK/backup" "$DEST/$NAME"
rmdir "$WORK"
echo "== 5. the copy"
cp -a "$DEST/$NAME" "$COPY/$NAME"
(cd "$COPY/$NAME" && sha256sum --quiet --strict -c SHA256SUMS) || die "the copy in $COPY/$NAME does not match: copy again"
(cd "$DEST/$NAME" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup in $DEST/$NAME does not match its SHA256SUMS"
echo "  ok    both copies match their SHA256SUMS"
# 6. The layout report (phase 2, read on this computer only; not part of SHA256SUMS). A failure
#    here leaves the backup as it is.
echo "== 6. the layout (tools/g2/layout: the boot ROM's structures, bad blocks, used/erased map)"
if "$LAYOUT" "$DEST/$NAME/nand-raw.bin" --manifest "$DEST/$NAME/manifest.txt" > "$DEST/$NAME/layout.txt"; then
    cp "$DEST/$NAME/layout.txt" "$COPY/$NAME/layout.txt"
    grep -E '^  (copy at page|firmware [12]:|true bad blocks:|DBBT lists:)' "$DEST/$NAME/layout.txt" | sed 's/^/  /'
else
    echo "  the layout report failed (the backup itself is fine): run $LAYOUT on nand-raw.bin later"
fi
cat <<EOF

The backup is done: $DEST/$NAME
               and: $COPY/$NAME
Keep both; copy one to a USB stick or another computer as well. Nothing was written to the
calculator. Now remove the short and press RESET: HP OS starts as before.

Send back (an issue on the Pr1sme repository): summary.txt, manifest.txt and layout.txt from the
folder, and console.log. NOT the image (nand-raw.bin): it holds HP's firmware and your own data.
EOF
[ $rc = 0 ] || echo "WARNING: the backup is complete but some blocks read differently or with errors (summary.txt)."
exit $rc
