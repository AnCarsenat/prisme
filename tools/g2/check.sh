#!/usr/bin/env bash
# The safety check of an HP Prime G2 kit: the RAM-boot kit (milestone 1), the read-only NAND
# backup kit (tools/g2/backup, phase 1: the kit with imx6ull-hp-prime-g2-backup.dtb) or the NAND
# restore kit (phase 3, writes block 3 only: the kit with imx6ull-hp-prime-g2-restore.dtb) or the
# NAND install kit (phase 4a, writes blocks 0..3 only). Exit 0 only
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
#    The restore kit: the backup kit's rules, but a second partition, block 3 alone, writeable,
#    and the kernel's CONFIG_PR1SME_NAND_WRITE_WINDOW = 3..3 with its patch instead of the
#    read-only one; pr1sme-nandrestore the only NAND writing tool.
#    The install kit (phase 4a, the kit with imx6ull-hp-prime-g2-install.dtb): as the restore kit,
#    but the second partition is blocks 0..3, the window 0..3 (the window patch plus the install
#    patch that changes its bounds only), pr1sme-nandinstall the only NAND writing tool.
#    The HP restore kit (the kit with imx6ull-hp-prime-g2-hprestore.dtb): as the install kit, but
#    the second partition is blocks 4..4095, the window 4..4095 (the window patch plus the hprestore
#    patch: its bounds, and a bad block never erased), pr1sme-hprestore the only NAND writing tool.
#    The Pr1sme install kit (imx6ull-hp-prime-g2-osinstall.dtb): the same with blocks 12..4095 and
#    pr1sme-osinstall.
#    The G2 kit with Pr1sme's storage (imx6ull-hp-prime-g2-nand.dtb beside the RAM boot's tree):
#    the RAM-boot kit's rules for the RAM boot (its tree's NAND disabled, ramboot.uu loading it
#    alone), and for the NAND boot one partition, blocks 512..4095, the kernel's window 512..4095
#    (the window patch plus the storage patch: ECC writes, erases and bad-block marks there only),
#    UBI and UBIFS without fastmap, BusyBox's ubiattach and ubimkvol the only UBI tools, the
#    storage script attaching after a NAND boot only (root filesystem unpacked here).
# 3. The keypad scan patch in the kernel: its three device-tree property names in the decompressed
#    zImage (the values: prisme-g2-check, on the tree).
# 4. A second opinion on the Linux device tree with dtc, if installed: decompiled, the NAND
#    controller must read status = "disabled" (the backup kit: "okay", with read-only; the
#    restore kit: "okay", two partitions, only block 3's not read-only).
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
if [ -f "$KIT/imx6ull-hp-prime-g2-osinstall.dtb" ] || [ -f "$KIT/imx6ull-hp-prime-g2-hprestore.dtb" ] || [ -f "$KIT/imx6ull-hp-prime-g2-install.dtb" ] ||
   [ -f "$KIT/imx6ull-hp-prime-g2-restore.dtb" ] || [ -f "$KIT/imx6ull-hp-prime-g2-backup.dtb" ] ||
   [ -f "$KIT/imx6ull-hp-prime-g2-nand.dtb" ]; then
    if [ -f "$KIT/imx6ull-hp-prime-g2-osinstall.dtb" ]; then
        DTB=imx6ull-hp-prime-g2-osinstall.dtb
        echo "== the Pr1sme install kit (writes blocks 12..4095 only): unpacking its root filesystem for the check"
    elif [ -f "$KIT/imx6ull-hp-prime-g2-hprestore.dtb" ]; then
        DTB=imx6ull-hp-prime-g2-hprestore.dtb
        echo "== the HP restore kit (writes blocks 4..4095 only): unpacking its root filesystem for the check"
    elif [ -f "$KIT/imx6ull-hp-prime-g2-install.dtb" ]; then
        DTB=imx6ull-hp-prime-g2-install.dtb
        echo "== the NAND install kit (writes blocks 0..3 only): unpacking its root filesystem for the check"
    elif [ -f "$KIT/imx6ull-hp-prime-g2-restore.dtb" ]; then
        DTB=imx6ull-hp-prime-g2-restore.dtb
        echo "== the NAND restore kit (writes block 3 only): unpacking its root filesystem for the check"
    elif [ -f "$KIT/imx6ull-hp-prime-g2-backup.dtb" ]; then
        DTB=imx6ull-hp-prime-g2-backup.dtb
        echo "== the NAND backup kit (read-only): unpacking its root filesystem for the check"
    else
        echo "== the G2 kit (RAM boot without NAND; NAND boot with Pr1sme's storage, blocks 512..4095): unpacking its root filesystem for the check"
    fi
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

