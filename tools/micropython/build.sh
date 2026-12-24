#!/usr/bin/env bash
# Build MicroPython, the calculator's Python (ADR-0015), into ~/.cache/prisme/micropython.
# Nothing is installed on the system.
#
#   tools/micropython/build.sh          # for this computer: ports/unix/build-standard/micropython
#   tools/micropython/build.sh --arm    # for the calculator (ARMv7, musl, static): build-arm/micropython
#   tools/micropython/test.sh           # Pr1sme's Python tests on the host build
#
# The source is MicroPython's own GitHub repository at a pinned release tag, and the checkout must
# be the pinned commit, or nothing is built. MicroPython is MIT-licensed.
# --arm needs the Bootlin toolchain that tools/giac/build-arm.sh downloads (and checks).
#
# Built without the parts that need other repositories (git submodules) or system libraries:
# no ffi (libffi), no ssl (mbedtls), no btree (berkeley-db), no frozen modules (asyncio, mip:
# micropython-lib). Pr1sme needs none of them. Logs go to $LOGS (default: the cache).
set -euo pipefail

TAG=v1.29.0
COMMIT=0fd6c573ea815774668bbb16b8e197c8822368b2
REPO=https://github.com/micropython/micropython

CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
SRC=$CACHE/micropython
TC=$CACHE/armtc/armv7-eabihf--musl--stable-2026.08-1
LOGS=${LOGS:-$CACHE}
JOBS=${JOBS:-3}

mkdir -p "$LOGS"
arm=0
case "${1:-}" in
    "") ;;
    --arm) arm=1 ;;
    *) echo "usage: $0 [--arm]" >&2; exit 2 ;;
esac

if [ ! -d "$SRC/.git" ]; then
    mkdir -p "$CACHE"
    git clone --quiet --depth 1 --branch "$TAG" "$REPO" "$SRC"
fi
if [ "$(git -C "$SRC" rev-parse HEAD)" != "$COMMIT" ]; then
    echo "$SRC is not MicroPython $TAG (commit $COMMIT): refusing to build it." >&2
    echo "(Remove it to download it again, or update TAG and COMMIT here after checking.)" >&2
    exit 1
fi
if [ -n "$(git -C "$SRC" status --porcelain --untracked-files=no)" ]; then
    echo "$SRC has changed files (git status): refusing to build it." >&2
    exit 1
fi

OPTS=(
    MICROPY_PY_FFI=0 MICROPY_PY_SSL=0 MICROPY_PY_BTREE=0 FROZEN_MANIFEST=
)

trap 'echo "MicroPython build failed: see the logs in $LOGS" >&2' ERR

# build DIR ARGS...: make the unix port in ports/unix/DIR, from scratch if the options changed
# (make does not notice that by itself).
build() {
    local dir=$1 stamp=$SRC/ports/unix/$1/prisme-options
    shift
    if [ "$(cat "$stamp" 2>/dev/null)" != "$*" ]; then
        rm -rf "${SRC:?}/ports/unix/$dir"
    fi
    make -j"$JOBS" -C "$SRC/ports/unix" BUILD="$dir" "$@"
    echo "$*" > "$stamp"
}

# mpy-cross (the bytecode compiler the build uses) always runs on this computer.
make -j"$JOBS" -C "$SRC/mpy-cross" > "$LOGS/micropython-mpy-cross.log" 2>&1

if [ $arm = 0 ]; then
    build build-standard "${OPTS[@]}" > "$LOGS/micropython-host.log" 2>&1
    out=$SRC/ports/unix/build-standard/micropython
else
    if [ ! -x "$TC/bin/arm-buildroot-linux-musleabihf-gcc" ]; then
        echo "No ARM toolchain in $TC: run tools/giac/build-arm.sh first (it fetches and checks it)." >&2
        exit 1
    fi
    export PATH=$TC/bin:$PATH
    build build-arm "${OPTS[@]}" CROSS_COMPILE=arm-buildroot-linux-musleabihf- \
        CFLAGS_EXTRA="-march=armv7-a -mfpu=neon -mfloat-abi=hard" LDFLAGS_EXTRA="-static" \
        STRIP=arm-buildroot-linux-musleabihf-strip \
        > "$LOGS/micropython-arm.log" 2>&1
    out=$SRC/ports/unix/build-arm/micropython
fi
echo "MicroPython $TAG: $out ($(stat -c %s "$out") bytes)"
