# HP Prime G2 — the read-only NAND backup kit (phase 1)

`tools/image/build.sh g2-backup` (output `~/.cache/prisme/image/out-g2-backup/kit`). The RAM-boot
kit of [`../g2`](../g2) (the same U-Boot, RAM layout, root filesystem) whose Linux **reads** the
NAND, for [`tools/g2/backup`](../../../../g2/backup). Human procedure:
[`docs/GUIDE.md`](../../../../../docs/GUIDE.md#backing-up-the-calculators-storage-phase-1-read-only).

| Here | What |
|---|---|
| `linux/imx6ull-hp-prime-g2-backup.dts` | includes `../g2/linux/imx6ull-hp-prime-g2.dts` unchanged; enables `&gpmi` with zephray's NAND pins, **without** `nand-on-flash-bbt`, one `read-only` partition (the whole 512 MiB) |
| `linux/linux.fragment` | after the G2 fragments: MTD (mtdchar is in its core), OF partitions, raw NAND, GPMI, APBH DMA, `CONFIG_PR1SME_NAND_READONLY`; nothing that writes (UBI, UBIFS, JFFS2, mtdblock, tests, oops/pstore, command-line partitions, partitioned master); `g_serial.n_ports=2` (the data port, `ttyGS1`) |
| `linux/patches/0001-mtd-add-PR1SME_NAND_READONLY…` | the read-only kernel patch (MTD core, raw NAND core, BBT, GPMI). New code, GPL-2.0 (the files it patches) |
| `busybox.fragment` | BusyBox without `nandwrite`, `flashcp`, `flash_eraseall`, `flash_lock`, `flash_unlock`, the `ubi*` applets |
| `rootfs-overlay/etc/inittab` | board/g2's, plus `pr1sme-nanddump serve /dev/ttyGS1 /dev/mtd0` |
| `post-build.sh` | installs `pr1sme-nanddump`; refuses a root filesystem with an MTD/UBI writing tool |

## Provenance

- The NAND pin multiplexing and pad settings (`pinctrl_gpmi_nand`): zephray's
  `arch/arm/boot/dts/imx6ull-14x14-prime.dts`, <https://github.com/zephray/linux-imx-pne>, branch
  `imx_4.14.98_2.0.0_ga`, commit `371433a62906e13328dd50818e5206cec6b33ce3` (sha256
  `d38f542c…a489af9`), GPL-2.0-only, as the RAM-boot kit's tree. Its `nand-on-flash-bbt` is not
  taken.
- The kernel patch: written for Pr1sme against Linux 6.18.66; nothing from HP.

## Open on hardware

- Whether the G2's NAND chip answers through these pins and timing mode 0 as zephray's did, its
  ID (the console's `nand:` lines), and the write-protect bit the probe logs.
- If the chip needs a vendor `SET_FEATURES` at probe (some parts with on-die ECC do), the
  read-only filter refuses it and the probe fails: safe (nothing read, nothing written); report.
