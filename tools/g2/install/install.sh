#!/usr/bin/env bash
# Phase 4a of writing Pr1sme to an HP Prime G2: INSTALL the NAND chain-loader in blocks 0..3 (the
# four FCB blocks of the boot area). UNTESTED ON HARDWARE. A human runs this, after docs/GUIDE.md
# ("Phase 4a: installing the loader"). Never run by automation (AGENTS.md).
#
#   tools/g2/install/install.sh --backup DIR [--kit DIR] [--hp-start loader|rom] [--menu-on-reset RULE] [--no-ramboot] [--dry-run]
#                               [--untested-loader] [--loader-commit COMMIT]
#
# RAM TEST FIRST (the owner's rule since the 4b incident, install-design §9): the loader images
# must have been RAM-tested on this calculator with tools/g2/install/try-loader.sh, which records
# their SHA-256s in ${PRISME_DATA:-~/.local/share/pr1sme}/loader-tested.txt after you confirm the
# outcome. install.sh refuses any other loader; --untested-loader overrides that, with a warning
# (never for a first install of a new loader).
#
# What it does, in order, stopping at the first problem:
#   1. checks the backup folder (its SHA256SUMS; blocks 0..3 vouched for by blocks.tsv);
#   2. builds the loader (build-loader.sh: its first stage and its boot menu) and the install images
#      from the backup (HP's FCB with four fields changed, the loader's pages, the menu's pages),
#      and checks them on this computer: the whole chip after the install decoded by
#      tools/g2/layout, the loader's own logic run over it (it must read HP's image exactly as the
#      layout crate does, and its menu image from each block); the images go next to the backup
#      folder; then the RAM-test record (above): refused unless these images were RAM-tested;
#   3. checks the NAND install kit (tools/g2/check.sh: the window is blocks 0..3 in the device tree,
#      the kernel configuration and both kernel patches) and refuses any other kit;
#   4. runs the RAM boot (tools/g2/ramboot/ramboot.sh --no-console) and logs the USB console,
#      unless --no-ramboot (the install kit is still running, e.g. right after uninstall.sh: an
#      update of the loader without entering the USB loading mode again);
#   5. shows what blocks 0..3 hold on the calculator now (nothing is written);
#   6. asks you to type INSTALL LOADER;
#   7. the install: blocks 3, 2, 1, then 0, each erased, programmed raw, read back and compared on
#      the calculator, the first failure stopping everything (block 0, the one the ROM reads first,
#      is written last: until then HP boots from its untouched FCB copy); then this computer reads
#      blocks 0..3 again and compares them itself; the summary and a log next to the backup folder.
#
# --hp-start rom: the loader starts HP through the ROM's own secondary boot instead of reading HP's
# image itself (see docs/pr1sme/install-design.md). --dry-run stops after step 3 (no USB).
# --menu-on-reset REG:MASK:VALUE (phase 4b, off by default): a plain RESET opens the boot menu when
# (REG & MASK) == VALUE, REG srsr, hpsr or lpsr; only from your H2 readings (docs/GUIDE.md, "The
# boot menu"). Without it RESET starts HP as On does, and the menu is 3 held at RESET.
# --loader-commit COMMIT: install a PINNED OLDER loader, one listed in known-good-loaders.tsv (installed
# on the owner's G2 before and seen to start HP OS): its first stage (and menu, if it has one) built
# from that commit's own sources with that commit's build-loader.sh and prisme-g2-install (a copy
# of the commit from this clone's git, `git archive`; nothing in this clone changes), its images
# made and checked by that commit's installer. The RAM-test record is not needed when the images
# are exactly the ones the list names (the same bytes ran from NAND on this calculator); otherwise
# --untested-loader. E.g. back to phase 4a without the pads (docs/GUIDE.md, "Back to a known-good
# loader"): Pr1sme's USB loading mode, uninstall.sh, then install.sh --no-ramboot --loader-commit 278d97a.
#
# The undo: tools/g2/install/uninstall.sh --backup DIR. Pad-free: from Pr1sme (Settings > System > USB
# loading mode, or `reboot -s` in its shell), or 2 held at RESET with an installed loader.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
KIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-install/kit
BACKUP=
HPSTART=loader
RULE=()
DRY=0
RAMBOOT=1
UNTESTED=0
PIN=
CPID=
OLD=
cleanup() {
    [ -z "$CPID" ] || kill "$CPID" 2>/dev/null || true
    [ -z "$OLD" ] || rm -rf "$OLD"
}
trap cleanup EXIT
TESTED=${PRISME_LOADER_TESTED:-${PRISME_DATA:-$HOME/.local/share/pr1sme}/loader-tested.txt}
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --kit) KIT=$2; shift 2 ;;
        --hp-start) HPSTART=$2; shift 2 ;;
        --menu-on-reset) RULE=(--menu-on-reset "$2"); shift 2 ;;
        --no-ramboot) RAMBOOT=0; shift ;;
        --dry-run) DRY=1; shift ;;
        --untested-loader) UNTESTED=1; shift ;;
        --loader-commit) PIN=$2; shift 2 ;;
        -h|--help) sed -n '2,49p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "install: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] || die "--backup DIR is required (see --help)"
