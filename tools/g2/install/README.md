# tools/g2/install — phases 4a, 4b: install and uninstall the NAND chain-loader

**Untested on hardware. It rewrites the boot area (blocks 0..3).** The human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#phase-4a-installing-the-loader). The loader:
[`platform/g2-loader`](../../../platform/g2-loader/README.md). The design:
[`docs/pr1sme/install-design.md`](../../../docs/pr1sme/install-design.md) §2–§5.

| | |
|---|---|
| `install.sh --backup DIR` | for the human: checks the backup, builds the loader and the install images and checks them (no device), checks the install kit, RAM-boots it, shows blocks 0..3, asks for `INSTALL LOADER`, writes 3, 2, 1, 0 (each verified before the next), checks again on this computer, logs next to the backup. `--dry-run`, `--hp-start rom`, `--menu-on-reset REG:MASK:VALUE` (phase 4b, off by default: a plain RESET opens the boot menu when `(REG & MASK) == VALUE`, REG `srsr`, `hpsr` or `lpsr`; only from the H2 facts, docs/GUIDE.md "Phase 4b") |
| `uninstall.sh --backup DIR` | the undo: RAM-boots the install kit (or `--no-ramboot`), shows blocks 0..3 (each must be the backup's, an install of ours from this backup, or erased; else `--allow-unknown`), asks for `UNINSTALL LOADER`, puts back every block that differs, 3 to 0, verified. Needs only the backup |
| `build-loader.sh` | the loader's production build (`platform/g2-loader/firmware`, `--locked`), refused if it is a QEMU test build; its SHA-256 |
| `ramboot.uu` | the install kit's uuu script: the RAM-boot kit's with the install device tree |
| `src/` (`prisme-g2-install`) | `loader.rs` the loader's boot image (IVT, boot data, configuration block, budget 32 pages); `fcb.rs` the new FCB (HP's, four fields changed, checksum, BCH40 like HP's; refuses unless re-encoding HP's FCB reproduces HP's bytes); `images.rs` blocks 0..3, the installed chip decoded with `tools/g2/layout`, the loader's own logic run over it; `session.rs`, `classify.rs` the checks around the writes; `synth.rs` synthetic chips for the tests |
| `tests/pipeline.rs` | install and uninstall over a socket pair with the calculator's tool on a fake NAND: byte-exact, interrupted, failed, another loader version, another calculator's backup, the calculator's refusals |
| `tests/qemu-loader-test.sh` | the loader on QEMU (test build: NAND and keys in RAM): HP's start, keys 1/2, every fallback, the production build; the boot menu (3 held, or `--menu-on-reset`): its framebuffer equal to the golden image (`fb-vs-png.py`), each entry, "HP once", power off |
| `tests/qemu-install-test.sh` | the install kit's kernel window 0..3 on QEMU with `nandsim` (`tools/image/build.sh qemu-nandinstall`) and the whole pipeline over a UART |

## The safety layers, from the computer to the chip

| Layer | What |
|---|---|
| The images | built only from this backup's blocks 0..3 (vouched for by `blocks.tsv`, the four FCB copies identical and clean); the new FCB differs from HP's in exactly four words and the checksum (checked by decoding it again); the whole chip after the install decoded as the ROM would (FCB copies, Firmware 1 = the loader, Firmware 2 = HP's firmware 1 unchanged, DBBT unchanged); the loader's own logic run over that chip must read HP's image exactly as `tools/g2/layout` does |
| The computer | install only if blocks 0..3 are exactly the backup's; uninstall only if each is the backup's, ours from this backup, or erased (else `--allow-unknown`); the typed confirmation; descending order; stop at the first failure; everything read back and compared again |
| The calculator's tool | writes only in a declared, strictly descending plan of blocks 0..3; each image checked against its SHA-256 before the erase; erase verified; read-back compared; the other blocks re-hashed; a failure ends the plan |
| The kernel | `CONFIG_PR1SME_NAND_WRITE_WINDOW` 0..3 (the restore kit's patch, then the install patch that changes only its bounds): MTD core, raw NAND command filter (program/erase commands only with a row address in blocks 0..3), GPMI write-protect pin; no bad-block table, no markbad |
| The device tree | the whole chip read-only, one writeable partition `fcb0-3` = blocks 0..3 |
| `tools/g2/check` | the kit: tree, kernel configuration (0..3), both patches as text (the install patch: the bounds and nothing else), root filesystem (`pr1sme-nandinstall` the only writer), the tool's MTD code; the restore kit keeps 3..3 and refuses every install part, the backup and RAM-boot kits refuse both |

Interrupted at any point, at least three of the four FCB copies are whole (HP's or ours, both start
HP), and block 0 is written last.
