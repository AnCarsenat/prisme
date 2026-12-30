#!/usr/bin/env bash
# The HP restore kit's write window (blocks 4..4095) and the whole fast-restore pipeline on a
# RUNNING kernel, without a calculator: QEMU's i.MX6UL board has no NAND model, so the test image
# (tools/image/build.sh qemu-nandhprestore) has the kit's MTD options and both
# CONFIG_PR1SME_NAND_WRITE_WINDOW patches (the window, then its bounds 4..4095 and the bad-block
# table honoured), plus nandsim, a simulated 128 MiB NAND (the G2's page, spare and block sizes)
# split on the command line like the kit: /dev/mtd0 the whole chip read-only,
# /dev/mtd1 blocks 4.. writeable, plus /dev/mtd2 blocks 0..7 writeable. The image proves:
#   - the whole chip cannot be opened for writing; on the blocks 0..7 partition the kernel refuses
#     (EROFS) erases and raw writes of blocks 0..3, erases spanning them, ECC and write() writes,
#     bad-block marks, lock; it allows the raw erase and program of block 5 (mtd-hprestoretest).
#     (No bad block in the simulated chip: nandsim marks its bad blocks through the MTD layer, which
#     the window refuses. The bad block of the backups, 9, is the computer's to skip: never written.
#     The kernel's own refusal to erase a bad block is checked in the patch text, tools/g2/check,
#     and in the built kernel, build.sh g2-hprestore);
#   - pr1sme-hprestore refuses a writeable read device and a window that is not blocks 4..;
#   - the pipeline, over the second UART (a socket here, a USB serial port on the calculator), from
#     synthetic backups (prisme-g2-hprestore make-test-backup):
#       a. an empty chip: the backup's DBBT blocks differ, refused without --allow-unknown; then the
#          restore: every written block of the backup written, read back, compared; the bad block
#          never touched; again: nothing to write;
#       b. the proof on a range that is the backup's (bad block inside): rewritten, identical;
#       c. "HP wrote" a block (a second backup with one more block, restored): the proof over it
#          refused, nothing written; the restore from the first backup erases it back;
#       d. refusals: no plan, outside the window, not ascending.
#   (The GPMI driver's part, the write-protect pin, needs the calculator: nandsim has no WP pin.)
#
#   tools/g2/restore/tests/qemu-hprestore-test.sh      (needs tools/image/build.sh qemu-nandhprestore)
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandhprestore/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-hprestore-test: $I/$f missing (tools/image/build.sh qemu-nandhprestore)"; exit 2; }
done
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-hprestore --bin prisme-g2-hprestore) || exit 1
HOST=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-hprestore
command -v dtc >/dev/null || { echo "qemu-hprestore-test: needs dtc"; exit 2; }
D=$(mktemp -d)
LOG=$D/console.log
: > "$LOG"
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-hprestore-test: dtc failed"; exit 1; }
MTDID='NAND 128MiB 3,3V 8-bit'
APPEND="console=ttymxc0,115200 nandsim.id_bytes=0xec,0xf1,0x00,0x95 \"mtdparts=$MTDID:128m@0(nand)ro,130560k@512k(hp-restore),1m@0(rwtest)\""
qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
    -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$I/rootfs.cpio.gz" -append "$APPEND" \
    -serial "file:$LOG" -serial "unix:$D/data.sock,server=on,wait=off" &
QPID=$!
cleanup() { kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }

# Backup A: this "calculator's" (1024 blocks); B: the same with block 600 written too (HP wrote).
WRITTEN=4..7,10..20,100,500,1023
"$HOST" make-test-backup --out "$D/A" --chip-blocks 1024 --written "$WRITTEN" --bad 9 || { bad "backup A"; exit 1; }
"$HOST" make-test-backup --out "$D/B" --chip-blocks 1024 --written "$WRITTEN,600" --bad 9 || { bad "backup B"; exit 1; }

t0=$(date +%s)
until grep -q "HPTEST: serving" "$LOG"; do
    kill -0 "$QPID" 2>/dev/null || { bad "QEMU exited"; tail -40 "$LOG"; exit 1; }
    [ $(( $(date +%s) - t0 )) -lt "$TIMEOUT" ] || { bad "no 'HPTEST: serving' in ${TIMEOUT}s"; tr -d '\r' < "$LOG" | tail -60; exit 1; }
    sleep 0.5
done
tr -d '\r' < "$LOG" | grep -E "^(HPTEST|HPWIN)" | grep -v "kmsg" | sed 's/^/  | /'
grep -q "HPTEST: mtd0 name=nand flags=0x0 offset=0 size=134217728" "$LOG" && ok "mtd0: the whole chip, read-only" || bad "mtd0"
grep -q "HPTEST: mtd1 name=hp-restore flags=0x400 offset=524288 size=133693440" "$LOG" && ok "mtd1: blocks 4.., writeable" || bad "mtd1"
grep -q "HPWIN: ok the whole chip cannot be opened for writing" "$LOG" && ok "the whole chip cannot be opened for writing" || bad "O_RDWR"
n=$(grep -c "HPWIN: ok .* refused (Read-only file system)" "$LOG")
[ "$n" = 15 ] && ok "15 erases, writes, marks and locks of blocks 0..3 (or not raw) refused with EROFS" || bad "$n of 15 refused with EROFS"
n=$(grep -c "HPWIN: ok .* allowed" "$LOG")
[ "$n" = 3 ] && ok "the raw erase and program of blocks 4..7 allowed" || bad "$n of 3 window operations allowed"
grep -q "HPWIN: done 0 failed" "$LOG" && ok "mtd-hprestoretest: 0 failed" || bad "mtd-hprestoretest failed"
grep -q "HPTEST: ok pr1sme-hprestore refuses a writeable read device" "$LOG" && ok "pr1sme-hprestore refuses a writeable whole-chip device" || bad "writeable read device accepted"
grep -q "HPTEST: ok pr1sme-hprestore refuses a window device that is not blocks 4.." "$LOG" && ok "pr1sme-hprestore refuses another window" || bad "wrong window accepted"
grep -q "HPTEST: ok pr1sme-hprestore accepts mtd0" "$LOG" && ok "pr1sme-hprestore accepts the kit's layout and reads Linux's bad-block table" || bad "layout"

