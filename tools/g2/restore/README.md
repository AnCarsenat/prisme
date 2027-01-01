# tools/g2/restore — phase 3: prove a restore, on NAND block 3 alone

**Untested on hardware. The first NAND write.** Phase 3 of writing Pr1sme to a calculator (route:
chain-load, HP untouched; each phase gated by the owner). The backup of phase 1 makes every later
phase reversible only once a restore has been seen to work: this writes back **block 3**, the
fourth copy of the boot ROM's FCB (the ROM reads it only if copies 0, 1 and 2 all fail to
decode), from the owner's backup, and checks it byte for byte. Block 3 already holds exactly the
backup's bytes, so the **visible effect of a successful run is none**. Human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-3-proving-a-restore-block-3-only).

| | |
|---|---|
| `restore.sh --backup DIR --block 3` | for the human: only block 3; checks the backup (`SHA256SUMS`, then block 3 against `blocks.tsv`), checks the restore kit (`tools/g2/check.sh`), RAM-boots it (`../ramboot/ramboot.sh --no-console`), logs the console, compares blocks 0..3 on the calculator with the backup (stops if any differs), asks for `WRITE BLOCK 3`, restores, checks on this computer, writes the log next to the backup folder. `--dry-run` stops before USB |
| `ramboot.uu` | the kit's uuu script: the RAM-boot kit's, with the restore device tree |
| `tests/restore-test.sh` | `restore.sh` refuses another block, a backup that does not vouch for block 3, a kit that is not a sound restore kit, before any USB step (synthetic backups only) |
| `tests/qemu-restore-test.sh` | on QEMU (`tools/image/build.sh qemu-nandrestore`, a test image with `nandsim`): the kernel's window on a running kernel (every erase, write and mark outside block 3 refused, the raw erase and program of block 3 allowed) and the whole restore over a UART from a synthetic backup |

The programs are in [`tools/recovery/g2-restore`](../../recovery/g2-restore) (`pr1sme-nandrestore` on
the calculator, `prisme-g2-restore` on the computer), the kernel's write window and the kit's device
tree in [`platform/nand/g2-write-window`](../../../platform/nand/g2-write-window), the kit's build in
[`tools/image/external/board/g2-restore`](../../image/external/board/g2-restore)
(`tools/image/build.sh g2-restore`, output `~/.cache/prisme/image/out-g2-restore/kit`, never
replacing the RAM-boot or backup kits).

## Back to HP OS, fast: `restore-hp.sh` (blocks 4..4095)

**Untested on hardware. Critical path.** The quick way back from a Pr1sme-only NAND to HP OS (and
the tool to prove it first, with HP OS in place): every block of **4..4095** put back from the
owner's backup, **only the blocks that differ**, never blocks 0..3 (the loader stays: RESET with
no key, or the menu's 1, starts HP; `tools/g2/install/uninstall.sh` afterwards gives the stock
calculator), never a bad block. Human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#back-to-hp-os-fast-restore-from-the-backup).

