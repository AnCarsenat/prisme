#!/usr/bin/env bash
# The NAND restore kit's write window and its whole restore pipeline on a RUNNING kernel, without a
# calculator: QEMU's i.MX6UL board has no NAND model, so the test image (tools/image/build.sh
# qemu-nandrestore) has the restore kit's MTD options and CONFIG_PR1SME_NAND_WRITE_WINDOW patch
# (block 3) plus nandsim, a simulated 128 MiB NAND (2 KiB pages, 64-byte spare areas, 128 KiB
# blocks: the G2's page and block sizes), split on the command line like the restore kit:
# /dev/mtd0 the whole chip read-only, /dev/mtd1 block 3 alone, plus /dev/mtd2 blocks 0..7
# writeable. The image proves:
#   - the whole chip cannot be opened for writing (EACCES);
#   - on the writeable blocks 0..7 partition, the kernel refuses with EROFS: erase of blocks 0,
#     2, 4 and of 3..4, raw writes in blocks 2 and 4 and spanning 3..4 (nothing of it written),
#     an ECC write, a spare-area-only write and write() in block 3, bad-block marks of 2, 3, 4,
#     lock and unlock; it allows the raw erase and program of block 3 (mtd-windowtest);
#   - pr1sme-nandrestore refuses a writeable read device and a window that is not block 3;
#   - the pipeline: the computer's side (prisme-g2-restore) restores block 3 over the second
#     UART (a socket here, a USB serial port on the calculator) from a synthetic backup folder:
#     erase verified, the written pages programmed raw, the erased ones left, read back byte for
#     byte, blocks 0..2 unchanged (exit 0); a backup whose block 3 differs from the chip is
#     refused before any write; a block other than 3 is refused.
#   (The GPMI driver's part, the write-protect pin, needs the calculator: nandsim has no WP pin.)
#
#   tools/g2/restore/tests/qemu-restore-test.sh      (needs tools/image/build.sh qemu-nandrestore)
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandrestore/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-restore-test: $I/$f missing (tools/image/build.sh qemu-nandrestore)"; exit 2; }
done
(cd "$ROOT" && CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} cargo build -q --release --locked -p prisme-g2-restore --bin prisme-g2-restore) || exit 1
HOST=$ROOT/target/release/prisme-g2-restore
command -v dtc >/dev/null || { echo "qemu-restore-test: needs dtc"; exit 2; }
D=$(mktemp -d)
LOG=$D/console.log
: > "$LOG"
# The data UART (UART2, ttymxc1) without its DMA channels: QEMU does not model the i.MX SDMA.
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-restore-test: dtc failed"; exit 1; }
MTDID='NAND 128MiB 3,3V 8-bit'
APPEND="console=ttymxc0,115200 nandsim.id_bytes=0xec,0xf1,0x00,0x95 \"mtdparts=$MTDID:128m@0(nand)ro,128k@384k(fcb3),1m@0(rwtest)\""
qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
    -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$I/rootfs.cpio.gz" -append "$APPEND" \
    -serial "file:$LOG" -serial "unix:$D/data.sock,server=on,wait=off" &
QPID=$!
cleanup() { kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }

# The synthetic backup folders, as tools/g2/backup writes them: the simulated chip (1024 blocks),
# erased but block 3, which holds mtd-windowtest's pattern (A); B: the same with one byte of
# block 3 changed (a backup that no longer matches the chip).
python3 -I - "$D" <<'EOF'
import hashlib, os, sys
d = sys.argv[1]
PAGE, OOB, PPB, BLOCKS = 2048, 64, 64, 1024
def page(p):
    if p not in (0, 1, PPB - 1):
        return b'\xff' * (PAGE + OOB)
    data = bytes((i * 7 + p * 13 + 0x5a) & 0xff for i in range(PAGE))
    oob = bytearray((i * 3 + p) & 0xff for i in range(OOB))
    oob[0] = 0
    return data + bytes(oob)
