#!/usr/bin/env bash
# The Pr1sme install kit's write window (blocks 12..4095) and the whole install pipeline on a
# RUNNING kernel, without a calculator: the test image (tools/image/build.sh qemu-nandosinstall) has
# the kit's MTD options and both CONFIG_PR1SME_NAND_WRITE_WINDOW patches (the window, then its bounds
# 12..4095 and the bad-block table honoured), plus nandsim, a simulated 128 MiB NAND (the G2's page,
# spare and block sizes), split on the command line like the kit: /dev/mtd0 the whole chip
# read-only, /dev/mtd1 blocks 12.. writeable, plus /dev/mtd2 blocks 8..15 writeable. It proves:
#   - the whole chip cannot be opened for writing; on the blocks 8..15 partition the kernel refuses
#     (EROFS) erases and raw writes of blocks 8..11, erases spanning 11..12, ECC and write() writes,
#     bad-block marks, lock; it allows the raw erase and program of blocks 12..15 (mtd-osinstalltest,
#     which leaves block 13 programmed: a stand-in for HP's firmware);
#   - pr1sme-osinstall refuses a writeable read device and a window that is not blocks 12..;
#   - the pipeline over the second UART, from a synthetic backup (HP's documented FCB layout,
#     prisme-g2-install make-test-chip; its blocks 4..150 written onto the chip first as "HP's") and
#     a synthetic kit (prisme-g2-osinstall make-test-kit):
#       a. the plan without the typed confirmation: nothing written; per-block actions in the log;
#       b. the install: Pr1sme's image written from block 77, "HP's firmware" in block 13 erased,
#          every block read back, compared again; blocks 0..11 untouched; again: nothing to write;
#       c. the image read back from the chip by the menu's own code (prisme-g2-osinstall images
#          compares the blocks byte for byte).
#   (The GPMI driver's part, the write-protect pin, needs the calculator: nandsim has no WP pin.)
#
#   tools/g2/osinstall/tests/qemu-osinstall-test.sh      (needs tools/image/build.sh qemu-nandosinstall)
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandosinstall/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-osinstall-test: $I/$f missing (tools/image/build.sh qemu-nandosinstall)"; exit 2; }
done
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-osinstall --bin prisme-g2-osinstall -p prisme-g2-install --bin prisme-g2-install) || exit 1
HOST=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-osinstall
INST=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install
command -v dtc >/dev/null || { echo "qemu-osinstall-test: needs dtc"; exit 2; }
D=$(mktemp -d)
LOG=$D/console.log
: > "$LOG"
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-osinstall-test: dtc failed"; exit 1; }
MTDID='NAND 128MiB 3,3V 8-bit'
APPEND="console=ttymxc0,115200 nandsim.id_bytes=0xec,0xf1,0x00,0x95 \"mtdparts=$MTDID:128m@0(nand)ro,129536k@1536k(pr1sme-os),1m@1024k(rwtest)\""
qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
    -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$I/rootfs.cpio.gz" -append "$APPEND" \
    -serial "file:$LOG" -serial "unix:$D/data.sock,server=on,wait=off" &
QPID=$!
cleanup() { kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }

"$INST" make-test-chip --out "$D/A" --blocks 1024 > /dev/null || { bad "make-test-chip"; exit 1; }
"$HOST" make-test-kit --out "$D/kit" --rootfs-bytes 3000000 || { bad "make-test-kit"; exit 1; }
"$HOST" images --backup "$D/A" --kit "$D/kit" --out "$D/img" --chip-blocks 1024 > "$D/img.txt" 2>&1 ||
    { bad "images"; cat "$D/img.txt"; exit 1; }
ok "the image of the synthetic kit, read back by the menu's own code on this computer"

t0=$(date +%s)
until grep -q "OSTEST: serving" "$LOG"; do
    kill -0 "$QPID" 2>/dev/null || { bad "QEMU exited"; tail -40 "$LOG"; exit 1; }
    [ $(( $(date +%s) - t0 )) -lt "$TIMEOUT" ] || { bad "no 'OSTEST: serving' in ${TIMEOUT}s"; tr -d '\r' < "$LOG" | tail -60; exit 1; }
    sleep 0.5
