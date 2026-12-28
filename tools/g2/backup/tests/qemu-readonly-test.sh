#!/usr/bin/env bash
# The NAND backup kit's read-only layers and its whole pipeline on a RUNNING kernel, without a
# calculator: QEMU's i.MX6UL board has no NAND model, so the test image (tools/image/build.sh
# qemu-nandtest) has the backup kit's MTD options and CONFIG_PR1SME_NAND_READONLY patch plus
# nandsim, a simulated 128 MiB NAND (2 KiB pages, 64-byte spare areas, 128 KiB blocks), split on
# the command line into /dev/mtd0, 8 MiB read-only, and /dev/mtd1, writeable. The image proves:
#   - layer a: the read-only partition cannot be opened for writing (EACCES), and a read-only
#     descriptor cannot erase or mark (EPERM);
#   - layer b: on the WRITEABLE partition, write(), MEMERASE(64), MEMWRITEOOB, MEMWRITE (raw and
#     ECC), MEMSETBADBLOCK, MEMLOCK and MEMUNLOCK all fail with EROFS, and the page still reads
#     erased (mtd-rotest);
#   - pr1sme-nanddump refuses the writeable device and reads the read-only one;
#   - the pipeline: the receiver (prisme-g2-backup) fetches /dev/mtd0 over the second UART (a
#     socket here, a USB serial port on the calculator): pass 1 raw, the ECC boot area, pass 2;
#     the image is the simulated chip exactly (erased: all 0xFF), both passes agree (exit 0).
#     (nandsim injects read errors and bit flips only into pages that were written, which this
#     kernel cannot do: the handling of bad blocks, read errors and flipping bits is tested by
#     tests/pipeline.rs on a fake NAND.)
#
#   tools/g2/backup/tests/qemu-readonly-test.sh      (needs tools/image/build.sh qemu-nandtest)
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandtest/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-readonly-test: $I/$f missing (tools/image/build.sh qemu-nandtest)"; exit 2; }
done
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-backup --bin prisme-g2-backup) || exit 1
RECV=$ROOT/target/release/prisme-g2-backup
command -v dtc >/dev/null || { echo "qemu-readonly-test: needs dtc"; exit 2; }
D=$(mktemp -d)
LOG=$D/console.log
: > "$LOG"
# The data UART (UART2, ttymxc1) without its DMA channels: QEMU does not model the i.MX SDMA, so
# the driver must use the FIFO (on the calculator the data port is USB, not this UART).
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-readonly-test: dtc failed"; exit 1; }
# nandsim: Samsung-style ID ec f1 00 95 = "NAND 128MiB 3,3V 8-bit", 2048 + 64 bytes, 128 KiB.
MTDID='NAND 128MiB 3,3V 8-bit'
APPEND="console=ttymxc0,115200 nandsim.id_bytes=0xec,0xf1,0x00,0x95 \"mtdparts=$MTDID:8m(nand)ro,-(rw)\""
qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
    -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$I/rootfs.cpio.gz" -append "$APPEND" \
    -serial "file:$LOG" -serial "unix:$D/data.sock,server=on,wait=off" &
QPID=$!
cleanup() { kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }
t0=$(date +%s)
until grep -q "NANDTEST: serving" "$LOG"; do
    kill -0 "$QPID" 2>/dev/null || { bad "QEMU exited"; tail -40 "$LOG"; exit 1; }
    [ $(( $(date +%s) - t0 )) -lt "$TIMEOUT" ] || { bad "no 'NANDTEST: serving' in ${TIMEOUT}s"; tr -d '\r' < "$LOG" | tail -60; exit 1; }
    sleep 0.5
