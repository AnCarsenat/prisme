#!/usr/bin/env bash
# Build the Pr1sme Linux image: kernel (zImage), device tree, and an initramfs root
# filesystem with BusyBox, MicroPython and /usr/bin/pr1sme. Everything happens in
# ~/.cache/prisme (PRISME_CACHE): no sudo, nothing installed on the system.
#
#   tools/image/build.sh            # = qemu: QEMU mcimx6ul-evk (i.MX6UL), see run-qemu.sh
#   tools/image/build.sh g2         # HP Prime G2: pending hardware facts (refuses for now)
#   tools/image/build.sh qemu source  # only download every source and check its hash
#
# Environment:
#   PRISME_BIN=path     use this ARM binary as /usr/bin/pr1sme instead of building one
#   PRISME_NO_GIAC=1    build pr1sme without Giac (no tools/giac/build-arm.sh needed)
#
# Downloads, each checked before use: Buildroot (pinned SHA-256, from buildroot.org), GNU bc if
# the system has none (pinned SHA-256, from ftp.gnu.org; the kernel build needs it), and what
# Buildroot itself fetches (kernel.org, BusyBox, MicroPython), checked against the hashes that
# ship with that Buildroot release. The toolchain and Giac come from tools/giac/build-arm.sh.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
HERE=$ROOT/tools/image
TARGET=${1:-qemu}
ACTION=${2:-all}

CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
BR_VERSION=2026.11
BR_SHA=55ca95e9c864403ebd87e346110a68d8c079644e9922cd886872674e4797d616
BR_URL=https://buildroot.org/downloads/buildroot-$BR_VERSION.tar.xz
BC_VERSION=1.08.2
BC_SHA=ae470fec429775653e042015edc928d07c8c3b2fc59765172a330d3d87785f86
BC_URL=https://ftp.gnu.org/gnu/bc/bc-$BC_VERSION.tar.gz
TC=$CACHE/armtc/armv7-eabihf--musl--stable-2026.08-1
RUST_TARGET=armv7-unknown-linux-musleabihf

IMG=$CACHE/image
DL=$IMG/dl
BR=$IMG/buildroot-$BR_VERSION
HOSTTOOLS=$CACHE/hosttools
JOBS=${PRISME_JOBS:-4}

case $TARGET in
    qemu) DEFCONFIG=pr1sme_qemu_defconfig ;;
    g2)
        echo "build.sh g2: the G2 image is pending hardware facts (display, keys, touch, DRAM," >&2
        echo "power pins); see tools/image/external/board/g2/README.md. Nothing was built." >&2
        exit 2 ;;
    *) echo "usage: $0 [qemu|g2]" >&2; exit 2 ;;
esac
OUT=$IMG/out-$TARGET

# fetch URL FILE SHA256: download unless present and matching; refuse a mismatch.
fetch() {
    local url=$1 file=$2 sha=$3
    if ! echo "$sha  $file" | sha256sum -c --quiet 2>/dev/null; then
        curl -fsSL --proto '=https' -o "$file" "$url"
    fi
    if ! echo "$sha  $file" | sha256sum -c --quiet; then
        echo "$file does not match its pinned SHA-256: refusing to use it." >&2
        exit 1
    fi
}

mkdir -p "$DL" "$HOSTTOOLS/bin"
start=$(date +%s)

# 1. Toolchain and Giac (both from tools/giac/build-arm.sh).
if [ ! -x "$TC/bin/arm-buildroot-linux-musleabihf-gcc" ] ||
   { [ -z "${PRISME_NO_GIAC:-}" ] && [ ! -f "$CACHE/giac-arm/install/lib/libgiac.a" ]; }; then
    echo "== toolchain and Giac for ARM (tools/giac/build-arm.sh)"
    "$ROOT/tools/giac/build-arm.sh"
fi

# 2. Host tools Buildroot requires and that the system may lack (bc).
if ! command -v bc >/dev/null && [ ! -x "$HOSTTOOLS/bin/bc" ]; then
    echo "== GNU bc $BC_VERSION (host tool for the kernel build)"
    mkdir -p "$HOSTTOOLS/src"
    (cd "$HOSTTOOLS/src" && fetch "$BC_URL" "bc-$BC_VERSION.tar.gz" "$BC_SHA" &&
        rm -rf "bc-$BC_VERSION" && tar xzf "bc-$BC_VERSION.tar.gz" && cd "bc-$BC_VERSION" &&
        ./configure --prefix="$HOSTTOOLS" > ../bc.log 2>&1 &&
        make -j"$JOBS" MAKEINFO=true >> ../bc.log 2>&1 && make install MAKEINFO=true >> ../bc.log 2>&1)
