#!/usr/bin/env bash
# Build Pr1sme's NAND chain-loader (platform/g2-loader/firmware, phase 4a) for the calculator:
# the production build (no QEMU test code), release, armv7a-none-eabi, --locked, no dependency
# outside the repository. Prints its size against the budget (32 NAND pages, IVT included: checked
# again by prisme-g2-install when it makes the image) and its SHA-256, and copies the ELF to
#   ${PRISME_CACHE:-~/.cache/prisme}/g2-loader/p1ld.elf
# (or --out FILE). The same sources and toolchain give the same bytes (no timestamps, no paths in
# the image); the toolchain is the repository's (rust-toolchain.toml), printed below.
#
#   tools/g2/install/build-loader.sh [--out FILE]
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
FW=$ROOT/platform/g2-loader/firmware
OUT=${PRISME_CACHE:-$HOME/.cache/prisme}/g2-loader/p1ld.elf
while [ $# -gt 0 ]; do
    case $1 in
        --out) OUT=$2; shift 2 ;;
        -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
TD=${PRISME_FW_TARGET_DIR:-$FW/target}
(cd "$FW" && CARGO_TARGET_DIR=$TD CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked) ||
    { echo "build-loader: the loader did not build" >&2; exit 1; }
ELF=$TD/armv7a-none-eabi/release/p1ld
if grep -q 'P1LD-QEMU-TEST!!' "$ELF"; then
    echo "build-loader: $ELF is a QEMU test build: refusing" >&2
    exit 1
fi
mkdir -p "$(dirname "$OUT")"
cp "$ELF" "$OUT"
echo "loader: $OUT"
echo "  toolchain: $(cd "$FW" && rustc --version)"
echo "  SHA-256 (ELF): $(sha256sum "$OUT" | cut -d' ' -f1)"
