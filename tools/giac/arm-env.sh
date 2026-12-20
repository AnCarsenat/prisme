#!/usr/bin/env bash
# Run a command with the environment for building Pr1sme with Giac for the calculator (ARMv7 musl):
#   tools/giac/arm-env.sh cargo test -p prisme-cas --features giac --target armv7-unknown-linux-musleabihf \
#       --target-dir target/arm-giac
# (its own target folder: the link settings differ from the everyday ARM build).
# Needs tools/giac/build-arm.sh first.
set -euo pipefail
CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
TC=$CACHE/armtc/armv7-eabihf--musl--stable-2026.08-1
SYSROOT=$TC/arm-buildroot-linux-musleabihf/sysroot
GCC_LIB=$(echo "$TC"/lib/gcc/arm-buildroot-linux-musleabihf/*)
export PATH=$TC/bin:$PATH
export PRISME_GIAC_DIR=$CACHE/giac-arm/install
export PRISME_GIAC_LINK_SEARCH=$SYSROOT/usr/lib:$SYSROOT/lib:$GCC_LIB
export CXX_armv7_unknown_linux_musleabihf=arm-buildroot-linux-musleabihf-g++
export CC_armv7_unknown_linux_musleabihf=arm-buildroot-linux-musleabihf-gcc
export AR_armv7_unknown_linux_musleabihf=arm-buildroot-linux-musleabihf-ar
export CXXFLAGS_armv7_unknown_linux_musleabihf="-march=armv7-a -mfpu=neon -mfloat-abi=hard"
# One unwinder for the whole program: Giac's C++ exceptions are thrown by GCC's libstdc++, and
# Rust's bundled LLVM libunwind cannot unwind them on ARM (aborts). So link with GCC, and give
# Rust GCC's unwinder (libgcc_eh) under the name it asks for, libunwind.
UNWIND=$CACHE/giac-arm/gcc-unwind
mkdir -p "$UNWIND"
ln -sf "$GCC_LIB/libgcc_eh.a" "$UNWIND/libunwind.a"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=arm-buildroot-linux-musleabihf-gcc
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_RUSTFLAGS="-C link-self-contained=no -L native=$UNWIND -C link-arg=-static -C link-arg=-lgcc"
exec "$@"