case $HPSTART in loader|rom) ;; *) die "--hp-start loader or rom" ;; esac
[ -d "$BACKUP" ] || die "$BACKUP: no such backup folder"
BACKUP=$(cd "$BACKUP" && pwd)
NAME=$(basename "$BACKUP")
STAMP=$(date +%Y%m%d-%H%M%S)
IMAGES=$(dirname "$BACKUP")/$NAME-loader-images
LOG=$(dirname "$BACKUP")/$NAME-install-$STAMP.log
CLOG=$(dirname "$BACKUP")/$NAME-install-$STAMP-console.log

# 1. The backup.
echo "== 1. the backup: $BACKUP"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup (SHA256SUMS, nand-raw.bin, blocks.tsv)"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS: use the other copy"
echo "  ok    every file matches SHA256SUMS"

# 2. The loader and the images.
echo "== 2. the loader and the install images (checked on this computer)"
LOADER=$(mktemp -d)/p1ld.elf
MENU=$(dirname "$LOADER")/p1ld-menu.elf
MARGS=(--menu "$MENU")
KNOWN=
if [ -n "$PIN" ]; then
    # A pinned older loader (known-good-loaders.tsv), built from its own commit with its own tools.
    KNOWN=$(grep -v '^#' "$HERE/known-good-loaders.tsv" | awk -F'\t' -v c="$PIN" 'length(c) >= 7 && index($1, c) == 1 || index(c, $1) == 1' | head -1)
    [ -n "$KNOWN" ] || die "--loader-commit $PIN: not in tools/g2/install/known-good-loaders.tsv (only loaders installed
on the owner's G2 and seen to start HP OS are accepted). Nothing was sent."
    PFULL=$(git -C "$ROOT" rev-parse --verify --quiet "$(cut -f1 <<<"$KNOWN")^{commit}") ||
        die "--loader-commit $PIN: commit $(cut -f1 <<<"$KNOWN") is not in this clone (git fetch origin). Nothing was sent."
    [ -z "${RULE[*]}" ] || die "--menu-on-reset is not for a pinned older loader. Nothing was sent."
    OLD=$(mktemp -d)
    echo "  pinned loader: $(cut -f2 <<<"$KNOWN"), commit $PFULL (known-good-loaders.tsv: $(cut -f5 <<<"$KNOWN"))"
    git -C "$ROOT" archive "$PFULL" | tar -x -C "$OLD" || die "could not copy commit $PFULL out of git"
    if grep -q -- '--menu-out' "$OLD/tools/g2/install/build-loader.sh"; then
        PRISME_FW_TARGET_DIR=$OLD/target-fw "$OLD/tools/g2/install/build-loader.sh" --out "$LOADER" --menu-out "$MENU" ||
            die "the pinned loader did not build"
    else
        PRISME_FW_TARGET_DIR=$OLD/target-fw "$OLD/tools/g2/install/build-loader.sh" --out "$LOADER" ||
            die "the pinned loader did not build"
        MARGS=()
    fi
    (cd "$OLD" && CARGO_TARGET_DIR=$OLD/target CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-install) ||
        die "could not build that commit's prisme-g2-install"
    TOOL=$OLD/target/release/prisme-g2-install
