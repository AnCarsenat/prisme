# platform/nand/g2-write-window — the restore kit's NAND write window (phase 3)

**Critical path (CODEOWNERS). Untested on hardware.** The only NAND write path in Pr1sme today: the
kernel side of phase 3 ([`tools/g2/restore`](../../../tools/g2/restore/README.md)), used only by the
restore kit (`tools/image/build.sh g2-restore`) and its QEMU test image.

| | |
|---|---|
| `linux/patches/0001-mtd-add-PR1SME_NAND_WRITE_WINDOW-…` | `CONFIG_PR1SME_NAND_WRITE_WINDOW`, against Linux 6.18.66: nothing outside blocks `CONFIG_PR1SME_NAND_WINDOW_FIRST..LAST` (Kconfig `range 3 3`, `static_assert`) may be erased or programmed, raw only; the layers are listed in the patch's message and in [`tools/g2/restore/README.md`](../../../tools/g2/restore/README.md). Applied **instead of** the backup kit's read-only patch (both change the same functions). New code, GPL-2.0 (the files it patches) |
| `linux/imx6ull-hp-prime-g2-restore.dts` | the backup kit's tree (included unchanged) plus one partition, `fcb3`, block 3 alone, writeable |

`tools/g2/check` holds the built kit to all of it (`check_restore_nand`,
`check_nand_window_patch`, the kernel configuration), and refuses any of it in the RAM-boot and
backup kits. Widening the window (phase 4 writes blocks 0..3) is a new, reviewed change to the
Kconfig range, the `static_assert`, the device tree and the checker together.
