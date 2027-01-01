# tools/recovery/g2-osinstall — Pr1sme alone in the NAND (blocks 12..4095)

**Untested on hardware. Critical path (CODEOWNERS): it writes blocks 12..4095 of the NAND**: Pr1sme
from block 77, HP's firmware images (12..76) and HP OS's storage erased (never blocks 0..11: the
loader, the DBBT; never a bad block). The human procedure: [`tools/g2/osinstall`](../../g2/osinstall/README.md),
[`docs/GUIDE.md`](../../../docs/GUIDE.md#pr1sme-alone-in-the-nand-install-and-boot). Back to HP OS:
`tools/g2/restore/restore-hp.sh`.

| | |
|---|---|
| `src/bin/pr1sme-osinstall.rs` | **on the calculator** (the Pr1sme install kit, `/usr/sbin/pr1sme-osinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1`): the HP restore kit's tool (`tools/recovery/g2-hprestore`) with the window 12..4095 |
| `src/mtd.rs`, `src/plan.rs`, `src/proto.rs`, `src/serve.rs`, `src/flash.rs`, `src/window.rs` | as the HP restore tool's (proven on the owner's G2), with the window 12..4095 and the label `pr1sme-os` (`tools/g2/check`: `check_osinstall_source`) |
| `src/image.rs` | **on the computer**: Pr1sme's image from the G2 kit (`prisme_g2_loader::osimage`: the header with each part's SHA-256 and the bad-block skip map, the stream across bad blocks, every page with HP's FCB layout and our metadata); U-Boot checked (its headers, Pr1sme's DRAM set-up as its DCD, the `pr1sme_nand` hand-over); every page decoded back by the layout crate and the loader; the menu's own `find_header` and `load` run over the image (`simulate`) |
| `src/host.rs`, `src/bin/prisme-g2-osinstall.rs` | the calculator's hashes compared block by block with the targets (`decide`: write / erase / same / bad, listed per block with both hashes), the writes ascending, the independent check of every block afterwards; `make-test-kit` for the tests |

Tests: `cargo test -p prisme-g2-osinstall` (the image across bad blocks read back by the menu's code,
a foreign U-Boot refused, the plan, the writer's faults, the pipeline over a socket pair: HP's
firmware and storage erased, blocks 0..11 untouched, a new bad block refused), on a running kernel with `nandsim`
(`tools/g2/osinstall/tests/qemu-osinstall-test.sh`), and the boot from the NAND on QEMU
(`tools/g2/osinstall/tests/qemu-osboot-test.sh`).
