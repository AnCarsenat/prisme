# HP Prime G2: hardware facts for Pr1sme bring-up

> Desk research, partly confirmed on one of the project's units on 2026-12-27 (§0). Every fact
> carries a source and a confidence level; "Open questions only hardware can answer" lists what bring-up must check.
> Nothing here is from HP's firmware (ADR-0003). Lefony OS is listed for completeness only: its
> approach (patching HP's executable, constants recovered from HP firmware) is not reused.

Date: 2026-12-24. Read-only desk research. No software was downloaded or installed; GitHub sources were read as text through the API.

**Confidence levels.** **H** means a primary source (source code, a device tree, a datasheet, or a project's own measured logs). **M** means a single secondary source or an inference from code. **L** means forum hearsay or my inference.

**Key sources** (cited by short name below):
- **[prinux]** zephray/prinux README and `flash_utility/*.uu`. https://github.com/zephray/prinux (scripts are public domain; v0.1 release 2019-10-26)
- **[zuboot]** zephray/uboot, branch `imx_v2018.03_4.14.98_2.0.0_ga`, `board/hp/mx6ull_prime/*`, `include/configs/mx6ull_prime.h`, `configs/mx6ull_prime_defconfig`. https://github.com/zephray/uboot (U-Boot, GPL-2.0+)
- **[zdts]** zephray/linux-imx-pne, branch `imx_4.14.98_2.0.0_ga`, `arch/arm/boot/dts/imx6ull-14x14-prime.dts` (+ `-nobbt.dts`). https://github.com/zephray/linux-imx-pne (Linux 4.14 NXP vendor tree, GPL-2.0-only; the DTS header is GPL-2.0-only)
- **[lefony]** maikopruett/Lefony-OS, files `hardware/prime_g2/README.md`, `BATTERY-CHARGER.md`, `docs/LEFONY-NATIVE-TOUCH.md`, `docs/UBOOT-ONESHOT-RECOVERY.md`, `native/prime_g2/nand_layout.json`, `vm/README.md`, `LICENSE.md`. https://github.com/maikopruett/Lefony-OS (2026; mixed licence, see §2)
- **[uefi]** imbushuo/PrimeG2Pkg, UEFI for the G2 that boots Windows IoT and Linux. https://github.com/imbushuo/PrimeG2Pkg (README says GPLv2)
- **[wiki]** Wikipedia, HP Prime. https://en.wikipedia.org/wiki/HP_Prime
- **[raymii]** "But can your calculator run Linux" (an updated prinux port with the new touch controller, X11 and Doom). https://raymii.org/s/articles/But_can_your_calculator_run_Linux.html (not reachable from here; content known only from search snippets and from [lefony]'s citations)
- **[qemu]** QEMU master: `hw/arm/fsl-imx6ul.c`, `hw/arm/mcimx6ul-evk.c`, `hw/display/imx6ul_lcdif.c`. https://github.com/qemu/qemu
- **[mainline]** torvalds/linux master tree listing and `drivers/input/touchscreen/goodix.c`.

---

## 0. Confirmed on hardware (2026-12-27, one unit)

The first RAM boot of the milestone-1 kit (`tools/image/build.sh g2`, `tools/g2/ramboot`) on a
project member's G2. One unit only: other production lots may differ. Source: that boot's
console log; **H** for this unit.

| Item | Observed |
|---|---|
| Boot | ROM Serial Download → U-Boot 2026.10 → Linux 6.18.66 from RAM, as planned; nothing written |
| Model | Linux: `Machine model: HP Prime G2` (our device tree) |
| SoC | i.MX6ULL, silicon revision 1.1 |
| RAM | 256 MiB (Linux: 244 MiB total after the kernel and its reservations) |
| Console | U-Boot's CDC ACM, then Linux `g_serial` (`ttyGS0`, 0525:a4a7): works |
| Keypad | `imx-keypad` (`event0`). Matrix positions confirmed with `evtest` for five keys: (row 2, col 5) = Vars (`KEY_F9`), (4, 4) = Apps (`KEY_F2`), (4, 3) = Home (`KEY_HOME`), (5, 4) = Up (`KEY_UP`), (7, 1) = Right (`KEY_RIGHT`): zephray's positions hold for these |
| Keypad timing (2026-12-30, kit a149646) | **Fast taps lost in the kernel.** About 20 fast taps on Down: `/dev/input/event0` received 640 bytes (40 events, about 7 taps' worth: per tap `MSC_SCAN`, `EV_KEY`, `SYN` down and up). Mainline `imx_keypad` scans on a jiffies timer (10 ms at the kernel's `HZ=100`) and accepts a state only after 3 identical scans, press and release alike: a press, or a gap between two presses, shorter than about 30-40 ms never became stable and vanished. Fixed by `board/g2/linux/patches/0003` (high-resolution scan timer) and the G2 tree: **a scan every 4 ms, a state accepted after 2 identical scans (8 ms debounce), a rescan every 10 ms while a key is held** (a second key pressed then raises no interrupt; mainline: 60 ms). `dmesg` shows the values at boot (`imx-keypad …: scan every 4000 us, 2 stable scans, …`). Cost: about 60 µs per scan (8 columns), only while keys are pressed; no timer runs when the keypad is idle. To confirm: 20 fast taps should give 20 × 6 = 120 events (1920 bytes) |
| Touch | Goodix on I2C2 0x14 (`event1`): `ID 5688, version: 0200` (GT5688). Reports about 0..320 × 0..240, with motion; orientation not checked yet. `Direct firmware load for goodix_5688_cfg.bin failed`: expected and wanted, the image ships no touch configuration, so Linux never rewrites the controller's |
| Battery ADC | ADC1 channel 1: `in_voltage1_raw` = 3738 while a multimeter read **4.15 V** on the cell. At the assumed 3.3 V / 4095 scale that is 3.012 V at the pin, so the divider ratio is **1.378** (not 2). The G2 image sets `PRISME_BATTERY_RATIO=1.378` (`board/g2/rootfs-overlay/etc/default/pr1sme`). One point only: the reference voltage and the ratio are folded together |
| RTC | SNVS RTC reads 1970 after the RAM boot: time is not kept (or HP OS does not set this clock) |
| MicroPython, Landlock | work |
| Display | dark, as expected in milestone 1 (no driver). Milestone 2 adds it (§1.1 "Display pixels") |
| Display (milestone 2, kit of PR #74) | **Works**: backlight on, the launcher drawn sharply, layout and fonts intact, vertical position right. Three faults (photos, 2026-12-27): the picture **shifted left by about one launcher column** (the first column and the clock missing; on the right a dark, then a light band); **colours wrong** (the cream paper `#F4F2EC` lavender, the red accent `#E8483C` blue); **washed out**. Analysis below |

**The display's offset and colours (analysis, to be confirmed).** PR #74 sent the first pixel 72
dot clocks after the start of the line sync (zephray's back porch 71 + sync 1). On the 8-bit
serial bus each pixel is three dot clocks, R, G, B. Both faults fit one cause: the panel takes
its first dot later than that, at a distance that is **not a multiple of three** past our first
pixel. If it starts at dot 241 (= 72 + 3 × 56 + 1), it shows our pixel 56 at its left edge
(the shift: about 57 pixels, "one column" of 64) and reads each pixel as (G, B, R): cream
(244, 242, 236) becomes (242, 236, 244), a lavender (green lowest), and red (232, 72, 60)
becomes (72, 60, 232), blue — as photographed. A plain red/blue swap would give (236, 242, 244),
a cyan tint, not lavender. Mainline's `panel-ilitek-ili9322` gives its serial-RGB
modes a back porch of 241 dot clocks (with a 1-dot sync), which hints that the ILI9322 starts
its line 241 dot clocks after the sync by default (its datasheet was not found). The Pr1sme kit therefore now sends the first
pixel at **241** (the mode: sync 3, back porch 237, front porch 36, line 1236 dots, 55.2 Hz at
18 MHz; `mxsfb.serial_hshift=1` adds the last dot), and keeps zephray's byte swizzle (1) and
clock edge. Vertical: unchanged (18 lines from sync to the first line, as zephray and the
ILI9322's timing table). Why zephray's 72 would have suited his unit is not known. **To be confirmed on hardware**; every value can be
tuned live with `pr1sme-display` (`docs/GUIDE.md`, "Tuning the display"), and the right ones
reported.

**Washed out:** the panel driver writes exactly zephray's VCOM (0x01 = 0x14, 0x02 = 0x3a) and
gamma (0x10–0x17) values, in his order, after the same reset, over the same SPI mode (3, 100 kHz,
8-bit, register then value, bit 7 clear); nothing reads them back (no MISO). Whether they suit
this panel is unknown: VCOM, VREG1OUT, contrast (0x0e) and brightness (0x0f) can now be tuned
live. The two public register maps of the ILI9322 disagree below 0x10 (zephray's: power 0x05,
contrast 0x0e, brightness 0x0f, display 0x30; mainline's: power 0x07, back porches 0x08/0x09,
polarity 0x0a, interface 0x0b); the G2 answers zephray's power writes, so Pr1sme follows his
map. Every register the driver may write is volatile (reset at each power-up and each panel
reset); the OTP registers 0x42–0x44 are never writable (`tools/g2/check`).

**Recalibrating the battery ratio:** with the calculator running Pr1sme, read
`cat /sys/bus/iio/devices/iio:device0/in_voltage1_raw` and measure the cell with a multimeter at
the same time; ratio = cell volts ÷ (raw × 3.3 / 4095). Put it on the kernel command line
(`PRISME_BATTERY_RATIO=…` in U-Boot's `bootargs`) or in `/etc/default/pr1sme`. More points
(a nearly empty cell) would show whether the line is straight.

- Panel contrast and brightness: the chip's own values looked washed out; **contrast 128 and brightness 128** (registers 0x0e/0x0f, set with `pr1sme-display`) looked right on the user's unit (2026-12-28) and are now the driver's defaults.

## 1. G2 hardware

### 1.1 Facts

| Item | Fact | Conf. | Source |
|---|---|---|---|
| Model | HP Prime G2 = **2AP18AA**, hardware rev D, July 2018 | H | [wiki], [prinux] |
| SoC | **NXP i.MX6ULL** (Cortex-A7). Wikipedia gives **MCIMX6Y2**. The exact speed/temperature suffix is not published. DT operating points reach 900 MHz; imbushuo says it runs at 396 MHz. | H (family), M (part) | [wiki], [zdts], [uefi] |
| RAM | **256 MiB DDR3(L)** at `0x80000000–0x8FFFFFFF`, 16-bit MMDC. The DCD DRAM-init table is in `board/hp/mx6ull_prime/imximage.cfg` (plus `plugin.S`). | H | [zuboot] `PHYS_SDRAM_SIZE SZ_256M`, DCD; [lefony] observed |
| NAND | **512 MiB raw SLC NAND** on GPMI: 2048-byte pages, 64-byte OOB, 128 KiB erase blocks (4096 blocks), BCH 8 bit/512 B. The chip part number is **not published**. | H (geometry), unknown (part) | [lefony] `nand_layout.json`; [prinux] backup offsets cover 0–512 MiB |
| NAND layout, prinux | `mtdparts=gpmi-nand:4m(boot),8m(kernel),1m(dtb),1m(misc),-(rootfs)`. This is **prinux's own** layout, written by `flash_linux_to_nand.uu`, not HP's. Linux writes a flash BBT in the last blocks (Lefony reserves the last 256 KiB as `nand_bbt`). | H | [zuboot], [lefony] |
| NAND layout, **stock HP** | **Not publicly documented.** Read from one unit's backup ("NAND layout of the stock G2" below): FCB × 4 in blocks 0..3, DBBT × 4 in blocks 4..7, boot image 1 in blocks 12..73, a different, smaller boot image 2 in blocks 74..76, BCH4 with 36 metadata bytes; HP OS's storage follows (not interpreted). The chip is a Hynix H27U4G8F2DTR-BC. | H (one unit, boot area), unknown (rest) | `tools/g2/layout` on the backup |
| Display controller | **Ilitek ILI9322** driver IC. It is controlled over **bit-banged 3-wire SPI** (mode 3, 100 kHz): SCK GPIO4_IO21, CS GPIO4_IO22, MOSI GPIO4_IO23, reset GPIO3_IO04, **no MISO** (registers cannot be read back). | H | [zdts], [lefony] |
| Display pixels | **LCDIF**, **8-bit serial RGB**: each pixel goes out as 3 transfers, so the physical horizontal count is 960 while the logical framebuffer is 320×240. Pixel clock 18 MHz, about 60.2 Hz. The Linux framebuffer was XRGB8888 at 1280-byte stride. zephray had to **patch mxsfb for "serial RGB mode"**; mainline DRM mxsfb probably lacks it. The panel supply is PF1550 **LDO1 3.3 V**, which must be enabled on a cold boot. **Pr1sme (milestone 2):** mainline DRM mxsfb indeed lacks the mode; Pr1sme's kernel patches add it (`MEDIA_BUS_FMT_RGB888_3X8`, zephray's register values) and a write-only ILI9322 panel driver with zephray's init sequence (`tools/image/external/board/g2/linux/patches`); LDO1 is on after a PMIC power cycle but at its OTP default **1.8 V** (`LDO1_VOLT` 0x4c = 0x10, read on the owner's G2 on 2026-12-31; HP OS used to raise it to 3.3 V): with HP OS erased the panel stayed white. **Pr1sme's U-Boot board code sets LDO1 to 3.3 V** at every start (`LDO1_VOLT` bits 4..0 = 0x1f, `LDO1_CTRL` bit 0 on; read-modify-write, read back, only after the PF1550's device ID 0x7c; its console prints one `PMIC: LDO1 (panel) ...` line), approved by the owner on 2026-12-31 (`tools/g2/check`: `check_uboot_pmic`; the only other PMIC field written is the charger's mode, §1.6); Linux never writes the PMIC: the first test showed a picture (§0), the horizontal start moved to 241 dot clocks, to be confirmed; timing and picture tunable live (`pr1sme-display`). | H (timings, patch), M (mainline gap) | [zdts] commit "prime: modify mxsfb to support serial rgb mode" (2019-07-14), [lefony] |
| Backlight | PWM7 (pad CSI_VSYNC), enable GPIO2_IO21 | H | [zdts] |
| Touch | **Goodix** on **I2C2 @ 0x14**, IRQ GPIO1_IO25 (falling edge), reset GPIO1_IO24. The DT says `goodix,gt928`, but a live unit reported product **5688** fw 0200, so the silicon is **GT5688**. Mainline `goodix.c` supports `"5688"` and `goodix,gt5688`. The newer port added an optional Ilitek at 0x26 for another variant, so **touch controllers differ between production lots**. | H (one unit), M (variants) | [zdts], [lefony], [mainline], [raymii] snippet |
| Keyboard | **i.MX KPP** keypad controller at `0x020b8000`, 8×8 matrix with **50 keys populated**. Rows ROW1–7 and columns COL0–7 are on ENET1/ENET2 pads; the full pin list is in [zdts] `pinctrl_kpp_1`. A decoded keymap is in [lefony] `reference/keypad-matrix.csv`. **ON is not in the matrix**: it reaches the SoC's **ONOFF** pad, read through the SNVS (`SNVS_HPSR` BTN), and probably the PF1550's ONKEY pin too (zephray used the PF1550 on-key). §1.4. | H (matrix), M (ONOFF) | [zdts], [lefony] |
| PMIC / charger | **NXP PF1550** on **I2C1 @ 0x08**, IRQ GPIO5_IO04 (SNVS_TAMPER4). It provides SW1–3, VREFDDR, LDO1–3, the charger and the on-key. **Charger op-mode resets to mode 1 (system powered from VBUS, battery NOT charged)**: an OS must write `CHG_OPER=BAT_ON`. HP OS did at every start; **Pr1sme's U-Boot does since 2027-01-01** (CHG_OPER bits 1..0 = 2, the owner's approval; §1.6). The charge voltage (4.20 V) is never written; the charge current is (§1.6). There is **no fuel gauge**: the battery level comes from i.MX **ADC1 ch1** (GPIO1_IO01) voltage. Mainline has `pf1550` MFD, regulator, charger and onkey drivers from 6.19 (not in 6.18; they write at probe, §1.6): Pr1sme uses its own charger driver (a fixed table of charger writes). The chip does not auto-increment: one register per I2C read. | H | [zdts], [lefony] BATTERY-CHARGER.md, [mainline] tree |
| USB | **USB OTG1** micro-B, used as peripheral (`dr_mode="peripheral"`). Linux exposes `g_serial` (`ttyGS0`) as the console. Host mode works only with external VBUS. | H | [zdts], [prinux], [uefi] |
| RTC | Only the on-SoC **SNVS_LP SRTC** (PF1550 has no RTC). Whether time survives "coma"/battery removal is **unknown**. | M | i.MX6ULL RM; [lefony] SNVS notes |
| Debug UART | U-Boot and DT use **UART1** (UART1_TX/RX pads, `ttymxc0`, 115200). **No public test-point location.** Everyone uses USB serial instead. | H (UART1), unknown (pads) | [zuboot], [zdts], [prinux] |
| LED | A GPIO1_IO02 "heartbeat" LED is declared (probably not user-visible) | M | [zdts] |
| Reset | There is a **RESET push-button on the back** (under the keypad / through a hole) | H | [prinux] |
| Boot-mode strap | A solder pad exposes **BOOT_MODE1**, pulled up to 3.3 V by 10 kΩ. Shorting it to GND while pressing RESET puts the ROM in **Serial Download (SDP)**, which shows up as "SE Blank 6ULL", **USB 15a2:0080**. Photo: https://www.zephray.me/uploads/blog/2019/1565879188956-sdp-mode.jpg (in zephray's post https://www.zephray.me/post/hp_prime_g2_linux/; on it the pads sit near the top edge above the SoC U501, left of Q605/D802, with J1201 at the top, RESET is SW501, board marked EA656MB-6-03 03D, dated 2018.02.05). **This requires opening the case.** | H | [prinux], [lefony] |
| SDP without opening | Not possible from stock HP OS. Once *our* bootloader is in NAND, there are two routes: (a) U-Boot's own `sdp 0` gadget (USB `cafe:5053`, Lefony "one-shot" via an SNVS LPGPR token); (b) i.MX `SRC_GPR9`/`SRC_GPR10` bit 28 boot-mode override plus a warm reset (U-Boot `bmode usb`). Route (b) is reported unreliable after a watchdog reset. Erasing mtd0 also forces ROM fallback to SDP, which is destructive. | H (a, from Lefony logs), M (b) | [lefony] UBOOT-ONESHOT-RECOVERY.md; [prinux]; NXP forum https://community.nxp.com/t5/i-MX-Processors/How-to-enter-USB-serial-download-mode-in-software/m-p/446633 |
| BOOT_CFG / fuses | BOOT_MODE[1:0]: 00 = boot from fuses, 01 = serial downloader, 10 = internal boot. The G2 runs at 10, and shorting MODE1 gives 00. That this lands in SDP implies **BT_FUSE_SEL = 0**: the boot config is not taken from fuses and the ROM falls to SDP. The actual BOOT_CFG/eFuse values have not been published. | H (table), M (inference) | https://docs.foundries.io/90/reference-manual/boards/imx6ull.html; NXP forum https://community.nxp.com/thread/429745 |
| HP's updater and SDP | **No evidence** that HP's Connectivity Kit uses ROM SDP. HP updates and "recovery mode" (hold Symb at power-on; C+F+O at power-on for the test menu) run inside HP's own bootloader/firmware over USB HID. | L | hpmuseum threads, e.g. https://hpmuseum.org/forum/thread-15008.html (G1-era advice mostly) |

| Keypad digits 1, 2, 3 | Matrix (row, column): **1 = (5, 5)**, **2 = (6, 7)**, **3 = (6, 6)** (the Pr1sme device tree's keymap, zephray's positions). Used by the phase 4a loader (`platform/g2-loader/src/keys.rs`); rows 1..7 and columns 0..7 wired. To confirm with `evtest` or `tools/g2/facts` (`reset-1/2/3`) | M (five other positions of the same map confirmed, §0) | [zdts], Pr1sme DTS |
| ROM persistent secondary boot | `SRC_GPR10` bit 30 set before a warm reset makes the ROM boot the secondary image (for NAND: the FCB's Firmware 2). U-Boot `bmode secondary` sets it (`IMX6_SRC_GPR10_PERSIST_SECONDARY_BOOT`). The phase 4a loader's fallback. Whether the G2's ROM honours it from NAND, and whether a WDOG reset keeps it: to confirm | M (U-Boot source; i.MX6 reference manuals' persistent-bit table) | U-Boot 2026.10 `arch/arm/mach-imx/init.c`, `sys_proto.h` |
| HP's DCD (documented header only) | 724 bytes, 60 write-data commands of one (address, value) pair each, width 4, flags `SET` without `MASK` (param `0x14`: a plain write per the reference manual's write-data table); every address inside CCM, CCM analog, IOMUXC, MMDC or DRAM (counts from `prisme-g2-install images`; no value read or kept) | H (one unit) | `tools/g2/install` on the backup |

### 1.2 Contradictions with current Pr1sme docs (worth fixing)

- `boot/CONTRACT.md` says the display is "320×240 16-bit". On hardware the panel bus is 8-bit serial RGB, and Linux used a 32-bit XRGB8888 framebuffer. 16-bit is a choice we may make, not a hardware fact.
- ADR-0007 says "QEMU does not model the display". Upstream QEMU gained an **i.MX6UL LCDIF model in April 2026** (see §4).
- ADR-0001 says "HP OS region never written" and "menu at power-on". The ROM boots exactly one bootstream from the NAND boot area, which today holds **HP's bootloader**. A power-on menu therefore **requires writing the ROM boot area**: the FCB plus our bootstream, keeping HP's original bootstream bytes unmodified and chain-loading them. Otherwise Pr1sme stays RAM-only via SDP. This is the central design tension; §6 has details.

### 1.3 CPU clock and core voltages (why the G2 may be slow, and what Pr1sme does not change)

Desk research, 2026-12-28; nothing measured on hardware yet. Pr1sme has no CPU frequency
scaling (`CONFIG_CPU_FREQ` off: it changes core voltages, a G2 safety rule), so the ARM core runs
at whatever the boot ROM and U-Boot leave.

| Item | Finding | Conf. | Source |
|---|---|---|---|
| Clock after the boot ROM | **396 MHz** ARM, 132 MHz AHB: "To i.MX6UL, when power up, default ARM core and AHB rate is 396M and 132M" | M (NXP's code comment; matches imbushuo's "runs at 396 MHz") | U-Boot 2026.10 `arch/arm/mach-imx/mx6/soc.c`, `arch_cpu_init`; [uefi] |
| What our U-Boot changes | **No clock**: the board file (`board/hp/mx6ull_prime/mx6ull_prime.c`) sets none; the DCD (`imximage.cfg`) writes only the CCM clock gates (`0x020c4068`–`0x020c4080`), IOMUX and the DRAM controller, not the ARM PLL (`CCM_ANALOG_PLL_ARM`, `0x020c8000`) or `CCM_CACRR`. `board_postclk_init` raises the internal **LDO_SOC to 1.175 V**; LDO_ARM is not touched. U-Boot prints the real clock: `CPU: Freescale i.MX6ULL rev1.1 … MHz (running at N MHz)`. | H (source) | U-Boot 2026.10 `mx6/soc.c`, `cpu.c` `print_cpuinfo`; tools/image/external/board/g2/uboot |
| What Linux changes | **No clock and no voltage**: `clk-imx6ul.c` sets AHB, ENET and CSI rates, never `arm`; without cpufreq nothing uses the operating points; the anatop regulator driver only reads its registers at probe | H (source) | Linux 6.18 `drivers/clk/imx/clk-imx6ul.c`, `drivers/regulator/anatop-regulator.c` |
| VDD_ARM per frequency | 900 MHz 1.275 V, 792 MHz 1.225 V, **528 MHz 1.175 V**, **396 MHz 1.025 V**, 198 MHz 0.950 V (VDD_SOC 1.175 V up to 792 MHz). These are the outputs of the SoC's **internal LDO_ARM** (anatop `PMU_REG_CORE`, fed by VDD_ARM_IN from the PF1550), not of the PMIC | H | Linux `imx6ull.dtsi` `operating-points` / `fsl,soc-operating-points`; i.MX6ULL RM, PMU chapter |
| LDO_ARM after reset | `PMU_REG_CORE` resets to `0x00482012`: REG0_TARG (ARM) = 0x12 = **1.150 V**, REG2_TARG (SOC) = 0x12 = 1.150 V (then 1.175 V by U-Boot). Whether HP's ROM path changes it is not known | M (QEMU's model of the RM reset value) | QEMU `hw/misc/imx6ul_ccm.c`; U-Boot `set_ldo_voltage` (0.7 V + 25 mV × value) |

**Conclusion.** 528 MHz needs VDD_ARM 1.175 V; the reset value is 1.150 V. Going faster therefore
needs a **core-voltage change** (LDO_ARM up a step, or two for 792 MHz), which Pr1sme does not
make on its own: it is a **future, reviewed decision** (a U-Boot change on a critical path, with
the voltage first raised and checked, then the ARM PLL), only if the first reading shows the
clock really is 396 MHz and speed is still a problem after the software fixes. If the reading
shows LDO_ARM already at 1.175 V or more, 528 MHz would need only a clock change: still a
reviewed U-Boot change, not done here.

**The reading.** pr1sme logs, at every start, read-only: `cpu: ARM core clock N MHz, ARM PLL N
MHz, vddarm N V, vddsoc N V` (clock from `/sys/kernel/debug/clk`, debugfs mounted read-only by
the image's init; voltages from the anatop regulators, `/sys/class/regulator/*/microvolts`).
U-Boot's `CPU:` line says the same for the clock.

**What made the screen lag (measured in QEMU, the reasons hold for any clock).** One frame per
touch event (a finger sends about 100 moves a second; a frame that takes longer than 10 ms
falls behind and the delay grows, holding up the keys pressed after it), and a per-pixel colour
conversion of the whole screen for every frame. The run loop now draws once for all waiting
moves; the backend writes only changed rows, through a 512-byte table.
`payloads/linux-calc/README.md` "Frame timing" has `PRISME_TRACE`, the on-device numbers.

### 1.4 On key and power-off (Pr1sme: SNVS power key and SNVS power-off)

Pr1sme loads no PMIC driver that writes (the mainline PF1550 driver unlocks the PMIC's OTP/test
registers at probe; Pr1sme's only PF1550 driver reads the charger, §1.6), so the PF1550's on-key
cannot be used. The i.MX6ULL has its own ON/OFF button input and
power-off request, in the SNVS (secure non-volatile storage, `0x020cc000`, the RTC's block):

| Fact | Conf. | Source |
|---|---|---|
| The G2's On key reaches the SoC's **ONOFF** pad: Lefony reads On on the real G2 only from `SNVS_HPSR` bit 6 (BTN), and takes its wake-up from `SNVS_LPSR` bit 18 (SPO, the SNVS power-key interrupt). zephray's kernel had the SNVS power key enabled too (NXP's `imx6ull.dtsi` of 4.14 enables `snvs-powerkey` by default), besides the PF1550 on-key | M (code that runs on G2s; not a schematic) | [lefony] `ports/lefony-prime-g2/ion/src/prime_g2/services.cpp` (`onKeyPressed`), `keyboard.cpp`; [zdts] `imx6ull.dtsi` |
| `SNVS_LPCR` (offset 0x38): bit 5 **DP_EN** ("dumb PMIC": the SNVS drives PMIC_ON_REQ as a level, software can turn the power off), bit 6 **TOP** (turn off system power: drops PMIC_ON_REQ when DP_EN is set), bits 17:16 BTN_PRESS_TIME (the button's long-press power-off, 5 s after reset). Pressing ONOFF while off raises PMIC_ON_REQ again | M | i.MX6ULL RM, SNVS chapter; mainline `snvs_pwrkey.c`, `imx6ul.dtsi` (`snvs-poweroff`: offset 0x38, mask and value 0x60) |
| Setting DP_EN on the G2 is harmless: zephray's kernel (vendor `snvs_pwrkey.c`, probe) and Lefony (`Services::init`) both set it at every start, and both ran on G2s | M | [zdts] `drivers/input/keyboard/snvs_pwrkey.c`; [lefony] `services.cpp` |
| The G2 wires PMIC_ON_REQ to the PF1550's **PWRON** input: Lefony powers off with LPCR DP_EN\|TOP and notes that the PMIC then sees "SNVS drops PMIC_ON_REQ"; NXP's PF1550 guidelines connect PWRON to the processor's PMIC_ON_REQ | M | [lefony] `services.cpp` (`powerOff`, `configurePF1550ForPowerOff`); NXP AN12055 (PF1550 schematic guidelines) |
| PF1550 PWRON: **level-sensitive** in the i.MX6ULL OTP versions (A1–A7, A9; only A8 is edge-sensitive): PWRON low is a turn-off event (RUN → REGS_DISABLE: all regulators off, VSNVS stays for the SNVS and RTC); PWRON high turns it on again. In REGS_DISABLE the PF1550's own ONKEY does not turn it on; SHIP mode (needs a charger to leave) is entered only if software sets GOTO_SHIP | H (datasheet), M (which OTP version the G2 has) | NXP PF1550 data sheet rev. 7, §9.1, §10.2–10.4, table 83, table 85 (`OTP_PWRON_CFG`) |

**What Pr1sme does** (`tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts`):

- **On**: `snvs-pwrkey` (mainline `drivers/input/keyboard/snvs_pwrkey.c`), `KEY_POWER`. Register
  writes: at probe, `SNVS_LPCR` |= DP_EN (bit 5, read-modify-write) and `SNVS_LPSR` = SPO
  (bit 18, write-1-to-clear: its own interrupt flag); at each button interrupt, `SNVS_LPSR` = SPO
  again. It reads `SNVS_HPVIDR1` (version), `SNVS_HPSR` (BTN), `SNVS_LPSR`. No
  `power-off-time-sec` (it would rewrite LPCR's BTN_PRESS_TIME).
- **Power off** (Settings > System, the battery guard of a sleeping Off; §1.5): `syscon-poweroff` on the SNVS (mainline
  `drivers/power/reset/syscon-poweroff.c`): at power-off only, `SNVS_LPCR` |= DP_EN|TOP (mask and
  value 0x60, read-modify-write), then 1 s of waiting and "Unable to poweroff system" if the
  power is still there. Not zephray's vendor value 0x61, which would also rewrite LPCR bit 0.
- Linux writes neither the PMIC (no PMIC driver that writes, no I2C userspace), the NAND nor
  the fuses.
  `tools/g2/check` allows exactly these two SNVS nodes and requires both drivers.
- Expected: Off drops PMIC_ON_REQ, the PF1550 turns its regulators off; On raises PMIC_ON_REQ,
  the PF1550 turns on and the boot ROM starts HP OS from the NAND (the RAM-booted Pr1sme is
  gone). With DP_EN set, holding On for 5 s probably cuts the power too (BTN_PRESS_TIME's reset
  value, unless HP OS changed it).
- If the power stays on (PWRON not wired, or edge-sensitive), the kernel has already stopped
  the devices: `pr1sme-poweroff` waits 5 s, says so, and restarts to HP OS (`reboot -h`), which
  manages its own power. Without a power-off driver at all, Linux would only halt the CPU in a
  busy loop with the power on (until RESET): `pr1sme-poweroff` then does nothing and Pr1sme
  turns the screen off instead.

**Open** (§ Open questions, 10): does On arrive (the `snvs-pwrkey` input device and its
interrupt), does Off cut the power, and does On start the calculator again afterwards (if not:
the USB cable, RESET, or, last, the battery connector).

### 1.5 Off: suspend to RAM (Pr1sme: `mem`, the On key and the SNVS RTC wake it)

Off (Shift+On, the 15-minute idle timer) is a suspend to RAM: `mem` into `/sys/power/state`
(`PRISME_OFF=mem`, the G2 image's default). What the kernel does on the i.MX6ULL (mainline
`arch/arm/mach-imx/pm-imx6.c`, `suspend-imx6.S`, Linux 6.18):

| Step | Detail | Conf. |
|---|---|---|
| drivers | every driver's suspend: DRM `mxsfb` (`drm_mode_config_helper_suspend`: the panel's disable, display off and power off (ILI9322 register 0x05 = 0), then unprepare; LCDIF stopped), `pwm-backlight` off, Goodix (the GT5688's sleep command), `imx_keypad` (its clock off; a wake source only with `PRISME_WAKE=keys`), the USB gadget, the ADC. Resume: the panel is reset and set up again (prepare: reset, VCOM, gamma; enable: power on, display on: about 0.3 s) | H (code), unproven on a G2 |
| platform | `imx6q_pm_enter(PM_SUSPEND_MEM)`: CCM low-power mode STOP with the ARM powered down (GPC), `CLPCR` VSTBY (PMIC_STBY_REQ asserted: the PF1550 goes to its standby, its rails at their OTP standby values) and SBYOS (24 MHz oscillator off); the DDR into self-refresh from code copied into OCRAM (`mmio-sram`, `CONFIG_SRAM`); the MMDC pads to low power. No PMIC register is written | H (code) |
| wake | the GPC unmasks only the wake-up interrupts: the SNVS power key (`wakeup-source` in `imx6ul.dtsi`, interrupt 4) and the SNVS RTC alarm (`rtc-snvs`, wake IRQ). The ARM core comes back through the boot ROM's warm-reset path to the resume address in `SRC_GPR1` | H (code), M (the ROM path on HP's fused G2) |
| `standby` | `PRISME_OFF=standby`: STOP with the ARM core powered (no ROM path), no VSTBY, the oscillator on: no PMIC standby. Draws more, avoids the two unknowns below | H (code) |

The two unknowns, to test on a unit: what the PF1550's OTP does in standby (if it dropped the
DDR rail the RAM would be lost: no wake, RESET needed), and whether the boot ROM on a G2 takes
the warm-reset path. Neither can damage anything: the worst case is a calculator that does not
wake and needs RESET (RAM lost, as a power-off).

**Confirmed on hardware (2027-01-01, the owner's G2):** Off with Shift+On and the wake with On work
(reported "works flawlessly"). With the image's default `PRISME_OFF=mem`, that answers both
unknowns for this unit: the RAM kept its contents through the PMIC standby, and the boot ROM took
the warm-reset path to the resume address.

Pr1sme's side (`crates/hal-linux/src/sleep.rs`): files synced, backlight off, the RTC alarm set
for the next battery check (`/sys/class/rtc/rtc0/wakealarm`: `+3600`), `mem` written. After the
write returns: the alarm cleared; a wake-up at the alarm's time with no key is a battery check
(the screen stays dark: suspend again, or a real power-off at 5 % or after 72 h asleep, the
alarm cleared first since the SNVS alarm can power the chip back on); anything else is the user:
the waking key dropped, the screen redrawn. `CLOCK_BOOTTIME` measures the sleep (the kernel adds
the suspended time from the RTC).

**Suspend current**: not measurable here (no meter on the cell). Estimate only: DDR3 self-refresh
(256 MiB) a few mA, the SoC in DSM well under 1 mA, plus the PF1550's standby quiescent current
and whatever the board keeps powered (the panel's LDO1 is always on): of the order of 5–15 mA,
so days to a couple of weeks on the G2's cell. The hourly checks (about a second awake each) and
the 72-hour limit are what protect it until a measurement exists.

**Tests on a unit** (USB console, `cat /var/log/pr1sme.log` for the `off:` lines):

1. Drivers only, no sleep: `echo devices > /sys/power/pm_test; echo mem > /sys/power/state`: the
   screen goes off and comes back about 5 s later with the picture right (the panel set up
   again), touch and keys still working. `echo none > /sys/power/pm_test` after. Then
   `echo core > /sys/power/pm_test` the same way (every step but the platform's last).
2. The real sleep from the console: `echo +20 > /sys/class/rtc/rtc0/wakealarm; echo mem >
   /sys/power/state`: the USB console drops; after 20 s the calculator should wake by itself
   (screen back, console back: `dmesg | tail -30`, `cat /sys/power/pm_wakeup_irq`). If it does
   not: press On; then RESET. Report which.
3. Shift+On: the screen goes dark at once; On wakes it in about a second with the same screen;
   the On press does not type anything. Repeat with an app open, with a Python script running,
   in exam mode (Settings > Exam: still on after the wake, the same time left).
4. Keys do not wake it (`PRISME_WAKE=on`); a touch does not either.
5. The battery check: `PRISME_OFF_CHECK=2` on the kernel command line, Shift+On, wait 5
   minutes: the log has `off: battery check after 2 min asleep (NN%): asleep again` twice, the
   screen stayed dark. With `PRISME_OFF_MAX=0.05` (3 minutes): `off: asleep 0 h: powering off`
   and the calculator powers off (On then starts the NAND's system).
6. The current, if a meter can be put in series with the cell: running, screen off (On), Off.
7. If step 2 fails: the same with `standby`; then report, and use `PRISME_OFF=standby` or
   `blank` meanwhile.

### 1.6 Charging (Pr1sme: U-Boot turns the charger on; Linux sets the charge current)

**The problem.** After a PMIC power cycle the PF1550's charger is in mode 1, "charger off, linear
on": the system runs from USB, the battery is never charged. HP OS set mode 2 at every start;
with HP OS erased (the owner's unit, Pr1sme alone in the NAND) nothing did. **Owner's decision
(2027-01-01): "Do all that is necessary to have good charging"**: writes to the charger block
needed for charging are allowed; the fuses, every other PMIC rail but LDO1, and the OTP stay
forbidden. Then (same day, after a test at 100 mA that only matched the calculator's own draw):
**"Needs fast charging. (Around 1H/2H for a full charge)"**.

**Registers.** NXP PF1550 data sheet Rev. 3.0 (2 May 2018, "advance information", a public
distributor copy: Farnell `datasheets/2645827.pdf`), tables 154-162 and 12 ("Pre-programmed OTP
configuration"), cross-checked with mainline Linux `include/linux/mfd/pf1550.h` and
`drivers/power/supply/pf1550-charger.c` (GPL-2.0) and Zephyr `drivers/charger/charger_pf1550.c`
(Apache-2.0). The charger registers load from OTP at a PMIC reset ("RW1S"). **Read on the
owner's G2 on 2027-01-01** (RAM boot, USB in, after Pr1sme's `CHG_OPER` write, before the current
writes):

| Reg | Name | Read | Decoded | Pr1sme |
|---|---|---|---|---|
| 0x86 | VBUS_SNS | 0x20 | bit 5 VBUS valid (USB in) | read |
| 0x87 | CHG_SNS | 0x01 | bits 3..0 = 1 fast charge, constant current; bits 7..4 (TREG, THM, WDT sense) 0. Other states: 0 precharge, 2 CV, 3 end of charge, **4 done**, 6 timer fault, 7 thermistor suspend, 8 input invalid, 9 battery over-voltage, 10 too hot, 12 linear only | read |
| 0x88 | BATT_SNS | 0x04 | 4: battery above the precharge threshold | read |
| 0x89 | CHG_OPER | 0x02 | bits 1..0 = 2 charger on (reset value 1: charger off, linear on); bit 3 WDTEN 0 (charger watchdog off); bit 4 DISBATFET 0 | **bits 1..0 ← 2** |
| 0x8a | CHG_TMR | 0x00 | FCHGTIME 0: fast-charge safety timer **disabled**; EOCTIME 0: end of charge after a 16 s debounce; TPRECHG 0: precharge timer 30 min | Linux, fast: **bits 2..0 ← 5 (10 h)** |
| 0x8d | CHG_EOC_CNFG | 0x40 | CHG_RESTART 0: recharge 100 mV below CHGCV; IEOC 4: end of charge at **50 mA**, the table's highest (table 156: 5, 10, 20, 30, 50 mA; 5-7 reserved) | read |
| 0x8e | CHG_CURR_CNFG | 0x00 | CHG_CC 0: **100 mA** fast charge (100 mA + 50 mA per step, 18 = 1 A; above reserved); PRECHGLB_THRSH 0: precharge below 2.8 V | U-Boot: **bits 4..0 ← 8 (500 mA)**; Linux, fast: **← 18 (1000 mA)** |
| 0x8f | BATT_REG | 0xab | CHGCV 0x2b: **4.20 V**; VSYSMIN 2: 4.3 V | guard CHGCV ≤ 0x2b; Linux: CHGCV **0x26 (4.10 V)** with "Charge to 90%", else 0x2b (4.20 V), never higher |
| 0x92 | THM_REG_CNFG | 0x00 | THM_CNFG 0: the thermistor does not control the charger (no cold/hot stop; JEITA off; its cool/warm sense, CHG_SNS bit 6, still works); REGTEMP 0: die thermal regulation at 80 °C; TEMP_FB_EN 0 | Linux, fast: **bits 1..0 ← 2 (JEITA 1)** |
| 0x94 | VBUS_INLIM_CNFG | 0xa0 | VBUS_LIN_ILIM 20: **1500 mA** input limit (table: 0-8 10-50 mA, 9 100, 10 150, 11 200, 12-19 300-1000 mA by 100, 20 1500) | U-Boot: **bits 7..3 ← 14 (500 mA)**; Linux: 20 (1500 mA) on a wall charger, 14 otherwise |
| 0x95 | VBUS_LIN_DPM | 0x00 | VBUS_DPM_REG 0: input DPM (charge current cut back when VBUS sags) at 3.9 V; VIN_DPM_STOP 200 mV | Linux: **bits 2..0 ← 7 (4.6 V)** |
| 0x9a | THM_ADJ_SETTING | - | JEITA: THM_WARM/COOL (45 °C / 15 °C by default), CV_ADJ (−60 mV), CC_ADJ (25 %) | read (printed) |

These are the data sheet's generic i.MX OTP values (table 12: CC 100 mA, VSYSMIN 4.3 V, CV 4.2 V,
ILIM 1500 mA, DPM 3.9 V, fast-charge timer disabled), not values tuned for the G2: HP OS must
have set its own at each start. The interrupt registers (0x80, 0x82, 0x84) are never read (0x80
clears on read) nor written.

**Fast charging (2027-01-01).** The G2's cell is 2000 mAh, 3.7-3.8 V Li-ion (Wikipedia "HP
Prime"; replacement cells HSTNJ-BC01 2000 mAh 3.8 V, the Samsung EB-L1G6LLU 2100 mAh fits). The
PF1550's highest charge current is **1000 mA** (CHG_CC 18; 19-31 are "reserved"): 0.5 C. A full
charge from empty is then about **2.5 h**: about 1.6 h of constant current to ~80 %, then the
constant-voltage stage down to 50 mA; 20→80 % about 1.2 h. **1 h is impossible with this chip**
(it would need 2 A), and 2 h gives about 90 %. The PMIC's die regulation (80 °C, REGTEMP 0) may fold
the current back while it dissipates (5 V − 3.7 V) × 1 A ≈ 1.3 W: a slower charge, never a hotter one.

What sets it (`pr1sme-pf1550-charger`, Linux; U-Boot's 500 mA / 500 mA until it runs):

- **Temperature protection first.** The data sheet's thermistor comparators (a 10 kΩ NTC on the
  THM pin, 10 kΩ bias) report cool/warm in CHG_SNS bit 6 (THM_SNS) even with THM_CNFG 0, with
  USB in. The first test read THM_SNS 0 at room temperature: the voltage was between the 15 °C and
  45 °C thresholds, which a floating pin (reads below −10 °C) or a shorted one (above 60 °C) cannot
  give, so the G2's battery thermistor is wired. 1000 mA only once THM_SNS has read 0 with USB in
  (or JEITA is already on), and then with **JEITA 1** on (THM_CNFG 2: charging stopped under 0 °C
  and over 60 °C, the current cut to 25 % and the voltage by 60 mV under 15 °C and over 45 °C)
  and the **10 h fast-charge timer** (FCHGTIME 5: the OTP had none). Otherwise 500 mA (0.25 C),
  the thermistor mode untouched.
- **The input: the USB PHY's charger detection** (mainline `phy-mxs-usb.c`
  `mxs_phy_charger_detect`, BC1.2 data-contact, primary and secondary detection through the
  anatop `USB1_CHRG_DETECT` registers, run by the chipidea gadget at every cable change; the
  type comes through the USB PHY's charger notifier): **1500 mA** in on a DCP (wall charger), CDP
  (charging port) or ACA, **500 mA** on an SDP (a computer's port: USB 2.0 allows 500 mA) or
  unknown; input voltage regulation at **4.6 V** (VBUS_DPM_REG 7), so a weak charger, port or
  long cable makes the charger take less current instead of collapsing VBUS. On a computer the
  calculator's own draw comes out of the 500 mA (about 4-5 h for a full charge, more while busy;
  less when the port sags, see below).
- **The gadget dropping off a computer (device test, 2027-01-02).** With the regulation at 4.4 V
  (the first value, the data sheet's typical), a computer's port sagged under 500 mA until the
  charger held VBUS at 4.4 V (VBUS_SNS bit 7, DPM, set; registers 86=a0 while charging), right at
  the USB side's VBUS-valid comparator (about 4.4 V): the gadget enumerated, dropped off 3 s
  later and came back 3 s after that, once not at all, and every drop re-ran the charger
  detection (four decisions in 11 s) with two I2C errors (-5) on the way. Mainline runs the
  BC1.2 detection before the gadget's D+ pull-up (`ci_udc_vbus_session`: the PHY's detection,
  then `ci_hdrc_gadget_connect`), so the detection does not disturb a connection by itself; the
  drops were VBUS. Now: 4.6 V, 200 mV above the comparator (the charger's panic stop, 200 mV
  below the regulation, lands at 4.4 V, still before it): a weak port gives less current, the
  connection stays. The driver decides once, 500 ms after the last notifier event (a plug-in
  brings several), and every bus transfer is tried three times (1-2 ms apart) before an error is
  logged.
- **Asleep** nothing follows the cable: the driver drops to 500 mA in at suspend and decides
  again at resume (500 ms after it). The charger runs on its own through the PMIC's standby (its
  registers keep their values; only a power cycle resets them), so a suspended calculator on a
  computer's port charges at up to 500 mA (Off on a computer is a suspend; a host that suspends
  its bus may expect less, as with any charging USB device); and Pr1sme does not suspend on a wall charger (Off turns the screen off, the
  calculator stays awake, charging at full speed; the idle timer suspends once the cable is out).
- **Ending earlier (the owner, 2027-01-01).** A higher end-of-charge current (100-150 mA) would
  cut the constant-voltage tail, but the PF1550's IEOC stops at 50 mA (already the chip's value):
  not possible in the charger. What shortens the end instead: **"Charge to 90%"** (Settings >
  Power, off by default, saved with the Offs in `/var/power`): the charge voltage 4.10 V
  (CHGCV 0x26) instead of 4.20 V, about 90 % of the capacity, most of the tail gone, easier on the
  cell. Only down from HP's 4.20 V: the driver sets 4.10 or 4.20 V alone (its one writable
  property, `constant_charge_voltage`, takes 4100000 or 4200000 and nothing else), and only if
  it read one of these two at probe; off, it sets 4.20 V back. The recharge threshold stays
  100 mV below the charge voltage (4.00 V with the setting).
- Not written: the end of charge (50 mA) and restart (−100 mV), the precharge, the JEITA
  thresholds and adjustments, the die regulation, the interrupt registers.
  Each write is read-modify-write, only if it reads otherwise, read back; nothing at all unless
  the charger is on with a charge voltage at most 4.20 V (U-Boot's checks, repeated).

**Why not mainline's driver.** Not in Linux 6.18 (Pr1sme's kernel), and its probe writes too
much: `pf1550-charger.c` `pf1550_reg_init` writes CHG_INT_MASK (0x82) = 0x51, BATT_REG CHGCV
(default 4.2 V, or the DT battery's), BATT_REG VSYSMIN (default 3.5 V, `nxp,min-system-microvolt`),
THM_REG_CNFG REGTEMP (default 95 °C, `nxp,thermal-regulation-celsius`), and CHG_OPER = 2 only with
a `monitored-battery`; the MFD core (`drivers/mfd/pf1550.c`) writes the test keys to read the OTP
(`PF1550_TEST_REG_KEY3`, `FMRADDR`). Every property has a default the driver writes anyway: no
DT setting leaves the charge voltage untouched.

**What Pr1sme does.**

- **U-Boot** (`board/g2/uboot/0001-*`, `pr1sme_charger_on`, every start: RAM boot and NAND boot,
  so after every PMIC power cycle): after the PF1550's ID (0x7c), prints one line with VBUS_SNS,
  CHG_SNS, BATT_SNS, CHG_CURR_CNFG, BATT_REG, THM_REG_CNFG and VBUS_INLIM_CNFG; if BATT_REG's
  CHGCV reads at most 0x2b (4.20 V): VBUS_INLIM_CNFG bits 7..3 to 14 (500 mA), CHG_CURR_CNFG
  bits 4..0 to 8 (500 mA) (`PMIC: charger input limit 500 mA set (...) fast charge 500 mA set
  (...)`), then CHG_OPER bits 1..0 to 2 (`PMIC: charger turned on (CHG_OPER was 0x..)`,
  `PMIC: charger already on`, or why not). Each read-modify-write, other bits kept, only if it
  reads otherwise, read back. Nothing else of the charger is written.
  `run pr1sme_charger` at the prompt prints the charger's registers one by one (read only).
- **Suspend and resume** do not power-cycle the PMIC (PMIC_STBY_REQ only, §1.5): CHG_OPER keeps
  its value; a real power-off does, and the next start goes through U-Boot again.
- **Linux** (`board/g2/linux/patches/0004`, `pr1sme-pf1550-charger`, the tree's `charger@8`,
  `compatible = "pr1sme,pf1550-charger"`, `usb-phy = <&usbphy1>`): the charge current above, from
  a fixed table of nine writes (six fields); no interrupt. `pf1550-usb` (USB: `online`,
  `usb_type` `Unknown SDP [DCP] CDP ACA`, `input_current_limit`) and `pf1550-battery` (Battery:
  `status` Charging for CHG_SNS 0-3, Full for 4, Not charging on USB with the charger off or a
  fault, Discharging without USB; `charge_type`, `health` (Overheat in a thermistor suspend,
  Safety timer expire), `present`, `constant_charge_current`, `constant_charge_voltage` (writable:
  4100000 or 4200000), `constant_charge_voltage_max` (4200000)); `/sys/bus/i2c/devices/0-0008/registers`
  prints the charger's registers; `dmesg` says each decision (`wall charger: input 1500 mA,
  charge 1000 mA (thermistor seen: JEITA, 10 h timer)`). `tools/g2/check` requires the driver,
  allows this node only (I2C1, 0x08, `usb-phy`, no other property, no child) and holds the patch
  to its table, its reads and its rules (`check_charger_patch`).
- **Pr1sme** (`crates/hal-linux`): charging, full, the cable and its type from those files; the
  top bar's arrow (charging), plug (on USB, not charging) or `full`; Settings > Power *Power from*,
  *Charger* (`wall charger, 1500 mA in` / `computer port, 500 mA in`), *Charge current*, *Charge
  to 90%* (written to `constant_charge_voltage` at each start and change), *Full in* (to 90 % with it,
  the rise of the last 30 minutes: rough, the voltage reads high while charging and stays flat at
  the end); no drain estimate on USB; an Off on USB never powers off for real, and on a wall
  charger it does not suspend.

**Open, to test on the unit:** that the USB PHY tells a wall charger from a computer on the G2
(`usb_type`), the charge time at 1000 mA, the case's temperature during it, that JEITA does not
suspend a battery at room temperature (it would mean the thermistor reading was luck), and that
the charger keeps mode 2 for a whole charge (WDTEN reads 0: no charger watchdog). The checks to run are in GUIDE.md
"Charging". QEMU models no PF1550: none of this runs in CI
beyond the checks and the unit tests.

---

## 2. Existing open work on the G2

| Project | What it is / what works | Loading method | Licence | Conf. |
|---|---|---|---|---|
| **prinux** (zephray, 2019) | Buildroot Linux 4.14 (NXP vendor kernel). Checked off: DDR init, U-Boot, LCD SPI and fbdev, PWM backlight, touchscreen, PMIC, keypad, NAND. **Standby not done.** No UI. | ROM SDP via pad short, then `uuu`: `run_linux_in_ram.uu` (U-Boot `-nojump`, zImage @0x80800000, DTB @0x83000000, cpio rootfs @0x86800000 under about 15 MB, then jump). Also NAND backup/restore/flash via NXP mfgtools initramfs plus `kobs-ng`. | Scripts public domain; U-Boot fork GPL-2.0+; kernel GPL-2.0 | H |
| **zephray/uboot** `mx6ull_prime` | U-Boot 2018.03 (NXP). NAND boot, UART1 console, no USB, no video, no PMIC, bootdelay 0. Board DTS is mostly an EVK copy. | — | GPL-2.0+ | H |
| **zephray/linux-imx-pne** | The kernel with `imx6ull-14x14-prime.dts` and `-nobbt.dts` variants, plus the mxsfb serial-RGB patch. The repo is still active (pushed 2026-12). | — | GPL-2.0 | H |
| **Updated prinux port** (2026, article on raymii.org) | Newer touch controller support, USB serial getty, X11, Doom. The `RaymiiOrg/prinux-linux` commit `8739abed…` cited by Lefony is **not reachable on GitHub from here** (404). | same as prinux | GPL-2.0 (kernel) | M |
| **PrimeG2Pkg** (imbushuo, 2019) | EDK2 UEFI; boots Windows 10 IoT and Linux. USB host needs external VBUS. | prinux tools plus imbushuo's U-Boot fork | GPLv2 (README) | H |
| **Lefony OS** (2026) | Bare-metal Upsilon port: LCD, keypad, GT5688 touch, PF1550 charger, ADC battery, NAND littlefs. One-shot U-Boot SDP recovery. Prime-specific **QEMU models** (LCD/ILI9322, KPP, Goodix, PF1550, USB, NAND). Claims HP + Lefony **dual boot**: HP V15751 booted from its menu on hardware once, but the installed dual-boot layout is "**not qualified on hardware**" and `physical_ab_migration_allowed: false`. | ROM SDP or U-Boot SDP, then their installer. It replaces the kernel mtd and keeps prinux U-Boot. | **Mixed.** Core/docs CC-BY-NC-SA-4.0 (**not GPL-compatible**). QEMU models and U-Boot patches GPL-2.0-or-later. Host installer/tools GPL-3.0-or-later. | H (their claims), M (maturity) |

**Is there a safe dual-boot?** No, not to the standard of ADR-0001 and ADR-0013. Lefony's approach (a) patches HP's executable in RAM with a "version-specific filesystem-boundary patch" on every HP boot, and (b) shrinks HP's filesystem. **Both conflict with ADR-0003 ("never modify HP firmware")**. Some of Lefony's battery constants are described as "recovered" from the shipping HP firmware. **Pr1sme must not reuse those parts, even as ideas.** Lefony's GPL-2.0+ QEMU models and U-Boot patches are licence-compatible, but would need a provenance review before reuse. ADR-0001 already forbids copying Lefony's core.

**Parisse fork.** Bernard Parisse (the Giac author) has a fork of prinux (https://github.com/parisseb/prinux). It is the same as upstream, with no extra work.

**Mainline status.**
- No Prime DTS exists in mainline Linux or U-Boot.
- Mainline drivers exist for every major block: PF1550 (mfd, regulator, charger, onkey), ILI9322 panel, Goodix GT5688, imx_keypad, GPMI NAND, chipidea USB, SNVS RTC.
- The likely gap is **LCDIF 8-bit serial RGB (RGB888_3X8)** in the DRM mxsfb driver. M confidence.

---

## 3. i.MX6ULL boot ROM: RAM-only boot over USB

| Fact | Conf. | Source |
|---|---|---|
| The SDP USB device is HID class, **VID:PID 15a2:0080** for 6ULL. Commands: WRITE_FILE, DCD_WRITE, JUMP_ADDRESS, READ/WRITE_REGISTER, ERROR_STATUS. | H | [lefony]; NXP RM ch. 8 "Serial Downloader"; uuu |
| To run code, the image needs an **IVT** (plus boot data). The **DCD** inside it programs MMDC (DRAM) before anything is loaded into DDR. Alternatively, load SPL into OCRAM and let SPL init DRAM. `u-boot-dtb.imx` contains IVT + DCD. Then `SDP: boot -nojump` (ROM runs DCD, loads U-Boot), `SDP: write` kernel/dtb/rootfs into DDR, and `SDP: jump -ivt`. | H | [prinux] `run_linux_in_ram.uu`, [zuboot] `imximage.cfg` |
| The G2 DCD is already public in [zuboot] `board/hp/mx6ull_prime/imximage.cfg`. It is derived from the Freescale EVK, GPL-2.0+. DDR timings came from HP hardware measurement, not from HP code. | H | [zuboot] |
| **Tools.** NXP **uuu** (mfgtools) is **BSD-3-Clause**. Boundary Devices **imx_usb_loader** is **LGPL-2.1**. Bootlin **snagboot** is **GPL-2.0**. Mainline U-Boot has SDP gadget support (`CONFIG_SPL_USB_SDP_SUPPORT`, `sdp` command). All are libusb/hidapi, and none needs sudo if a udev rule grants access to 15a2:0080. | H | https://github.com/nxp-imx/mfgtools, https://github.com/boundarydevices/imx_usb_loader, https://github.com/bootlin/snagboot |
| **HAB on retail G2s is OPEN on every unit reported publicly.** zephray's unsigned U-Boot runs both via ROM SDP and from NAND on many units (prinux, imbushuo, Lefony, raymii). A closed part would refuse it. **This is not proven for every production lot.** Later lots changed the touch controller, so HP could also have changed fuses. | H (reported units), unknown (all lots) | inference from [prinux], [uefi], [lefony] |
| **Closed HAB with an unsigned image:** the ROM refuses to execute it (authentication fails) and stays in or falls back to the serial downloader. The **RAM load does not brick**: nothing persistent is touched. Closing HAB needs an explicit OCOTP fuse write (SEC_CONFIG), which is **irreversible**. Never ship code paths that write OCOTP (disable U-Boot `fuse`, avoid `nvmem` writes). | H (mechanism) | NXP HAB guide; https://docs.foundries.io/95/reference-manual/security/secure-boot-imx-habv4.html; https://dev.variscite.com/dart-6ul/yocto/high-assurance-boot/ |
| Open HAB still logs events. U-Boot `hab_status` reports whether the part is open or closed, read-only. **This is the cheapest way to settle the HAB question per unit.** | H | foundries.io doc above |
| The i.MX6ULL has no CAAM (HAB uses the SW engine) | M | Variscite doc |

---

## 4. QEMU

| Fact | Conf. | Source |
|---|---|---|
| The `mcimx6ul-evk` machine models the **i.MX6UL** (not the ULL): a single Cortex-A7, default 512 MiB RAM (use `-m 256M` to match the G2). | H | [qemu] `mcimx6ul-evk.c`, docs |
| **Modelled:** CCM, SRC, GPCv2, SNVS, GPIO, GPT, EPIT, ECSPI, I2C, UART, ENET, USB (chipidea + usbphy), USDHC, WDT, and **LCDIF** (`hw/display/imx6ul_lcdif.c`, added 2026-04-12, so present in **v11.1+, verify**; the latest tag is v11.2.0). | H | [qemu] |
| **Stubs ("unimplemented"):** IOMUXC, MMDC, OCOTP, PWM, ADC, APBH-DMA/**GPMI NAND**, SDMA, SAI, CAN, CSU, TZASC. **No KPP**, no PF1550, no Goodix, no ILI9322. | H | [qemu] `fsl-imx6ul.c` |
| Linux boots with mainline `imx_v6_v7_defconfig` and `-M mcimx6ul-evk -m 256M -kernel zImage -dtb imx6ul-14x14-evk.dtb -append "console=ttymxc0" -nographic`. For G2-like work, write a "G2-on-QEMU" DTS that keeps UART1/I2C/GPIO/LCDIF and disables GPMI/KPP/PWM. A 6ULL DTS needs care because IOMUXC offsets differ from the 6UL; since IOMUXC is a stub, pinctrl writes are ignored. | M | standard practice; [qemu] |
| There is no ROM model: SDP and DCD are not emulated, so boot uses `-kernel`/`-bios u-boot.bin` directly. The real NAND boot path can't be tested in QEMU. | H | [qemu] |
| **Closeness to the G2:** right CPU core, interrupt controller, UART, I2C, GPIO, LCDIF and USB IP. Missing: panel serial-RGB semantics, keypad, touch, PMIC/charger, ADC, NAND, power states. Lefony's out-of-tree QEMU models (GPL-2.0-or-later) cover these and could be studied or reused after a provenance check. | H | [lefony] vm/README.md |

---

## 5. Risks

| Risk | Bricks? | Reversible? | Notes |
|---|---|---|---|
| RAM-only boot via ROM SDP | No (ROM is mask, re-enterable) | Yes, press RESET | Main residual risks: wrong PMIC regulator writes (over-voltage on SW1/LDOs) and ESD/shorts while the case is open. **Never write PF1550 voltage registers in early tests.** |
| **Linux NAND driver during "RAM-only" boot** | Can corrupt HP data | Maybe not | `nand-on-flash-bbt` in the Prime DTS makes Linux **create and write a BBT in the last NAND blocks** if none exists. On stock HP NAND that **writes to HP's flash**, and it may mis-mark blocks as bad because HP's OOB layout differs. zephray added a `-nobbt` DTS for this reason. **For any first test, disable `&gpmi` in the DT and do not run U-Boot `nand` commands.** Read-only NAND use comes later, behind a reviewed driver config (no BBT write, `nand_bbt` read-only). *That is the NAND backup kit (`tools/g2/backup`): no `nand-on-flash-bbt`, a read-only partition, `CONFIG_PR1SME_NAND_READONLY` (writes, erases, marks and BBT writes refused in the kernel), checked by `tools/g2/check.sh`.* |
| Writing the NAND boot area (FCB/bootstream) | **Yes, soft-brick** (the pad-short SDP route always remains) | Yes, if a raw dump of the boot area exists, ROM SDP still works (open case), and HAB is open | Keep two bootstream copies (`kobs-ng` writes redundant copies). An HP OS update via the Connectivity Kit may overwrite our boot area (unknown). |
| Full raw NAND restore | — | Unreliable | prinux's raw `nanddump --noecc --oob` backup is author-disclaimed. **Bug: `restore_nand.uu` restores only 0–256 MiB** of the 512 MiB backed up, and backup filenames are inconsistent (`.gz` only on the last chunk). **Do not use as-is.** |
| Fuse (OCOTP) writes | **Permanent brick or lock** | **No** | Exclude every fuse-writing path from builds (U-Boot `CONFIG_CMD_FUSE=n`, no nvmem write). |
| Battery: charger left in mode 1 | No | Yes | Under our OS with USB plugged in, the **battery does not charge** unless `CHG_OPER=BAT_ON` is set. A user may think it charged. **Pr1sme's U-Boot sets it at every start (§1.6)**; the top bar shows a plug, not the charging arrow, if the charger is still off. |
| Battery: no suspend | No | Yes | prinux has no standby. A RAM-booted OS left on drains the cell. Deep discharge of Li-ion can trigger protection ("coma"); recovery is unknown. **Add an idle auto power-off** (PF1550 power-off) in the first payload. |
| Battery-cold vs warm boot | No | Yes | LDO1 (panel 3.3 V) may be left at 3.3 V by the previous OS and hide missing init: after a PMIC power cycle it is 1.8 V (seen 2026-12-31; U-Boot now sets 3.3 V). Test from a cold start. |
| Wrong pad shorted | **Hardware damage** | No | Pad-short is a human, gated step with a photo guide. Never short with the unit on USB and battery out without checking. |
| Exam mode / integrity | — | — | Nothing here touches HP exam mode. Our payload must not claim to be HP or emulate HP exam LEDs (ADR-0009). |

---

## NAND layout of the stock G2 (phase 2, from the backup)

Read on the computer from one unit's read-only backup (`G2-20261228-1509`, 2026-12-28; both
passes agree, 0 read errors) with `tools/g2/layout` (`prisme-g2-layout nand-raw.bin --manifest
manifest.txt`; also run by `backup.sh` into `layout.txt`). Only the i.MX6UL/ULL boot ROM's
**documented** structures were decoded (FCB, DBBT, IVT / boot data / DCD headers; field order
from U-Boot `imx-nandbcb.h`, `cmd_nandbcb.c`, `mxs_nand.c`, `imximage.h`, the same as NXP
imx-kobs); HP's code was not disassembled or read beyond those header fields, and none of its
bytes is in the repository (ADR-0003). One unit: **H** for this unit; other lots may differ.

| Fact | Value | From |
|---|---|---|
| NAND chip | Hynix **H27U4G8F2DTR-BC** (maker 0xad, device 0xdc), 512 MiB SLC, 2048 + 64 bytes per page, 64 pages (128 KiB) per block, 4096 blocks | manifest `kmsg01..03` |
| Write-protect pin | asserted by the read-only kit during the backup (`write-protect pin asserted`) | manifest `kmsg04` |
| Blocks that read differently between the two passes | none | manifest `flaky_blocks` |
| **FCB** | **4 copies**, page 0 of **blocks 0, 1, 2, 3** (64 pages apart); every copy ECC-clean with the ROM's FCB layout (32 metadata bytes, 8 × 128 bytes, BCH40 over GF(2^13), no randomizer), checksum right, all four **identical** | layout report |
| FCB fields | fingerprint `FCB ` (0x20424346), version 0x01000000; timing data setup 80, hold 60, address setup 25, sample 6; PageDataSize 2048, TotalPageSize 2112, SectorsPerBlock 64; **EccBlock0EccType = EccBlockNEccType = 2 (BCH4)**, EccBlock0Size = EccBlockNSize = 512, **MetadataBytes 36**, NumEccBlocksPerPage 3 (+ block 0), BCH_Type 0 (GF(2^13)), EraseThreshold 0; BootPatch 0; **Firmware1_startingPage 768, PagesInFirmware1 3918; Firmware2_startingPage 4736, PagesInFirmware2 175; DBBTSearchAreaStartAddress 256**; BadBlockMarkerByte 1992, BadBlockMarkerStartBit 4, BBMarkerPhysicalOffset 2048, **DISBBM 0 (marker swap on)**, BBMarkerPhysicalOffsetInSpareData 34; TM timings, ONFI sync, DISBBM search, read retry all 0; every reserved word 0 | layout report |
| Page layout of everything the ROM reads after the FCB | 36 metadata bytes, then 4 × (512 data bytes + 52 parity bits, BCH4): 2110 of the 2112 bytes. The swap position the FCB gives (byte 1992, bit 4) is exactly what Linux's `gpmi-nand` rule computes for this layout | FCB fields |
| **DBBT** | 4 copies, page 0 of **blocks 4, 5, 6, 7** (from page 256, 64 pages apart), ECC-clean, version 0x01000000, DBBTNumOfPages 1; the bad-block page (4 pages after each header) lists **2018, 3707** | layout report |
| **Firmware 1** (the image the ROM boots) | pages 768..4685 = **blocks 12..73** (block 73 up to its page 13); 3918 pages, all ECC-clean with the FCB's layout | FCB, layout report |
| Firmware 1 headers | IVT at byte 0x400 of its first page: tag 0xd1, length 32, version 0x41; **entry 0x80002000**, DCD 0x80000440, boot data 0x80000420, self 0x80000400, **CSF 0 (not signed)**. Boot data: **start 0x80000000** (DRAM), length 8022918 bytes (3918 pages), plugin 0. DCD header: tag 0xd2, length 724 bytes, version 0x41 | layout report |
| **Firmware 2** (the ROM's fallback) | pages 4736..4910 = **blocks 74..76** (block 76 up to its page 46); 175 pages, ECC-clean. **A different, smaller image**, not a copy of firmware 1 | FCB, layout report |
| Firmware 2 headers | IVT at 0x400: version 0x41, entry 0x80002000, DCD 0x80000440, boot data 0x80000420, self 0x80000400, **CSF 0 (not signed)**; boot data start 0x80000000, length 358314 bytes (175 pages), plugin 0; DCD header length 724, version 0x41 | layout report |
| Blocks 8..11 | written (11 pages each, the four blocks identical), ECC-clean with the FCB's layout, but **not referenced by the FCB or the DBBT**; not interpreted (HP's) | layout report, `blocks.tsv` |
| Rest of the boot area | in blocks 0..7 only page 0 (FCB, DBBT) and page 4 (DBBT list) are written; the rest of those blocks is erased | layout report |
| **Why Linux said "1332 not correctable"** | Linux's `gpmi-nand` reads this chip with its own layout (10 metadata bytes, **BCH8** per 512 bytes); HP's pages are written with **BCH4 and 36 metadata bytes**, so every written page of blocks 0..31 fails with Linux's layout: 1336 written pages − the 4 FCB copies = **1332**, exactly the backup's count. The FCB pages pass because BCH40's generator polynomial contains BCH8's (both GF(2^13)) and an FCB page is a run of BCH40 codewords followed by zeros. With the FCB's own layout the whole boot area (blocks 0..76) is clean: 0 corrected, 0 not correctable | layout report |
| **True bad blocks** | **2018, 3707**: pages 0 and 1 all 0x00 (marker 0x00), the rest erased, and listed in the DBBT. Factory or marked later: not distinguishable | layout report |
| Linux's "bad" blocks 0..3 | **not bad**: their marker byte (byte 2048 of page 0) is 0x00 because the FCB layout ends at byte 1576 and HP's writer programmed the rest of the page, the marker byte included, as 0x00. Their FCB copies read clean. (U-Boot's `nandbcb` writes 0xFF there for this reason.) Phase 3/4 must therefore never let a generic Linux/U-Boot bad-block scan decide anything about blocks 0..3 (the phase-3 restore kit's kernel erases its window, block 3, whatever Linux's in-RAM table says) | layout report |
| Linux-style flash BBT (`Bbt0`/`1tbB`) | none (last four blocks) | layout report |
| Used / erased map (coarse: a block is "erased" only if every byte, spare included, is 0xFF) | **used 0..150**, erased 151..383, used 384, erased 385..391, **used 392..1178**, erased 1179..2017, bad 2018, erased 2019..3706, bad 3707, erased 3708..4095. Totals: 939 used, 3155 erased, 2 bad. **Erased blocks may still belong to HP OS's storage** (free space it manages, wear levelling, reserved areas): none of them may be assumed free. HP's own formats were not parsed | layout report |

**Secure boot (HAB): open.** U-Boot's `hab_status` on this unit (console, 2026-12-27/28):
`Secure boot disabled`, `HAB Configuration: 0xf0, HAB State: 0x66`. In U-Boot's
`arch/arm/include/asm/mach-imx/hab.h`, configuration 0xf0 is `HAB_CFG_OPEN` ("Non-secure IC";
closed would be 0xcc) and state 0x66 is `HAB_STATE_NONSECURE`. "Secure boot disabled" is U-Boot's
`imx_hab_is_enabled()`: bit 1 (SEC_CONFIG[1]) of fuse bank 0 word 6 (i.MX6 series, `mx6/soc.c`
`imx_sec_config_fuse`), whose shadow register (OCOTP 0x021bc460) the diagnostics read as
0x00000000. Closing a part is programming exactly that bit (U-Boot
`doc/imx/habv4/guides/mx6_mx7_secure_boot.txt` §1.7: "Once the fuse is programmed, the chip does
not load an image that has not been signed"; NXP AN4581); it is not programmed. The six HAB events
logged are the ROM failing to authenticate our unsigned SDP-loaded image, which an open part
records and runs anyway (it did run). The sixth names **`0x00910000`, length `0x1e8`** — the
length of the RAM-boot kit's DCD (60 writes): the ROM's own copy of the DCD, i.e. **the ROM keeps
data in the on-chip RAM at `0x00910000`** while it boots (install-design §9: the 4b loader's stack
reached past it, 4a's did not). Both HP boot images carry **no CSF** (CSF pointer 0): HP's
own boot does not use HAB either. **Consequence: an unsigned boot image of ours, placed where an
FCB points, is booted by the ROM from NAND.** **H** for this unit (fuse read + `hab_status`).
Other boot fuses read on the same boot: bank 0 word 5 (BOOT_CFG fuses) 0, BT_FUSE_SEL (word 6
bit 4) 0, SRC_SBMR1 0 and SRC_SBMR2 0x00000001 (BMOD 00) — that boot was the pad-short Serial
Download one, so the BOOT_CFG the ROM uses for a normal NAND boot (from the boot pins in internal
boot mode, among them the FCB search stride and count) is **not** visible there; the image shows
the copies 64 pages apart, which the ROM found (HP OS boots).

The install design that follows from this layout: [`docs/pr1sme/install-design.md`](pr1sme/install-design.md).

## Open questions only hardware can answer

1. Is HAB open on *our* units? Run `hab_status` from RAM-loaded U-Boot, or read OCOTP_CFG5 SEC_CONFIG read-only. Record the serial-number / date-code lot. *One unit: open (SEC_CONFIG[1] = 0, `HAB_CFG_OPEN`, `HAB_STATE_NONSECURE`), and HP's boot images are unsigned ("NAND layout of the stock G2").*
2. What are BOOT_CFG / eFuse values and BT_FUSE_SEL? Read OCOTP and SRC_SBMR1/2, read-only.
3. What is the stock HP NAND layout? Read the ROM FCB/DBBT and the bootstream positions, read-only, using standard i.MX structures, without disassembling HP code. Is there a Linux-style BBT? Which ECC/OOB scheme does HP use? *One unit: answered in "NAND layout of the stock G2" (FCB/DBBT/boot images, BCH4 + 36 metadata bytes, no Linux BBT, true bad blocks 2018 and 3707).*
4. Does an HP firmware update rewrite the NAND boot area (FCB/bootstreams)? This decides whether a NAND-resident Pr1sme menu survives HP updates.
5. Which touch controller and revision does each unit have (GT5688 vs others), and what is the panel glass / ILI9322 variant? *One unit: GT5688, firmware 0200 (§0).* Touch orientation against the screen: to check now that the screen works.
6. Is UART1 exposed on test pads?
7. Does the SNVS RTC keep time with the battery in but the device "off", and through coma? *One unit: after a RAM boot it reads 1970 (§0): not kept, or never set by HP OS.*
8. Is mainline DRM mxsfb usable for 8-bit serial RGB, or is a patch needed? *A patch is needed (the code has no such mode); Pr1sme's port (milestone 2) waits for the next RAM boot: colours, orientation, timings, and whether PF1550 LDO1 is on without Linux touching the PMIC.*
9. Does U-Boot SDP or `bmode usb` (software entry to SDP) work reliably on our units? This would remove the case-opening step after first install.
10. What are real power draw and idle drain with our payload, and does PF1550 power-off / ON-key wake work? *Pr1sme now reads On through the SNVS power key and turns off through the SNVS power-off request (§1.4), without a PMIC driver: to confirm that On arrives, that Off cuts the power, and that On starts the calculator again (HP OS) afterwards.*
11. After a RAM boot over SDP, does a watchdog reset (Linux `reboot`, Pr1sme's Settings > System > Restart to HP OS) start HP OS from NAND, or does the ROM keep the Serial Download boot mode latched when RESET was pressed with the short (SRC_SBMR2 BMOD) and come back as `15a2:0080`? Is the RESET button POR_B? Read-only to find out: `reboot -h` from the console, with the short removed.
12. Does `reboot -s` (Pr1sme's `pr1sme-reboot-usb`: `SRC_GPR9 = 0x20`, `SRC_GPR10` bit 28, `SRC_SCR` warm-reset enable, then the WDOG1 software reset) bring the ROM back as `15a2:0080` without the short? With `warm_reset=0` (a cold reset, Linux's default `SRC_SCR`) too? (§1, route (b), "reported unreliable after a watchdog reset".)
13. Battery: is the ADC-to-cell line straight (more calibration points than the one in §0), and what reference does ADC1 really use?
14. What clock and core voltages does the ARM run at after our RAM boot (pr1sme's `cpu:` log line, U-Boot's `CPU: … (running at N MHz)`), and how long do frames take (`PRISME_TRACE`)? (§1.3)
15. Boot selection (phase 4, `docs/pr1sme/install-design.md` §8.2): what do SRC_SRSR (`0x020d8008`), SNVS_HPSR and SNVS_LPSR read after an On power-up, a RESET press and a watchdog restart (read-only `md.l` in the RAM-boot kit's U-Boot; the On case with the BOOT_MODE1 short held)? Does a marker in OCRAM survive RESET and vanish after Off/On? Are keys held while pressing RESET still held when a loader runs? Which SNVS low-power general-purpose registers does HP OS leave untouched?
16. Phase 3 (`tools/g2/restore`): does the GPMI raw write of block 3 with the write-protect pin released only for the operation succeed, and does block 3 read back byte for byte? The probe's `pr1sme: write window blocks 3..3 …, write-protect pin asserted` line and the restore log answer it. *One unit: yes (2026-12-28, `RESTORE PROVEN`).*
17. Phase 4a (`platform/g2-loader`): does the GPMI deliver raw pages by programmed I/O (the loader's self-test reads its own page back: the breadcrumb, since the 4b fix in `SRC_GPR3..8` and read by `tools/g2/install/read-crumbs.sh`, says whether it passed and in which block)? (4a: yes in practice, HP started through the loader. 4b, 13 pages, hung before its code could be seen to run: install-design §9; the boot ROM of this silicon revision 1.1 is one NXP lists as rounding NAND images up to 18 KiB units against its free on-chip RAM.) Does the ROM honour `SRC_GPR10` bit 30 (persistent secondary boot) from NAND after the loader's WDOG reset? Does HP's bootloader start from the loader's hand-over (DCD run by the loader, IVT/boot data as the ROM's) as it does from the ROM's? How much later does HP start? Is the KPP readable by the loader at the moment it runs, and are 1, 2, 3 at the positions above? The first install answers them (with the backup and `uninstall.sh` ready).

## Recommended safe first test (human-run, gated per ADR-0007)

**Goal:** prove that our own unsigned code runs on our G2 from **RAM only**, and read the facts above, with **zero NAND, PMIC-voltage or fuse writes**.

1. **Preparation, no hardware.** Build mainline U-Boot (or zephray's `mx6ull_prime` rebased) with:
   - the public G2 DCD;
   - `CONFIG_CMD_NAND=n`, `CONFIG_CMD_FUSE=n`, `CONFIG_ENV_IS_NOWHERE`, PMIC voltage writes disabled;
   - bootdelay > 0 and a USB gadget console (or UART1 if pads are found).

   Boot it in QEMU `mcimx6ul-evk` first, as far as QEMU allows.
2. Take a photo of the board and identify the BOOT_MODE1 pad from the zephray photo. A human opens the case.
3. Battery charged, USB connected, short BOOT_MODE1 to GND, press RESET. Check `lsusb` shows `15a2:0080`. A udev rule avoids sudo.
4. Run `uuu` (or snagboot or imx_usb_loader) with `SDP: boot -f u-boot.imx`. Only the ROM's DCD and the RAM load happen.
5. In U-Boot, run **read-only** commands only:
   - `hab_status`;
   - `md` of OCOTP shadow regs (SEC_CONFIG, BOOT_CFG), SRC_SBMR1/2 and the CPU ID;
   - `i2c probe` on I2C1/I2C2 (read-only), expecting 0x08 and 0x14;
   - read PF1550 ID and charger status registers;
   - read the KPP status;
   - optionally light the backlight via PWM7 only.

   Log everything.
6. Press RESET with nothing else touched. Confirm **HP OS boots normally** and the HP data is intact.
7. **Second session** (separately approved): boot a minimal kernel with initramfs from RAM.
   - The DTB has **`&gpmi` disabled**: no NAND access at all, which removes the BBT-write hazard.
   - Bring up the display via ILI9322 + LCDIF, plus keypad, touch, `g_serial`, and an idle auto power-off.

   Reading the NAND boot area comes in a later session, with a reviewed read-only driver configuration.

This satisfies ADR-0013 step 1 (read-only probe). It answers open questions 1, 2, 5, 9 (partly) and 10. It writes nothing persistent, and HP OS is untouched.

## Licences of things we would reuse

| Component | Licence | OK under GPL-3.0-or-later project? |
|---|---|---|
| zephray/uboot `mx6ull_prime` board + DCD | GPL-2.0+ | Yes (U-Boot is a separate program anyway) |
| zephray Prime DTS / mxsfb patch (Linux) | GPL-2.0-only | Yes as a separate kernel/DTB (aggregation). It can't be relicensed GPL-3; keep it in the kernel tree. |
| prinux uuu scripts | Public domain | Yes |
| NXP uuu | BSD-3-Clause | Yes |
| imx_usb_loader | LGPL-2.1 | Yes (as a separate tool) |
| snagboot | GPL-2.0 | Yes (as a separate tool) |
| NXP mfgtools initramfs used by prinux | NXP BSP terms | Avoid redistributing. Build our own. |
| QEMU + upstream LCDIF model | GPL-2.0-or-later | Yes |
| Lefony QEMU models / U-Boot patches | GPL-2.0-or-later | Licence-compatible, **but** review provenance (Lefony also does HP-firmware analysis). Prefer reimplementation from datasheets. |
| Lefony core, docs, battery constants | CC-BY-NC-SA-4.0, some HP-derived | **No** (ADR-0001, ADR-0003) |
| PrimeG2Pkg | GPLv2 (EDK2 parts BSD-2-Clause-Patent) | Reference only |