H() { "$HOST" "$@" --port "$D/data.sock" --chip-blocks 1024; }
echo "== a. the restore onto an empty chip"
H restore --backup "$D/A" --confirm "RESTORE HP OS" > "$D/a0.out" 2>&1
[ $? = 1 ] && grep -q "this calculator's backup" "$D/a0.out" && ok "the DBBT blocks differ: refused without --allow-unknown, nothing written" || { bad "a0"; cat "$D/a0.out"; }
H restore --backup "$D/A" --allow-unknown > "$D/a1.out" 2>&1
grep -q "nothing written" "$D/a1.out" && ok "without --confirm: the plan only" || { bad "a1"; cat "$D/a1.out"; }
H restore --backup "$D/A" --confirm "RESTORE HP OS" --allow-unknown --log "$D/a.log" > "$D/a.out" 2>&1
rc=$?
sed 's/^/  | /' "$D/a.out"
[ $rc = 0 ] && grep -q "18 blocks written, 0 erased" "$D/a.out" && grep -q "every good block is the backup's" "$D/a.out" &&
    ok "restored: the backup's 18 written blocks of 4.. written, read back, every good block compared" || bad "a: rc $rc"
grep -q "pr1sme-hprestore: block 9:" "$LOG" && bad "block 9 (bad) was written" || ok "the bad block 9 never written"
grep -q "pr1sme-hprestore: block [0-3]:" "$LOG" && bad "a block of 0..3 was written" || ok "blocks 0..3 never written"
H restore --backup "$D/A" --confirm "RESTORE HP OS" > "$D/a2.out" 2>&1 && grep -q "nothing to write" "$D/a2.out" &&
    ok "again: nothing to write (only what differs is written; the DBBT blocks now identify the chip)" || { bad "a2"; cat "$D/a2.out"; }

echo "== b. the proof"
H prove --backup "$D/A" --range 3..20 --confirm "PROVE RESTORE" > "$D/b0.out" 2>&1
[ $? = 1 ] && grep -q "not inside" "$D/b0.out" && ok "a proof range reaching block 3: refused" || { bad "b0"; cat "$D/b0.out"; }
H prove --backup "$D/A" --range 5..25 --confirm "PROVE RESTORE" --log "$D/b.log" > "$D/b.out" 2>&1
rc=$?
[ $rc = 0 ] && grep -q "14 blocks written, 6 erased" "$D/b.out" && grep -q "every good block is the backup's" "$D/b.out" &&
    ok "the proof on 5..25 (bad block 9 inside): 14 written, 6 erased, all identical to the backup" || { bad "b: rc $rc"; cat "$D/b.out"; }

echo "== c. HP wrote a block since the backup"
H restore --backup "$D/B" --confirm "RESTORE HP OS" > "$D/c0.out" 2>&1 && grep -q "1 blocks written, 0 erased" "$D/c0.out" &&
    ok "(set-up: block 600 written, as HP would)" || { bad "c0"; cat "$D/c0.out"; }
H prove --backup "$D/A" --range 590..610 --confirm "PROVE RESTORE" > "$D/c1.out" 2>&1
[ $? = 1 ] && grep -q "HP has written there" "$D/c1.out" && ok "the proof over it: refused, nothing written" || { bad "c1"; cat "$D/c1.out"; }
H restore --backup "$D/A" --confirm "RESTORE HP OS" > "$D/c2.out" 2>&1 && grep -q "0 blocks written, 1 erased" "$D/c2.out" &&
    ok "the restore from backup A erases block 600 back, nothing else" || { bad "c2"; cat "$D/c2.out"; }

echo "== d. refusals"
python3 -I - "$D/data.sock" <<'EOF' && ok "the calculator refuses plans and writes outside the window, without a plan, out of order" || bad "protocol refusals"
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.settimeout(3)
def ask(line):
    s.sendall(line.encode() + b"\n")
    time.sleep(0.5)
    out = b""
    try:
        while True:
            out += s.recv(65536)
    except socket.timeout:
        pass
    return out
h = "0" * 64
answers = [ask("HASH 0 4"), ask("BEGIN 0 10"), ask("BEGIN 3 9"), ask("BEGIN 4 4096"), ask("ERASE 30"), ask("BEGIN 4 30"),
           ask("ERASE 3"), ask("ERASE 31"), ask("ERASE 30"), ask("ERASE 29")]
want = [b"only blocks 4..4095", b"refused", b"refused", b"refused", b"refused", b"plan=4..30", b"outside the plan",
        b"outside the plan", b"result=ok", b"not after the last block written"]
bad = [(i, a[:160]) for i, (a, w) in enumerate(zip(answers, want)) if w not in a]
if bad:
    print(bad)
    sys.exit(1)
EOF
! grep -qi "Bad block table written" "$LOG" && ok "no bad-block table written" || bad "a bad-block table was written"
[ "$fails" = 0 ] && echo "qemu-hprestore-test: all passed" || { echo "qemu-hprestore-test: $fails failed"; exit 1; }
