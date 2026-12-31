#!/usr/bin/env bash
# The G2 kit's storage (install-design section 10.5) on a RUNNING kernel, without a calculator: the
# test image (tools/image/build.sh qemu-nandstorage) has the G2 kit's storage options (MTD, the
# window at blocks 512..4095, UBI, UBIFS without fastmap) and both CONFIG_PR1SME_NAND_WRITE_WINDOW
# patches (the window, then platform/nand/g2-write-window/linux/storage), the G2 kit's BusyBox
# applets and its real storage script (S10pr1sme-storage), plus nandsim, a simulated 128 MiB NAND
# (the G2's page, spare and block sizes; block 519 bad), split on the command line: /dev/mtd0 blocks
# 512..1023 "pr1sme-data" (the NAND boot tree's partition), /dev/mtd1 blocks 504..519 writeable.
# Four boots of QEMU (nandsim forgets everything when QEMU exits: the first boot's storage is dumped
# and replayed into the next, page by page, as the chip would have kept it):
#   1. no PRISME_BOOT (a RAM boot): the kernel refuses (EROFS) erases, ECC and raw writes and
#      bad-block marks of blocks 504..511 and an erase across 511..512, and in blocks 512.. every raw,
#      spare-area and OOB-only write and the lock; it allows the erase, the ECC write of data and the
#      bad-block mark there, and never erases a bad block. The storage script attaches nothing;
#   2. PRISME_BOOT=nand, the region erased: the first start: UBI formats it, the volume "pr1sme" is
#      created, UBIFS mounted on /var/lib/pr1sme; files written (the home folder, a program, the exam
#      store, 3 MiB of random bytes), synced; the region dumped while mounted (a power cut);
#   3. PRISME_BOOT=nand on that dump: the same volume attached and mounted, no new volume, every file
#      as written (the 3 MiB byte for byte), writable again;
#   4. PRISME_BOOT=nand on a region whose first block holds something else (HP's data after
#      restore-hp.sh, say): refused, nothing attached, the block not changed.
#   (The GPMI driver's part, the write-protect pin and its ECC page write, needs the calculator.)
#
#   tools/g2/storage/tests/qemu-storage-test.sh      (needs tools/image/build.sh qemu-nandstorage)
set -uo pipefail
I=${PRISME_IMAGE_DIR:-${PRISME_CACHE:-$HOME/.cache/prisme}/image/out-qemu-nandstorage/images}
TIMEOUT=${PRISME_SMOKE_TIMEOUT:-240}
for f in zImage imx6ul-14x14-evk.dtb rootfs.cpio.gz; do
    [ -f "$I/$f" ] || { echo "qemu-storage-test: $I/$f missing (tools/image/build.sh qemu-nandstorage)"; exit 2; }
done
command -v dtc >/dev/null || { echo "qemu-storage-test: needs dtc"; exit 2; }
command -v python3 >/dev/null || { echo "qemu-storage-test: needs python3"; exit 2; }
D=$(mktemp -d)
QPID=
cleanup() { [ -z "$QPID" ] || kill "$QPID" 2>/dev/null; wait 2>/dev/null; rm -rf "$D"; }
trap cleanup EXIT
fails=0
ok() { echo "ok    $*"; }
bad() { echo "FAIL  $*"; fails=$((fails + 1)); }
dtc -q -I dtb -O dts "$I/imx6ul-14x14-evk.dtb" |
    awk '/serial@21e8000 \{/{f=1} f && /^\t*(dmas|dma-names) = /{next} f && /\};/{f=0} {print}' |
    dtc -q -I dts -O dtb -o "$D/evk.dtb" || { echo "qemu-storage-test: dtc failed"; exit 1; }
MTDID='NAND 128MiB 3,3V 8-bit'
PARTS="\"mtdparts=$MTDID:64m@64m(pr1sme-data),2m@63m(rwtest)\""

