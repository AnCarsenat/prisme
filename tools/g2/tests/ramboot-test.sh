#!/usr/bin/env bash
# ramboot.sh refuses a kit that fails the safety check, before touching any USB device; its
# --dry-run on the good kit prints the plan and stops. Needs a built kit (tools/image/build.sh g2);
# touches no USB device (every run here is --dry-run or refused before the USB step).
#
#   tools/g2/tests/ramboot-test.sh [KIT_DIR]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
KIT=${1:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2/kit}
RB=$ROOT/tools/g2/ramboot/ramboot.sh
[ -f "$KIT/SHA256SUMS" ] || { echo "no kit at $KIT (tools/image/build.sh g2)"; exit 2; }
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
expect() { # expect NAME WANT_STATUS NEEDLE -- command...
    local name=$1 want=$2 needle=$3; shift 4
    local out st
    out=$("$@" < /dev/null 2>&1); st=$?
    if [ "$st" = "$want" ] && grep -qF -- "$needle" <<<"$out" && ! grep -q '== 4\.' <<<"$out"; then
        echo "ok    $name"
    else
        echo "FAIL  $name (status $st, want $want, looking for: $needle)"; echo "$out" | tail -15
        fails=$((fails + 1))
    fi
}
mk() { rm -rf "$T/$1"; cp -r "$KIT" "$T/$1"; }
reseal() { (cd "$T/$1" && rm -f SHA256SUMS && sha256sum -- * > SHA256SUMS); }

expect "good kit, --dry-run: plan, no USB" 0 "--dry-run: stopping here" -- "$RB" --dry-run --kit "$KIT"

mk tampered; echo "# changed" >> "$T/tampered/ramboot.uu"
expect "file changed after the build: refused" 1 "refusing" -- "$RB" --dry-run --kit "$T/tampered"

for line in "FB: ucmd nand erase.chip" "FB: ucmd fuse prog -y 0 5 0x2" "FB: flash -raw2sparse all rootfs.cpio.uboot" "SDP: write -f zImage -addr 0x8f000000"; do
    mk bad; sed -i "/^SDP: jump/i $line" "$T/bad/ramboot.uu"; reseal bad
    expect "uuu line '$line': refused" 1 "refusing" -- "$RB" --dry-run --kit "$T/bad"
done

mk cfg; echo CONFIG_CMD_NAND=y >> "$T/cfg/u-boot.config"; reseal cfg
expect "U-Boot with CMD_NAND: refused" 1 "CONFIG_CMD_NAND=y is forbidden" -- "$RB" --dry-run --kit "$T/cfg"

mk kcfg; echo "CONFIG_MTD_NAND_GPMI_NAND=y" >> "$T/kcfg/linux.config"; reseal kcfg
expect "kernel with GPMI NAND: refused" 1 "CONFIG_MTD_NAND_GPMI_NAND=y is forbidden" -- "$RB" --dry-run --kit "$T/kcfg"

mk panel; echo "CONFIG_DRM_PANEL_ILITEK_IL9322=y" >> "$T/panel/linux.config"; reseal panel
expect "kernel with mainline's ILI9322 driver: refused" 1 "CONFIG_DRM_PANEL_ILITEK_IL9322=y is forbidden" -- "$RB" --dry-run --kit "$T/panel"

# The NAND backup kit's tree dropped into the RAM-boot kit: the kit is then held to the backup
# kit's rules, which it fails (no read-only patch, no checked root filesystem...): refused.
BKIT=${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2-backup/kit
if [ -f "$BKIT/imx6ull-hp-prime-g2-backup.dtb" ]; then
    mk mixed; cp "$BKIT/imx6ull-hp-prime-g2-backup.dtb" "$T/mixed/"; reseal mixed
    expect "RAM-boot kit with the backup kit's NAND tree added: refused" 1 "one tree per kit" -- "$RB" --dry-run --kit "$T/mixed"
fi

# console.py: a bare LF is shown as CR LF, a CR LF stays as it is, across chunk boundaries.
expect "console.py: lone LF shown as CR LF" 0 "ok" -- python3 -B -c "
import importlib.util, sys
spec = importlib.util.spec_from_file_location('console', '$ROOT/tools/g2/ramboot/console.py')
c = importlib.util.module_from_spec(spec); spec.loader.exec_module(c)
a, p = c.crlf(b'one\ntwo\r\nthree\r', 0x0D)
b, p = c.crlf(b'\nfour\n', p)
assert a + b == b'one\r\ntwo\r\nthree\r\nfour\r\n', a + b
print('ok')"

if command -v dtc >/dev/null; then
    mk dtb
    dtc -q -I dtb -O dts "$KIT/imx6ull-hp-prime-g2.dtb" |
        awk '/nand-controller@1806000 \{/{f=1} f && /status = "disabled";/{sub(/disabled/,"okay"); f=0} {print}' |
        dtc -q -I dts -O dtb -o "$T/dtb/imx6ull-hp-prime-g2.dtb"
    reseal dtb
    expect "device tree with the NAND controller enabled: refused" 1 "is enabled" -- "$RB" --dry-run --kit "$T/dtb"
fi
[ "$fails" = 0 ] && echo "ramboot-test: all passed" || { echo "ramboot-test: $fails failed"; exit 1; }
