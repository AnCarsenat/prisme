#!/usr/bin/env bash
# Build Giac 2.1.0 for this computer (the simulator's CAS), into ~/.cache/prisme/giac.
# The download is checked against a pinned SHA-256 before anything is unpacked or run.
#
#   tools/giac/build-host.sh
#   PRISME_GIAC_DIR=~/.cache/prisme/giac/install cargo run -p prisme-sim --features giac
#
# Needs a C++ compiler, make, GMP and MPFR headers. Takes about 10-20 minutes.
set -euo pipefail

URL=https://www-fourier.univ-grenoble-alpes.fr/~parisse/giac/giac_stable.tgz
SHA256=a392ec533115de8773489f10297b3e6c8b30bc96ab4603846ae099660e491620
DIR=${PRISME_GIAC_CACHE:-$HOME/.cache/prisme/giac}
mkdir -p "$DIR"
cd "$DIR"

if ! echo "$SHA256  giac_stable.tgz" | sha256sum -c --quiet 2>/dev/null; then
    echo "downloading Giac..."
    curl -fsSL --proto '=https' -C - -o giac_stable.tgz "$URL" || curl -fsSL --proto '=https' -o giac_stable.tgz "$URL"
fi
if ! echo "$SHA256  giac_stable.tgz" | sha256sum -c --quiet; then
    echo "giac_stable.tgz does not match the pinned SHA-256: refusing to build it." >&2
    echo "(Upstream may have published a new release: check it, then update SHA256 here.)" >&2
    exit 1
fi

rm -rf giac-2.1.0
tar xzf giac_stable.tgz
cd giac-2.1.0
# Only the library: no GUI, no optional extras.
./configure --prefix="$DIR/install" --disable-gui --disable-fltk --disable-ao --disable-ecm \
    --disable-pari --disable-ntl --disable-cocoa --disable-gsl --disable-lapack --disable-png \
    --disable-samplerate --disable-curl --disable-glpk --disable-nauty --disable-micropy \
    --disable-quickjs --enable-static --disable-shared CXXFLAGS="-O2 -fPIC" > "$DIR/configure.log"
make -j"$(nproc)" -C src libgiac.la > "$DIR/make.log"
make -C src install > "$DIR/install.log"
echo "Giac installed in $DIR/install"
echo "Run: PRISME_GIAC_DIR=$DIR/install cargo run -p prisme-sim --features giac"