else
    "$HERE/build-loader.sh" --out "$LOADER" --menu-out "$MENU" || die "the loader did not build"
    (cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-install) ||
        die "could not build prisme-g2-install"
    TOOL=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install
fi
rm -f "$IMAGES/menu.img"
"$TOOL" images --backup "$BACKUP" --loader "$LOADER" "${MARGS[@]}" --hp-start "$HPSTART" "${RULE[@]}" --out "$IMAGES" ||
    die "the install images failed their checks (above). Nothing was sent."

# 2b. The RAM test (try-loader.sh) of exactly these images on this calculator.
LSUM=$(sha256sum "$IMAGES/loader.img" | cut -d' ' -f1)
MSUM=-
[ ! -f "$IMAGES/menu.img" ] || MSUM=$(sha256sum "$IMAGES/menu.img" | cut -d' ' -f1)
echo "== 2b. the RAM-test record ($TESTED)"
if [ -n "$KNOWN" ] && [ "$(cut -f3 <<<"$KNOWN")" = "$LSUM" ] && [ "$(cut -f4 <<<"$KNOWN")" = "$MSUM" ]; then
    echo "  ok    a known-good loader: these images (loader.img $LSUM, menu.img $MSUM) are byte for byte the"
    echo "        ones that were installed on this calculator and started HP OS (known-good-loaders.tsv)"
elif [ -f "$TESTED" ] && grep -q "^$LSUM $MSUM [^ ]* ok\( \|$\)" "$TESTED"; then
    echo "  ok    these images (loader.img $LSUM, menu.img $MSUM) were RAM-tested OK on this calculator:"
    grep "^$LSUM $MSUM " "$TESTED" | tail -1 | sed 's/^/          /'
elif [ "$UNTESTED" = 1 ]; then
    cat <<EOF2 >&2

  WARNING: --untested-loader. These images (loader.img $LSUM, menu.img $MSUM) were NOT
  RAM-tested OK on this calculator (no line in $TESTED). The 4b loader passed every
  test on QEMU and still hung on the calculator (white screen, no USB): only the RAM test runs the
  loader on the real chip before its blocks are written. Recovery after a hang needs the case
  opened (the BOOT_MODE1 pads) and uninstall.sh.

EOF2
else
    if [ "$DRY" = 1 ]; then
        echo "  NOTE  not RAM-tested on this calculator yet: install.sh (without --dry-run) will refuse these images"
        echo "        until tools/g2/install/try-loader.sh --backup $BACKUP records them as tested OK."
    else
        die "these loader images were never RAM-tested OK on this calculator (no line for loader.img $LSUM
and menu.img $MSUM in $TESTED). Run first:
  tools/g2/install/try-loader.sh --backup $BACKUP
(the loader runs from RAM over USB; nothing is written to the NAND). Nothing was sent."
    fi
fi

# 3. The kit.
echo "== 3. safety check of the NAND install kit"
[ -f "$KIT/imx6ull-hp-prime-g2-install.dtb" ] ||
    die "$KIT is not the NAND install kit (no imx6ull-hp-prime-g2-install.dtb). Build it: tools/image/build.sh g2-install"
"$ROOT/tools/g2/check.sh" "$KIT" || die "the kit failed its safety check: refusing. Nothing was sent to the calculator."
KIT=$(cd "$KIT" && pwd)

cat <<EOF2

== The plan
  The calculator boots the NAND install kit from RAM (the same RAM boot as before). Its Linux reads
  the NAND and can write FOUR blocks: 0..3, the boot area's four FCB copies. The kernel refuses every
  other erase, write and bad-block mark (checked above).
  Then:
    - the calculator reports what blocks 0..3 hold now; they must be exactly the backup's;
    - you type INSTALL LOADER;
    - blocks 3, 2, 1, then 0 are erased, programmed raw and read back; the first failure stops
      everything, and block 0 (the copy the ROM reads first) is written last;
    - this computer reads blocks 0..3 again and compares them with the images itself.
  Afterwards, with no key held, the calculator starts HP as before (through the loader). Holding 2
  while pressing RESET (or at power-on) gives the USB loading mode, without opening the case.
  Undo at any time: tools/g2/install/uninstall.sh --backup $BACKUP
  The images: $IMAGES
  The log goes next to the backup:
    $LOG
