#!/usr/bin/env bash
# Build NXP's uuu (mfgtools, BSD-3-Clause) from its official source into ~/.cache/prisme/uuu.
# No sudo, nothing installed on the system. uuu speaks the i.MX ROM's Serial Download Protocol;
# ramboot.sh uses it ONLY to load files into RAM and jump (see ramboot.uu).
#
# Pinned: the release tag AND its commit (a moved tag is refused), and tinyxml2 (zlib licence)
# at the commit uuu's own submodule records. Needs: git, cmake, a C++ compiler, pkg-config,
# libusb-1.0, libzstd, bzip2, zlib, openssl (development files).
set -euo pipefail
CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
U=$CACHE/uuu
UUU_TAG=uuu_1.5.243
UUU_COMMIT=230f1b150eb7f9ea906a0138c0e28240a8e2df8f
TINYXML2_COMMIT=e05956094c27117f989d22f25b75633123d72a83
JOBS=${PRISME_JOBS:-4}
BIN=$U/install/bin/uuu

if [ -x "$BIN" ] && [ "$(cat "$U/install/VERSION" 2>/dev/null)" = "$UUU_COMMIT" ]; then
    echo "$BIN"
    exit 0
fi
mkdir -p "$U"
cd "$U"

# checkout DIR URL COMMIT [TAG]: a shallow fetch of exactly that commit, verified.
checkout() {
    local dir=$1 url=$2 commit=$3 tag=${4:-}
    if [ ! -d "$dir/.git" ]; then
        git init -q "$dir"
        git -C "$dir" remote add origin "$url"
    fi
    if [ -n "$tag" ]; then
        git -C "$dir" fetch -q --depth 1 origin "refs/tags/$tag:refs/tags/$tag"
        [ "$(git -C "$dir" rev-parse "refs/tags/$tag^{commit}")" = "$commit" ] ||
            { echo "$url: tag $tag is not commit $commit: refusing." >&2; exit 1; }
    else
        git -C "$dir" fetch -q --depth 1 origin "$commit"
    fi
    git -C "$dir" -c advice.detachedHead=false checkout -q --force "$commit"
    [ "$(git -C "$dir" rev-parse HEAD)" = "$commit" ] || { echo "$dir: not at $commit" >&2; exit 1; }
}

echo "== uuu $UUU_TAG ($UUU_COMMIT), from https://github.com/nxp-imx/mfgtools" >&2
rm -rf src && checkout src https://github.com/nxp-imx/mfgtools.git "$UUU_COMMIT" "$UUU_TAG"
[ "$(git -C src ls-tree HEAD tinyxml2 | awk '{print $3}')" = "$TINYXML2_COMMIT" ] ||
    { echo "uuu's tinyxml2 submodule is not at the pinned commit: refusing." >&2; exit 1; }

echo "== tinyxml2 $TINYXML2_COMMIT (uuu's submodule), from https://github.com/leethomason/tinyxml2" >&2
rm -rf tinyxml2 && checkout tinyxml2 https://github.com/leethomason/tinyxml2.git "$TINYXML2_COMMIT"
cmake -S tinyxml2 -B build-tinyxml2 -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -Dtinyxml2_BUILD_TESTING=OFF -DCMAKE_INSTALL_PREFIX="$U/deps" -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_POSITION_INDEPENDENT_CODE=ON > build-tinyxml2.log 2>&1
cmake --build build-tinyxml2 -j"$JOBS" >> build-tinyxml2.log 2>&1
cmake --install build-tinyxml2 >> build-tinyxml2.log 2>&1

rm -rf build-uuu
PKG_CONFIG_PATH="$U/deps/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" \
    cmake -S src -B build-uuu -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$U/install" \
    -DCMAKE_PREFIX_PATH="$U/deps" > build-uuu.log 2>&1
cmake --build build-uuu -j"$JOBS" >> build-uuu.log 2>&1
mkdir -p "$U/install/bin"
cp build-uuu/uuu/uuu "$BIN"
echo "$UUU_COMMIT" > "$U/install/VERSION"
echo "$BIN"
