# tools/recovery/g2-hprestore — back to HP OS from the backup, fast (blocks 4..4095)

**Untested on hardware. Critical path (CODEOWNERS): it writes blocks 4..4095 of the NAND** (HP's
DBBT, firmware images and storage; never blocks 0..3, never a bad block). The human procedure:
[`tools/g2/restore/restore-hp.sh`](../../g2/restore/README.md),
[`docs/GUIDE.md`](../../../docs/GUIDE.md#back-to-hp-os-fast-restore-from-the-backup).

| | |
|---|---|
| `src/bin/pr1sme-hprestore.rs` | **on the calculator** (the HP restore kit, `/usr/sbin/pr1sme-hprestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1`): refuses any other layout, answers the computer |
| `src/mtd.rs` | its MTD access: the whole chip read-only (`MEMGETINFO`, `MEMGETBADBLOCK`, `MEMREAD` raw, only pages of 4..), the window device of blocks 4.. to the chip's end (`MEMERASE` of one of its blocks, `MEMWRITE` of one raw page, `MTD_OPS_RAW`), each after its window test (`tools/g2/check`: `check_hprestore_source`) |
| `src/plan.rs` | the writes: a declared plan (a range of 4..4095), blocks strictly ascending; per block: refuse a block outside the plan or not after the last, a block Linux's table calls bad, an image without the announced SHA-256; hash the neighbours; erase, check erased; program every page that is not all 0xFF, raw; read back and compare; the neighbours unchanged. The first failure ends the plan |
| `src/proto.rs`, `src/serve.rs` | the protocol (the backup's frames): `HELLO`, `HASH`/`RAW` (blocks 4.. only), `BEGIN first last`, `WRITE b sha256` + the image, `ERASE b` (the all-0xFF image made on the calculator: nothing sent) |
| `src/host.rs`, `src/bin/prisme-g2-hprestore.rs` | **on the computer**: the backup (`blocks.tsv`, `nand-raw.bin`), the calculator's hashes compared block by block (`decide`: bad / same / erase / write; the proof: only blocks already the backup's), the DBBT blocks 4..7 as the calculator's identity, the writes, the independent check of every good block afterwards |
| `src/flash.rs`, `src/window.rs` | the NAND interface and `FakeFlash` (sparse; erase sets 0xFF, programming clears bits, the window and the bad-block table enforced like the kernel, faults on demand); the window: blocks 4..4095, label `hp-restore` |

Tests: `cargo test -p prisme-g2-hprestore` (plans, faults: a bit that does not program, a failed
erase, a failed program, a bad block; never a write outside the window; the decision; the whole
pipeline over a socket pair: restore, proof, refusals) and on a running kernel with `nandsim`
(`tools/g2/restore/tests/qemu-hprestore-test.sh`).