EOF2
if [ "$DRY" = 1 ]; then
    echo
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --dry-run
    echo "install --dry-run: stopping here; no USB device was touched."
    exit 0
fi

# 4. The RAM boot, and the console log.
echo
if [ "$RAMBOOT" = 1 ]; then
    echo "== 4. RAM boot (tools/g2/ramboot/ramboot.sh)"
    "$ROOT/tools/g2/ramboot/ramboot.sh" --kit "$KIT" --no-console ||
        die "the RAM boot did not complete (nothing but RAM was loaded). Remove the short, press RESET: HP OS starts as before."
    python3 -I "$ROOT/tools/g2/ramboot/console.py" --log "$CLOG" --no-input > /dev/null 2>&1 &
    CPID=$!
else
    echo "== 4. --no-ramboot: talking to the install kit that is running (its data port must be there)"
fi

# 5. What the calculator holds now.
echo "== 5. blocks 0..3 on the calculator (nothing is written yet)"
"$TOOL" hello --backup "$BACKUP" --loader "$LOADER" "${MARGS[@]}" --hp-start "$HPSTART" "${RULE[@]}" --log "$LOG.hello" ||
    die "not writing (above). Nothing was written. Press RESET (without the short): HP OS starts as before.
Send $LOG.hello and $CLOG."

# 6. Typed confirmation.
echo
echo "== 6. confirm"
printf 'Type INSTALL LOADER to write blocks 3, 2, 1 and 0 (anything else cancels): '
read -r answer
[ "$answer" = "INSTALL LOADER" ] || die "cancelled. Nothing was written. Press RESET (without the short): HP OS starts as before."

# 7. The install and the checks.
echo "== 7. the install"
set +e
"$TOOL" install --backup "$BACKUP" --loader "$LOADER" "${MARGS[@]}" --hp-start "$HPSTART" "${RULE[@]}" --confirm "$answer" --log "$LOG"
rc=$?
set -e
sleep 2
# The console logger runs only after a RAM boot (not with --no-ramboot).
if [ -n "$CPID" ]; then
    kill "$CPID" 2>/dev/null || true
    wait "$CPID" 2>/dev/null || true
    CPID=
fi
echo
echo "Log: $LOG"
echo "Console: $CLOG"
if [ $rc = 0 ]; then
    cat <<EOF2

Phase 4a done: the loader is installed. Remove the short (if any) and press RESET with no key held:
HP OS should start as before. Then try: hold 2, press RESET, keep 2 held for a second: the
computer should show USB 15a2:0080 (lsusb); a RAM boot then works without opening the case.
If HP does not start: hold 2 at RESET (USB mode) and run uninstall.sh, or use the BOOT_MODE1 short;
then, with the install kit still running (no RESET), a loader known to start HP, without the pads:
  tools/g2/install/install.sh --backup $BACKUP --no-ramboot --loader-commit 278d97a
Before that, with this PR's loader: 5 held at RESET (the dry run: HP's start without the jump, then
the USB loading mode) and tools/g2/install/read-crumbs.sh at once (docs/GUIDE.md).

Send back (an issue on the Pr1sme repository): the log files above (block hashes and the kernel's
messages, none of HP's bytes or your data). NOT the backup, NOT the images folder.
EOF2
else
    cat <<EOF2 >&2

The install did NOT complete (the lines marked FAIL above). Unless block 0 was written, HP's own FCB
copy 0 is untouched and the ROM reads it first: HP boots as before. Put everything back now with:
  tools/g2/install/uninstall.sh --backup $BACKUP
(the calculator may stay in the install kit: run it while it still shows on USB, or RAM-boot again).
Send back the log files.
EOF2
fi
exit $rc
