# HP Prime G2 board support — pending hardware facts

The G2 image (`tools/image/build.sh g2`) is deliberately not built yet: its device tree and
kernel fragment need facts confirmed on real units, not guesses (AGENTS.md, `boot/CONTRACT.md`).

## Known so far (desk research, to confirm on our units; sources in `docs/HARDWARE.md`)

- SoC i.MX6ULL (Cortex-A7), **256 MiB DDR3 at 0x80000000**.
- Mainline Linux has **no** HP Prime device tree. The starting point is zephray's *prinux*
  work (GPL-2.0): `zephray/linux-imx-pne`, `arch/arm/boot/dts/imx6ull-14x14-prime.dts` (and its
  `-nobbt` variant) plus an mxsfb patch for the panel (ILI9322, LCDIF 8-bit serial RGB). Nothing
  from it is copied here yet; importing it needs a licence/provenance note (AGENTS.md).
- Mainline drivers exist for the other blocks (PF1550 PMIC/charger/on-key, Goodix touch,
  imx_keypad, chipidea USB); the likely gap is LCDIF serial RGB in DRM mxsfb.

## Still needed

| Needed | For |
|---|---|
| A G2 DTS (from prinux, rebased on mainline, reviewed) | `/dev/fb0`, keys, touch, power |
| Panel bring-up on mainline (serial RGB) | the framebuffer |
| Touch controller per production lot (GT5688 or other) | evdev touch |
| UART pads (if any) or a USB gadget console | debug console |
| How the image is RAM-loaded (ROM SDP + U-Boot, gated human step) | the first boot |

## Safety rules for every G2 image

1. **RAM boot via initramfs only.** Nothing is written to the calculator.
2. **NAND controller disabled in the device tree** (`&gpmi { status = "disabled"; }`) and
   `CONFIG_MTD_NAND_GPMI_NAND` off. The stock Prime DTS has `nand-on-flash-bbt`: Linux would
   *write* a bad-block table into the stock unit's NAND.
3. **No fuse (OCOTP) writes**: no `nvmem` write path; any U-Boot used has `CONFIG_CMD_FUSE=n`
   and `CONFIG_CMD_NAND=n`; no U-Boot `nand`/`fuse` commands are ever run.
4. No PF1550 regulator voltage writes in early tests.

`build.sh g2` will check rules 2 and 3 on the built DTB and kernel config and refuse otherwise.
