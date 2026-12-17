#!/usr/bin/env bash
# Emulator boot smoke test (ADR-0007, ADR-0010 tier 2).
# Builds the bare-metal boot probe and boots it on QEMU's mcimx6ul-evk (i.MX6UL, Cortex-A7, the
# HP Prime G2's SoC family). Passes only if the probe prints its banner and QEMU exits by itself.
set -euo pipefail
cd "$(dirname "$0")/../.."

PROBE=payloads/baremetal/hello
ELF=$PROBE/target/armv7a-none-eabi/release/bootprobe
BANNER="PR1SME-BOOT-OK"

# Build from inside the probe: Cargo reads .cargo/config.toml (target, linker script) from the
# current directory, not from the manifest's folder.
(cd "$PROBE" && cargo build --quiet --release --locked)

set +e
out=$(timeout 20 qemu-system-arm -M mcimx6ul-evk -m 128M -nographic -monitor none -serial stdio \
    -semihosting-config enable=on,target=native -kernel "$ELF" 2>&1)
rc=$?
set -e

echo "$out"
if [ $rc -eq 124 ]; then
    echo "boot-smoke: FAILED: QEMU did not exit within 20 s (the probe hung)"
    exit 1
fi
if [ $rc -ne 0 ]; then
    echo "boot-smoke: FAILED: QEMU exited with $rc"
    exit 1
fi
if ! grep -q "$BANNER" <<<"$out"; then
    echo "boot-smoke: FAILED: no '$BANNER' on the serial console"
    exit 1
fi
echo "boot-smoke: ok (booted on mcimx6ul-evk)"
