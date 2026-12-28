#!/usr/bin/env bash
# The NAND install kit's write window (blocks 0..3) and the whole install / uninstall pipeline on a
# RUNNING kernel, without a calculator: QEMU's i.MX6UL board has no NAND model, so the test image
# (tools/image/build.sh qemu-nandinstall) has the install kit's MTD options and both
# CONFIG_PR1SME_NAND_WRITE_WINDOW patches (the window, then its bounds 0..3), plus nandsim, a
# simulated 128 MiB NAND (2 KiB pages, 64-byte spare areas, 128 KiB blocks: the G2's), split on
# the command line like the install kit: /dev/mtd0 the whole chip read-only, /dev/mtd1 blocks 0..3,
# plus /dev/mtd2 blocks 0..7 writeable. The image proves:
#   - the whole chip cannot be opened for writing; on the blocks 0..7 partition the kernel refuses
#     (EROFS) erases of blocks 4, 5, 3..4 and 0..7, raw writes in blocks 4 and 7 and spanning 3..4,
#     ECC, spare-only and write() writes in block 0, bad-block marks of 0, 3, 4, lock and unlock;
#     it allows the raw erase and program of each of blocks 0..3 (mtd-installtest);
#   - pr1sme-nandinstall refuses a writeable read device and a window that is not blocks 0..3;
#   - the pipeline, over the second UART (a socket here, a USB serial port on the calculator), from
#     a synthetic backup (HP's documented FCB layout, tools/g2/install make-test-chip) and a loader
#     image made by the installer:
#       a. the boot area seeded from the backup (an uninstall over erased blocks: --allow-unknown);
#       b. an install stopped after two blocks (an interruption): blocks 3, 2 written, 1 and 0 the
#          backup's (the ROM would read block 0, HP's); the uninstall puts back 3 and 2 only;
#       c. the full install, 3, 2, 1, 0, read back byte for byte; installing again is refused;
#       d. the uninstall: blocks 0..3 the backup's again, byte for byte;
#       e. refusals: no typed confirmation, another calculator's backup, the calculator's own
#          refusals (a plan not descending, outside the window, no plan, out of order).
#   (The GPMI driver's part, the write-protect pin, needs the calculator: nandsim has no WP pin.)
#
#   tools/g2/install/tests/qemu-install-test.sh      (needs tools/image/build.sh qemu-nandinstall)
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandinstall/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-install-test: $I/$f missing (tools/image/build.sh qemu-nandinstall)"; exit 2; }
done
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
(cd "$ROOT" && cargo build -q --release --locked -p prisme-g2-install) || exit 1
HOST=${CARGO_TARGET_DIR:-$ROOT/target}/release/prisme-g2-install
FW=$ROOT/platform/g2-loader/firmware
FWT=${PRISME_FW_TARGET_DIR:-$FW/target}
(cd "$FW" && CARGO_TARGET_DIR=$FWT cargo build -q --release --locked) || exit 1
command -v dtc >/dev/null || { echo "qemu-install-test: needs dtc"; exit 2; }
D=$(mktemp -d)
LOG=$D/console.log
: > "$LOG"
cp "$FWT/armv7a-none-eabi/release/p1ld" "$D/p1ld.elf"
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-install-test: dtc failed"; exit 1; }
MTDID='NAND 128MiB 3,3V 8-bit'
APPEND="console=ttymxc0,115200 nandsim.id_bytes=0xec,0xf1,0x00,0x95 \"mtdparts=$MTDID:128m@0(nand)ro,512k@0(fcb0-3),1m@0(rwtest)\""
qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
    -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$I/rootfs.cpio.gz" -append "$APPEND" \
    -serial "file:$LOG" -serial "unix:$D/data.sock,server=on,wait=off" &
QPID=$!
cleanup() { kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }

# The synthetic backups: A, this "calculator's" (1024 blocks, as the simulated chip); B, another
# one's (its FCB differs).
"$HOST" make-test-chip --out "$D/A" --blocks 1024 > /dev/null || { bad "make-test-chip"; exit 1; }
"$HOST" make-test-chip --out "$D/B" --blocks 1024 --fw1-pages 71 > /dev/null || { bad "make-test-chip B"; exit 1; }
"$HOST" images --backup "$D/A" --loader "$D/p1ld.elf" --out "$D/imgA" --chip-blocks 1024 > "$D/imgA.txt" 2>&1 ||
    { bad "the install images of backup A"; cat "$D/imgA.txt"; exit 1; }
ok "the install images of the synthetic backup pass the installer's checks"
for k in 0 1 2 3; do
    IMG[$k]=$(sha256sum "$D/imgA/block$k.bin" | cut -d' ' -f1)
    BAK[$k]=$(python3 -I -c "import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],'rb').read()[$k*135168:($k+1)*135168]).hexdigest())" "$D/A/nand-raw.bin")
