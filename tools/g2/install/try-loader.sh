#!/usr/bin/env bash
# The RAM TEST of the NAND chain-loader, before any install (the owner's rule since the 4b incident,
# install-design §9): the exact images install.sh would write are built from your backup, and the
# loader is run from the calculator's RAM over USB by the i.MX ROM's serial downloader (uuu
# `SDP: boot`: write into RAM, jump). NOTHING IS WRITTEN TO THE NAND, the fuses or the PMIC. When
# every step behaves, and you confirm it, the images' SHA-256s are recorded in
#   ${PRISME_DATA:-~/.local/share/pr1sme}/loader-tested.txt
# which install.sh requires. A human runs this, after docs/GUIDE.md ("RAM-test the loader").
#
#   tools/g2/install/try-loader.sh --backup DIR [--hp-start loader|rom] [--menu-on-reset RULE] [--step N] [--dry-run]
#
# The steps (each starts with the calculator's ROM in Serial Download mode, USB 15a2:0080: the
# first one from Pr1sme's USB loading mode (Settings > System > USB loading mode, or `reboot -s`),
# or 2 held at RESET with a loader installed, or the BOOT_MODE1 pad short while pressing RESET; the
# next ones after the loader's own USB loading mode):
#   1. 2 held: the first stage must give the USB loading mode (checked here: the ROM comes back on
#      USB, and the breadcrumb says so);
#   2. 3 held: the first stage must give the USB loading mode too (a RAM test has no menu image in
#      the NAND: error 0x12, checked here);
#   3. no key: the first stage must read HP's image from the NAND itself and start HP: you say
#      whether HP OS started;
#   4. (Serial Download mode again: the pad short + RESET, or 2 + RESET with a working loader
#      installed) the boot menu's image on its own (the ROM runs its DCD, Pr1sme's DRAM set-up, as
#      the first stage would): you say whether the menu is on the screen, then choose "USB loading
#      mode" (checked here). Last, so that HP's DCD in step 3 never runs over Pr1sme's DRAM set-up
#      (a warm reset keeps the DRAM controller's).
#
# How this differs from the ROM's NAND boot (and what it therefore does NOT test):
#   - the ROM loads the first stage over USB, not from the NAND: its NAND load (the 18 KiB units of
#     install-design §9, the 4b incident) is not exercised; the image's size limit is checked by
#     the build and the installer instead;
#   - the first stage sent is loader-ramtest.img: the RAM-TEST build of the same sources (feature
#     ramtest, build-loader.sh --ramtest-out; marked, refused by every install path) with the
#     install's configuration and its RAM-test flag (word 24) set: it proves its NAND reader on HP's
#     firmware 1 (the loader is not in the NAND yet) instead of on its own pages; it has the GPMI
#     start-up the production build leaves out (below), and on a NAND reader failure it records the
#     full evidence in the breadcrumb (the GPMI's registers and clocks, the raw page's IVT bytes,
#     the BCH's view); it never loads the menu (none in the NAND); its fallbacks are all the USB
#     loading mode. What is recorded as tested stays loader.img and menu.img;
#   - the ROM did not start the NAND controller: the RAM-test build does (its GPMI start-up, as
#     Linux's gpmi-nand on the backup kit: the ENFC clock at 22 MHz from PLL2 PFD2, the clocks,
#     the pads, the GPMI's and the BCH's block resets, ONFI mode 0 timing); the production build
#     has no start-up: after the ROM's NAND boot the controller is running (as 4a);
#   - the ROM's serial downloader may leave other state (clocks, caches) than its NAND boot;
#   - 3 held cannot load the menu from the NAND (it is not there): step 3 starts the menu image
#     itself, as the first stage would after loading it.
# --step N runs step N alone (1..4; a diagnosis: it reads the breadcrumb, records nothing).
# --dry-run builds and checks the images and prints the plan, touching no USB device.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
BACKUP=
HPSTART=loader
RULE=()
DRY=0
ONLY=
TESTED=${PRISME_LOADER_TESTED:-${PRISME_DATA:-$HOME/.local/share/pr1sme}/loader-tested.txt}
while [ $# -gt 0 ]; do
    case $1 in
        --backup) BACKUP=$2; shift 2 ;;
        --hp-start) HPSTART=$2; shift 2 ;;
        --menu-on-reset) RULE=(--menu-on-reset "$2"); shift 2 ;;
        --dry-run) DRY=1; shift ;;
        --step) ONLY=$2; shift 2 ;;
        -h|--help) sed -n '2,48p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1 (see --help)" >&2; exit 2 ;;
    esac
done
die() { echo; echo "try-loader: $*" >&2; exit 1; }

[ "$(id -u)" != 0 ] || die "do not run this as root (docs/GUIDE.md: the udev rule gives your user the access)."
[ -n "$BACKUP" ] || die "--backup DIR is required (see --help)"
case $HPSTART in loader|rom) ;; *) die "--hp-start loader or rom" ;; esac
case $ONLY in ''|1|2|3|4) ;; *) die "--step 1, 2, 3 or 4" ;; esac
[ -d "$BACKUP" ] || die "$BACKUP: no such backup folder"
BACKUP=$(cd "$BACKUP" && pwd)
NAME=$(basename "$BACKUP")
IMAGES=$(dirname "$BACKUP")/$NAME-loader-images

