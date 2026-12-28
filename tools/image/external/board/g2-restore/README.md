# HP Prime G2 — the NAND restore kit (phase 3, writes block 3 only)

`tools/image/build.sh g2-restore` (output `~/.cache/prisme/image/out-g2-restore/kit`). The backup
kit of [`../g2-backup`](../g2-backup) (the same U-Boot, RAM layout, BusyBox without NAND applets)
with exactly one change: a write window of block 3 and the tool that restores it, for
[`tools/g2/restore`](../../../../g2/restore). Human procedure:
[`docs/GUIDE.md`](../../../../../docs/GUIDE.md#phase-3-proving-a-restore-block-3-only).

| Here | What |
|---|---|
| `linux/linux.fragment` | after the G2 fragments: the backup kit's MTD options, `CONFIG_PR1SME_NAND_WRITE_WINDOW` with `FIRST = LAST = 3` instead of `CONFIG_PR1SME_NAND_READONLY`; nothing else that writes; `g_serial.n_ports=2` |
| `rootfs-overlay/etc/inittab` | board/g2's, plus `pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1` |
| `post-build.sh` | installs `pr1sme-nandrestore`; refuses a root filesystem with any other MTD/UBI writing tool (the backup kit's reader included) |

The kernel patch and the device tree are in
[`platform/nand/g2-write-window`](../../../../../platform/nand/g2-write-window) (critical path); BusyBox
takes the backup kit's `busybox.fragment`.
