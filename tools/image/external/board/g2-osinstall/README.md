# HP Prime G2 — the Pr1sme install kit (Pr1sme's image into the NAND: writes blocks 77..4095 only)

`tools/image/build.sh g2-osinstall` (output `~/.cache/prisme/image/out-g2-osinstall/kit`). The
install kit of [`../g2-install`](../g2-install) with the write window at **blocks 77..4095** (everything after HP's
boot area and firmware copies) and the tool that writes Pr1sme's image there, for [`tools/g2/osinstall/install-pr1sme.sh`](../../../../g2/osinstall/README.md). Human procedure:
[`docs/GUIDE.md`](../../../../../docs/GUIDE.md#pr1sme-alone-in-the-nand-install-and-boot).

| Here | What |
|---|---|
| `linux/linux.fragment` | after the G2 fragments: the install kit's MTD options, `CONFIG_PR1SME_NAND_WRITE_WINDOW` with `FIRST = 77`, `LAST = 4095`; nothing else that writes; `g_serial.n_ports=2` |
| `rootfs-overlay/etc/inittab` | board/g2's, plus `pr1sme-osinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1` |
| `post-build.sh` | installs `pr1sme-osinstall`; refuses a root filesystem with any other MTD/UBI writing tool (the other kits' tools included) |

The kernel patches (the window, then its bounds 77..4095 and the bad-block table honoured,
`linux/osinstall`) and the device tree are in
[`platform/nand/g2-write-window`](../../../../../platform/nand/g2-write-window) (critical path);
BusyBox takes the backup kit's `busybox.fragment`.