done
tr -d '\r' < "$LOG" | grep -E "^(OSTEST|OSWIN)" | grep -v "kmsg" | sed 's/^/  | /'
grep -q "OSTEST: mtd0 name=nand flags=0x0 offset=0 size=134217728" "$LOG" && ok "mtd0: the whole chip, read-only" || bad "mtd0"
grep -q "OSTEST: mtd1 name=pr1sme-os flags=0x400 offset=1572864 size=132644864" "$LOG" && ok "mtd1: blocks 12.., writeable" || bad "mtd1"
grep -q "OSWIN: ok the whole chip cannot be opened for writing" "$LOG" && ok "the whole chip cannot be opened for writing" || bad "O_RDWR"
n=$(grep -c "OSWIN: ok .* refused (Read-only file system)" "$LOG")
[ "$n" = 15 ] && ok "15 erases, writes, marks and locks of blocks 8..11 (or not raw) refused with EROFS" || bad "$n of 15 refused with EROFS"
n=$(grep -c "OSWIN: ok .* allowed" "$LOG")
[ "$n" = 2 ] && ok "the raw erase and program of blocks 12..15 allowed" || bad "$n of 2 window operations allowed"
grep -q "OSWIN: done 0 failed" "$LOG" && ok "mtd-osinstalltest: 0 failed" || bad "mtd-osinstalltest failed"
grep -q "OSTEST: ok pr1sme-osinstall refuses a writeable read device" "$LOG" && ok "pr1sme-osinstall refuses a writeable whole-chip device" || bad "writeable read device accepted"
grep -q "OSTEST: ok pr1sme-osinstall refuses a window device that is not blocks 12.." "$LOG" && ok "pr1sme-osinstall refuses another window" || bad "wrong window accepted"
grep -q "OSTEST: ok pr1sme-osinstall accepts mtd0" "$LOG" && ok "pr1sme-osinstall accepts the kit's layout" || bad "layout"

H() { "$HOST" "$@" --port "$D/data.sock" --chip-blocks 1024; }
echo "== a. the plan only"
H install --backup "$D/A" --kit "$D/kit" --log "$D/a.log" > "$D/a.out" 2>&1
grep -q "nothing written" "$D/a.out" && grep -q "^[0-9]*	write	" "$D/a.log" && grep -q "^1023	same	" "$D/a.log" &&
    grep -q "^13	erase-hp-firmware	" "$D/a.log" && grep -q "^12	same	" "$D/a.log" &&
    ok "without --confirm: the plan, per block, in the log; nothing written" || { bad "a"; cat "$D/a.out"; }
echo "== b. the install"
H install --backup "$D/A" --kit "$D/kit" --confirm "yes" > "$D/b0.out" 2>&1
[ $? = 1 ] && grep -q "is not \"INSTALL PR1SME\"" "$D/b0.out" && ok "another confirmation: nothing sent" || { bad "b0"; cat "$D/b0.out"; }
H install --backup "$D/A" --kit "$D/kit" --confirm "INSTALL PR1SME" --log "$D/b.log" > "$D/b.out" 2>&1
rc=$?
sed 's/^/  | /' "$D/b.out"
[ $rc = 0 ] && grep -q "every good block holds its target" "$D/b.out" && ok "installed: written, read back, the region compared again" || bad "b: rc $rc"
grep -q "pr1sme-osinstall: block \([0-9]\|1[01]\):" "$LOG" && bad "a block of 0..11 was written" || ok "blocks 0..11 never written"
grep -q "pr1sme-osinstall: block 13: written and verified (0 pages programmed" "$LOG" && ok "block 13 (\"HP's firmware\") erased" || bad "block 13 not erased"
H install --backup "$D/A" --kit "$D/kit" --confirm "INSTALL PR1SME" > "$D/b2.out" 2>&1 && grep -q "0 blocks written, 0 erased" "$D/b2.out" &&
    ok "again: nothing to write" || { bad "b2"; cat "$D/b2.out"; }
! grep -qi "Bad block table written" "$LOG" && ok "no bad-block table written" || bad "a bad-block table was written"
[ "$fails" = 0 ] && echo "qemu-osinstall-test: all passed" || { echo "qemu-osinstall-test: $fails failed"; exit 1; }