# The keypad scan patch (board/g2/linux/patches/0003) is in the kernel the kit boots: the
# names of its three device-tree properties in the decompressed zImage (CONFIG_KERNEL_GZIP: the
# first gzip member after the decompressor; gzip's complaint about the trailing bytes is
# expected). The tree's values are checked by prisme-g2-check above.
echo "== keypad scan timing in the kernel (zImage)"
off=$(LC_ALL=C grep -obUaP '\x1f\x8b\x08' "$KIT/zImage" | head -1 | cut -d: -f1 || true)
[ -n "$off" ] || fail "no gzip payload in zImage (the kernel must be CONFIG_KERNEL_GZIP)"
kstrings=$(tail -c +"$((off + 1))" "$KIT/zImage" | { gzip -dc 2>/dev/null || true; } |
    LC_ALL=C grep -aoE 'pr1sme,(scan-period-us|stable-scans|held-scan-period-us)' | sort -u || true)
for p in pr1sme,scan-period-us pr1sme,stable-scans pr1sme,held-scan-period-us; do
    grep -qx "$p" <<<"$kstrings" || fail "the kernel does not read $p: the keypad patch is not in it"
done
echo "  ok    the kernel reads pr1sme,scan-period-us, pr1sme,stable-scans, pr1sme,held-scan-period-us"

