<!-- SPDX-License-Identifier: GPL-2.0-or-later -->
# Kernel patches for the HP Prime G2's display (milestone 2), untested on hardware

Applied by Buildroot to Linux 6.18 (`BR2_LINUX_KERNEL_PATCH`) in **both** images: the G2's, and
QEMU's, where the EVK's ordinary parallel panel proves the patched `mxsfb` unchanged for it
(`tools/image/run-qemu.sh --smoke`). `git format-patch` form; to refresh them, apply them to a
6.18 tree, commit, and `git format-patch --zero-commit --no-signature -2`.

| Patch | What | Licence |
|---|---|---|
| `0001-drm-mxsfb-…` | DRM `mxsfb`: the 8-bit serial RGB bus (`MEDIA_BUS_FMT_RGB888_3X8`): 8-bit bus and words, input byte swap, byte packaging 0x7, the clock and every horizontal count ×3 (the mode stays in pixels, as ingenic-drm does for this bus); only XRGB8888 framebuffers on it. Parallel buses: unchanged | GPL-2.0-or-later (the file's) |
| `0002-drm-panel-…` | `panel-hp-prime-g2` (`hp,prime-g2-panel`): the ILI9322 over a write-only SPI bus; reset, VCOM, gamma, power on/off; a fixed list of writable registers that excludes the panel's OTP ones (0x42–0x44); the 320×240 mode (18 MHz dot clock), bus format and flags; the backlight from the device tree | GPL-2.0-or-later (new file, SPDX header) |

## Provenance

Both are adapted from Wenting Zhang (zephray)'s G2 port of Linux 4.14,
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

Changed from zephray's: DRM instead of fbdev; the horizontal timings in pixels ×3 (sync start to
first data: 72 dots, as his; front porch 99 instead of 100, sync 3 dots instead of 1); the panel
driver refuses any register outside its list. Mainline's `panel-ilitek-ili9322` was not used: it
reads the chip ID back (the G2's bus has no data-in line) and its register map differs from the
one proven on the G2. Nothing from HP's firmware (ADR-0003).
