#!/usr/bin/env bash
# Cross-build Giac 2.1.0 (with GMP and MPFR) for the calculator: ARMv7, musl, static.
# Everything goes to ~/.cache/prisme; nothing is installed on the system.
#
#   tools/giac/build-arm.sh
#   tools/giac/arm-env.sh cargo test -p prisme-cas --features giac --target armv7-unknown-linux-musleabihf
#
# Downloads, each checked against a pinned SHA-256 before use:
# - Bootlin's armv7-eabihf musl toolchain (GCC 15.3), prebuilt by toolchains.bootlin.com;
# - GMP 6.3.0 and MPFR 4.2.2 from ftp.gnu.org (GNU signatures checked when the hashes were pinned);
# - Giac 2.1.0, shared with build-host.sh.
set -euo pipefail

CACHE=${PRISME_CACHE:-$HOME/.cache/prisme}
TC_NAME=armv7-eabihf--musl--stable-2026.08-1
TC_URL=https://toolchains.bootlin.com/downloads/releases/toolchains/armv7-eabihf/tarballs/$TC_NAME.tar.xz
TC_SHA=9147bafae4aa272321a3c6440d04d83b7e23411b2d344f875541d84c4444ba9b
GMP_URL=https://ftp.gnu.org/gnu/gmp/gmp-6.3.0.tar.xz
GMP_SHA=a3c2b80201b89e68616f4ad30bc66aee4927c3ce50e33929ca819d5c43538898
MPFR_URL=https://ftp.gnu.org/gnu/mpfr/mpfr-4.2.2.tar.xz
MPFR_SHA=b67ba0383ef7e8a8563734e2e889ef5ec3c3b898a01d00fa0a6869ad81c6ce01
GIAC_URL=https://www-fourier.univ-grenoble-alpes.fr/~parisse/giac/giac_stable.tgz
GIAC_SHA=a392ec533115de8773489f10297b3e6c8b30bc96ab4603846ae099660e491620

HOST=arm-buildroot-linux-musleabihf
TC=$CACHE/armtc/$TC_NAME
OUT=$CACHE/giac-arm
PREFIX=$OUT/install
JOBS=$(nproc)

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

mkdir -p "$CACHE/armtc" "$OUT/src" "$PREFIX"
(cd "$CACHE/armtc" && fetch "$TC_URL" "$TC_NAME.tar.xz" "$TC_SHA" && { [ -d "$TC_NAME" ] || tar xJf "$TC_NAME.tar.xz"; })
cd "$OUT/src"
fetch "$GMP_URL" gmp-6.3.0.tar.xz "$GMP_SHA"
fetch "$MPFR_URL" mpfr-4.2.2.tar.xz "$MPFR_SHA"
fetch "$GIAC_URL" giac_stable.tgz "$GIAC_SHA"

export PATH=$TC/bin:$PATH
export CC=$HOST-gcc CXX=$HOST-g++ AR=$HOST-ar RANLIB=$HOST-ranlib
FLAGS="-O2 -fPIC -march=armv7-a -mfpu=neon -mfloat-abi=hard"
# GCC 15 defaults to C23, which GMP 6.3.0's configure tests do not compile under.
CFLAGS_C="$FLAGS -std=gnu17"

if [ ! -f "$PREFIX/lib/libgmp.a" ]; then
echo "GMP..."
rm -rf gmp-6.3.0 && tar xJf gmp-6.3.0.tar.xz && cd gmp-6.3.0
./configure --host=$HOST --prefix="$PREFIX" --enable-cxx --enable-static --disable-shared \
    CFLAGS="$CFLAGS_C" CXXFLAGS="$FLAGS" > "$OUT/gmp.log" 2>&1
make -j"$JOBS" >> "$OUT/gmp.log" 2>&1 && make install >> "$OUT/gmp.log" 2>&1
cd ..
fi

if [ ! -f "$PREFIX/lib/libmpfr.a" ]; then
echo "MPFR..."
rm -rf mpfr-4.2.2 && tar xJf mpfr-4.2.2.tar.xz && cd mpfr-4.2.2
./configure --host=$HOST --prefix="$PREFIX" --with-gmp="$PREFIX" --enable-static --disable-shared \
    CFLAGS="$CFLAGS_C" > "$OUT/mpfr.log" 2>&1
make -j"$JOBS" >> "$OUT/mpfr.log" 2>&1 && make install >> "$OUT/mpfr.log" 2>&1
cd ..
fi

echo "Giac (10-20 minutes)..."
rm -rf giac-2.1.0 && tar xzf giac_stable.tgz && cd giac-2.1.0
# Giac's config.sub (older) does not know musl targets: use the one MPFR 4.2.2 ships.
rm -rf ../mpfr-sub && mkdir ../mpfr-sub && tar xJf ../mpfr-4.2.2.tar.xz -C ../mpfr-sub mpfr-4.2.2/config.sub
cp ../mpfr-sub/mpfr-4.2.2/config.sub config/config.sub
# NUMA thread pinning (cocoa.cc) uses glibc-only pthread_attr_setaffinity_np; musl has none,
# and the calculator has one core. Keep that block for glibc only.
sed -i 's/^#if defined __linux__ && defined HAVE_LIBPTHREAD && !defined EMCC/#if defined __GLIBC__ \&\& defined __linux__ \&\& defined HAVE_LIBPTHREAD \&\& !defined EMCC/' src/cocoa.cc
grep -q '^#if defined __GLIBC__ && defined __linux__ && defined HAVE_LIBPTHREAD' src/cocoa.cc
./configure --host=$HOST --prefix="$PREFIX" --enable-static --disable-shared \
    --disable-gui --disable-fltk --disable-ao --disable-ecm --disable-pari --disable-ntl \
    --disable-cocoa --disable-gsl --disable-lapack --disable-png --disable-samplerate \
    --disable-curl --disable-glpk --disable-nauty --disable-micropy --disable-quickjs \
    CPPFLAGS="-I$PREFIX/include" LDFLAGS="-L$PREFIX/lib" CXXFLAGS="$FLAGS" CFLAGS="$CFLAGS_C" \
    > "$OUT/giac-configure.log" 2>&1
make -j"$JOBS" -C src libgiac.la > "$OUT/giac-make.log" 2>&1
make -C src install > "$OUT/giac-install.log" 2>&1
echo "Giac for ARM installed in $PREFIX"
