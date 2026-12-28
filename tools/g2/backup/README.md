# tools/g2/backup — read-only NAND backup of the HP Prime G2 (phase 1)

**Untested on hardware.** Phase 1 of writing Pr1sme to a calculator (route: chain-load, HP
untouched; each phase gated by the owner): a full copy of the calculator's NAND — HP's
bootloader, HP OS, the owner's data — to the computer, **read only**, twice compared, kept in two
places. It is what makes every later phase reversible (ADR-0013 step 2). Phase 2 analyses it on
the computer (the i.MX ROM's documented NAND structures only: FCB, DBBT, boot stream positions),
phase 3 proves a restore, phase 4 installs. The human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#backing-up-the-calculators-storage-phase-1-read-only).

| | |
|---|---|
| `backup.sh` | for the human: checks the backup kit, builds the receiver, RAM-boots the kit (`../ramboot/ramboot.sh --no-console`), logs the console, receives the NAND, writes the folder, copies it to a second place and checks the copy. `--dry-run` stops before touching USB |
| `ramboot.uu` | the kit's uuu script: the RAM-boot kit's, with the backup device tree |
| `src/bin/pr1sme-nanddump.rs` | **on the calculator** (`/usr/sbin/pr1sme-nanddump`, started by init on `ttyGS1`): opens `/dev/mtd0` read-only, refuses it if MTD says it is writeable, answers the computer's requests |
| `src/mtd.rs` | its MTD access: `MEMGETINFO`, `MEMGETBADBLOCK`, `MEMREAD` (raw: data and spare areas as stored; or through ECC, with the correction counts). Nothing else (`tools/g2/check`: `check_nanddump_source`) |
| `src/bin/prisme-g2-backup.rs`, `src/receive.rs` | **on the computer**: `receive` (the backup), `find-port`, `seal` |
| `src/proto.rs` | the protocol on the data port: requests `HELLO`, `RAW a n`, `HASH a n`, `ECC a n`, `STOP` (nothing writes); frames `P1BK kind flags block len payload SHA-256(header+payload)` |
| `tests/pipeline.rs` | the pipeline without a calculator: a fake NAND with bad blocks, an unreadable page, bits that flip on some reads; a link that damages a frame and adds noise (`cargo test -p prisme-g2-backup`, run by the gauntlet, also on ARM) |
| `tests/qemu-readonly-test.sh` | on QEMU (`tools/image/build.sh qemu-nandtest`, a test image with `nandsim`): the read-only layers on a running kernel, and the whole pipeline over a UART |
| `tests/backup-test.sh` | `backup.sh` refuses unsound kits before any USB step (needs the built kits) |

## How the copy is taken

1. `HELLO`: the reader describes the NAND (geometry, Linux's in-RAM bad-block table, built by
   reading the factory markers), its read-only checks (`writeable=no`) and the kernel's NAND
   messages (among them the patch's line: `pr1sme: read-only …, write-protect pin asserted`).
2. **Pass 1**, `RAW 0 4096`: every block, every page as stored: 2048 data bytes then the 64-byte
   spare area (OOB), no ECC, no block-mark swap (the patch makes the GPMI's raw read return the
   physical bytes). 4096 × 64 × 2112 bytes = **553 648 128 bytes (528 MiB)**. Each frame's SHA-256
   is checked; a damaged one is asked again (`STOP`, drain, re-request). The reader's SHA-256 of
   the whole range must equal the image's.
3. **The boot area through ECC**, `ECC 0 32` (4 MiB): data areas corrected with *Linux's* BCH
   layout, and per page: corrected bit flips, uncorrectable steps. HP's layout may differ (the
   FCB itself uses its own ECC): this is for comparison; phase 2 decodes the raw image.
4. **Pass 2**, `HASH 0 4096`: every block read again, only its SHA-256 sent; compared with pass 1
   on both sides (the reader keeps pass 1's hashes, 128 KiB). The reader's SHA-256 of the second
   read must equal the image's.
5. A block that read differently or with a read error is read twice more. All versions go to
   `flaky/`; the image keeps the version most error-free reads agree on (pass 1 when none
   agree). Reported in `summary.txt` and `manifest.txt`, never hidden.

**Speed** (estimate; the USB serial gadget, not the NAND, sets it): about 1 to 3 MB/s, so pass 1
takes 3 to 9 minutes; pass 2 is bound by the NAND (timing mode 0, the patch never raises it) and
SHA-256 on the 396 MHz Cortex-A7: about 2 to 4 minutes.

## The backup folder

`~/.local/share/pr1sme/backups/<name>-<date>-<time>/`, copied to `~/Pr1sme-backups/<same>/`
(`--dest`, `--copy`; `<name>`: `--serial`, e.g. the last characters of the serial number):

| File | |
|---|---|
| `nand-raw.bin` | the whole chip, raw: block after block, page after page, 2048 data + 64 spare bytes, as stored |
| `boot-ecc.bin`, `boot-ecc.tsv` | the boot area's data areas through Linux's ECC; per page: status, corrected, uncorrectable, max bit flips |
| `blocks.tsv` | per block: bad (Linux's table), read errors per pass, SHA-256 of pass 1 and pass 2, notes |
| `flaky/` | only if some block read differently: every version of it |
| `manifest.txt` | the kit (`KIT-INFO`), the reader's description, every result and hash |
| `summary.txt` | the short report |
| `console.log` | the USB console during the backup |
| `SHA256SUMS` | of every file (`sha256sum -c SHA256SUMS`) |

**What to send back**: `summary.txt`, `manifest.txt` and `console.log` — not the image, which
holds HP's firmware and the owner's data, and is never committed or published (ADR-0003).

## The read-only layers (each checked by `tools/g2/check.sh` before the kit is used)

| Layer | What | Checked |
|---|---|---|
| Device tree | NAND controller enabled only in `imx6ull-hp-prime-g2-backup.dtb`; no `nand-on-flash-bbt` (no bad-block table written, it lives in RAM); one partition, the whole chip, `read-only` (mtdchar refuses to open it for writing; the MTD core refuses writes, erases and marks on it) | the DTB parsed; `dtc` second opinion |
| Kernel patch `CONFIG_PR1SME_NAND_READONLY` | `-EROFS` from every MTD write, erase, OTP write/lock, chip lock and bad-block mark; the raw NAND core lets only read commands (and RESET) reach the chip and never sends data; timing mode 0 (no SET_FEATURES); no bad-block table written; GPMI writes refused, the write-protect pin kept asserted, raw reads as stored | `.config`; the patch text (each guard in its function, the exact command list, no write added); `build.sh` checks each guard is in the built kernel's source |
| Kernel options | MTD options only from an allow-list; no UBI, UBIFS, JFFS2, mtdblock, MTD tests, mtdoops/pstore, nandsim, command-line partitions, partitioned master | `.config` |
| Root filesystem | no `nandwrite`, `flash_erase`, `flashcp`, `kobs-ng`, `ubiformat`, `mtd_debug`…, file or BusyBox applet | the cpio unpacked and listed; `busybox.config` |
| The reader | opens `/dev/mtd0` read-only, refuses a writeable device, three read ioctls; the protocol has no write request | its source (`check_nanddump_source`); tests |

On QEMU (`tests/qemu-readonly-test.sh`), on a writeable `nandsim` partition, `write()`, erase,
OOB/page writes, bad-block marks, lock and unlock are all refused with `EROFS`, and the read-only
partition cannot be opened for writing.

The RAM-boot kit is unchanged: it still has no NAND access at all, and `check.sh` still refuses it
any.