done
tr -d '\r' < "$LOG" | grep -E "^(NANDTEST|ROTEST)" | grep -v "kmsg" | sed 's/^/  | /'
grep -q "NANDTEST: mtd0 name=nand flags=0x0 size=8388608" "$LOG" && ok "mtd0: the read-only partition (no MTD_WRITEABLE)" || bad "mtd0 is not the 8 MiB read-only partition"
grep -q "NANDTEST: mtd1 name=rw flags=0x400" "$LOG" && ok "mtd1: a writeable partition (MTD_WRITEABLE)" || bad "mtd1 is not writeable: layer b would not be tested"
grep -q "ROTEST: ok open(read-only partition, O_RDWR) refused (Permission denied)" "$LOG" && ok "layer a: the read-only partition cannot be opened for writing" || bad "layer a"
n=$(grep -c "ROTEST: ok .* refused (Read-only file system)" "$LOG")
[ "$n" = 9 ] && ok "layer b: 9 writes, erases, locks and marks on the writeable partition refused with EROFS" || bad "layer b: $n of 9 refused with EROFS"
grep -q "ROTEST: done 0 failed" "$LOG" && ok "mtd-rotest: 0 failed, page 0 still erased, block 0 not marked bad" || bad "mtd-rotest failed"
grep -q "NANDTEST: ok pr1sme-nanddump refuses a writeable device" "$LOG" && ok "pr1sme-nanddump refuses /dev/mtd1 (writeable)" || bad "pr1sme-nanddump accepted a writeable device"
grep -q "NANDTEST: ok pr1sme-nanddump reads the read-only /dev/mtd0" "$LOG" && ok "pr1sme-nanddump reads /dev/mtd0" || bad "pr1sme-nanddump cannot read /dev/mtd0"
! grep -qi "bbt.*writ\|Bad block table written" "$LOG" && ok "no bad-block table written" || bad "a bad-block table was written"

echo "== the pipeline: prisme-g2-backup over the second UART"
"$RECV" receive --port "$D/data.sock" --out "$D/backup" --any-geometry --ecc-blocks 4 --timeout 120 \
    --label QEMU-TEST > "$D/recv.out" 2> "$D/recv.err"
rc=$?
sed 's/^/  | /' "$D/recv.out"
[ $rc = 0 ] && ok "the receiver finished: complete, both reads agree (exit 0)" ||
    { bad "receiver exit $rc (want 0)"; tail -20 "$D/recv.err"; }
M=$D/backup/manifest.txt
if [ -f "$M" ]; then
    grep -q "^flaky_blocks=none$" "$M" && ok "no block read differently" || bad "flaky blocks: $(grep flaky_blocks "$M")"
    grep -q "^pass1_match=yes$" "$M" && ok "pass 1: the reader's SHA-256 of the range matches the image" || bad "$(grep pass1_match "$M")"
    grep -q "^pass2_match=yes$" "$M" && ok "pass 2: the reader's SHA-256 of its second read matches the image" || bad "$(grep pass2_match "$M")"
    grep -q "^writeable=no$" "$M" && grep -q "^name=nand$" "$M" && ok "manifest: the reader read the read-only partition" || bad "manifest: writeable/name"
    grep -q "^bad_blocks=none$" "$M" && ok "no bad block" || bad "$(grep bad_blocks= "$M")"
    size=$(stat -c %s "$D/backup/nand-raw.bin")
    [ "$size" = $((64 * 64 * 2112)) ] && ok "image: 64 blocks x 64 pages x 2112 bytes" || bad "image size $size"
    python3 -I -c "import sys; d=open(sys.argv[1],'rb').read(); sys.exit(0 if d == b'\xff'*len(d) else 1)" "$D/backup/nand-raw.bin" &&
        ok "image: all 0xFF, the simulated chip exactly" || bad "image is not all 0xFF"
    (cd "$D/backup" && sha256sum --quiet --strict -c SHA256SUMS) && ok "SHA256SUMS holds" || bad "SHA256SUMS"
    [ "$(stat -c %s "$D/backup/boot-ecc.bin")" = $((4 * 64 * 2048)) ] && ok "boot area through ECC: 4 blocks" || bad "boot-ecc.bin"
else
    bad "no manifest.txt"
fi
[ "$fails" = 0 ] && echo "qemu-readonly-test: all passed" || { echo "qemu-readonly-test: $fails failed"; exit 1; }