| | |
|---|---|
| `restore-hp.sh --backup DIR --prove FIRST..LAST` | **the proof** (HP OS intact): rewrites blocks FIRST..LAST, which must ALL already hold the backup's bytes (checked on the calculator first, else refused with nothing written), then compares everything; you type `PROVE RESTORE`. Nothing visible changes |
| `restore-hp.sh --backup DIR` | **the restore**: every block of 4..4095 that differs from the backup erased (the backup's is erased: nothing sent) or written raw from it; bad blocks never written; you type `RESTORE HP OS`. Run again after an interruption: it continues (only what still differs is written) |
| `ramboot-hp.uu` | the HP restore kit's uuu script: the RAM-boot kit's, with the HP restore device tree |
| `tests/qemu-hprestore-test.sh` | on QEMU (`tools/image/build.sh qemu-nandhprestore`, `nandsim` with a bad block): the kernel's window on a running kernel and the whole pipeline over a UART (restore, proof, a block HP wrote, refusals) |

Speed: the calculator hashes every block of the window and sends only the hashes (about 550 MB
read on the calculator, a few KB on the cable), the computer compares them with the backup's
`blocks.tsv`; then about a block per second is written (HP's used span on the owner's unit is
about 1 100 blocks). The programs: [`tools/recovery/g2-hprestore`](../../recovery/g2-hprestore); the
kernel window (`linux/hprestore`: bounds 4..4095, and Linux's bad-block table honoured on erase) and
the tree in [`platform/nand/g2-write-window`](../../../platform/nand/g2-write-window); the kit in
[`tools/image/external/board/g2-hprestore`](../../image/external/board/g2-hprestore)
(`tools/image/build.sh g2-hprestore`), checked by `tools/g2/check.sh` (`Kind::HpRestore`).

## The write-limiting layers (each checked by `tools/g2/check.sh` before the kit is used)

| Layer | What | Checked / proven |
|---|---|---|
| Device tree | the backup kit's tree (the whole chip one `read-only` partition, `/dev/mtd0`; no `nand-on-flash-bbt`) plus **one** partition, `fcb3`, `reg = <0x60000 0x20000>` (block 3 alone), the only one without `read-only` (`/dev/mtd1`) | the DTB parsed (`check_restore_nand`): exactly these two, in this order; `dtc` second opinion; fixtures for a wider, moved, read-only, mislabelled window, a writeable whole chip, a third partition |
| Kernel `CONFIG_PR1SME_NAND_WRITE_WINDOW` (blocks `CONFIG_PR1SME_NAND_WINDOW_FIRST..LAST`, Kconfig `range 3 3`, a `static_assert` that both are 3) | MTD core: erase and write refused (`-EROFS`) unless the whole operation is inside block 3 (chip offsets), writes unless raw with data; OTP, lock, unlock, panic write, bad-block mark always refused. Raw NAND core: `nand_exec_op()` lets reach the chip reads, STATUS, READID, PARAM, GET_FEATURES, RESET, and SEQIN / ERASE1 **only with a row address in block 3**, data out and PAGEPROG only after such a SEQIN, ERASE2 only after such an ERASE1 (state per chip; any other address command clears it); everything else (SET_FEATURES, RNDIN, lock, OTP, vendor commands) refused; timing mode 0; no bad-block table written; markbad refused; the window erased whatever Linux's in-RAM bad-block table says (HP's FCB pages store 0x00 at the marker byte). GPMI: write-protect pin asserted at init and released only while a (filtered) program or erase runs, asserted again on every path; `controller_wp`; ECC and OOB writes and markbad refused; raw writes of whole window pages, data and spare exactly as given; raw reads as stored | `.config` (the option, both values 3); the patch text (`check_nand_window_patch`: each guard in its function, the exact command filter, the exact window arithmetic, the WP pin lines, no write added; fixtures for each loosening); `build.sh` checks each window line is in the built kernel's source; QEMU: 16 refusals and 3 allowed operations on a running kernel |
| Kernel options | the backup kit's MTD allow-list; no UBI, UBIFS, JFFS2, mtdblock, MTD tests, nandsim, command-line partitions, partitioned master, nor the read-only patch | `.config` |
| Root filesystem | no NAND writing tool or applet but `pr1sme-nandrestore`, started by init on `ttyGS1` with `/dev/mtd0 /dev/mtd1`; not the backup kit's reader, no module | the cpio unpacked and listed (`check_restore_rootfs`) |
| The tool | `pr1sme-nandrestore`: opens the whole chip read-only (refused if writeable) and the window device only if labelled `fcb3`, at block 3, one block; `MEMERASE` once (block 3) and `MEMWRITE` once (one raw page of block 3), each after its window test; its protocol's one write request is `RESTORE 3 <sha256>` followed by the image | its source (`check_nandrestore_source`); `cargo test -p prisme-g2-restore` (refusals, faults) |
| The computer | only block 3; the backup must vouch for it; the calculator's blocks 0..3 must equal the backup's; the owner types `WRITE BLOCK 3`; the result checked on the computer too | `restore-test.sh`, `qemu-restore-test.sh`, the pipeline tests |

The normal (RAM-boot) and backup kits keep refusing every write: `check.sh` refuses the restore
kit's tree, kernel option, patch and tool in either (tests in `tools/g2/check`).

**Not testable before the calculator**: the GPMI part (the write-protect pin, raw page layout on
the real controller); `nandsim` has no write-protect pin and no GPMI. The first run on the device is
the proof, with the backup ready.