fi

# 3. Buildroot.
(cd "$DL" && fetch "$BR_URL" "buildroot-$BR_VERSION.tar.xz" "$BR_SHA")
[ -d "$BR" ] || tar xJf "$DL/buildroot-$BR_VERSION.tar.xz" -C "$IMG"

# Buildroot, with a clean environment (it refuses some variables, and its PATH must be sane).
BIN=
br() {
    env -i HOME="$HOME" TERM="${TERM:-dumb}" LANG=C.UTF-8 \
        PATH="$HOSTTOOLS/bin:/usr/local/bin:/usr/bin:/bin" \
        PRISME_TC="$TC" PRISME_BIN="$BIN" BR2_DL_DIR="$DL" \
        make -C "$BR" O="$OUT" BR2_EXTERNAL="$HERE/external" BR2_JLEVEL="$JOBS" "$@"
}
if [ "$ACTION" = source ]; then
    br "$DEFCONFIG" > /dev/null
    br source
    echo "All sources are in $DL, checked against this Buildroot release's hashes."
    exit 0
fi

# 4. The pr1sme binary: PRISME_BIN if given; else the workspace's `pr1sme` binary (the launcher,
#    once its device backend lands); else the stand-in in tools/image/standin.
mkdir -p "$OUT"
if [ -n "${PRISME_BIN:-}" ]; then
    BIN=$(realpath "$PRISME_BIN")
    echo "== pr1sme: using $BIN"
else
    # Which workspace package has a `pr1sme` binary, and whether it has a `giac` feature.
    read -r PKG HAS_GIAC < <(cd "$ROOT" && cargo metadata --no-deps --format-version 1 --locked |
        python3 -I -c '
import json, sys
m = json.load(sys.stdin)
for p in m["packages"]:
    if any(t["name"] == "pr1sme" and "bin" in t["kind"] for t in p["targets"]):
        print(p["name"], int("giac" in p["features"])); break
else:
    print("- 0")')
    if [ "$PKG" = "-" ]; then
        SRC=$HERE/standin
        CARGO_ARGS=(--manifest-path "$SRC/Cargo.toml")
        HAS_GIAC=1
        echo "== pr1sme: stand-in (no workspace package has a pr1sme binary yet)"
    else
        SRC=$ROOT
        CARGO_ARGS=(-p "$PKG" --bin pr1sme)
        echo "== pr1sme: building $PKG"
    fi
    export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
    if [ -z "${PRISME_NO_GIAC:-}" ] && [ "$HAS_GIAC" = 1 ]; then
        TD=$SRC/target/image-giac
        (cd "$SRC" && "$ROOT/tools/giac/arm-env.sh" cargo build --release --locked --target $RUST_TARGET \
            --target-dir "$TD" --features giac "${CARGO_ARGS[@]}")
    else
        TD=$SRC/target
        (cd "$SRC" && cargo build --release --locked --target $RUST_TARGET "${CARGO_ARGS[@]}")
    fi
    BIN=$TD/$RUST_TARGET/release/pr1sme
fi
file "$BIN" | grep -q 'ARM' || { echo "$BIN is not an ARM binary" >&2; exit 1; }

# 5. Buildroot.
echo "== Buildroot $BR_VERSION: $DEFCONFIG"
br "$DEFCONFIG" > /dev/null
br

# 6. Report.
I=$OUT/images
echo
echo "Pr1sme image ($TARGET) in $I, built in $(( ($(date +%s) - start) / 60 )) min:"
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    printf '  %-24s %8s KiB\n' "$f" $(( $(stat -c %s "$I/$f") / 1024 ))
done
printf '  %-24s %8s KiB\n' "(rootfs unpacked)" "$(du -sk --apparent-size "$OUT/target" | cut -f1)"
printf '  %-24s %8s KiB\n' "(/usr/bin/pr1sme)" $(( $(stat -c %s "$OUT/target/usr/bin/pr1sme") / 1024 ))
echo "Run it: tools/image/run-qemu.sh   (smoke test: tools/image/run-qemu.sh --smoke)"
