# platform/nand/g2-write-window — the NAND write windows of the restore kit (phase 3) and the install kit (phase 4a)

**Critical path (CODEOWNERS). Untested on hardware** (phase 3's window was run once on the owner's
G2, 2026-12-28: block 3 restored byte for byte). The only NAND write paths in Pr1sme: the kernel
side of phase 3 ([`tools/g2/restore`](../../../tools/g2/restore/README.md)) and of phase 4a
([`tools/g2/install`](../../../tools/g2/install/README.md)), used only by the restore kit
(`tools/image/build.sh g2-restore`), the install kit (`g2-install`) and their QEMU test images.

| | |
|---|---|
| `linux/patches/0001-mtd-add-PR1SME_NAND_WRITE_WINDOW-…` | `CONFIG_PR1SME_NAND_WRITE_WINDOW`, against Linux 6.18.66: nothing outside blocks `CONFIG_PR1SME_NAND_WINDOW_FIRST..LAST` (Kconfig `range 3 3`, `static_assert`) may be erased or programmed, raw only; the layers are listed in the patch's message and in [`tools/g2/restore/README.md`](../../../tools/g2/restore/README.md). Applied **instead of** the backup kit's read-only patch (both change the same functions). New code, GPL-2.0 (the files it patches). Both kits |
| `linux/install/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-0-3-install-kit.patch` | **the install kit only**, on top of the above: the window's bounds become blocks **0..3** (Kconfig `range 0 3`, defaults 0 and 3, the `static_assert` pinned to exactly 0 and 3); no other line changes |
| `linux/hprestore/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-4-4095-HP-restore-kit.patch` | **the HP restore kit only** (`tools/g2/restore/restore-hp.sh`), on top of the first: the window's bounds become blocks **4..4095** (Kconfig `range 4 4095`, the `static_assert` pinned to 4 and 4095) and `nand_erase_nand` honours Linux's in-RAM bad-block table again for a window from block 4 on (a bad block is never erased; the first patch's bypass exists only for HP's FCB blocks) |
| `linux/osinstall/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-12-4095-Pr1sme-install-kit.patch` | **the Pr1sme install kit only** (`tools/g2/osinstall/install-pr1sme.sh`): as the HP restore kit's, with the bounds **12..4095** (`range 12 4095`, `static_assert` 12 and 4095), the bad-block table honoured on erase |
| `linux/storage/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-512-4095-Pr1sme-storage.patch` | **the G2 kit only** (Pr1sme's files after a NAND boot, install-design §10.5): the bounds **512..4095** (`range 512 4095`, `static_assert` 512 and 4095); in the window ECC page writes of data only instead of raw ones (raw, OOB-only and spare-area writes refused), bad-block marks of a window block; the bad-block table honoured on erase. `check_nand_storage_patch` |
| `linux/imx6ull-hp-prime-g2-nand.dts` | the NAND boot's tree (in the NAND image only; the RAM boot's tree keeps the controller disabled): the backup kit's tree with its partition replaced by one, `pr1sme-data`, blocks 512..4095 (`reg = <0x4000000 0x1c000000>`), writeable |
| `linux/imx6ull-hp-prime-g2-osinstall.dts` | the backup kit's tree plus one partition, `pr1sme-os`, blocks 12..4095 (`reg = <0x180000 0x1fe80000>`), writeable |
| `linux/imx6ull-hp-prime-g2-hprestore.dts` | the backup kit's tree plus one partition, `hp-restore`, blocks 4..4095 (`reg = <0x80000 0x1ff80000>`), writeable |
| `linux/imx6ull-hp-prime-g2-restore.dts` | the backup kit's tree (included unchanged) plus one partition, `fcb3`, block 3 alone, writeable |
| `linux/imx6ull-hp-prime-g2-install.dts` | the backup kit's tree plus one partition, `fcb0-3`, blocks 0..3 (`reg = <0x0 0x80000>`), writeable |

`tools/g2/check` holds the built kits to all of it (`check_restore_nand`, `check_install_nand`,
`check_nand_window_patch`, `check_nand_install_patch`, `check_hprestore_nand`,
`check_nand_hprestore_patch`, the kernel configurations: 3..3 in the restore kit, 0..3 in the install
kit, 4..4095 in the HP restore kit), and refuses any of it in the RAM-boot and backup kits, the
install patch and tree in the restore kit, and the restore tree in the install kit.
