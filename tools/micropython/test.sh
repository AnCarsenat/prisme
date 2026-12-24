#!/usr/bin/env bash
# Run Pr1sme's Python tests on MicroPython, the calculator's interpreter (ADR-0015), instead of
# the desktop's python3 that the gauntlet uses. Builds MicroPython first if needed (build.sh).
#
#   tools/micropython/test.sh            # the host build (ports/unix/build-standard)
#   tools/micropython/test.sh --arm      # the calculator's build, run under qemu-arm
#
# Extra arguments go to cargo test, e.g. tools/micropython/test.sh -- --nocapture.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SRC=${PRISME_CACHE:-$HOME/.cache/prisme}/micropython

arm=0
if [ "${1:-}" = "--arm" ]; then
    arm=1
    shift
fi

if [ $arm = 0 ]; then
    "$ROOT/tools/micropython/build.sh"
    mpy=$SRC/ports/unix/build-standard/micropython
else
    "$ROOT/tools/micropython/build.sh" --arm
    command -v qemu-arm > /dev/null || { echo "--arm needs qemu-arm" >&2; exit 1; }
    # process.rs picks the interpreter by name ("micropython" gets MicroPython's arguments).
    mpy=$(mktemp -d)/micropython
    trap 'rm -rf "$(dirname "$mpy")"' EXIT
    printf '#!/bin/sh\nexec qemu-arm %q "$@"\n' "$SRC/ports/unix/build-arm/micropython" > "$mpy"
    chmod +x "$mpy"
    # Scripts with files run under Landlock (crates/python/src/sandbox.rs): let qemu-arm read
    # the ARM build, and /proc, which it uses.
    export PRISME_PYTHON_PATHS=$SRC/ports/unix/build-arm:/proc
fi

# A wrong path would quietly fall back to python3: make sure it is MicroPython.
[ "$("$mpy" -c 'import sys; print(sys.implementation.name)')" = micropython ] || {
    echo "$mpy is not a working MicroPython" >&2
    exit 1
}

cd "$ROOT"
PRISME_PYTHON=$mpy cargo test --no-fail-fast \
    -p prisme-python -p prisme-python-app -p prisme-program -p prisme-launcher "$@"