done

t0=$(date +%s)
until grep -q "INSTTEST: serving" "$LOG"; do
    kill -0 "$QPID" 2>/dev/null || { bad "QEMU exited"; tail -40 "$LOG"; exit 1; }
    [ $(( $(date +%s) - t0 )) -lt "$TIMEOUT" ] || { bad "no 'INSTTEST: serving' in ${TIMEOUT}s"; tr -d '\r' < "$LOG" | tail -60; exit 1; }
    sleep 0.5
done
tr -d '\r' < "$LOG" | grep -E "^(INSTTEST|INSTWIN)" | grep -v "kmsg" | sed 's/^/  | /'
grep -q "INSTTEST: mtd0 name=nand flags=0x0 offset=0 size=134217728" "$LOG" && ok "mtd0: the whole chip, read-only" || bad "mtd0"
grep -q "INSTTEST: mtd1 name=fcb0-3 flags=0x400 offset=0 size=524288" "$LOG" && ok "mtd1: blocks 0..3, writeable" || bad "mtd1"
grep -q "INSTWIN: ok open(whole chip, read-only partition, O_RDWR) refused (Permission denied)" "$LOG" && ok "the whole chip cannot be opened for writing" || bad "O_RDWR"
n=$(grep -c "INSTWIN: ok .* refused (Read-only file system)" "$LOG")
[ "$n" = 16 ] && ok "16 erases, writes, marks and locks outside blocks 0..3 (or not raw) refused with EROFS" || bad "$n of 16 refused with EROFS"
n=$(grep -c "INSTWIN: ok .* allowed" "$LOG")
[ "$n" = 12 ] && ok "the raw erase and program of each of blocks 0..3 allowed (12 operations)" || bad "$n of 12 window operations allowed"
grep -q "INSTWIN: ok blocks 0..7 erased (4..7 never written)" "$LOG" && ok "nothing outside blocks 0..3 written" || bad "outside writes"
grep -q "INSTWIN: ok no block marked bad" "$LOG" && ok "no block marked bad" || bad "marked bad"
grep -q "INSTWIN: done 0 failed" "$LOG" && ok "mtd-installtest: 0 failed" || bad "mtd-installtest failed"
grep -q "INSTTEST: ok pr1sme-nandinstall refuses a writeable read device" "$LOG" && ok "pr1sme-nandinstall refuses a writeable whole-chip device" || bad "writeable read device accepted"
grep -q "INSTTEST: ok pr1sme-nandinstall refuses a window device that is not blocks 0..3" "$LOG" && ok "pr1sme-nandinstall refuses a window that is not blocks 0..3" || bad "wrong window accepted"
grep -q "write window blocks 0..3 only" "$LOG" && ok "the kernel reports the window: blocks 0..3" || echo "note  (the GPMI probe line is not printed by nandsim)"

H() { "$HOST" "$@" --port "$D/data.sock" --chip-blocks 1024; }
echo "== a. the boot area seeded from the backup (uninstall over erased blocks)"
H uninstall --backup "$D/A" --confirm "UNINSTALL LOADER" > "$D/a0.out" 2>&1
[ $? = 1 ] && grep -q "allow-unknown" "$D/a0.out" && ok "erased blocks 0..3 and nothing recognised: refused without --allow-unknown" || { bad "a0"; cat "$D/a0.out"; }
H uninstall --backup "$D/A" --confirm "UNINSTALL LOADER" --allow-unknown --log "$D/a.log" > "$D/a.out" 2>&1 &&
    grep -q "UNINSTALLED" "$D/a.out" && ok "blocks 0..3 written from the backup in the order 3, 2, 1, 0 and read back" || { bad "seed"; cat "$D/a.out"; }

echo "== b. an install interrupted after two blocks"
H install --backup "$D/A" --loader "$D/p1ld.elf" --confirm "INSTALL LOADER" --stop-after 2 --log "$D/b.log" > "$D/b.out" 2>&1
rc=$?
[ $rc = 1 ] && grep -q "Block 0 is untouched" "$D/b.out" && ok "stopped after blocks 3 and 2: block 0 untouched (HP's FCB copy, the ROM's first)" || { bad "b: rc $rc"; cat "$D/b.out"; }
H hello --backup "$D/A" --loader "$D/p1ld.elf" > "$D/b2.out" 2>&1
grep -q "block 0: HP's" "$D/b2.out" && grep -q "block 1: HP's" "$D/b2.out" && grep -q "block 2: the loader's install image" "$D/b2.out" &&
    grep -q "block 3: the loader's install image" "$D/b2.out" && ok "the calculator holds: 0 and 1 HP's, 2 and 3 the install images" || { bad "b2"; cat "$D/b2.out"; }
