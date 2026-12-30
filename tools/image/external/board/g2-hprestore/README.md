# HP Prime G2 — the HP restore kit (HP OS back from the backup: writes blocks 4..4095 only)

`tools/image/build.sh g2-hprestore` (output `~/.cache/prisme/image/out-g2-hprestore/kit`). The
install kit of [`../g2-install`](../g2-install) with the write window at **blocks 4..4095** (the
whole chip but the four FCB blocks) and the tool that puts the owner's backup back there, fast,
for [`tools/g2/restore/restore-hp.sh`](../../../../g2/restore/README.md). Human procedure:
[`docs/GUIDE.md`](../../../../../docs/GUIDE.md#back-to-hp-os-fast-restore-from-the-backup).

| Here | What |
|---|---|
| `linux/linux.fragment` | after the G2 fragments: the install kit's MTD options, `CONFIG_PR1SME_NAND_WRITE_WINDOW` with `FIRST = 4`, `LAST = 4095`; nothing else that writes; `g_serial.n_ports=2` |
| `rootfs-overlay/etc/inittab` | board/g2's, plus `pr1sme-hprestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1` |
| `post-build.sh` | installs `pr1sme-hprestore`; refuses a root filesystem with any other MTD/UBI writing tool (the other kits' tools included) |

The kernel patches (the window, then its bounds 4..4095 and the bad-block table honoured,
`linux/hprestore`) and the device tree are in
[`platform/nand/g2-write-window`](../../../../../platform/nand/g2-write-window) (critical path);
BusyBox takes the backup kit's `busybox.fragment`.