# An initramfs holding /dump.gz, appended to the image's (the kernel unpacks both).
extra_initrd() {
    python3 -I - "$1" "$2" <<'EOF'
import gzip, sys
data = open(sys.argv[1], 'rb').read()
def entry(name, mode, body):
    n = name.encode() + b'\0'
    h = '070701' + ''.join('%08x' % v for v in (1, mode, 0, 0, 1, 0, len(body), 0, 0, 0, 0, len(n), 0))
    out = h.encode() + n
    out += b'\0' * ((4 - len(out) % 4) % 4) + body
    return out + b'\0' * ((4 - len(out) % 4) % 4)
cpio = entry('dump.gz', 0o100644, data) + entry('TRAILER!!!', 0, b'')
open(sys.argv[2], 'wb').write(gzip.compress(cpio))
EOF
}

# boot NAME APPEND [INITRD]: one boot until "STTEST: end"; its console in $D/NAME.log.
boot() {
    local name=$1 append=$2 initrd=${3:-$I/rootfs.cpio.gz}
    : > "$D/$name.log"
    : > "$D/$name.uart2"
    qemu-system-arm -M mcimx6ul-evk -m 512M -display none \
        -kernel "$I/zImage" -dtb "$D/evk.dtb" -initrd "$initrd" \
        -append "console=ttymxc0,115200 loglevel=4 nandsim.id_bytes=0xec,0xf1,0x00,0x95 nandsim.badblocks=519 $PARTS $append" \
        -serial "file:$D/$name.log" -serial "file:$D/$name.uart2" &
    QPID=$!
    local t0
    t0=$(date +%s)
    until grep -q "STTEST: end" "$D/$name.log"; do
        if ! kill -0 "$QPID" 2>/dev/null; then bad "$name: QEMU exited"; tail -40 "$D/$name.log"; return 1; fi
        if [ $(( $(date +%s) - t0 )) -ge "$TIMEOUT" ]; then
            bad "$name: no 'STTEST: end' in ${TIMEOUT}s"; tr -d '\r' < "$D/$name.log" | tail -60; return 1
        fi
        sleep 0.5
    done
    sleep 1
    kill "$QPID" 2>/dev/null; wait "$QPID" 2>/dev/null; QPID=
    tr -d '\r' < "$D/$name.log" > "$D/$name.txt"
    grep -E "^(STTEST|STWIN|STREPLAY)" "$D/$name.txt" | grep -v "kmsg" | sed 's/^/  | /'
}
has() { grep -qF -- "$2" "$D/$1.txt"; }

echo "== 1. a RAM boot: the window, nothing attached"
boot window "STORAGE_TEST=window" || exit 1
has window "STTEST: mtd0 name=pr1sme-data flags=0x400 offset=67108864 size=67108864" && ok "mtd0: blocks 512..1023, writeable" || bad "mtd0"
has window "STTEST: mtd1 name=rwtest flags=0x400 offset=66060288 size=2097152" && ok "mtd1: blocks 504..519, writeable" || bad "mtd1"
n=$(grep -c "STWIN: ok .* refused (Read-only file system)" "$D/window.txt")
[ "$n" = 11 ] && ok "11 erases, writes, marks and locks outside blocks 512.. (or not ECC data writes) refused with EROFS" || bad "$n of 11 refused with EROFS"
n=$(grep -c "STWIN: ok .* allowed" "$D/window.txt")
[ "$n" = 4 ] && ok "the erase, the ECC data write and the bad-block mark of blocks 512.. allowed" || bad "$n of 4 window operations allowed"
has window "STWIN: ok erase of the bad block 518 refused" && ok "a bad block is never erased" || bad "the bad block 518 was erased"
has window "STWIN: done 0 failed" && ok "mtd-storagetest: 0 failed" || bad "mtd-storagetest failed"
has window "STTEST: state ram" && has window "STTEST: ubi none" && has window "STTEST: mount " && ! grep -q "STTEST: mount ubi0" "$D/window.txt" &&
    ok "no PRISME_BOOT: the storage script attaches and mounts nothing" || bad "the storage script did something on a RAM boot"
! grep -qi "Bad block table written" "$D/window.txt" && ok "no bad-block table written" || bad "a bad-block table was written"

