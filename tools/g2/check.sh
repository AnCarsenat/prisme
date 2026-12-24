#!/usr/bin/env bash
# The safety check of an HP Prime G2 RAM-boot kit (milestone 1). Exit 0 only if every check
# passes; tools/image/build.sh g2 deletes a kit that fails, tools/g2/ramboot/ramboot.sh refuses it.
#
#   tools/g2/check.sh KIT_DIR        (default: ~/.cache/prisme/image/out-g2/kit)
#
# 1. Integrity: every file matches the kit's SHA256SUMS (written when the kit was built).
# 2. The rules, on the built files (prisme-g2-check, tools/g2/check/src/lib.rs): no NAND,
#    fuse or PMIC write path in the device trees, the kernel and U-Boot configurations, the
#    ROM's DCD, or the uuu script; a sane RAM layout.
# 3. A second opinion on the Linux device tree with dtc, if installed: decompiled, the NAND
#    controller must read status = "disabled".
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
KIT=${1:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-g2/kit}
fail() { echo "G2 kit check: $*" >&2; echo "This kit must not be used." >&2; exit 1; }

[ -d "$KIT" ] || fail "no kit at $KIT (build it: tools/image/build.sh g2)"
[ -f "$KIT/SHA256SUMS" ] || fail "$KIT has no SHA256SUMS"
echo "== integrity (SHA256SUMS)"
(cd "$KIT" && sha256sum --quiet --strict -c SHA256SUMS) || fail "a file does not match SHA256SUMS"
# Every file of the kit must be listed (nothing slipped in afterwards).
for f in "$KIT"/*; do
    b=$(basename "$f")
    [ "$b" = SHA256SUMS ] && continue
    grep -q "  $b\$" "$KIT/SHA256SUMS" || fail "$b is not listed in SHA256SUMS"
done
echo "  ok    every file matches SHA256SUMS"

echo "== safety rules (prisme-g2-check)"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-check) ||
    fail "could not build prisme-g2-check"
"$ROOT/target/release/prisme-g2-check" "$KIT" || fail "a safety rule failed (above)"

if command -v dtc >/dev/null; then
    echo "== second opinion (dtc)"
    dts=$(dtc -q -I dtb -O dts "$KIT/imx6ull-hp-prime-g2.dtb") || fail "dtc cannot read the Linux DTB"
    gpmi=$(printf '%s\n' "$dts" | awk '/nand-controller@1806000 \{/{f=1;d=0} f{d+=gsub(/\{/,"{");d-=gsub(/\}/,"}"); print; if(d==0 && /\}/)exit}')
    printf '%s\n' "$gpmi" | grep -q 'status = "disabled";' || fail "dtc: the NAND controller is not disabled"
    ! printf '%s\n' "$dts" | grep -q 'nand-on-flash-bbt' || fail "dtc: nand-on-flash-bbt present"
    echo "  ok    dtc: nand-controller@1806000 status = \"disabled\", no nand-on-flash-bbt"
fi
echo "G2 kit check passed: $KIT"
