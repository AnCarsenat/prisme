# tools/g2/osinstall — Pr1sme alone in the NAND (install-design §10.2, §10.3)

**Untested on hardware. Critical path.** Pr1sme's image (U-Boot, Linux, the device tree, the root
filesystem) written into blocks **77..4095**, every other block there erased: HP OS's storage is
gone (HP OS comes back with [`tools/g2/restore/restore-hp.sh`](../restore/README.md)). Blocks 0..76
(the loader, the DBBT, HP's firmware images) are not touched. The boot menu's **Pr1sme** then loads
it from the NAND (no computer). Human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#pr1sme-alone-in-the-nand-install-and-boot).

| | |
|---|---|
| `install-pr1sme.sh --backup DIR --os-kit DIR --kit DIR` | for the human: checks the backup and both kits, builds the image and reads it back with the menu's code, RAM-boots the Pr1sme install kit, prints the plan per block (the log), asks for `INSTALL PR1SME`, writes, checks everything again |
| `ramboot-os.uu` | the Pr1sme install kit's uuu script: the RAM-boot kit's, with the install device tree |
| `tests/qemu-osinstall-test.sh` | on QEMU (`tools/image/build.sh qemu-nandosinstall`, `nandsim`): the kernel's window 77..4095 on a running kernel and the whole install pipeline |
| `tests/qemu-osboot-test.sh` | on QEMU: the loader's first stage (no key, the Pr1sme-only rule) opens the menu, the menu loads Pr1sme from the region, checks every part and jumps to a stand-in U-Boot; the parts in DRAM byte for byte the kit's; HP OS refused, a damaged image and an empty region give the USB loading mode |

The programs: [`tools/recovery/g2-osinstall`](../../recovery/g2-osinstall); the image format:
[`platform/g2-loader/src/osimage.rs`](../../../platform/g2-loader/src/osimage.rs); the kernel window
(`linux/osinstall`) and the tree in [`platform/nand/g2-write-window`](../../../platform/nand/g2-write-window);
the kit in [`tools/image/external/board/g2-osinstall`](../../image/external/board/g2-osinstall).
