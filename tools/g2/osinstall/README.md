# tools/g2/osinstall — Pr1sme alone in the NAND (install-design §10.2, §10.3)

**Untested on hardware. Critical path.** Pr1sme's image (U-Boot, Linux, the device tree, the root
filesystem) written from block **77**, every other block of **12..4095** erased: HP's firmware
images and HP OS's storage are gone (they come back with
[`tools/g2/restore/restore-hp.sh`](../restore/README.md)). Blocks 0..11 (the loader, the DBBT) are
not touched. A start with no key then boots Pr1sme from the NAND (or shows the menu: `--default`). Human procedure:
[`docs/GUIDE.md`](../../../docs/GUIDE.md#pr1sme-alone-in-the-nand-install-and-boot).

| | |
|---|---|
| `install-pr1sme.sh --backup DIR --os-kit DIR --kit DIR [--default pr1sme\|menu] [--storage auto\|keep\|wipe]` | for the human: checks the backup and both kits, builds the image and reads it back with the menu's code, RAM-boots the Pr1sme install kit, prints the plan per block (the log), asks for `INSTALL PR1SME`, writes, checks everything again |
| `ramboot-os.uu` | the Pr1sme install kit's uuu script: the RAM-boot kit's, with the install device tree |
| `tests/qemu-osinstall-test.sh` | on QEMU (`tools/image/build.sh qemu-nandosinstall`, `nandsim`): the kernel's window 12..4095 on a running kernel and the whole install pipeline |
| `tests/qemu-osboot-test.sh` | on QEMU: the loader's first stage (no key, the rule) hands over to the menu image, which (default Pr1sme) loads Pr1sme from the region at once, checks every part and jumps to a stand-in U-Boot; the default menu and 3 held show the menu; the parts in DRAM byte for byte the kit's; HP OS refused, a damaged image and an empty region give the USB loading mode |

The programs: [`tools/recovery/g2-osinstall`](../../recovery/g2-osinstall); the image format:
[`platform/g2-loader/src/osimage.rs`](../../../platform/g2-loader/src/osimage.rs); the kernel window
(`linux/osinstall`) and the tree in [`platform/nand/g2-write-window`](../../../platform/nand/g2-write-window);
the kit in [`tools/image/external/board/g2-osinstall`](../../image/external/board/g2-osinstall).
