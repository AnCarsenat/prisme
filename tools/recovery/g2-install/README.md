# tools/recovery/g2-install — the calculator's side of install and uninstall (phase 4a)

**Untested on hardware. Critical path (CODEOWNERS): it writes the NAND's boot area (blocks 0..3).**
The computer's side and the human procedure: [`tools/g2/install`](../../g2/install/README.md),
[`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-4a-installing-the-loader).

| | |
|---|---|
| `src/bin/pr1sme-nandinstall.rs` | **on the calculator** (the install kit, `/usr/sbin/pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1`): refuses any other layout, answers the computer |
| `src/mtd.rs` | its MTD access: the whole chip read-only (`MEMGETINFO`, `MEMGETBADBLOCK`, `MEMREAD` raw), the window device of blocks 0..3 (`MEMERASE` of one of its blocks, `MEMWRITE` of one raw page, `MTD_OPS_RAW`), each after its window test. Nothing else (`tools/g2/check`: `check_nandinstall_source`) |
| `src/plan.rs` | the writes: a declared plan of 1..4 blocks of 0..3, strictly descending; per block: refuse anything but the plan's next block and an image with the announced SHA-256; hash blocks 0..3; erase, check erased; program every page that is not all 0xFF, raw; read back and compare; the other blocks unchanged. The first failure ends the plan |
| `src/proto.rs`, `src/serve.rs` | the protocol (the backup's frames): `HELLO`, `HASH`/`RAW` (blocks 0..3 only), `BEGIN 3210`, `WRITE b sha256` + the image frame, the result |
| `src/flash.rs`, `src/window.rs` | the NAND interface and `FakeFlash` (erase sets 0xFF, programming clears bits, the window enforced, faults on demand); the window: blocks 0..3, label `fcb0-3` |

Tests: `cargo test -p prisme-g2-nandinstall` (plans, faults: a bit that does not program, a failed
erase, a failed program; never a write outside the window), the pipeline with the computer's side
(`tools/g2/install/tests/pipeline.rs`) and on a running kernel with `nandsim`
(`tools/g2/install/tests/qemu-install-test.sh`).
