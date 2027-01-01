#!/usr/bin/env bash
# Build the browser simulator into a folder the page loads it from (tools/websim/README.md):
#   prisme_websim.js, prisme_websim_bg.wasm   (wasm-bindgen's output for `--target web`)
#
#   tools/websim/build.sh OUT_DIR
#   WASM_BINDGEN=/path/to/wasm-bindgen tools/websim/build.sh OUT_DIR
#
# Needs the wasm32-unknown-unknown Rust target (`rustup target add wasm32-unknown-unknown`).
# wasm-bindgen: $WASM_BINDGEN, else `wasm-bindgen` on PATH if it is the pinned version, else the
# pinned release is downloaded into target/websim/tools and checked against its SHA-256 before
# it is run. Its version must be exactly the `wasm-bindgen` crate's (tools/websim/Cargo.toml).
# Nothing is installed on the system.
set -euo pipefail
shopt -s inherit_errexit
[ $# -eq 1 ] || { echo "usage: $0 OUT_DIR" >&2; exit 2; }
out=$(realpath -m "$1")
cd "$(dirname "$0")/../.."

WASM_BINDGEN_VERSION=0.2.130
WASM_BINDGEN_TARGET=x86_64-unknown-linux-musl
# From the release's asset digest (GitHub API), checked against the downloaded file.
WASM_BINDGEN_SHA256=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f
TARGET=wasm32-unknown-unknown
TOOLS=target/websim/tools

if ! grep -q "^wasm-bindgen = { version = \"=$WASM_BINDGEN_VERSION\"" tools/websim/Cargo.toml; then
    echo "tools/websim/Cargo.toml and build.sh pin different wasm-bindgen versions" >&2
    exit 1
fi

find_wasm_bindgen() {
    if [ -n "${WASM_BINDGEN:-}" ]; then
        echo "$WASM_BINDGEN"
        return
    fi
    if command -v wasm-bindgen >/dev/null 2>&1 && [ "$(wasm-bindgen --version)" = "wasm-bindgen $WASM_BINDGEN_VERSION" ]; then
        command -v wasm-bindgen
        return
    fi
    local name=wasm-bindgen-$WASM_BINDGEN_VERSION-$WASM_BINDGEN_TARGET
    local dir=$TOOLS/$name
    if [ ! -x "$dir/wasm-bindgen" ]; then
        if [ "$(uname -s)-$(uname -m)" != Linux-x86_64 ]; then
            echo "no pinned wasm-bindgen for $(uname -s)-$(uname -m): install wasm-bindgen-cli $WASM_BINDGEN_VERSION and set WASM_BINDGEN" >&2
            exit 1
        fi
        local tmp
        tmp=$(mktemp -d)
        local tgz=$tmp/wasm-bindgen.tar.gz
        curl --proto '=https' --tlsv1.2 -fsSL -o "$tgz" \
            "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$WASM_BINDGEN_VERSION/$name.tar.gz" >&2
        if ! echo "$WASM_BINDGEN_SHA256  $tgz" | sha256sum -c --quiet - >&2; then
            echo "wasm-bindgen download: SHA-256 mismatch, refusing to run it" >&2
            rm -rf "$tmp"
            exit 1
        fi
        mkdir -p "$TOOLS"
        tar -xzf "$tgz" -C "$TOOLS" "$name/wasm-bindgen"
        rm -rf "$tmp"
    fi
    echo "$dir/wasm-bindgen"
}

if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed | grep -qx "$TARGET"; then
    echo "the $TARGET Rust target is missing: rustup target add $TARGET" >&2
    exit 1
fi

wasm_bindgen=$(find_wasm_bindgen)
echo "wasm-bindgen: $wasm_bindgen ($("$wasm_bindgen" --version))"

cargo build --locked --release --target "$TARGET" -p prisme-websim
mkdir -p "$out"
"$wasm_bindgen" --target web --no-typescript --out-dir "$out" "target/$TARGET/release/prisme_websim.wasm"
echo "websim built: $out ($(du -h "$out/prisme_websim_bg.wasm" | cut -f1) wasm)"
