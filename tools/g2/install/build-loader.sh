#!/usr/bin/env bash
# Build Pr1sme's NAND chain-loader (platform/g2-loader/firmware) for the calculator: its first
# stage (p1ld, the image the ROM loads: at most 9 NAND pages, link.x, checked again by
# prisme-g2-install) and its second stage (p1ld-menu, the boot menu, phase 4b). The production
# build (no QEMU test code), release, armv7a-none-eabi, --locked, no dependency outside the
# repository. Prints the SHA-256s and copies the ELFs to
#   ${PRISME_CACHE:-~/.cache/prisme}/g2-loader/p1ld.elf and p1ld-menu.elf
# (or --out FILE, the menu next to it as p1ld-menu.elf, or --menu-out FILE). With --ramtest-out
# FILE also the RAM-TEST build of the first stage (feature ramtest: the same sources with the GPMI
# start-up and the full breadcrumb evidence, for try-loader.sh; marked, never installed). The same
# sources and toolchain give the same bytes (no timestamps, no paths in the image); the toolchain
# is the repository's (rust-toolchain.toml), printed below.
#
#   tools/g2/install/build-loader.sh [--out FILE] [--menu-out FILE] [--ramtest-out FILE]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
FW=$ROOT/platform/g2-loader/firmware
OUT=${PRISME_CACHE:-$HOME/.cache/prisme}/g2-loader/p1ld.elf
MOUT=
ROUT=
while [ $# -gt 0 ]; do
    case $1 in
        --out) OUT=$2; shift 2 ;;
        --menu-out) MOUT=$2; shift 2 ;;
        --ramtest-out) ROUT=$2; shift 2 ;;
        -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
TD=${PRISME_FW_TARGET_DIR:-$FW/target}
(cd "$FW" && CARGO_TARGET_DIR=$TD CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked) ||
    { echo "build-loader: the loader did not build" >&2; exit 1; }
# The menu with its own profile (firmware/Cargo.toml `[profile.menu]`: opt-level 3, its load is
# CPU-bound); the first stage stays the release profile's ("z", its 9 pages).
(cd "$FW" && CARGO_TARGET_DIR=$TD CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --profile menu --locked --bin p1ld-menu) ||
    { echo "build-loader: the boot menu did not build" >&2; exit 1; }
MOUT=${MOUT:-$(dirname "$OUT")/p1ld-menu.elf}
ELF=$TD/armv7a-none-eabi/release/p1ld
MELF=$TD/armv7a-none-eabi/menu/p1ld-menu
for e in "$ELF" "$MELF"; do
    if grep -q 'P1LD-QEMU-TEST!!\|P1LD-RAMTEST!!!!' "$e"; then
        echo "build-loader: $e is a QEMU test or RAM-test build: refusing" >&2
        exit 1
    fi
done
mkdir -p "$(dirname "$OUT")" "$(dirname "$MOUT")"
cp "$ELF" "$OUT"
cp "$MELF" "$MOUT"
if [ -n "$ROUT" ]; then
    # Another target directory: the production ELFs above are not rebuilt over.
    (cd "$FW" && CARGO_TARGET_DIR=$TD/ramtest CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked \
        --features ramtest --bin p1ld) || { echo "build-loader: the RAM-test build did not build" >&2; exit 1; }
    RELF=$TD/ramtest/armv7a-none-eabi/release/p1ld
    grep -q 'P1LD-RAMTEST!!!!' "$RELF" || { echo "build-loader: the RAM-test build has no marker" >&2; exit 1; }
    mkdir -p "$(dirname "$ROUT")"
    cp "$RELF" "$ROUT"
    echo "  RAM-test build: $ROUT (try-loader.sh only; never installed), SHA-256 (ELF) $(sha256sum "$ROUT" | cut -d' ' -f1)"
fi
echo "loader: $OUT"
echo "  boot menu: $MOUT"
echo "  toolchain: $(cd "$FW" && rustc --version)"
echo "  SHA-256 (ELF): $(sha256sum "$OUT" | cut -d' ' -f1), menu $(sha256sum "$MOUT" | cut -d' ' -f1)"
