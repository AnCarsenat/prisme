# tools/recovery/g2-restore — the block-3 restore (phase 3), both sides

**Untested on hardware. Critical path (CODEOWNERS): it writes the NAND.** The programs of phase 3
([`tools/g2/restore`](../../g2/restore/README.md), the human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-3-proving-a-restore-block-3-only)).

| | |
|---|---|
| `src/bin/pr1sme-nandrestore.rs` | **on the calculator** (the restore kit, `/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1`): refuses any other layout, answers the computer |
| `src/mtd.rs` | its MTD access: the whole chip read-only (`MEMGETINFO`, `MEMGETBADBLOCK`, `MEMREAD` raw), the window device (`MEMERASE` of its one block, `MEMWRITE` of one raw page, `MTD_OPS_RAW`). Nothing else (`tools/g2/check`: `check_nandrestore_source`) |
| `src/restore.rs` | the restore: refuse anything but block 3, an image of one raw block with the announced SHA-256; hash blocks 0..3; erase block 3 and check it reads erased; program every page that is not all 0xFF, raw; read back and compare; hash blocks 0..2 again |
| `src/proto.rs`, `src/serve.rs` | the protocol on the data port (the backup's frames): `HELLO`, `HASH a n` and `RAW a n` (blocks 0..3 only), `RESTORE 3 <sha256>` then `ready=1`, the image frame, the result. Nothing else writes |
| `src/bin/prisme-g2-restore.rs`, `src/host.rs`, `src/backup.rs` | **on the computer**: `check-backup`, `hello` (blocks 0..3 now against the backup, no write), `restore` (needs `--confirm "WRITE BLOCK 3"`), `find-port` |
| `src/flash.rs` | the NAND interface, and `FakeFlash` for tests (erase sets 0xFF, programming only clears bits, the kernel's window enforced, faults on demand) |
| `tests/pipeline.rs` | the whole restore over a socket pair from a synthetic backup: byte-exact, a block put back, a bit that does not program (caught by the read-back), a failed erase (nothing programmed), a failed program, a damaged image frame, every refused request; never a write outside block 3 |