if command -v dtc >/dev/null; then
    echo "== second opinion (dtc)"
    dts=$(dtc -q -I dtb -O dts "$KIT/$DTB") || fail "dtc cannot read the Linux DTB"
    gpmi=$(awk '/nand-controller@1806000 \{/{f=1;d=0} f{d+=gsub(/\{/,"{");d-=gsub(/\}/,"}"); print; if(d==0 && /\}/)exit}' <<<"$dts")
    ! grep -q 'nand-on-flash-bbt' <<<"$dts" || fail "dtc: nand-on-flash-bbt present"
    if [ "$DTB" = imx6ull-hp-prime-g2.dtb ]; then
        grep -q 'status = "disabled";' <<<"$gpmi" || fail "dtc: the NAND controller is not disabled"
        echo "  ok    dtc: nand-controller@1806000 status = \"disabled\", no nand-on-flash-bbt"
        if [ -f "$KIT/imx6ull-hp-prime-g2-nand.dtb" ]; then
            nts=$(dtc -q -I dtb -O dts "$KIT/imx6ull-hp-prime-g2-nand.dtb") || fail "dtc cannot read the NAND boot's DTB"
            ngpmi=$(awk '/nand-controller@1806000 \{/{f=1;d=0} f{d+=gsub(/\{/,"{");d-=gsub(/\}/,"}"); print; if(d==0 && /\}/)exit}' <<<"$nts")
            ! grep -q 'nand-on-flash-bbt' <<<"$nts" || fail "dtc: nand-on-flash-bbt in the NAND boot's tree"
            grep -q 'status = "okay";' <<<"$ngpmi" || fail "dtc: the NAND boot's NAND controller is not enabled"
            [ "$(grep -c 'reg = <' <<<"$ngpmi")" = 2 ] || fail "dtc: the NAND boot's controller does not have exactly one partition"
            grep -q 'reg = <0x4000000 0x1c000000>;' <<<"$ngpmi" || fail "dtc: no blocks 512..4095 partition (0x4000000, 0x1c000000)"
            grep -q 'label = "pr1sme-data";' <<<"$ngpmi" || fail "dtc: the storage partition is not labelled pr1sme-data"
            ! grep -q 'read-only;' <<<"$ngpmi" || fail "dtc: the storage partition is read-only"
            echo "  ok    dtc: the NAND boot's nand-controller@1806000 \"okay\", one partition, blocks 512..4095, no nand-on-flash-bbt"
        fi
    elif [ "$DTB" = imx6ull-hp-prime-g2-backup.dtb ]; then
        grep -q 'status = "okay";' <<<"$gpmi" || fail "dtc: the backup kit's NAND controller is not enabled"
        [ "$(grep -c 'read-only;' <<<"$gpmi")" = 1 ] || fail "dtc: the NAND partition is not read-only"
        [ "$(grep -c 'reg = <' <<<"$gpmi")" = 2 ] || fail "dtc: the NAND controller has more than one partition"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", one read-only partition, no nand-on-flash-bbt"
    elif [ "$DTB" = imx6ull-hp-prime-g2-osinstall.dtb ]; then
        printf '%s\n' "$gpmi" | grep -q 'status = "okay";' || fail "dtc: the Pr1sme install kit's NAND controller is not enabled"
        [ "$(printf '%s\n' "$gpmi" | grep -c 'read-only;')" = 1 ] || fail "dtc: not exactly one read-only partition"
        [ "$(printf '%s\n' "$gpmi" | grep -c 'reg = <')" = 3 ] || fail "dtc: the NAND controller does not have exactly two partitions"
        printf '%s\n' "$gpmi" | grep -q 'reg = <0x00 0x20000000>;' || fail "dtc: no whole-chip partition"
        printf '%s\n' "$gpmi" | grep -q 'reg = <0x180000 0x1fe80000>;' || fail "dtc: no blocks 12..4095 partition (0x180000, 0x1fe80000)"
        printf '%s\n' "$gpmi" | grep -A1 'reg = <0x00 0x20000000>;' | grep -q 'read-only;' ||
            fail "dtc: the whole-chip partition is not the read-only one"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", the whole chip read-only, blocks 12..4095 writeable, no nand-on-flash-bbt"
    elif [ "$DTB" = imx6ull-hp-prime-g2-hprestore.dtb ]; then
        grep -q 'status = "okay";' <<<"$gpmi" || fail "dtc: the HP restore kit's NAND controller is not enabled"
        [ "$(grep -c 'read-only;' <<<"$gpmi")" = 1 ] || fail "dtc: not exactly one read-only partition"
        [ "$(grep -c 'reg = <' <<<"$gpmi")" = 3 ] || fail "dtc: the NAND controller does not have exactly two partitions"
        grep -q 'reg = <0x00 0x20000000>;' <<<"$gpmi" || fail "dtc: no whole-chip partition"
        grep -q 'reg = <0x80000 0x1ff80000>;' <<<"$gpmi" || fail "dtc: no blocks 4..4095 partition (0x80000, 0x1ff80000)"
        [ "$(grep -A1 'reg = <0x00 0x20000000>;' <<<"$gpmi" | grep -c 'read-only;')" -ge 1 ] ||
            fail "dtc: the whole-chip partition is not the read-only one"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", the whole chip read-only, blocks 4..4095 writeable, no nand-on-flash-bbt"
    elif [ "$DTB" = imx6ull-hp-prime-g2-install.dtb ]; then
        grep -q 'status = "okay";' <<<"$gpmi" || fail "dtc: the install kit's NAND controller is not enabled"
        [ "$(grep -c 'read-only;' <<<"$gpmi")" = 1 ] || fail "dtc: not exactly one read-only partition"
        [ "$(grep -c 'reg = <' <<<"$gpmi")" = 3 ] || fail "dtc: the NAND controller does not have exactly two partitions"
        grep -q 'reg = <0x00 0x20000000>;' <<<"$gpmi" || fail "dtc: no whole-chip partition"
        grep -q 'reg = <0x00 0x80000>;' <<<"$gpmi" || fail "dtc: no blocks 0..3 partition (0x0, 0x80000)"
        [ "$(grep -A1 'reg = <0x00 0x20000000>;' <<<"$gpmi" | grep -c 'read-only;')" -ge 1 ] ||
            fail "dtc: the whole-chip partition is not the read-only one"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", the whole chip read-only, blocks 0..3 writeable, no nand-on-flash-bbt"
    else
        grep -q 'status = "okay";' <<<"$gpmi" || fail "dtc: the restore kit's NAND controller is not enabled"
        [ "$(grep -c 'read-only;' <<<"$gpmi")" = 1 ] || fail "dtc: not exactly one read-only partition"
        [ "$(grep -c 'reg = <' <<<"$gpmi")" = 3 ] || fail "dtc: the NAND controller does not have exactly two partitions"
        grep -q 'reg = <0x00 0x20000000>;' <<<"$gpmi" || fail "dtc: no whole-chip partition"
        grep -q 'reg = <0x60000 0x20000>;' <<<"$gpmi" || fail "dtc: no block-3 partition (0x60000, 0x20000)"
        # The read-only line belongs to the whole chip: it follows its reg.
        [ "$(grep -A1 'reg = <0x00 0x20000000>;' <<<"$gpmi" | grep -c 'read-only;')" -ge 1 ] ||
            fail "dtc: the whole-chip partition is not the read-only one"
        echo "  ok    dtc: nand-controller@1806000 \"okay\", the whole chip read-only, block 3 writeable, no nand-on-flash-bbt"
    fi
fi
echo "G2 kit check passed: $KIT"
