# HP Prime G2 — the NAND install kit (phase 4a, writes blocks 0..3 only)

`tools/image/build.sh g2-install` (output `~/.cache/prisme/image/out-g2-install/kit`). The restore
kit of [`../g2-restore`](../g2-restore) (the backup kit's U-Boot, RAM layout and BusyBox without
NAND applets, the window patch) with the write window widened to **blocks 0..3** and the tool
that installs or uninstalls the chain-loader there, for [`tools/g2/install`](../../../../g2/install).
Human procedure: [`docs/GUIDE.md`](../../../../../docs/GUIDE.md#phase-4a-installing-the-loader).

| Here | What |
|---|---|
| `linux/linux.fragment` | after the G2 fragments: the restore kit's MTD options, `CONFIG_PR1SME_NAND_WRITE_WINDOW` with `FIRST = 0`, `LAST = 3`; nothing else that writes; `g_serial.n_ports=2` |
| `rootfs-overlay/etc/inittab` | board/g2's, plus `pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1` |
| `post-build.sh` | installs `pr1sme-nandinstall`; refuses a root filesystem with any other MTD/UBI writing tool (the restore kit's tool and the backup kit's reader included) |

The kernel patches (the window, then its widening to 0..3, `linux/install`) and the device tree
are in [`platform/nand/g2-write-window`](../../../../../platform/nand/g2-write-window) (critical
path); BusyBox takes the backup kit's `busybox.fragment`.
