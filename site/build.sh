#!/usr/bin/env bash
# Build the website into target/site/public (site/README.md):
#   /            the landing page (site/index.html, site/style.css, site/assets/)
#   /docs/       docs/*.md as an mdBook
#   /sim/        the browser simulator (site/sim/, and tools/websim built to WebAssembly)
# then check every link inside it.
#
#   site/build.sh           build and check
#   MDBOOK=/path/to/mdbook site/build.sh
#
# mdBook: $MDBOOK, else `mdbook` on PATH if it is the pinned version, else the pinned release is
# downloaded into target/site/tools and checked against its SHA-256 before it is run. Nothing is
# installed on the system.
#
# The simulator: tools/websim/build.sh (the wasm32-unknown-unknown Rust target, and the pinned
# wasm-bindgen, downloaded and checked the same way, or $WASM_BINDGEN).
set -euo pipefail
shopt -s inherit_errexit
cd "$(dirname "$0")/.."

MDBOOK_VERSION=v0.5.4
MDBOOK_TARGET=x86_64-unknown-linux-musl
# From the release's asset digest (GitHub API), checked against the downloaded file.
MDBOOK_SHA256=5222beabd3e37dc5be0d18ff99b79058469354db5c220153a1b92db5ba12be89

OUT=target/site
PUBLIC=$OUT/public

find_mdbook() {
    if [ -n "${MDBOOK:-}" ]; then
        echo "$MDBOOK"
        return
    fi
    if command -v mdbook >/dev/null 2>&1 && [ "$(mdbook --version)" = "mdbook ${MDBOOK_VERSION#v}" ]; then
        command -v mdbook
        return
    fi
    local dir=$OUT/tools/mdbook-$MDBOOK_VERSION
    if [ ! -x "$dir/mdbook" ]; then
        if [ "$(uname -s)-$(uname -m)" != Linux-x86_64 ]; then
            echo "no pinned mdBook for $(uname -s)-$(uname -m): install mdBook $MDBOOK_VERSION and set MDBOOK" >&2
            exit 1
        fi
        local tmp
        tmp=$(mktemp -d)
        local tgz=$tmp/mdbook.tar.gz
        curl --proto '=https' --tlsv1.2 -fsSL -o "$tgz" \
            "https://github.com/rust-lang/mdBook/releases/download/$MDBOOK_VERSION/mdbook-$MDBOOK_VERSION-$MDBOOK_TARGET.tar.gz" >&2
        if ! echo "$MDBOOK_SHA256  $tgz" | sha256sum -c --quiet - >&2; then
            echo "mdBook download: SHA-256 mismatch, refusing to run it" >&2
            rm -rf "$tmp"
            exit 1
        fi
        mkdir -p "$dir"
        tar -xzf "$tgz" -C "$dir" mdbook
        rm -rf "$tmp"
    fi
    echo "$dir/mdbook"
}

mdbook=$(find_mdbook)
echo "mdBook: $mdbook ($("$mdbook" --version))"

python3 -I site/stage.py . "$OUT/stage"
"$mdbook" build "$OUT/stage"

rm -rf "$PUBLIC"
mkdir -p "$PUBLIC"
cp site/index.html site/style.css "$PUBLIC/"
cp -r site/assets "$PUBLIC/assets"
cp -r "$OUT/stage/book" "$PUBLIC/docs"
mkdir -p "$PUBLIC/sim"
cp site/sim/index.html site/sim/sim.css site/sim/sim.js "$PUBLIC/sim/"
tools/websim/build.sh "$PUBLIC/sim/pkg"

python3 -I site/check_links.py "$PUBLIC" /prisme/
echo "site built: $PUBLIC"
