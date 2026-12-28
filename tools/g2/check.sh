#!/usr/bin/env bash
# The safety check of an HP Prime G2 kit: the RAM-boot kit (milestone 1) or the read-only NAND
# backup kit (tools/g2/backup, phase 1: the kit with imx6ull-hp-prime-g2-backup.dtb). Exit 0 only
# if every check passes; tools/image/build.sh deletes a kit that fails, tools/g2/ramboot/ramboot.sh
# and tools/g2/backup/backup.sh refuse it.
#
#   tools/g2/check.sh KIT_DIR        (default: ~/.cache/prisme/image/out-g2/kit)
#
# 1. Integrity: every file matches the kit's SHA256SUMS (written when the kit was built).
# 2. The rules, on the built files (prisme-g2-check, tools/g2/check/src/lib.rs): no NAND,
#    fuse or PMIC write path in the device trees, the kernel and U-Boot configurations, the
#    ROM's DCD, or the uuu script; a sane RAM layout.
#    The backup kit: its own rules for the NAND (enabled in its tree only, one read-only
#    partition, the kernel's CONFIG_PR1SME_NAND_READONLY and its patch, no UBI/UBIFS/JFFS2,
#    no NAND writing tool in the root filesystem, unpacked here for the check); every other
#    rule is the RAM-boot kit's.
# 3. A second opinion on the Linux device tree with dtc, if installed: decompiled, the NAND
#    controller must read status = "disabled" (the backup kit: "okay", with read-only).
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

DTB=imx6ull-hp-prime-g2.dtb
ARGS=()
if [ -f "$KIT/imx6ull-hp-prime-g2-backup.dtb" ]; then
    DTB=imx6ull-hp-prime-g2-backup.dtb
    echo "== the NAND backup kit (read-only): unpacking its root filesystem for the check"
    T=$(mktemp -d)
    trap 'rm -rf "$T"' EXIT
    # rootfs.cpio.uboot: a 64-byte U-Boot header (its CRC checked by prisme-g2-check), then gzip.
    tail -c +65 "$KIT/rootfs.cpio.uboot" | gzip -dc > "$T/rootfs.cpio" || fail "cannot unpack rootfs.cpio.uboot"
    ARGS=(--rootfs-cpio "$T/rootfs.cpio")
fi
echo "== safety rules (prisme-g2-check)"
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-check) ||
    fail "could not build prisme-g2-check"
"$ROOT/target/release/prisme-g2-check" "$KIT" "${ARGS[@]}" || fail "a safety rule failed (above)"

if command -v dtc >/dev/null; then
    echo "== second opinion (dtc)"
    dts=$(dtc -q -I dtb -O dts "$KIT/$DTB") || fail "dtc cannot read the Linux DTB"
    gpmi=$(printf '%s\n' "$dts" | awk '/nand-controller@1806000 \{/{f=1;d=0} f{d+=gsub(/\{/,"{");d-=gsub(/\}/,"}"); print; if(d==0 && /\}/)exit}')
    ! printf '%s\n' "$dts" | grep -q 'nand-on-flash-bbt' || fail "dtc: nand-on-flash-bbt present"
    if [ "$DTB" = imx6ull-hp-prime-g2.dtb ]; then
        printf '%s\n' "$gpmi" | grep -q 'status = "disabled";' || fail "dtc: the NAND controller is not disabled"
        echo "  ok    dtc: nand-controller@1806000 status = \"disabled\", no nand-on-flash-bbt"
    else
        printf '%s\n' "$gpmi" | grep -q 'status = "okay";' || fail "dtc: the backup kit's NAND controller is not enabled"
        [ "$(printf '%s\n' "$gpmi" | grep -c 'read-only;')" = 1 ] || fail "dtc: the NAND partition is not read-only"
        [ "$(printf '%s\n' "$gpmi" | grep -c 'reg = <')" = 2 ] || fail "dtc: the NAND controller has more than one partition"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", one read-only partition, no nand-on-flash-bbt"
    fi
fi
echo "G2 kit check passed: $KIT"