echo "== 1. the backup: $BACKUP"
[ -f "$BACKUP/SHA256SUMS" ] && [ -f "$BACKUP/nand-raw.bin" ] && [ -f "$BACKUP/blocks.tsv" ] ||
    die "$BACKUP is not a backup folder of tools/g2/backup (SHA256SUMS, nand-raw.bin, blocks.tsv)"
(cd "$BACKUP" && sha256sum --quiet --strict -c SHA256SUMS) || die "the backup does not match its SHA256SUMS"
echo "  ok    every file matches SHA256SUMS"

echo "== 2. the loader and the images install.sh would write (checked on this computer)"
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
"$HERE/build-loader.sh" --out "$W/p1ld.elf" --menu-out "$W/p1ld-menu.elf" --ramtest-out "$W/p1ld-ramtest.elf" ||
    die "the loader did not build"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-install) ||
    die "could not build prisme-g2-install"
TOOL=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install
"$TOOL" images --backup "$BACKUP" --loader "$W/p1ld.elf" --menu "$W/p1ld-menu.elf" --ramtest-loader "$W/p1ld-ramtest.elf" \
    --hp-start "$HPSTART" "${RULE[@]}" --out "$IMAGES" > "$W/images.txt" || { cat "$W/images.txt"; die "the images failed their checks. Nothing was sent."; }
grep -E '^  (loader|boot menu):' "$W/images.txt"
LSUM=$(sha256sum "$IMAGES/loader.img" | cut -d' ' -f1)
MSUM=$(sha256sum "$IMAGES/menu.img" | cut -d' ' -f1)
cp "$IMAGES/loader-ramtest.img" "$IMAGES/menu.img" "$W/"
cat <<EOF