blk3 = b''.join(page(p) for p in range(PPB))
erased = b'\xff' * len(blk3)
for name, b3 in (('A', blk3), ('B', blk3[:5000] + bytes([blk3[5000] ^ 1]) + blk3[5001:])):
    os.makedirs(f'{d}/{name}')
    tsv = ['block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote']
    he = hashlib.sha256(erased).hexdigest()
    with open(f'{d}/{name}/nand-raw.bin', 'wb') as f:
        for b in range(BLOCKS):
            blk = b3 if b == 3 else erased
            f.write(blk)
            h = hashlib.sha256(blk).hexdigest() if b == 3 else he
            tsv.append(f'{b}\t0\t0\t0\t{h}\t{h}\t')
    open(f'{d}/{name}/blocks.tsv', 'w').write('\n'.join(tsv) + '\n')
print(hashlib.sha256(blk3).hexdigest())
EOF
WANT=$(python3 -I -c "import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],'rb').read()[3*135168:4*135168]).hexdigest())" "$D/A/nand-raw.bin")

t0=$(date +%s)
until grep -q "RESTTEST: serving" "$LOG"; do
    kill -0 "$QPID" 2>/dev/null || { bad "QEMU exited"; tail -40 "$LOG"; exit 1; }
    [ $(( $(date +%s) - t0 )) -lt "$TIMEOUT" ] || { bad "no 'RESTTEST: serving' in ${TIMEOUT}s"; tr -d '\r' < "$LOG" | tail -60; exit 1; }
    sleep 0.5
done
tr -d '\r' < "$LOG" | grep -E "^(RESTTEST|WINTEST)" | grep -v "kmsg" | sed 's/^/  | /'
grep -q "RESTTEST: mtd0 name=nand flags=0x0 offset=0 size=134217728" "$LOG" && ok "mtd0: the whole chip, read-only (no MTD_WRITEABLE)" || bad "mtd0 is not the whole chip read-only"
grep -q "RESTTEST: mtd1 name=fcb3 flags=0x400 offset=393216 size=131072" "$LOG" && ok "mtd1: block 3 alone, writeable" || bad "mtd1 is not block 3"
grep -q "RESTTEST: mtd2 name=rwtest flags=0x400 offset=0 size=1048576" "$LOG" && ok "mtd2: blocks 0..7, writeable (only the kernel's window stands in the way)" || bad "mtd2"
grep -q "WINTEST: ok open(whole chip, read-only partition, O_RDWR) refused (Permission denied)" "$LOG" && ok "the whole chip cannot be opened for writing" || bad "the read-only partition opened for writing"
n=$(grep -c "WINTEST: ok .* refused (Read-only file system)" "$LOG")
[ "$n" = 16 ] && ok "16 erases, writes, marks and locks outside the window (or not raw) refused with EROFS" || bad "$n of 16 refused with EROFS"
for w in "MEMERASE block 2" "MEMERASE block 4" "MEMERASE blocks 3..4" "MEMWRITE raw, block 2" "MEMWRITE raw, block 4" \
         "MEMWRITE raw spanning blocks 3..4" "MEMSETBADBLOCK block 3"; do
    grep -q "WINTEST: ok $w refused (Read-only file system)" "$LOG" || bad "$w not refused with EROFS"
