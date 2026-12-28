#!/usr/bin/env bash
# backup.sh refuses a kit that is not a sound NAND backup kit, before touching any USB device;
# its --dry-run on the good kit prints the plan and stops. Needs both built kits
# (tools/image/build.sh g2-backup, and g2 for the "RAM-boot kit refused" case); touches no USB
# device (every run is --dry-run or refused before the USB step) and writes only to a temporary
# folder.
#
#   tools/g2/backup/tests/backup-test.sh [BACKUP_KIT_DIR [RAMBOOT_KIT_DIR]]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
C=${PRISME_CACHE:-$HOME/.cache/prisme}/image
KIT=${1:-$C/out-g2-backup/kit}
RKIT=${2:-$C/out-g2/kit}
BK=$ROOT/tools/g2/backup/backup.sh
[ -f "$KIT/SHA256SUMS" ] || { echo "no backup kit at $KIT (tools/image/build.sh g2-backup)"; exit 2; }
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
expect() { # expect NAME WANT_STATUS NEEDLE -- command...
    local name=$1 want=$2 needle=$3; shift 4
    local out st
    out=$("$@" < /dev/null 2>&1); st=$?
    if [ "$st" = "$want" ] && grep -qF -- "$needle" <<<"$out" && ! grep -q '== 4\. looking' <<<"$out"; then
        echo "ok    $name"
    else
        echo "FAIL  $name (status $st, want $want, looking for: $needle)"; echo "$out" | tail -15
        fails=$((fails + 1))
    fi
}
mk() { rm -rf "$T/$1"; cp -r "$KIT" "$T/$1"; }
reseal() { (cd "$T/$1" && rm -f SHA256SUMS && sha256sum -- * > SHA256SUMS); }
B=(--dest "$T/dest" --copy "$T/copy" --serial TEST)

expect "good kit, --dry-run: plan, two places, no USB" 0 "--dry-run: stopping here" -- "$BK" "${B[@]}" --dry-run --kit "$KIT"
out=$("$BK" "${B[@]}" --dry-run --kit "$KIT" 2>&1)
grep -q "TWO places" <<<"$out" && grep -q "NAND READ-ONLY" <<<"$out" && echo "ok    the plan names both places and the read-only tree" ||
    { echo "FAIL  plan text"; fails=$((fails + 1)); }
expect "the same folder twice: refused" 1 "the copy must be somewhere else" -- "$BK" --dest "$T/x" --copy "$T/x" --dry-run --kit "$KIT"
if [ -f "$RKIT/SHA256SUMS" ]; then
    expect "the RAM-boot kit: refused (not the backup kit)" 1 "is not the NAND backup kit" -- "$BK" "${B[@]}" --dry-run --kit "$RKIT"
fi

mk tampered; echo "# changed" >> "$T/tampered/ramboot.uu"
expect "file changed after the build: refused" 1 "refusing" -- "$BK" "${B[@]}" --dry-run --kit "$T/tampered"

mk kcfg; sed -i '/^CONFIG_PR1SME_NAND_READONLY=y$/d' "$T/kcfg/linux.config"; reseal kcfg
expect "kernel without CONFIG_PR1SME_NAND_READONLY: refused" 1 "CONFIG_PR1SME_NAND_READONLY=y is required" -- "$BK" "${B[@]}" --dry-run --kit "$T/kcfg"
for sym in MTD_UBI UBIFS_FS JFFS2_FS MTD_BLOCK MTD_TESTS MTD_CMDLINE_PARTS MTD_PARTITIONED_MASTER MTD_NAND_NANDSIM; do
    mk k$sym; echo "CONFIG_$sym=y" >> "$T/k$sym/linux.config"; reseal k$sym
    expect "kernel with $sym: refused" 1 "CONFIG_$sym=y is forbidden" -- "$BK" "${B[@]}" --dry-run --kit "$T/k$sym"
done

mk patch; sed -i '0,/^+\t\treturn -EROFS;/s//+\t\treturn 0;/' "$T/patch/nand-readonly.patch"; reseal patch
expect "patch with a guard weakened: refused" 1 "does not start by returning -EROFS" -- "$BK" "${B[@]}" --dry-run --kit "$T/patch"

mk bb; echo "CONFIG_NANDWRITE=y" >> "$T/bb/busybox.config"; reseal bb
expect "BusyBox with nandwrite: refused" 1 "CONFIG_NANDWRITE=y is forbidden" -- "$BK" "${B[@]}" --dry-run --kit "$T/bb"

# A root filesystem with a NAND writing tool added (repacked, its U-Boot header rebuilt so its
# CRC holds: only the content rule can refuse it).
mk rootfs
python3 -I - "$T/rootfs/rootfs.cpio.uboot" <<'PY'
import gzip, struct, sys, zlib
p = sys.argv[1]
img = open(p, 'rb').read()
cpio = gzip.decompress(img[64:])
end = cpio.rfind(b'070701')  # the TRAILER!!! entry
def entry(name, data):
    h = b'070701' + b''.join(b'%08x' % v for v in (99999, 0o100755, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name) + 1, 0))
    e = h + name + b'\0'
    e += b'\0' * (-len(e) % 4) + data
    return e + b'\0' * (-len(e) % 4)
cpio = cpio[:end] + entry(b'usr/sbin/nandwrite', b'\x7fELF') + cpio[end:]
data = gzip.compress(cpio)
hdr = bytearray(img[:64])
struct.pack_into('>I', hdr, 12, len(data))
struct.pack_into('>I', hdr, 24, zlib.crc32(data))
struct.pack_into('>I', hdr, 4, 0)
struct.pack_into('>I', hdr, 4, zlib.crc32(bytes(hdr)))
open(p, 'wb').write(bytes(hdr) + data)
PY
reseal rootfs
expect "root filesystem with nandwrite: refused" 1 "/usr/sbin/nandwrite: a NAND, MTD or UBI writing tool" -- "$BK" "${B[@]}" --dry-run --kit "$T/rootfs"

if command -v dtc >/dev/null; then
    mk dtb
    dtc -q -I dtb -O dts "$KIT/imx6ull-hp-prime-g2-backup.dtb" | grep -v '^[[:space:]]*read-only;' |
        dtc -q -I dts -O dtb -o "$T/dtb/imx6ull-hp-prime-g2-backup.dtb"
    reseal dtb
    expect "device tree with the NAND partition writeable: refused" 1 "is not read-only" -- "$BK" "${B[@]}" --dry-run --kit "$T/dtb"
    mk bbt
    dtc -q -I dtb -O dts "$KIT/imx6ull-hp-prime-g2-backup.dtb" |
        awk '/nand-controller@1806000 \{/{print; print "\t\t\tnand-on-flash-bbt;"; next} {print}' |
        dtc -q -I dts -O dtb -o "$T/bbt/imx6ull-hp-prime-g2-backup.dtb"
    reseal bbt
    expect "device tree with nand-on-flash-bbt: refused" 1 "nand-on-flash-bbt" -- "$BK" "${B[@]}" --dry-run --kit "$T/bbt"
fi
! ls -A "$T/dest" "$T/copy" 2>/dev/null | grep -q TEST && echo "ok    no backup folder was created by a refused or dry run" ||
    { echo "FAIL  a backup folder exists"; fails=$((fails + 1)); }
[ "$fails" = 0 ] && echo "backup-test: all passed" || { echo "backup-test: $fails failed"; exit 1; }
