#!/usr/bin/env bash
# restore.sh refuses a block other than 3, a backup that does not vouch for block 3 and a kit that
# is not a sound NAND restore kit, before touching any USB device; its --dry-run with the good kit
# and a synthetic backup prints the plan and stops. Never uses a real backup: the backups here are
# synthetic (a chip-sized image in a temporary folder, about 0.55 GB, erased but blocks 0..3).
# Needs the built restore kit for the kit cases (tools/image/build.sh g2-restore; the backup kit,
# if built, for "the backup kit refused"); touches no USB device.
#
#   tools/g2/restore/tests/restore-test.sh [RESTORE_KIT_DIR [BACKUP_KIT_DIR]]
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../../../.." && pwd)
C=${PRISME_CACHE:-$HOME/.cache/prisme}/image
KIT=${1:-$C/out-g2-restore/kit}
BKIT=${2:-$C/out-g2-backup/kit}
RS=$ROOT/tools/g2/restore/restore.sh
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
expect() { # expect NAME WANT_STATUS NEEDLE -- command...
    local name=$1 want=$2 needle=$3; shift 4
    local out st
    out=$("$@" < /dev/null 2>&1); st=$?
    if [ "$st" = "$want" ] && grep -qF -- "$needle" <<<"$out" && ! grep -q '== 4\. looking\|== 3\. RAM boot' <<<"$out"; then
        echo "ok    $name"
    else
        echo "FAIL  $name (status $st, want $want, looking for: $needle)"; echo "$out" | tail -15
        fails=$((fails + 1))
    fi
}
# A synthetic backup of a whole G2 chip (4096 blocks): blocks 0..3 hold a pattern, the rest erased.
python3 -I - "$T/good" <<'EOF'
import hashlib, os, sys
d = sys.argv[1]
os.makedirs(d)
RB = 64 * 2112
erased = b'\xff' * RB
he = hashlib.sha256(erased).hexdigest()
fcb = bytes((i * 7 + 3) & 0xff for i in range(2112)) + b'\xff' * (RB - 2112)
hf = hashlib.sha256(fcb).hexdigest()
with open(f'{d}/nand-raw.bin', 'wb') as f:
    for b in range(4096):
        f.write(fcb if b < 4 else erased)
rows = ['block\tbad\tread_errors_pass1\tread_errors_pass2\tsha256_pass1\tsha256_pass2\tnote']
rows += [f'{b}\t{int(b < 4)}\t0\t0\t{hf if b < 4 else he}\t{hf if b < 4 else he}\t' for b in range(4096)]
open(f'{d}/blocks.tsv', 'w').write('\n'.join(rows) + '\n')
open(f'{d}/manifest.txt', 'w').write('label=TEST\n')
EOF
(cd "$T/good" && sha256sum -- * > SHA256SUMS)

expect "block 2: refused" 1 "phase 3 restores block 3 only" -- "$RS" --backup "$T/good" --block 2 --dry-run --kit "$KIT"
expect "block 0: refused" 1 "phase 3 restores block 3 only" -- "$RS" --backup "$T/good" --block 0 --dry-run --kit "$KIT"
expect "no --block: refused" 1 "are required" -- "$RS" --backup "$T/good" --dry-run --kit "$KIT"
expect "no such backup: refused" 1 "no such backup folder" -- "$RS" --backup "$T/none" --block 3 --dry-run --kit "$KIT"
mkdir -p "$T/notabackup"
expect "a folder that is not a backup: refused" 1 "is not a backup folder" -- "$RS" --backup "$T/notabackup" --block 3 --dry-run --kit "$KIT"
cp -r "$T/good" "$T/tampered"
printf '\x00' | dd of="$T/tampered/nand-raw.bin" bs=1 seek=$((3 * 135168 + 7)) conv=notrunc status=none
expect "an image that changed since the backup: refused (SHA256SUMS)" 1 "does not match its SHA256SUMS" -- "$RS" --backup "$T/tampered" --block 3 --dry-run --kit "$KIT"
(cd "$T/tampered" && rm SHA256SUMS && sha256sum -- * > SHA256SUMS)
expect "an image that changed, resealed: refused (blocks.tsv)" 1 "does not match its record" -- "$RS" --backup "$T/tampered" --block 3 --dry-run --kit "$KIT"
rm -rf "$T/tampered"
cp -r "$T/good" "$T/flaky"
awk -F'\t' 'BEGIN{OFS="\t"} $1=="3"{$4=2} {print}' "$T/good/blocks.tsv" > "$T/flaky/blocks.tsv"
(cd "$T/flaky" && rm SHA256SUMS && sha256sum -- * > SHA256SUMS)
expect "block 3 read with errors by the backup: refused" 1 "read it with errors" -- "$RS" --backup "$T/flaky" --block 3 --dry-run --kit "$KIT"
rm -rf "$T/flaky"
if [ -f "$KIT/SHA256SUMS" ]; then
    expect "good kit and backup, --dry-run: plan, no USB" 0 "--dry-run: stopping here" -- "$RS" --backup "$T/good" --block 3 --dry-run --kit "$KIT"
    out=$("$RS" --backup "$T/good" --block 3 --dry-run --kit "$KIT" 2>&1)
    grep -q "EXACTLY as before" <<<"$out" && grep -q "NAND read-only but block 3" <<<"$out" &&
        echo "ok    the plan says the visible effect is none and names the block-3 tree" || { echo "FAIL  plan text"; fails=$((fails + 1)); }
    if [ -f "$BKIT/SHA256SUMS" ]; then
        expect "the backup kit: refused (not the restore kit)" 1 "is not the NAND restore kit" -- "$RS" --backup "$T/good" --block 3 --dry-run --kit "$BKIT"
    fi
    rm -rf "$T/kit"; cp -r "$KIT" "$T/kit"
    sed -i 's/CONFIG_PR1SME_NAND_WINDOW_LAST=3/CONFIG_PR1SME_NAND_WINDOW_LAST=4/' "$T/kit/linux.config"
    (cd "$T/kit" && rm -f SHA256SUMS && sha256sum -- * > SHA256SUMS)
    expect "a kit whose window is blocks 3..4: refused" 1 "the kit failed its safety check" -- "$RS" --backup "$T/good" --block 3 --dry-run --kit "$T/kit"
    rm -rf "$T/kit"; cp -r "$KIT" "$T/kit"
    echo x >> "$T/kit/nand-write-window.patch"
    expect "a kit changed after it was built: refused" 1 "the kit failed its safety check" -- "$RS" --backup "$T/good" --block 3 --dry-run --kit "$T/kit"
else
    echo "skip  the kit cases: no restore kit at $KIT (tools/image/build.sh g2-restore)"
fi
[ "$fails" = 0 ] && echo "restore-test: all passed" || { echo "restore-test: $fails failed"; exit 1; }