done
grep -q "WINTEST: ok the last page of block 3 still erased" "$LOG" && ok "the spanning write wrote nothing" || bad "the spanning write changed block 3"
n=$(grep -c "WINTEST: ok .* allowed" "$LOG")
[ "$n" = 3 ] && ok "the raw erase and program of block 3 allowed (3 operations)" || bad "$n of 3 window operations allowed"
grep -q "WINTEST: ok block 3 holds the test pattern" "$LOG" && ok "block 3 programmed raw, read back as written" || bad "block 3 pattern"
grep -q "WINTEST: ok blocks 0, 1, 2 and 4..7 still erased" "$LOG" && ok "nothing outside block 3 changed" || bad "a block outside the window changed"
grep -q "WINTEST: ok no block marked bad" "$LOG" && ok "no block marked bad" || bad "a block was marked bad"
grep -q "WINTEST: done 0 failed" "$LOG" && ok "mtd-windowtest: 0 failed" || bad "mtd-windowtest failed"
grep -q "RESTTEST: ok pr1sme-nandrestore refuses a writeable read device" "$LOG" && ok "pr1sme-nandrestore refuses a writeable whole-chip device" || bad "pr1sme-nandrestore accepted a writeable read device"
grep -q "RESTTEST: ok pr1sme-nandrestore refuses a window device that is not block 3" "$LOG" && ok "pr1sme-nandrestore refuses a window that is not block 3" || bad "pr1sme-nandrestore accepted a wrong window"
grep -q "RESTTEST: block3_sha256=$WANT" "$LOG" && ok "the tool's hash of block 3 = the synthetic backup's" || bad "block 3 hash differs from the backup's"
! grep -qi "bbt.*writ\|Bad block table written" "$LOG" && ok "no bad-block table written" || bad "a bad-block table was written"

echo "== refusals before any write"
"$HOST" restore --backup "$D/A" --block 2 --confirm "WRITE BLOCK 3" --port "$D/data.sock" --chip-blocks 1024 > "$D/r2.out" 2>&1
[ $? = 1 ] && grep -q "phase 3 restores block 3 only" "$D/r2.out" && ok "block 2 refused by the computer" || { bad "block 2"; cat "$D/r2.out"; }
"$HOST" restore --backup "$D/A" --block 3 --confirm "yes" --port "$D/data.sock" --chip-blocks 1024 > "$D/rc.out" 2>&1
[ $? = 1 ] && grep -q "needs --confirm" "$D/rc.out" && ok "no write without the typed confirmation" || { bad "confirmation"; cat "$D/rc.out"; }
"$HOST" restore --backup "$D/B" --block 3 --confirm "WRITE BLOCK 3" --port "$D/data.sock" --chip-blocks 1024 > "$D/rb.out" 2>&1
[ $? = 1 ] && grep -q "read differently from the backup" "$D/rb.out" && ok "a backup whose block 3 differs from the chip is refused before writing" || { bad "backup B"; cat "$D/rb.out"; }

echo "== the pipeline: prisme-g2-restore over the second UART"
"$HOST" restore --backup "$D/A" --block 3 --confirm "WRITE BLOCK 3" --port "$D/data.sock" --chip-blocks 1024 \
    --log "$D/restore.log" > "$D/r.out" 2>&1
rc=$?
sed 's/^/  | /' "$D/r.out"
[ $rc = 0 ] && ok "the restore finished: proven (exit 0)" || bad "restore exit $rc (want 0)"
grep -q "RESTORE PROVEN" "$D/r.out" && ok "RESTORE PROVEN" || bad "not proven"
grep -q "^erase=ok$" "$D/restore.log" && grep -q "^erase_verified=yes$" "$D/restore.log" && ok "block 3 erased, and read erased before programming" || bad "erase"
grep -q "^pages_programmed=3$" "$D/restore.log" && grep -q "^pages_skipped=61$" "$D/restore.log" && ok "3 pages programmed raw, 61 erased pages left alone" || bad "$(grep pages_ "$D/restore.log")"
grep -q "^readback_sha256=$WANT$" "$D/restore.log" && ok "read back byte for byte: the backup's SHA-256" || bad "read-back hash"
grep -q "^blocks_0_2_unchanged=yes$" "$D/restore.log" && ok "blocks 0..2 unchanged" || bad "blocks 0..2"
"$HOST" hello --backup "$D/A" --block 3 --port "$D/data.sock" --chip-blocks 1024 > "$D/h.out" 2>&1 &&
    ok "afterwards blocks 0..3 still read exactly as the backup" || { bad "after"; cat "$D/h.out"; }
grep -q "pr1sme-nandrestore: block 3: restored and verified" "$LOG" && ok "the calculator's log: restored and verified" || bad "calculator log"
[ "$fails" = 0 ] && echo "qemu-restore-test: all passed" || { echo "qemu-restore-test: $fails failed"; exit 1; }
