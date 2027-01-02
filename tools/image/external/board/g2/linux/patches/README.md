<!-- SPDX-License-Identifier: GPL-2.0-or-later -->
# Kernel patches for the HP Prime G2: the display (milestone 2, being tuned on hardware), the keypad and the charger's status

Applied by Buildroot to Linux 6.18 (`BR2_LINUX_KERNEL_PATCH`) in **both** images: the G2's, and
QEMU's, where the EVK's ordinary parallel panel proves the patched `mxsfb` unchanged for it
(`tools/image/run-qemu.sh --smoke`). `git format-patch` form; to refresh them, apply them to a
6.18 tree, commit, and `git format-patch --zero-commit --no-signature -4`.

| Patch | What | Licence |
|---|---|---|
| `0001-drm-mxsfb-…` | DRM `mxsfb`: the 8-bit serial RGB bus (`MEDIA_BUS_FMT_RGB888_3X8`): 8-bit bus and words, input byte swap, byte packaging 0x7, the clock and every horizontal count ×3 (the mode stays in pixels, as ingenic-drm does for this bus); only XRGB8888 framebuffers on it. Parallel buses: unchanged. Live tuning, this bus only: `serial_hshift` (dots before the first pixel, default 1), `serial_vshift`, `serial_swizzle` (default 1), `serial_clk` (module parameters, read at each mode set) | GPL-2.0-or-later (the file's) |
| `0002-drm-panel-…` | `panel-hp-prime-g2` (`hp,prime-g2-panel`): the ILI9322 over a write-only SPI bus; reset, VCOM, gamma, power on/off; a fixed list of writable registers that excludes the panel's OTP ones (0x42–0x44); the 320×240 mode (18 MHz dot clock), bus format and flags; the backlight from the device tree. Live tuning (module parameters, written at each prepare): `vcom_amp`, `vcom_high`, `vreg1out`, `contrast`, `brightness`, `gamma`, inside the register list (checked by `tools/g2/check`: `check_panel_patch`) | GPL-2.0-or-later (new file, SPDX header) |
| `0003-Input-imx_keypad-…` | `imx_keypad`: the scans from a soft (softirq) high-resolution timer instead of a jiffies timer (10 ms at `HZ=100`), and the timing from the device tree: `pr1sme,scan-period-us` (1000–10000), `pr1sme,stable-scans` (2–5), `pr1sme,held-scan-period-us` (1000–60000, the rescan while a key is held). Absent: mainline's values (10 ms, 3 scans, 60 ms); out of range: clamped. Key reporting, the interrupt sequence and the matrix scan itself unchanged. The G2 tree sets 4000 / 2 / 10000 (`tools/g2/check`: `check_keypad_patch` on the patch, the bounds on the tree, the property names in the kit's kernel) | GPL-2.0 (the file's, `SPDX-License-Identifier: GPL-2.0`) |
| `0004-power-supply-add-pr1sme-pf1550-charger-…` | `pr1sme-pf1550-charger` (`pr1sme,pf1550-charger`, `CHARGER_PR1SME_PF1550`): the NXP PF1550 charger as `pf1550-usb` (online, usb_type, input_current_limit) and `pf1550-battery` (status, charge_type, health, present, constant_charge_current), a read-only `registers` attribute, and the charge current for the source: 1500 mA in on a wall charger (the USB PHY's BC1.2 detection through its charger notifier), 500 mA otherwise and at suspend; 4.6 V input regulation (above the USB PHY's VBUS-valid comparator; every bus transfer tried three times; one decision 500 ms after the last cable event); 1000 mA charge current once the battery thermistor reads between 15 and 45 °C, with JEITA and the 10 h timer written first, else 500 mA; "Charge to 90%": `constant_charge_voltage` (the one writable property) takes 4100000 or 4200000 alone (CHGCV 0x26 or 0x2b, never higher, only if it read one of them at probe). Nine table entries (six charger fields), read-modify-write, read back; never a rail voltage, an interrupt register or the OTP (`tools/g2/check`: `check_charger_patch`; `docs/HARDWARE.md` §1.6) | GPL-2.0-only (new file, SPDX header) |

## Provenance

`0004` is Pr1sme's own driver; the register addresses, fields and values come from NXP's PF1550
data sheet (Rev. 3.0, tables 154-166), the status mapping follows mainline Linux's `include/linux/mfd/pf1550.h` and `drivers/power/supply/pf1550-charger.c` (Robin
Gong, Samuel Kayode; GPL-2.0, Linux 6.19), which Pr1sme does not use because their probe writes
the charger's settings and the MFD core unlocks the OTP registers. Nothing from HP's firmware.

`0003` is Pr1sme's own change to mainline Linux 6.18.66's `drivers/input/keyboard/imx_keypad.c`
(Alberto Panizzo, 2009, GPL-2.0); nothing from zephray's tree, which uses the vendor driver's
jiffies timing, nor from HP's firmware. Why: `docs/HARDWARE.md` §0 ("Keypad timing").

`0001` and `0002` are adapted from Wenting Zhang (zephray)'s G2 port of Linux 4.14,
<https://github.com/zephray/linux-imx-pne>, branch `imx_4.14.98_2.0.0_ga`:

- the serial RGB register settings from commit `e066c6dbc9a3f4b281f82d4b8f94397d6412129f`
  ("prime: modify mxsfb to support serial rgb mode", 2019-07-14), `drivers/video/fbdev/mxsfb.c`
  (GPL-2.0-or-later; file at commit `371433a6…`: sha256 `10ea8173…434ffb`);
- the panel's reset timing and register writes from `drivers/video/backlight/ili9322.c` at
  commit `371433a62906e13328dd50818e5206cec6b33ce3` ("GPLv2 or later"; sha256
  `fab01c01…af87f703`);
- the timings (18 MHz, porches 100/71/1 dots, 6/17/1 lines, sync low, data enable high, the
  clock edge) from `arch/arm/boot/dts/imx6ull-14x14-prime-nobbt.dts` at the same commit
  (GPL-2.0-only; sha256 `c470f904…b4d4`).

Changed from zephray's: DRM instead of fbdev; the horizontal timings in pixels ×3; after the first
hardware test (2026-12-27: picture ~57 pixels to the left, colours rotated), the first pixel 241
dot clocks after the line sync instead of his 72 (sync 3, back porch 237 + `serial_hshift` 1,
front porch 35, line 1236 dots: `docs/HARDWARE.md` §0, to be confirmed); live tuning of the
timing and of the panel's VCOM, VREG1OUT, contrast, brightness and gamma (`pr1sme-display` in the
G2 image); the panel driver refuses any register outside its list (zephray's, plus VREG1OUT 0x03,
contrast 0x0e and brightness 0x0f from his register names; never the OTP registers 0x42–0x44). Mainline's `panel-ilitek-ili9322` was not used: it
reads the chip ID back (the G2's bus has no data-in line) and its register map differs from the
one proven on the G2. Nothing from HP's firmware (ADR-0003).