H uninstall --backup "$D/A" --confirm "UNINSTALL LOADER" --log "$D/b3.log" > "$D/b3.out" 2>&1 &&
    grep -q "writing blocks \[3, 2\]" "$D/b3.out" && grep -q "UNINSTALLED" "$D/b3.out" &&
    ok "the uninstall put back blocks 3 and 2 only, byte for byte" || { bad "b3"; cat "$D/b3.out"; }

echo "== c. the full install"
H install --backup "$D/A" --loader "$D/p1ld.elf" --confirm "yes" > "$D/c0.out" 2>&1
[ $? = 1 ] && grep -q "needs --confirm" "$D/c0.out" && ok "no write without the typed confirmation" || { bad "c0"; cat "$D/c0.out"; }
H install --backup "$D/A" --loader "$D/p1ld.elf" --confirm "INSTALL LOADER" --log "$D/c.log" > "$D/c.out" 2>&1
rc=$?
sed -n '/== writing/,$p' "$D/c.out" | sed 's/^/  | /'
[ $rc = 0 ] && grep -q "INSTALLED" "$D/c.out" && ok "installed: blocks 3, 2, 1, 0 written and read back byte for byte (exit 0)" || { bad "c: rc $rc"; cat "$D/c.out"; }
order=$(grep -o "pr1sme-nandinstall: writing block [0-9]" "$LOG" | tail -4 | awk '{print $NF}' | tr -d '\n')
[ "$order" = 3210 ] && ok "the calculator's log: blocks written in the order 3, 2, 1, 0" || bad "order $order"
for k in 0 1 2 3; do
    grep -q "^block $k now SHA-256 ${IMG[$k]}" "$D/c.log" || bad "block $k is not its install image"
done
grep -q "^block 0 now SHA-256 ${IMG[0]}" "$D/c.log" && ok "every block's SHA-256 is its install image's" || true
H install --backup "$D/A" --loader "$D/p1ld.elf" --confirm "INSTALL LOADER" > "$D/c2.out" 2>&1
[ $? = 1 ] && grep -q "is not the backup's" "$D/c2.out" && ok "installing again is refused before any write" || { bad "c2"; cat "$D/c2.out"; }

echo "== e. refusals"
H uninstall --backup "$D/B" --confirm "UNINSTALL LOADER" > "$D/e1.out" 2>&1
[ $? = 1 ] && grep -q "is it this calculator's" "$D/e1.out" && ok "another calculator's backup: nothing recognised, nothing written" || { bad "e1"; cat "$D/e1.out"; }
python3 -I - "$D/data.sock" <<'EOF' && ok "the calculator refuses plans that are not descending or leave the window, and writes outside a plan" || bad "protocol refusals"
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
answers = [ask("BEGIN 0123"), ask("BEGIN 43"), ask("BEGIN 33"), ask("WRITE 3 " + h), ask("BEGIN 32"), ask("WRITE 2 " + h)]
want = [b"refused", b"refused", b"refused", b"no plan", b"plan=32", b"not the plan's next block"]
bad = [(i, a[:120]) for i, (a, w) in enumerate(zip(answers, want)) if w not in a]
if bad:
    print(bad)
    sys.exit(1)
EOF

echo "== d. the uninstall"
H uninstall --backup "$D/A" --confirm "UNINSTALL LOADER" --log "$D/d.log" > "$D/d.out" 2>&1
rc=$?
sed -n '/== blocks 0..3/,$p' "$D/d.out" | sed 's/^/  | /'
[ $rc = 0 ] && grep -q "UNINSTALLED" "$D/d.out" && ok "uninstalled (exit 0)" || { bad "d: rc $rc"; cat "$D/d.out"; }
for k in 0 1 2 3; do
    grep -q "^block $k now SHA-256 ${BAK[$k]}" "$D/d.log" || bad "block $k is not the backup's"
done
grep -q "^block 3 now SHA-256 ${BAK[3]}" "$D/d.log" && ok "blocks 0..3: the backup's SHA-256, byte for byte" || true
H hello --backup "$D/A" > "$D/d2.out" 2>&1
[ "$(grep -c ": HP's (the backup's bytes)" "$D/d2.out")" = 4 ] && ok "afterwards all four blocks read as the backup's" || { bad "d2"; cat "$D/d2.out"; }
! grep -qi "bbt.*writ\|Bad block table written" "$LOG" && ok "no bad-block table written" || bad "a bad-block table was written"
[ "$fails" = 0 ] && echo "qemu-install-test: all passed" || { echo "qemu-install-test: $fails failed"; exit 1; }