== The plan
  The images (in $IMAGES):
    loader.img          $LSUM   (what install.sh writes)
    menu.img            $MSUM   (what install.sh writes)
    loader-ramtest.img  $(sha256sum "$W/loader-ramtest.img" | cut -d' ' -f1)   (the RAM-test build of the same sources, RAM-test flag set: what is sent)
  Four steps, each one sending an image into the calculator's RAM over USB (nothing is written to
  the NAND, the fuses or the PMIC); after each, RESET (or the loader's own resets) leaves the
  calculator as it was:
    1. hold 2: the loader must come back as the ROM's USB device (checked here);
    2. hold 3: the same (a RAM test has no menu image in the NAND; checked here);
    3. no key, the loader: HP OS must start (you say);
    4. Serial Download mode again, no key, the menu image: the boot menu on the screen (you say),
       then choose USB loading mode in it (checked here).
  When all four pass and you confirm, this line is added to $TESTED:
    $LSUM $MSUM <date> ok
  and install.sh will then accept these images (and only these) for this calculator.
EOF
if [ "$DRY" = 1 ]; then
    echo
    echo "try-loader --dry-run: stopping here; no USB device was touched."
    exit 0
fi

# The ROM's USB device (exactly one): "busnum devnum", or nothing.
rom() {
    local d n=0 out=
    for d in /sys/bus/usb/devices/*; do
        [ -f "$d/idVendor" ] || continue
        if [ "$(cat "$d/idVendor")" = 15a2 ] && [ "$(cat "$d/idProduct")" = 0080 ]; then
            n=$((n + 1))
            out="$(cat "$d/busnum") $(cat "$d/devnum")"
        fi
    done
    [ $n = 1 ] && echo "$out"
    return 0
}
need_rom() {
    local r
    r=$(rom)
    [ -n "$r" ] || die "no (or more than one) USB device 15a2:0080: the calculator is not in Serial Download mode.
From Pr1sme: Settings > System > USB loading mode (or reboot -s); with a loader installed: 2 held at
RESET; else the BOOT_MODE1 short while pressing RESET (docs/GUIDE.md). Then run try-loader.sh again."
    local node
    node=$(printf '/dev/bus/usb/%03d/%03d' ${r% *} ${r#* })
    [ -r "$node" ] && [ -w "$node" ] || die "no permission on $node. Add the udev rule from docs/GUIDE.md, replug."
    echo "$r"
}
UUU=$("$ROOT/tools/g2/ramboot/build-uuu.sh")
# send IMAGE: uuu SDP: boot (into RAM, then the jump). uuu may not return after the jump: it is
# stopped once the ROM's device has gone, or after 30 s.
send() {
    printf 'uuu_version 1.5.0\nSDP: boot -f %s\n' "$1" > "$W/try.uu"
    local before
    before=$(rom)
    (cd "$W" && exec "$UUU" try.uu) > "$W/uuu.log" 2>&1 &
    local pid=$! i
    for i in $(seq 1 60); do
        [ "$(rom)" != "$before" ] && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.5
    done
    sleep 1
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    echo "$before"
}
# back BEFORE SECS: the ROM's device again, re-enumerated (another devnum), within SECS.
back() {
    local i r
    for i in $(seq 1 $(($2 * 2))); do
        r=$(rom)
        [ -n "$r" ] && [ "$r" != "$1" ] && return 0
        sleep 0.5
    done
    return 1
}
crumbs() { "$HERE/read-crumbs.sh" --elf "$W/p1ld-ramtest.elf" | tee "$W/crumbs.txt"; }
ask() { # question: y/n
    local a
    printf '%s [y/n] ' "$1"
    read -r a
    [ "$a" = y ] || [ "$a" = Y ]
}
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }
fail() { echo; echo "FAIL  $*" >&2; echo "Nothing was recorded; nothing was written to the NAND. Send $W/uuu.log and the lines above." >&2; trap - EXIT; exit 1; }

echo
echo "== 3. the calculator's ROM (USB 15a2:0080)"
need_rom > /dev/null
echo "  found. The short is only needed while pressing RESET: it can be removed now."

if want 1; then
    echo
    echo "== step 1 of 4: 2 held -> USB loading mode"
    printf 'Hold the key 2 on the calculator (keep it held), then press Enter here: '
    read -r _
    old=$(send "loader-ramtest.img")
    if back "$old" 20; then
        echo "  the ROM's USB device is back (re-enumerated): release 2."
        crumbs || true
        grep -q "last step:  3," "$W/crumbs.txt" && grep -q "choice:     3," "$W/crumbs.txt" ||
            fail "step 1: back on USB, but the breadcrumb does not say \"USB loading mode, from 2\" (above)"
        echo "ok    step 1: 2 held gave the USB loading mode"
    else
        fail "step 1: the loader did not give the USB loading mode within 20 s (screen? HP?). Short BOOT_MODE1 and press
RESET, then: tools/g2/install/read-crumbs.sh"
    fi
fi

if want 2; then
    echo
    echo "== step 2 of 4: 3 held -> USB loading mode (a RAM test: no menu image in the NAND)"
    printf 'Hold the key 3 (keep it held), then press Enter here: '
    read -r _
    old=$(send "loader-ramtest.img")
    back "$old" 20 || fail "step 2: no USB loading mode within 20 s"
    echo "  back on USB: release 3."
    crumbs || true
    grep -q "error:      0x12," "$W/crumbs.txt" || fail "step 2: the breadcrumb does not say \"RAM test: no menu image\" (above)"
    echo "ok    step 2: 3 held gave the USB loading mode"
fi

if want 3; then
    echo
    echo "== step 3 of 4: no key -> HP OS (the loader reads HP's image itself)"
    printf 'Release every key, then press Enter here: '
    read -r _
    old=$(send "loader-ramtest.img")
    if back "$old" 15; then
        crumbs || true
        fail "step 3: the loader came back to the ROM instead of starting HP (the breadcrumb above says why)"
    fi
    ask "Did HP OS start (its own screen, as after a normal power-on)?" || fail "step 3: HP did not start. Short BOOT_MODE1,
press RESET, run tools/g2/install/read-crumbs.sh and send its output"
    echo "ok    step 3: HP OS started from the loader"
fi

if want 4; then
    echo
    echo "== step 4 of 4: the boot menu's image on its own (the ROM runs Pr1sme's DRAM set-up, then starts it)"
    echo "Put the calculator in Serial Download mode again: the pad short while pressing RESET (or, with a"
    printf 'working loader installed, 2 held at RESET). When lsusb shows 15a2:0080, release every key and press Enter here: '
    read -r _
    need_rom > /dev/null
    old=$(send "menu.img")
    ask "Is the Pr1sme boot menu on the calculator's screen?" || fail "step 4: no menu on the screen"
    echo "Now choose \"USB loading mode\" in the menu (Down to it, then Enter)."
    back "$old" 60 || fail "step 4: the menu's USB loading mode did not come within 60 s"
    crumbs || true
    grep -q "last step:  3," "$W/crumbs.txt" || fail "step 4: back on USB, but the breadcrumb does not say \"USB loading mode\""
    echo "ok    step 4: the menu showed and gave the USB loading mode"
fi

if [ -n "$ONLY" ]; then
    echo
    echo "try-loader --step $ONLY: done; nothing is recorded by a single step."
    exit 0
fi
echo
echo "== all four steps passed"
printf 'Type TESTED OK to record these images as RAM-tested on this calculator (anything else: nothing recorded): '
read -r a
[ "$a" = "TESTED OK" ] || { echo "Nothing recorded."; exit 1; }
mkdir -p "$(dirname "$TESTED")"
echo "$LSUM $MSUM $(date -u +%Y-%m-%dT%H:%M:%SZ) ok try-loader hp-start=$HPSTART ${RULE[*]}" >> "$TESTED"
echo "Recorded in $TESTED. install.sh --backup $BACKUP (with the same options) will accept these images."