echo "== 2. the first NAND boot: formatted, created, mounted, files written, a power cut"
boot first "PRISME_BOOT=nand STORAGE_TEST=first" || exit 1
has first "STTEST: state nand" && ok "the storage script says: files kept on the NAND" || bad "state"
has first "STTEST: mount ubi0:pr1sme ubifs" && ok "ubi0:pr1sme mounted on /var/lib/pr1sme (UBIFS)" || bad "not mounted"
has first "pr1sme-storage: first start on this NAND: creating the volume pr1sme" && ok "first start: the volume created" || bad "no volume created"
has first "STTEST: volumes 1 name pr1sme" && ok "one volume, pr1sme" || bad "volumes"
grep -q "STTEST: kmsg .*ubi0: attached mtd0" "$D/first.txt" && ok "UBI attached mtd0 (pr1sme-data)" || bad "UBI did not attach mtd0"
grep -q "STTEST: kmsg .*UBIFS.*default file-system created\|STTEST: kmsg .*UBIFS (ubi0:0): default file-system created" "$D/first.txt" &&
    ok "UBIFS created its file system on the empty volume" || bad "no UBIFS file system created"
has first "STTEST: dumped" || bad "no dump"
tr -d '\r' < "$D/first.uart2" | sed -n '/^STDUMP-BEGIN$/,/^STDUMP-END$/p' | sed '1d;$d' | base64 -d > "$D/dump.gz" 2>/dev/null &&
    gzip -t "$D/dump.gz" && ok "the region dumped ($(stat -c %s "$D/dump.gz") bytes compressed)" || { bad "the dump is not readable"; exit 1; }
big=$(sed -n 's/^STTEST: written big //p' "$D/first.txt")

echo "== 3. the next NAND boot: everything kept"
extra_initrd "$D/dump.gz" "$D/extra.cpio.gz" && cat "$I/rootfs.cpio.gz" "$D/extra.cpio.gz" > "$D/again.cpio.gz" || { bad "initrd"; exit 1; }
boot again "PRISME_BOOT=nand STORAGE_TEST=again" "$D/again.cpio.gz" || exit 1
grep -q "STREPLAY: [1-9][0-9]* pages of 32768 written" "$D/again.txt" && ok "the first boot's storage replayed into the erased chip" || bad "replay"
has again "STTEST: state nand" && has again "STTEST: mount ubi0:pr1sme ubifs" && ok "attached and mounted again" || bad "not mounted again"
! has again "creating the volume" && has again "STTEST: volumes 1 name pr1sme" && ok "the same volume: nothing created, nothing formatted" || bad "a volume was created again"
! grep -qi "empty MTD device detected\|default file-system created" "$D/again.txt" && ok "UBI and UBIFS found their data (no new format)" || bad "formatted again"
has again "STTEST: notes kept across the power cut" && has again "STTEST: program print(42)" &&
    has again "STTEST: hidden hidden by an exam" && ok "the home folder, the program and the exam store kept" || bad "files lost"
[ -n "$big" ] && has again "STTEST: big $big want $big" && ok "3 MiB of random bytes kept byte for byte ($big)" || bad "the big file differs"
has again "STTEST: writable again" && ok "writable again" || bad "not writable"

echo "== 4. a region holding something else: refused, untouched"
python3 -I -c "import gzip,os,sys; sys.stdout.buffer.write(gzip.compress(os.urandom(131072)))" > "$D/foreign.gz"
extra_initrd "$D/foreign.gz" "$D/extra2.cpio.gz" && cat "$I/rootfs.cpio.gz" "$D/extra2.cpio.gz" > "$D/foreign.cpio.gz" || { bad "initrd"; exit 1; }
boot foreign "PRISME_BOOT=nand STORAGE_TEST=foreign" "$D/foreign.cpio.gz" || exit 1
has foreign "STTEST: state refused" && has foreign "STTEST: ubi none" && ok "refused: nothing attached" || bad "a foreign region was attached"
has foreign "STTEST: first page unchanged by the script" && ok "the foreign block was not changed" || bad "the foreign block changed"
! grep -q "STTEST: mount ubi0" "$D/foreign.txt" && ok "/var/lib/pr1sme stays in RAM" || bad "mounted"

[ "$fails" = 0 ] && echo "qemu-storage-test: all passed" || { echo "qemu-storage-test: $fails failed"; exit 1; }
