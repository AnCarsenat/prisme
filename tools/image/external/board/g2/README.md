# HP Prime G2 board support — milestone 1 (RAM boot, works on one unit) and 2 (display, being tuned)

`tools/image/build.sh g2` builds everything the first device test needs and assembles the kit
for [`tools/g2/ramboot`](../../../../g2/ramboot) (human procedure:
[`docs/GUIDE.md`](../../../../../docs/GUIDE.md#first-test-on-a-g2-ram-boot-nothing-written)).
Milestone 1 booted on a real G2 on 2026-12-27 (console, keypad, touch, battery ADC:
[`docs/HARDWARE.md`](../../../../../docs/HARDWARE.md) §0). The display (milestone 2) showed the launcher on
2026-12-27, shifted and with wrong colours: the horizontal start is now 241 dot clocks (to be
confirmed), and `pr1sme-display` tunes it live.

| Here | What |
|---|---|
| `uboot/0001-…patch` | U-Boot board `mx6ull_prime`: DCD, device tree (UART1, I2C1/2, USB OTG), RAM-only environment with the read-only diagnostics (`pr1sme_diag`) and the boot (`pr1sme_linux`), console on USB CDC ACM (0525:a4a7) |
| `uboot/0002-…patch` | `CONFIG_PRISME_READONLY`: U-Boot without `mw`, `mm`, `nm`, `cp`, `i2c mw/mm/nm/write`, nor their help text |
| `linux/imx6ull-hp-prime-g2.dts` | Linux 6.18 device tree |
| `linux/linux.fragment` | the G2 kernel options (safety, size, G2 drivers), after `board/common/linux.fragment` |
| `linux/patches/` | Linux patches: DRM `mxsfb` 8-bit serial RGB, the `panel-hp-prime-g2` driver, `imx_keypad`'s high-resolution scan timing ([README](linux/patches/README.md)); applied to the QEMU kernel too |
| `rootfs-overlay/etc/inittab` | the root shell on the USB serial port (`ttyGS0`) |
| `rootfs-overlay/etc/default/pr1sme` | pr1sme's G2 settings (battery ratio 1.378), read by `pr1sme-session` |
| `rootfs-overlay/usr/sbin/pr1sme-display` | live display tuning (root): timing, colour order, panel VCOM/contrast/brightness/gamma; `--save` for the next kit ([GUIDE](../../../../../docs/GUIDE.md#tuning-the-display)) |
| `rootfs-overlay/etc/init.d/S05pr1sme-display` | applies `/etc/pr1sme-display.conf` at boot, present only when `build.sh g2` found a `g2-display.txt` (`PRISME_G2_DISPLAY`) |

## Safety rules (enforced on the built files by `tools/g2/check.sh`, not by these comments)

1. **RAM boot only.** The root filesystem is an initramfs; the U-Boot environment lives in RAM.
2. **No NAND access on a RAM boot.** `&gpmi` disabled in the RAM boot's tree and U-Boot's; U-Boot
   has no NAND, MTD, UBI, MMC or SPI-flash code or command; no `nand-on-flash-bbt` anywhere
   (zephray's non-`nobbt` tree has it: Linux would *write* a bad-block table). The NAND boot's tree
   (`imx6ull-hp-prime-g2-nand.dtb`, only in the NAND image) has one partition, blocks 512..4095,
   Pr1sme's storage; the kernel's `CONFIG_PR1SME_NAND_WRITE_WINDOW` (512..4095,
   `linux/storage.fragment`, `platform/nand/g2-write-window/linux/storage`) refuses every write
   elsewhere; UBI/UBIFS are attached by `rootfs-overlay/etc/init.d/S10pr1sme-storage` after a NAND
   boot only (install-design §10.5).
3. **No fuse writes.** U-Boot: no `fuse` command (`hab_status` and `md` of the OCOTP shadow
   registers only read). Linux: no OCOTP nvmem driver, OCOTP node disabled, no `/dev/mem`.
4. **No PMIC voltage writes.** No mainline PF1550 driver (the core driver, 6.19+, unlocks the
   PMIC's OTP/test registers at probe; its charger driver rewrites the charge voltage and thermal
   settings); only Pr1sme's charger driver (`linux/patches/0004`,
   `pr1sme,pf1550-charger`: six charger fields from a fixed table, never a rail voltage, the
   charge voltage only 4.10 or 4.20 V); no
   cpufreq; no userspace I2C
   (`/dev/i2c-*`); U-Boot's I2C write subcommands compiled out. U-Boot's board code writes the
   PMIC's owner-approved fields only: LDO1 to 3.3 V and on (2026-12-31); the charger's input
   limit (VBUS_INLIM_CNFG bits 7..3 = 14, 500 mA), charge current (CHG_CURR_CNFG bits 4..0 = 8,
   500 mA) and operating mode (CHG_OPER bits 1..0 = 2, charger on) (2027-01-01), only while the
   charge voltage the chip holds is at most 4.20 V (`tools/g2/check`: `check_uboot_pmic`).
5. **No flashing route from the host.** U-Boot has no DFU, fastboot, SDP, mass storage, bmode;
   the uuu script may only contain `SDP: boot`, `SDP: write -addr` (to RAM) and `SDP: jump`.
6. **No reset by itself; a restart on request.** `wdog1` is enabled for `imx2_wdt`'s restart
   handler (Settings > Restart to HP OS, `reboot -h`; Settings > USB loading mode, `reboot -s`), without `fsl,ext-reset-output` (the reset
   stays inside the chip; the G2's WDOG_B wiring is unknown). Nothing starts the watchdog:
   U-Boot has no watchdog driver, the kernel driver does not, nothing opens `/dev/watchdog`. One
   left running before Linux (a fuse, the ROM) is fed by the kernel
   (`CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED=y`, `CONFIG_WATCHDOG_OPEN_TIMEOUT=0`: forever), and
   `CONFIG_WATCHDOG_NOWAYOUT` is off.
7. **The panel is configured, never programmed.** `panel-hp-prime-g2` writes a fixed list of
   ILI9322 registers (zephray's, plus VREG1OUT, contrast and brightness for live tuning) and
   refuses the rest, so never its OTP registers (a repository test, `check_panel_patch`, holds
   the list to that); the SPI bus carries the
   panel alone (no `spidev`, no other device; checked on the DTB), and mainline's ILI9322
   driver, which may write any register, is refused in the kernel.

## What milestones 1 and 2 have and lack

| Block | State |
|---|---|
| DRAM (256 MiB DDR3) | zephray's DCD, run by the ROM |
| Console | USB serial: U-Boot's CDC ACM, then Linux `g_serial` (`ttyGS0`); UART1 too (no known pads) |
| Keypad (i.MX KPP, 50 keys) | `imx-keypad` with Pr1sme's codes (`crates/hal-linux/src/keymap.rs`). Which key sits at each matrix position is read from zephray's comments (the alpha legends); confirm with `evtest` / `hexdump /dev/input/event*`. Scan every 4 ms, 8 ms debounce, 10 ms rescan while held (`linux/patches/0003`, the tree's `pr1sme,*` properties; mainline's 30-40 ms lost fast taps) |
| Touch | Goodix `gt5688` on I2C2 0x14 (other lots may carry another controller) |
| Battery voltage | ADC1 channel 1 through IIO (reference assumed 3.3 V); divider ratio 1.378, calibrated on one unit (`rootfs-overlay/etc/default/pr1sme`, `docs/HARDWARE.md` §0) |
| RTC | SNVS |
| Display (LCDIF + ILI9322, 8-bit serial RGB) | **milestone 2, a picture on one unit (2026-12-27), timing being tuned** (`pr1sme-display`): DRM `mxsfb` with the serial-RGB patch, `panel-hp-prime-g2` on a bit-banged, write-only SPI bus (`spi-gpio`), `/dev/fb0` 320×240 XRGB8888. The panel's 3.3 V (PF1550 LDO1) is set by U-Boot: Linux never writes the PMIC |
| On key, Off | the SNVS's own: `snvs-pwrkey` (On, `KEY_POWER`; writes `SNVS_LPCR` DP_EN and `SNVS_LPSR` SPO) and `syscon-poweroff` (Off: `SNVS_LPCR` DP_EN\|TOP, which drops PMIC_ON_REQ); no PMIC driver. To be confirmed on hardware (`docs/HARDWARE.md` §1.4); `tools/g2/check` allows exactly these two nodes |
| Charger (PF1550) | **on, being tested** (`docs/HARDWARE.md` §1.6): U-Boot sets 500 mA in, 500 mA charge current and CHG_OPER to charge at every start (the charge voltage untouched); Linux sets the charge current with `pr1sme-pf1550-charger` (1500 mA in on a wall charger by the USB PHY's detection, 1000 mA charge with the thermistor seen, JEITA, 10 h timer; "Charge to 90%": 4.10 V; `pf1550-usb`: online, usb_type, input limit; `pf1550-battery`: Charging, Full, Not charging, Discharging, charge current; `/sys/bus/i2c/devices/0-0008/registers`). U-Boot's `run pr1sme_charger` prints the charger's registers |
| Backlight (PWM7) | `pwm-backlight`, 200 Hz, enable GPIO2_IO21, 256 levels, half at boot; switched with the panel |
| Suspend to RAM | **on, to be proven on a unit** (`docs/HARDWARE.md` §1.5): Off (Shift+On) writes `mem` (`/etc/default/pr1sme`: `PRISME_OFF=mem`); wake: the SNVS power key, the SNVS RTC alarm (hourly battery checks) |
| LED, cpufreq | off |
| Network | none (no IP in the kernel; the ifupdown scripts are left out of the image) |

Sizes (2026-12-24 build): `zImage` 3.6 MiB, gzip (the generic i.MX kernel: 11 MiB), DTB
25 KiB, `u-boot-dtb.imx` 207 KiB, `rootfs.cpio.uboot` 13.3 MiB.

## Provenance and licences

| What | From | Licence |
|---|---|---|
| U-Boot | mainline v2026.10 (Buildroot's pinned, hashed release) | GPL-2.0+ |
| DCD (`imximage.cfg` DATA lines) | zephray/uboot, branch `imx_v2018.03_4.14.98_2.0.0_ga`, commit `83c84d5e5b7a72855f4455c499b23ee6ead4f74d`, `board/hp/mx6ull_prime/imximage.cfg` (sha256 `1cb4cef2…aee41`); plugin and CSF variants dropped | GPL-2.0+ |
| U-Boot board file, header, Kconfig | written for Pr1sme from mainline `board/nxp/mx6ullevk` (Freescale, GPL-2.0+) | GPL-2.0+ |
| Pin data (U-Boot and Linux device trees), keypad positions, I2C addresses, interrupt lines | zephray/linux-imx-pne, branch `imx_4.14.98_2.0.0_ga`, commit `371433a62906e13328dd50818e5206cec6b33ce3`, `arch/arm/boot/dts/imx6ull-14x14-prime-nobbt.dts` (sha256 `c470f904…b4d4`) | GPL-2.0-only (the Linux DTS keeps that SPDX header; it is a separate file built into the separate DTB, ADR-0008 aggregation) |
| Read-only commands patch (`0002`) | written for Pr1sme | GPL-2.0+ |
| Linux patches (`linux/patches`: serial RGB in DRM `mxsfb`, `panel-hp-prime-g2`) | adapted from zephray/linux-imx-pne (commits `e066c6db…` and `371433a6…`), details in [linux/patches/README.md](linux/patches/README.md) | GPL-2.0-or-later |
| Display, backlight and SPI wiring in the Linux DTS | zephray's `imx6ull-14x14-prime-nobbt.dts` (as above) | GPL-2.0-only |

Nothing from HP's firmware (ADR-0003); nothing from Lefony OS. The U-Boot patches are in
`git format-patch` form, applied by Buildroot (`BR2_TARGET_UBOOT_PATCH`); to refresh them,
apply them to a U-Boot v2026.10 tree, commit, and `git format-patch -2`.
