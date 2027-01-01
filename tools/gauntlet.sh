#!/usr/bin/env bash
# The gauntlet: every check a change must pass before it may merge (AGENTS.md).
# CI runs exactly this script, so a green local run predicts a green CI run.
#
#   tools/gauntlet.sh            the everyday stages (fmt clippy test arm wasm deny secrets)
#   tools/gauntlet.sh --emu      also boot the bare-metal probe on QEMU's i.MX6UL board;
#                                required for major changes (AGENTS.md)
#   tools/gauntlet.sh fmt test   run only the named stages
#
# GAUNTLET_STRICT=1 (set in CI): a missing tool fails the run instead of skipping the stage.
# Critical path: weakening or skipping a stage needs human review (CODEOWNERS).

set -uo pipefail
cd "$(dirname "$0")/.."

ARM=armv7-unknown-linux-musleabihf
STRICT=${GAUNTLET_STRICT:-0}
failed=()
skipped=()

say() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

# Exit code 3 means "skipped: tool missing". It must not collide with a real failure (cargo-deny
# exits 1 on a violation), or a failing check would pass as skipped.
SKIP=3

# need TOOL: a program on PATH, or a cargo subcommand ("cargo-deny" -> `cargo deny`).
need() {
    command -v "$1" >/dev/null 2>&1 && return 0
    case $1 in cargo-*) cargo "${1#cargo-}" --version >/dev/null 2>&1 && return 0 ;; esac
    if [ "$STRICT" = 1 ]; then
        echo "missing tool: $1 (strict mode)"
        return 2
    fi
    echo "SKIPPED: $1 not installed"
    return $SKIP
}

has_workspace() { [ -f Cargo.toml ]; }

stage_fmt() { has_workspace || return 0; cargo fmt --all --check; }

stage_clippy() { has_workspace || return 0; cargo clippy --workspace --all-targets --locked -- -D warnings; }

stage_test() { has_workspace || return 0; cargo test --workspace --locked; }

# Device build + the tests on emulated ARM (qemu-arm user mode, ADR-0010). The simulator is
# host-only.
stage_arm() {
    has_workspace || return 0
    need qemu-arm || return $?
    cargo test --workspace --locked --exclude prisme-sim --target "$ARM"
}

# The browser simulator (tools/websim) built for WebAssembly, linted: the host stages test its
# logic, this catches what only the wasm32 build sees (cfgs, code unused there). The site's
# build (pages.yml) links the .wasm itself.
stage_wasm() {
    has_workspace || return 0
    local wasm=wasm32-unknown-unknown
    if ! rustup target list --installed 2>/dev/null | grep -qx "$wasm"; then
        if [ "$STRICT" = 1 ]; then
            echo "missing Rust target: $wasm (strict mode)"
            return 2
        fi
        echo "SKIPPED: Rust target $wasm not installed (rustup target add $wasm)"
        return $SKIP
    fi
    cargo clippy --locked --target "$wasm" -p prisme-websim -- -D warnings
}

stage_deny() {
    has_workspace || return 0
    need cargo-deny || return $?
    cargo deny --locked check
}

# Boot the bare-metal probe on QEMU's i.MX6UL board (ADR-0007, ADR-0010 tier 2).
stage_emu() {
    [ -x tools/emu/boot-smoke.sh ] || return 0
    need qemu-system-arm || return $?
    tools/emu/boot-smoke.sh
}

# Cheap built-in scan for private keys and common cloud tokens. Excludes this script, which
# contains the patterns.
stage_secrets() {
    local hits
    hits=$(git grep -nIE \
        -e '-----BEGIN ((RSA|EC|DSA|OPENSSH|PGP) )?PRIVATE KEY' \
        -e 'AKIA[0-9A-Z]{16}' \
        -e 'gh[pousr]_[A-Za-z0-9]{36}' \
        -e 'xox[baprs]-[A-Za-z0-9-]{10,}' \
        -- . ':!tools/gauntlet.sh' 2>/dev/null)
    if [ -n "$hits" ]; then
        echo "possible secrets committed:"
        echo "$hits"
        return 2
    fi
    echo "no secrets found"
}

all=(fmt clippy test arm wasm deny secrets)
stages=()
emu=0
for a in "$@"; do
    case $a in
        --emu) emu=1 ;;
        *) stages+=("$a") ;;
    esac
done
[ ${#stages[@]} -eq 0 ] && stages=("${all[@]}")
# --emu adds the emulator boot after the ARM tests.
if [ $emu = 1 ] && [[ " ${stages[*]} " != *" emu "* ]]; then
    stages+=(emu)
fi

for s in "${stages[@]}"; do
    if ! declare -F "stage_$s" >/dev/null; then
        echo "unknown stage: $s (stages: ${all[*]} emu)"
        exit 2
    fi
    say "$s"
    "stage_$s"
    rc=$?
    if [ $rc -eq $SKIP ]; then
        skipped+=("$s")
    elif [ $rc -ne 0 ]; then
        failed+=("$s")
    fi
done

say "result"
[ ${#skipped[@]} -gt 0 ] && echo "skipped (tool missing): ${skipped[*]}"
if [ ${#failed[@]} -gt 0 ]; then
    echo "FAILED: ${failed[*]}"
    exit 1
fi
echo "gauntlet passed: ${stages[*]}"
