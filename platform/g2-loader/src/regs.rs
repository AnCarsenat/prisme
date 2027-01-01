//! Every register the loader writes, in one list. The firmware (`firmware/src/hw.rs`) writes
//! memory-mapped registers only through its `Reg` enum, whose addresses are these constants
//! (`tools/g2/check`, `check_loader_source`, holds it to that), plus HP's DCD (only inside
//! [`crate::dcd::RANGES`]) and the copy of HP's image (only inside DRAM).
//!
//! Phase 4b (the boot menu, only when it opens: 3 held at RESET, or `--menu-on-reset`) adds the
//! display's registers ([`MENU_WRITTEN`]), Pr1sme's DRAM set-up (through the DCD path, only
//! inside [`crate::dcd::RANGES`]), the framebuffer (DRAM only), the panel's registers over its
//! bus (only [`crate::display::panel::ALLOWED`]), the "HP once" marker in `SRC_GPR9`, and for
//! "Power off" one SNVS register, `SNVS_LPCR`, only ever OR-ed with DP_EN | TOP. Nothing of it
//! runs on the 4a paths (no key, 1, 2, or any other key).
//!
//! Never written: the NAND (no program, erase, or any command but READ0/READSTART and their
//! address cycles; the write-protect pin is asserted while the loader reads), the fuses (OCOTP),
//! the PMIC (no I2C at all), the SNVS but `SNVS_LPCR` DP_EN | TOP, the watchdog's timeout (it is never armed: its enable bit
//! is write-once, and HP's firmware would not feed a watchdog it did not start).

/// One register the loader writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reg {
    pub addr: u32,
    /// Access width in bytes.
    pub width: u8,
    pub name: &'static str,
    /// Why, and whether its value is put back before HP starts.
    pub why: &'static str,
}

/// CCM clock gate register 5: the KPP clock (CG4, bits 9..8; Linux `clk-imx6ul.c`).
pub const CCM_CCGR5: u32 = 0x020C_407C;
/// IOMUXC: base of the pad mux and pad control registers.
pub const IOMUXC: u32 = 0x020E_0000;
/// KPP: control, data direction, data (16-bit registers; the status register is not written).
pub const KPP_KPCR: u32 = 0x020B_8000;
pub const KPP_KDDR: u32 = 0x020B_8004;
pub const KPP_KPDR: u32 = 0x020B_8006;
/// GPMI (the NAND controller): CTRL0, its SET/CLR aliases, CTRL1 SET/CLR, ECCCTRL CLR, DATA.
pub const GPMI: u32 = 0x0180_6000;
pub const GPMI_CTRL0: u32 = GPMI;
pub const GPMI_CTRL0_SET: u32 = GPMI + 0x04;
pub const GPMI_CTRL0_CLR: u32 = GPMI + 0x08;
pub const GPMI_ECCCTRL: u32 = GPMI + 0x20;
pub const GPMI_ECCCTRL_SET: u32 = GPMI + 0x24;
pub const GPMI_ECCCTRL_CLR: u32 = GPMI + 0x28;
pub const GPMI_CTRL1: u32 = GPMI + 0x60;
pub const GPMI_CTRL1_SET: u32 = GPMI + 0x64;
pub const GPMI_CTRL1_CLR: u32 = GPMI + 0x68;
pub const GPMI_DATA: u32 = GPMI + 0xa0;
pub const GPMI_STAT: u32 = GPMI + 0xb0;
/// GPMI timing (bus cycles) and the busy timeout: set only by the firmware's GPMI start-up, when
/// the ROM did not leave the controller running (a RAM test).
pub const GPMI_TIMING0: u32 = GPMI + 0x70;
pub const GPMI_TIMING1: u32 = GPMI + 0x80;
/// GPMI_DEBUG2 and GPMI_DEBUG3 (read only, the RAM-test build's evidence: the main and pin state
/// machines, the BCH data handshake, and the device/APB word counters; U-Boot `regs-gpmi.h`).
pub const GPMI_DEBUG2: u32 = GPMI + 0xe0;
pub const GPMI_DEBUG3: u32 = GPMI + 0xf0;
/// 4 + RESET: the registers read into `SRC_GPR3..8` (`crate::evidence`), in that order. Reads
/// only. Not GPMI_TIMING2 (offset 0x90): on the i.MX6 it times the ONFI synchronous and Toggle
/// (DDR) modes only, which neither the ROM's asynchronous boot nor the loader uses (Linux never
/// writes it for these modes); the APBH-DMA's control register instead.
pub const GPMI_FACTS: [u32; 6] = [GPMI_CTRL0, GPMI_CTRL1, GPMI_TIMING0, GPMI_TIMING1, APBH_CTRL0, CCM_CS2CDR];
/// The APBH-DMA's control register (the GPMI's DMA engine and bus bridge): SFTRST 31, CLKGATE 30,
/// APB_BURST8_EN 29, APB_BURST_EN 28, the channels' resets 16..23 and clock gates 0..15. Read by
/// the facts (4 + RESET). Its block reset (Linux `mxs_dma_init`: `stmp_reset_block`, then the two
/// burst bits) only in the RAM-test start-up.
///
/// **0x0180_4000** on the i.MX6UL/ULL (Linux `imx6ul.dtsi` `dma-controller@1804000`, U-Boot
/// `imx-regs.h` `APBH_DMA_ARB_BASE_ADDR` for MX6UL/ULL; the GPMI 0x2000 above, the BCH 0x4000
/// above: [`GPMI_BLOCKS`]). #96 had 0x0180_0000, U-Boot's `GPU_ARB_BASE_ADDR` (the i.MX6SX's
/// GPU; nothing on the 6ULL): the RAM-test start-up's first write there was RAM test 3's CPU
/// exception, and #96's 4 + RESET would have faulted on its read too (install-design §9.7).
pub const APBH_CTRL0: u32 = 0x0180_4000;
pub const APBH_CTRL0_SET: u32 = APBH_CTRL0 + 0x04;
pub const APBH_CTRL0_CLR: u32 = APBH_CTRL0 + 0x08;
/// The APBH-DMA's registers the NAND reader uses (`crate::gpmi`; U-Boot `regs-apbh.h`, the MX6
/// layout: each register 16 bytes with its SET/CLR/TOG aliases, channel n's at 0x100 + 0x70·n):
/// CTRL1 (the channels' completion bits 15..0), CTRL2 (their error bits 15..0), CHANNEL_CTRL (the
/// channels' resets 31..16), and channel 0's (the GPMI's, chip select 0) current and next
/// descriptor and semaphore.
pub const APBH_CTRL1: u32 = APBH_CTRL0 + 0x10;
pub const APBH_CTRL1_CLR: u32 = APBH_CTRL1 + 0x08;
pub const APBH_CTRL2: u32 = APBH_CTRL0 + 0x20;
pub const APBH_CTRL2_CLR: u32 = APBH_CTRL2 + 0x08;
pub const APBH_CHANNEL_CTRL: u32 = APBH_CTRL0 + 0x30;
pub const APBH_CHANNEL_CTRL_SET: u32 = APBH_CHANNEL_CTRL + 0x04;
pub const APBH_CH0_CURCMDAR: u32 = APBH_CTRL0 + 0x100;
pub const APBH_CH0_NXTCMDAR: u32 = APBH_CTRL0 + 0x110;
pub const APBH_CH0_SEMA: u32 = APBH_CTRL0 + 0x140;
/// APB_BURST_EN | APB_BURST8_EN (Linux `mxs_dma_init`, for the APBH).
pub const APBH_BURST: u32 = (1 << 28) | (1 << 29);
/// The BCH engine's control register and its SET/CLR aliases: the GPMI start-up takes the engine
/// out of reset as Linux's `gpmi_init` does on the i.MX6 (a full block reset; "we got failures
/// otherwise"). The loader never enables it (its reads are raw, decoded in software).
pub const BCH: u32 = 0x0180_8000;
pub const BCH_CTRL: u32 = BCH;
pub const BCH_CTRL_SET: u32 = BCH + 0x04;
pub const BCH_CTRL_CLR: u32 = BCH + 0x08;
/// The three blocks of the NAND path on the i.MX6UL/ULL, their 8 KiB windows (`imx6ul.dtsi`:
/// `dma_apbh` 0x01804000 0x2000, `gpmi` 0x01806000 0x2000 and `bch` 0x01808000 0x2000) and the
/// clock gates each needs (Linux `clk-imx6ul.c`: `apbh_dma` CCGR0 shift 4; `per_bch` CCGR4 12,
/// `gpmi_bch_apb` 24, `gpmi_bch` 26, `gpmi_io` 28, `gpmi_apb` 30; the device tree's clocks of
/// `gpmi` and `dma_apbh`): (name, base, CCGR0 bits, CCGR4 bits). The RAM-test start-up turns
/// these on, reads them back, and only then touches a block (`tools/g2/check` holds it to that).
pub const GPMI_BLOCKS: [(&str, u32, u32, u32); 3] = [
    ("APBH-DMA", 0x0180_4000, 3 << 4, 0),
    ("GPMI", 0x0180_6000, 0, (3 << 24) | (3 << 26) | (3 << 28) | (3 << 30) | (3 << 12)),
    ("BCH", 0x0180_8000, 0, (3 << 12) | (3 << 24) | (3 << 26)),
];
/// Each block's window size (`imx6ul.dtsi`).
pub const GPMI_BLOCK_SIZE: u32 = 0x2000;
/// CCM clock gates 0 (APBH-DMA, CG2: the GPMI's bus) and 4 (the GPMI and BCH clocks, CG12..15,
/// and per_bch, CG6; Linux `clk-imx6ul.c`).
pub const CCM_CCGR0: u32 = 0x020C_4068;
pub const CCM_CCGR4: u32 = 0x020C_4078;
/// The CCGR bits the GPMI start-up turns on.
pub const CCGR0_APBHDMA: u32 = 3 << 4;
pub const CCGR4_GPMI: u32 = (0xff << 24) | (3 << 12);
/// CCM_CS2CDR: the ENFC clock root, which is the GPMI's I/O clock (`gpmi_io`, CCGR4 CG14; Linux
/// `clk-imx6ul.c`: `enfc_sel` bits 15..17, `enfc_pred` bits 18..20, `enfc_podf` bits 21..26, for the
/// i.MX6UL and i.MX6ULL alike). The GPMI start-up sets it as Linux does for this NAND: the source
/// PLL2 PFD2 (396 MHz, Linux `clk_set_parent(enfc_sel, pll2_pfd2_396m)`), divided to 22 MHz
/// (`gpmi_nfc_compute_timings`: 22 MHz for the ONFI asynchronous modes 0..3): /3 then /6.
/// Read-modify-write of those 12 bits only, with the GPMI's clocks gated meanwhile (i.MX6 erratum
/// ERR007177, as U-Boot's `setup_gpmi_io_clk`).
pub const CCM_CS2CDR: u32 = 0x020C_402C;
pub const CS2CDR_ENFC_MASK: u32 = 0xfff << 15;
pub const CS2CDR_ENFC_22MHZ: u32 = (3 << 15) | (2 << 18) | (5 << 21);
/// Read only: PLL2 (the 528 MHz system PLL) and its phase fractional dividers, the source of the
/// ENFC clock above: the start-up proceeds only if PLL2 is locked and PFD2 is not gated (it never
/// writes the analog block).
pub const ANALOG_PLL_SYS: u32 = 0x020C_8030;
pub const ANALOG_PFD_528: u32 = 0x020C_8100;
pub const PLL_LOCK: u32 = 1 << 31;
pub const PFD2_CLKGATE: u32 = 1 << 23;
/// The NAND pads (Linux `imx6ul-pinfunc.h`, `MX6UL_PAD_NAND_*__RAWNAND_*`, mux mode 0): 16
/// consecutive mux registers from `NAND_PAD_MUX` (RE_B, WE_B, DATA00..07, ALE, WP_B, READY_B,
/// CE0_B, CE1_B, CLE) and pad controls from `NAND_PAD_CTL`; the pad settings of the backup kit's
/// device tree (`pinctrl_gpmi_nand`: 0xb0b1, READY_B 0xb000), with which Linux read this NAND.
pub const NAND_PAD_MUX: u32 = 0x0178;
pub const NAND_PAD_CTL: u32 = 0x0404;
pub const NAND_PADS: usize = 16;
/// Index of READY_B among them.
pub const NAND_PAD_READY: usize = 12;
pub const NAND_PAD_VALUE: u32 = 0xb0b1;
pub const NAND_PAD_VALUE_READY: u32 = 0xb000;
/// The GPMI's timing for the start-up, at its 22 MHz I/O clock (45 ns a cycle, [`CS2CDR_ENFC_22MHZ`]):
/// address setup 3 cycles (136 ns), data hold 2 (91 ns), data setup 4 (182 ns): every ONFI mode 0
/// minimum (tALS/tCLS 50 ns, tDH 20 ns, tDS 40 ns, tRP/tWP 50 ns, tRC/tWC 100 ns) with margin, and
/// tREA (40 ns at most) well inside the read strobe. The busy timeout at its largest (~12 s).
pub const GPMI_TIMING0_SAFE: u32 = (3 << 16) | (2 << 8) | 4;
pub const GPMI_TIMING1_SAFE: u32 = 0xffff << 16;
/// What Linux's `gpmi_init` sets in GPMI_CTRL1 besides DEV_RESET (which the loader keeps clear:
/// the write-protect pin asserted): ATA_IRQRDY_POLARITY (ready high, 2), BCH_MODE (18),
/// GANGED_RDYBUSY (19), DECOUPLE_CS (24).
pub const GPMI_CTRL1_LINUX: u32 = (1 << 2) | (1 << 18) | (1 << 24) | (1 << 19);

// --- The ROM's GPMI set-up, as recorded on the owner's G2 (4 + RESET, `read-crumbs.sh --gpmi-facts`)
//
// `None` until the owner's reading is pasted here (docs/GUIDE.md, "The GPMI facts"): the values the
// ROM leaves after its own NAND boot, the state in which the loader's NAND reader is known to work.
// The RAM-test start-up (only in the RAM-test build) then uses them instead of the reasoned
// defaults below. Only the RAM-test build reads these; the production loader never writes them.

/// GPMI_CTRL1 as the ROM left it (`read-crumbs.sh --gpmi-facts`: "CTRL1").
pub const ROM_GPMI_CTRL1: Option<u32> = None;
/// GPMI_TIMING0 (its bits 23..0: "TIMING0").
pub const ROM_GPMI_TIMING0: Option<u32> = None;
/// GPMI_TIMING1 (its bits 31..16: "TIMING1").
pub const ROM_GPMI_TIMING1: Option<u32> = None;
/// CCM_CS2CDR's ENFC bits 26..15 ("CS2CDR"; only those 12 bits are used).
pub const ROM_CS2CDR: Option<u32> = None;

/// The RAM-test start-up's values: the ROM's where recorded, else the reasoned defaults
/// (Linux's CTRL1 bits, ONFI mode 0 timing at 22 MHz, the ENFC clock at 22 MHz).
pub const RAMTEST_CTRL1: u32 = match ROM_GPMI_CTRL1 {
    Some(v) => v,
    None => GPMI_CTRL1_LINUX,
};
pub const RAMTEST_TIMING0: u32 = match ROM_GPMI_TIMING0 {
    Some(v) => v & 0x00ff_ffff,
    None => GPMI_TIMING0_SAFE,
};
pub const RAMTEST_TIMING1: u32 = match ROM_GPMI_TIMING1 {
    Some(v) => v & 0xffff_0000,
    None => GPMI_TIMING1_SAFE,
};
pub const RAMTEST_ENFC: u32 = match ROM_CS2CDR {
    Some(v) => v & CS2CDR_ENFC_MASK,
    None => CS2CDR_ENFC_22MHZ,
};
/// SRC: control (warm reset enable), general purpose registers 9 and 10 (the ROM's boot-mode
/// override and persistent secondary-boot bit).
pub const SRC_SCR: u32 = 0x020D_8000;
pub const SRC_GPR9: u32 = 0x020D_8040;
pub const SRC_GPR10: u32 = 0x020D_8044;
/// SRC_GPR3..SRC_GPR8: the loader's breadcrumb (six words). General purpose registers of the
/// reset controller: on the multi-core i.MX6 they hold the entry and argument of cores 1..3, which
/// the i.MX6ULL (one core) does not have; its ROM reads only GPR1/GPR2 (the resume entry of core
/// 0, after a low-power mode) and GPR9/GPR10 (the boot-mode override). They keep their value over
/// a warm (watchdog) reset, as GPR9/GPR10 do, and are cleared by a power-on reset. Read over USB
/// by `tools/g2/install/read-crumbs.sh` (the ROM's serial downloader) or by `tools/g2/facts`.
/// Before the loader jumps to HP all six are cleared again (HP sees them as at power-on, as
/// with #90's loader, which started HP; #92 left a record in GPR8 for HP, install-design §9.6).
/// On the owner's G2 the RESET button clears them (a power-on reset); the loader's own resets
/// (the USB loading mode) and Pr1sme's `reboot` (USB loading mode) keep them.
pub const CRUMB_GPRS: [u32; 6] = [0x020D_8028, 0x020D_802C, 0x020D_8030, 0x020D_8034, 0x020D_8038, 0x020D_803C];
/// WDOG1 control (16-bit): only to request the software reset.
pub const WDOG1_WCR: u32 = 0x020B_C000;

// --- Phase 4b: the menu's display, power-off, "HP once" --------------------------------------------

/// CCM: the LCDIF clock's dividers and source (read-modify-write of their fields only).
pub const CCM_CBCMR: u32 = 0x020C_4018;
pub const CCM_CSCDR2: u32 = 0x020C_4038;
/// CCM analog: the video PLL (PLL5) and its fraction, and MISC2's clear alias (VIDEO_DIV only).
pub const ANALOG_PLL_VIDEO: u32 = 0x020C_80A0;
pub const ANALOG_PLL_VIDEO_CLR: u32 = 0x020C_80A8;
pub const ANALOG_PLL_VIDEO_NUM: u32 = 0x020C_80B0;
pub const ANALOG_PLL_VIDEO_DENOM: u32 = 0x020C_80C0;
pub const ANALOG_MISC2: u32 = 0x020C_8170;
pub const ANALOG_MISC2_CLR: u32 = 0x020C_8178;
/// MISC2's set alias: VIDEO_DIV put back as found when the menu hands the display over
/// (`display::handover`).
pub const ANALOG_MISC2_SET: u32 = 0x020C_8174;
/// GPIO data and direction registers of banks 2, 3, 4 (backlight enable, panel reset, the
/// panel's SPI lines); always read-modify-write of the one bit.
pub const GPIO2_DR: u32 = 0x020A_0000;
pub const GPIO2_GDIR: u32 = 0x020A_0004;
pub const GPIO3_DR: u32 = 0x020A_4000;
pub const GPIO3_GDIR: u32 = 0x020A_4004;
pub const GPIO4_DR: u32 = 0x020A_8000;
pub const GPIO4_GDIR: u32 = 0x020A_8004;
/// PWM7 (the backlight): control, sample, period.
pub const PWM7_PWMCR: u32 = 0x020F_8000;
pub const PWM7_PWMSAR: u32 = 0x020F_800C;
pub const PWM7_PWMPR: u32 = 0x020F_8010;
/// Read only, for the menu's timing (`trail::time`): the ARM PLL (PLL1), the CCM's clock switch
/// (CCSR) and the ARM divider (CACRR).
pub const ANALOG_PLL_ARM: u32 = 0x020C_8000;
pub const CCM_CCSR: u32 = 0x020C_400C;
pub const CCM_CACRR: u32 = 0x020C_4010;

/// The ARM core's clock in MHz from those three registers (i.MX6ULL reference manual, CCM clock
/// tree): PLL1 (24 MHz × DIV_SELECT / 2, or 24 MHz bypassed) when CCSR PLL1_SW_CLK_SEL is 0, else
/// the step clock (CCSR STEP_SEL: 24 MHz, or the secondary clock: PLL2 528 MHz or its PFD2
/// 396 MHz, SECONDARY_CLK_SEL), then /(ARM_PODF + 1).
pub fn arm_mhz(pll_arm: u32, ccsr: u32, cacrr: u32) -> u32 {
    let src = if ccsr & (1 << 2) == 0 {
        if pll_arm & (1 << 16) != 0 {
            24
        } else {
            12 * (pll_arm & 0x7f)
        }
    } else if ccsr & (1 << 8) == 0 {
        24
    } else if ccsr & (1 << 3) != 0 {
        528
    } else {
        396
    };
    src / ((cacrr & 7) + 1)
}

/// The USB port the ROM's serial downloader uses (USB OTG1) and its PHY, for the menu's USB
/// loading mode only (`hw::usb_detach`, the menu's way to the ROM's serial downloader after the
/// ROM itself left the port running, as when the menu came over USB: try-loader.sh step 4):
/// - `CCM_CCGR6` (read only) CG0, the controller's clock gate (`usboh3`): nothing is read or
///   written there with it off (the port then never ran since the power-on);
/// - `USB_OTG1_USBCMD` (UOG1_USBCMD, i.MX6ULL reference manual): RS (bit 0) cleared, which
///   drops the device's pull-up (the computer sees the device leave), then RST (bit 1), the
///   controller's own reset (it clears itself);
/// - `USBPHY1_CTRL_SET`: SFTRST (bit 31) then CLKGATE (bit 30), the PHY's reset value (Linux
///   `mxs-phy`: `stmp_reset_block`, `mxs_phy_shutdown`), as at a power-on.
pub const CCM_CCGR6: u32 = 0x020C_4080;
pub const CCGR6_USBOH3: u32 = 3;
pub const USB_OTG1_USBCMD: u32 = 0x0218_4140;
pub const USBCMD_RS: u32 = 1 << 0;
pub const USBCMD_RST: u32 = 1 << 1;
pub const USBPHY1_CTRL_SET: u32 = 0x020C_9034;
pub const USBPHY_CTRL_SFTRST: u32 = 1 << 31;
pub const USBPHY_CTRL_CLKGATE: u32 = 1 << 30;
/// How long the device stays detached (no pull-up) before the reset: far longer than a hub needs
/// to see it leave (2.5 µs of SE0) and than its attach debounce (100 ms), so the computer ends
/// the old session before the ROM attaches again.
pub const USB_DETACH_MS: u32 = 500;

/// The LCDIF.
pub const LCDIF: u32 = 0x021C_8000;
/// `SNVS_LPCR`: the only SNVS register the loader writes, for "Power off", OR-ed with
/// [`LPCR_DP_EN`] | [`LPCR_TOP`] (Pr1sme's Linux `syscon-poweroff`: offset 0x38, mask 0x60).
pub const SNVS_LPCR: u32 = 0x020C_C038;
pub const LPCR_DP_EN: u32 = 1 << 5;
pub const LPCR_TOP: u32 = 1 << 6;
/// Read only: the reset status registers `--menu-on-reset` may consult
/// ([`crate::config::ResetSource`]).
pub const SRC_SRSR: u32 = 0x020D_8008;
pub const SNVS_HPSR: u32 = 0x020C_C014;
pub const SNVS_LPSR: u32 = 0x020C_C04C;
/// Read only: the DRAM controller's control register (MMDC_MDCTL; bit 31 SDE_0, chip select 0
/// enabled: a DCD, HP's or Pr1sme's, or Linux set the DRAM up and no cold reset came since) and
/// the clock gate of its register interface (CCM_CCGR3 CG12, `mmdc_p0_ipg`, Linux `clk-imx6ul.c`:
/// read MDCTL only when it is on). A warm reset (the watchdog's with `SRC_SCR` warm_rst_enable set,
/// the default; Linux's `reboot`) does not reset the MMDC: HP's DCD would then run over a live
/// controller (install-design §9.9: `reboot -h` from Linux, then a white screen). The loader then
/// first does a cold reset ([`HP_ONCE`]).
pub const MMDC_MDCTL: u32 = 0x021B_0000;
pub const MDCTL_SDE0: u32 = 1 << 31;
pub const CCM_CCGR3: u32 = 0x020C_4074;
pub const CCGR3_MMDC_IPG: u32 = 3 << 24;
/// The "HP once" marker: `SRC_GPR9` = `"P1HP"` with `SRC_GPR10` bit 28 clear (the ROM reads
/// GPR9 only when bit 28 is set; GPR9 and GPR10 survive the watchdog reset, as the USB loading
/// mode shows). Set by the menu's "HP OS" before its reset; the loader clears it (GPR9 = 0) and
/// starts HP.
pub const HP_ONCE: u32 = u32::from_le_bytes(*b"P1HP");

/// The registers the menu path writes (phase 4b), besides [`WRITTEN`]'s SRC/WDOG for its resets.
pub const MENU_WRITTEN: &[Reg] = &[
    Reg { addr: CCM_CBCMR, width: 4, name: "CCM_CBCMR", why: "LCDIF1_PODF = /4 (read-modify-write)" },
    Reg {
        addr: CCM_CSCDR2,
        width: 4,
        name: "CCM_CSCDR2",
        why: "LCDIF1 pre-clock = PLL5, pre-divider /3 (read-modify-write)",
    },
    Reg {
        addr: ANALOG_PLL_VIDEO,
        width: 4,
        name: "CCM_ANALOG_PLL_VIDEO",
        why: "PLL5 = 864 MHz, post divider /4, enabled",
    },
    Reg {
        addr: ANALOG_PLL_VIDEO_CLR,
        width: 4,
        name: "CCM_ANALOG_PLL_VIDEO_CLR",
        why: "BYPASS cleared once PLL5 locked",
    },
    Reg { addr: ANALOG_PLL_VIDEO_NUM, width: 4, name: "CCM_ANALOG_PLL_VIDEO_NUM", why: "0 (no fraction)" },
    Reg { addr: ANALOG_PLL_VIDEO_DENOM, width: 4, name: "CCM_ANALOG_PLL_VIDEO_DENOM", why: "1" },
    Reg {
        addr: ANALOG_MISC2_CLR,
        width: 4,
        name: "CCM_ANALOG_MISC2_CLR",
        why: "VIDEO_DIV (bits 30..31) to /1, only if it is /2 or /4",
    },
    Reg {
        addr: ANALOG_MISC2_SET,
        width: 4,
        name: "CCM_ANALOG_MISC2_SET",
        why: "VIDEO_DIV (bits 30..31) back as found at the menu's start, at the hand-over",
    },
    Reg {
        addr: IOMUXC,
        width: 4,
        name: "IOMUXC (display::PADS, PWM_PAD, HSYNC_DAISY)",
        why: "the LCD, panel SPI/reset, backlight pads as the device tree",
    },
    Reg { addr: GPIO2_DR, width: 4, name: "GPIO2_DR / GDIR", why: "bit 21: the backlight enable" },
    Reg { addr: GPIO3_DR, width: 4, name: "GPIO3_DR / GDIR", why: "bit 4: the panel's reset" },
    Reg { addr: GPIO4_DR, width: 4, name: "GPIO4_DR / GDIR", why: "bits 21..23: the panel's SPI clock, select, data" },
    Reg { addr: PWM7_PWMCR, width: 4, name: "PWM7 PWMCR/PWMSAR/PWMPR", why: "the backlight, 50 %" },
    Reg {
        addr: LCDIF,
        width: 4,
        name: "LCDIF",
        why: "reset, 8-bit serial RGB timing and format, framebuffer, run (display::lcdif)",
    },
    Reg { addr: SNVS_LPCR, width: 4, name: "SNVS_LPCR", why: "\"Power off\" only: |= DP_EN | TOP" },
    Reg {
        addr: SRC_GPR9,
        width: 4,
        name: "SRC_GPR9",
        why: "the \"HP once\" marker before the menu's reset to HP; cleared (0) when the loader takes it",
    },    Reg {
        addr: USB_OTG1_USBCMD,
        width: 4,
        name: "USB_OTG1_USBCMD",
        why: "the menu's USB loading mode, only if the controller is clocked and running (the ROM's serial downloader left it so): RS cleared (the device detached), then RST (its own reset)",
    },
    Reg {
        addr: USBPHY1_CTRL_SET,
        width: 4,
        name: "USBPHY1_CTRL_SET",
        why: "after that: SFTRST, then CLKGATE (the PHY's reset value, as at a power-on)",
    },
];

/// The KPP pads: (mux register offset, pad control offset, daisy (input select) offset or 0,
/// pad control value from the Pr1sme device tree). Mux mode 6 (KPP) for all; daisy value 0.
/// From Linux `imx6ul-pinfunc.h` (`MX6UL_PAD_ENET*__KPP_*`) and `pinctrl_kpp` of
/// `imx6ull-hp-prime-g2.dts`.
pub const KPP_PADS: [(u32, u32, u32, u32); 15] = [
    (0x00c8, 0x0354, 0x05c4, 0x110b0), // ENET1_RX_DATA1 = COL0
    (0x00cc, 0x0358, 0x05d4, 0x1b010), // ENET1_RX_EN    = ROW1
    (0x00d0, 0x035c, 0x05c8, 0x110b0), // ENET1_TX_DATA0 = COL1
    (0x00d4, 0x0360, 0x05d8, 0x1b010), // ENET1_TX_DATA1 = ROW2
    (0x00d8, 0x0364, 0x05cc, 0x110b0), // ENET1_TX_EN    = COL2
    (0x00dc, 0x0368, 0, 0x1b010),      // ENET1_TX_CLK   = ROW3
    (0x00e0, 0x036c, 0, 0x110b0),      // ENET1_RX_ER    = COL3
    (0x00e4, 0x0370, 0, 0x1b010),      // ENET2_RX_DATA0 = ROW4
    (0x00e8, 0x0374, 0, 0x110b0),      // ENET2_RX_DATA1 = COL4
    (0x00ec, 0x0378, 0, 0x1b010),      // ENET2_RX_EN    = ROW5
    (0x00f0, 0x037c, 0, 0x110b0),      // ENET2_TX_DATA0 = COL5
    (0x00f4, 0x0380, 0, 0x1b010),      // ENET2_TX_DATA1 = ROW6
    (0x00f8, 0x0384, 0, 0x110b0),      // ENET2_TX_EN    = COL6
    (0x00fc, 0x0388, 0, 0x1b010),      // ENET2_TX_CLK   = ROW7
    (0x0100, 0x038c, 0, 0x110b0),      // ENET2_RX_ER    = COL7
];
/// The KPP function of those pads.
pub const KPP_MUX_MODE: u32 = 6;

/// The written registers, for the documentation and the checker (IOMUXC: the 15 pads' mux,
/// pad control and 5 daisy registers, listed by [`KPP_PADS`]).
pub const WRITTEN: &[Reg] = &[
    Reg { addr: CCM_CCGR5, width: 4, name: "CCM_CCGR5", why: "KPP clock on (CG4) for the scan; put back" },
    Reg { addr: IOMUXC, width: 4, name: "IOMUXC (KPP_PADS)", why: "the 15 keypad pads to KPP, pull-ups; put back" },
    Reg { addr: KPP_KPCR, width: 2, name: "KPP_KPCR", why: "rows and columns enabled for the scan; put back" },
    Reg { addr: KPP_KDDR, width: 2, name: "KPP_KDDR", why: "columns output, rows input; put back" },
    Reg { addr: KPP_KPDR, width: 2, name: "KPP_KPDR", why: "one column driven low at a time; put back" },
    Reg {
        addr: GPMI_CTRL1_CLR,
        width: 4,
        name: "GPMI_CTRL1_CLR",
        why: "the write-protect pin asserted (DEV_RESET cleared) while the loader reads; at the GPMI start-up also GPMI_MODE (NAND)",
    },
    Reg {
        addr: GPMI_CTRL1_SET,
        width: 4,
        name: "GPMI_CTRL1_SET",
        why: "DEV_RESET put back if the ROM had left it set; at the GPMI start-up ATA_IRQRDY_POLARITY (ready high), BCH_MODE, DECOUPLE_CS, GANGED_RDYBUSY (as Linux's gpmi_init)",
    },
    Reg {
        addr: GPMI_ECCCTRL_CLR,
        width: 4,
        name: "GPMI_ECCCTRL_CLR",
        why: "the BCH engine off (ENABLE_ECC cleared): raw reads",
    },
    Reg {
        addr: GPMI_ECCCTRL_SET,
        width: 4,
        name: "GPMI_ECCCTRL_SET",
        why: "ENABLE_ECC put back if the ROM had left it set",
    },
    Reg {
        addr: CRUMB_GPRS[0],
        width: 4,
        name: "SRC_GPR3..SRC_GPR8",
        why: "the breadcrumb (CRUMB_GPRS), or with 4 held the ROM's GPMI set-up (evidence::gpmi_facts); all cleared before HP's entry",
    },
    Reg {
        addr: CCM_CCGR0,
        width: 4,
        name: "CCM_CCGR0",
        why: "GPMI start-up only (the ROM left the GPMI off: a RAM test): APBH-DMA clock on (CCGR0_APBHDMA)",
    },
    Reg {
        addr: CCM_CCGR4,
        width: 4,
        name: "CCM_CCGR4",
        why: "GPMI start-up only: the GPMI and BCH clocks on (CCGR4_GPMI)",
    },
    Reg {
        addr: IOMUXC + NAND_PAD_MUX,
        width: 4,
        name: "IOMUXC (NAND pads)",
        why: "GPMI start-up only: the 16 NAND pads to the GPMI, the backup kit's pad settings",
    },
    Reg {
        addr: CCM_CS2CDR,
        width: 4,
        name: "CCM_CS2CDR",
        why: "GPMI start-up only: the ENFC (GPMI I/O) clock: the ROM's recorded ENFC bits (ROM_CS2CDR), else PLL2 PFD2 /3 /6 = 22 MHz as Linux (its 12 bits only, RAMTEST_ENFC)",
    },
    Reg {
        addr: GPMI_CTRL0_CLR,
        width: 4,
        name: "GPMI_CTRL0_SET / CLR",
        why: "GPMI start-up only: the controller's block reset (the mxs procedure: SFTRST and CLKGATE cleared, SFTRST set, then both cleared)",
    },
    Reg {
        addr: BCH_CTRL_CLR,
        width: 4,
        name: "BCH_CTRL_SET / CLR",
        why: "GPMI start-up only: the BCH engine's block reset, as Linux's gpmi_init (the engine stays disabled)",
    },
    Reg {
        addr: GPMI_TIMING0,
        width: 4,
        name: "GPMI_TIMING0 / TIMING1",
        why: "GPMI start-up only: the ROM's recorded timing (ROM_GPMI_*), else ONFI mode 0 at 22 MHz with margin (GPMI_TIMING0_SAFE, GPMI_TIMING1_SAFE)",
    },
    Reg {
        addr: GPMI_CTRL1_CLR,
        width: 4,
        name: "GPMI_CTRL1_CLR / SET (start-up)",
        why: "GPMI start-up only: CTRL1 = the ROM's recorded value (ROM_GPMI_CTRL1), else Linux's bits (GPMI_CTRL1_LINUX); DEV_RESET kept clear",
    },
    Reg {
        addr: APBH_CTRL0_CLR,
        width: 4,
        name: "APBH_CTRL0_SET / CLR",
        why: "GPMI start-up only: the APBH-DMA's block reset and its burst bits, as Linux's mxs_dma_init (no DMA channel is ever started)",
    },
    Reg {
        addr: APBH_CH0_NXTCMDAR,
        width: 4,
        name: "APBH_CH0_NXTCMDAR / APBH_CH0_SEMA",
        why: "the NAND reader (gpmi.rs): DMA channel 0's chain (READ0 + address, READSTART, wait for ready, the page read into the on-chip RAM; ECCCTRL 0), then its semaphore 1 (the start); the GPMI's data register is never accessed by the CPU",
    },
    Reg {
        addr: APBH_CTRL0_CLR,
        width: 4,
        name: "APBH_CTRL0_CLR / CTRL1_CLR / CTRL2_CLR",
        why: "the NAND reader: channel 0's clock gate opened (bit 0 only), its completion and error bits cleared",
    },
    Reg {
        addr: APBH_CHANNEL_CTRL_SET,
        width: 4,
        name: "APBH_CHANNEL_CTRL_SET",
        why: "the NAND reader: DMA channel 0's reset (bit 16 only), at the start and after a chain that did not end",
    },
    Reg {
        addr: SRC_SCR,
        width: 4,
        name: "SRC_SCR",
        why: "warm_rst_enable (bit 0) set before the USB-mode and secondary-boot resets; cleared before the menu's reset to HP and before HP's start when the DRAM controller is still set up (a cold reset: the DRAM controller back in its reset state)",
    },
    Reg {
        addr: SRC_GPR9,
        width: 4,
        name: "SRC_GPR9",
        why: "0x20, the serial downloader (USB loading mode only; U-Boot `bmode usb`); 0 before the ROM's secondary boot; the \"HP once\" marker before the cold reset that comes first when the DRAM controller is still set up (a warm reset after Linux)",
    },
    Reg {
        addr: SRC_GPR10,
        width: 4,
        name: "SRC_GPR10",
        why: "bit 28 (USB loading mode) or bit 30 (the ROM's persistent secondary boot), or bit 30 cleared",
    },
    Reg {
        addr: WDOG1_WCR,
        width: 2,
        name: "WDOG1_WCR",
        why: "0x24: WDE with SRS low, an immediate software reset (USB loading mode, secondary boot)",
    },
];

/// `SRC_GPR10` bit 28: the ROM takes its boot configuration from `SRC_GPR9` (U-Boot
/// `IMX6_SRC_GPR10_BMODE`).
pub const GPR10_BMODE: u32 = 1 << 28;
/// `SRC_GPR10` bit 30: the ROM boots the secondary image (Firmware 2 of the FCB) after a warm
/// reset (U-Boot `IMX6_SRC_GPR10_PERSIST_SECONDARY_BOOT`, `bmode secondary`).
pub const GPR10_PERSIST_SECONDARY: u32 = 1 << 30;
/// `SRC_GPR9` for the serial downloader (U-Boot `bmode usb` on the 6UL/6ULL, as
/// `pr1sme-reboot-usb`).
pub const GPR9_SERIAL_DOWNLOADER: u32 = 0x20;
/// `SRC_SCR` bit 0: a watchdog reset is warm (keeps GPR9/GPR10).
pub const SCR_WARM_RESET: u32 = 1;
/// `WDOG1_WCR`: WDE (bit 2) and WDA (bit 5, no external WDOG_B), SRS (bit 4) low: reset now
/// (Linux `imx2_restart_handler` without `fsl,ext-reset-output`).
pub const WCR_RESET_NOW: u16 = 0x0024;

/// The NAND commands the loader sends: READ0 and READSTART. No other command byte exists in
/// the firmware (`check_loader_source`).
pub const NAND_READ0: u8 = 0x00;
pub const NAND_READSTART: u8 = 0x30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_written_register_is_a_dcd_target_or_the_nand_array() {
        for r in WRITTEN {
            // The KPP, SRC, WDOG and GPMI are none of the DCD's ranges; the CCM and IOMUXC are.
            let dcd = crate::dcd::allowed(r.addr, r.width);
            assert_eq!(
                dcd,
                [CCM_CCGR0, CCM_CCGR4, CCM_CCGR5, CCM_CS2CDR, IOMUXC, IOMUXC + NAND_PAD_MUX].contains(&r.addr),
                "{}",
                r.name
            );
        }
        // The menu's: the CCM, CCM analog and IOMUXC are DCD ranges, nothing else is; none is
        // the GPMI, the OCOTP (0x021BC000) or an I2C controller.
        for r in MENU_WRITTEN {
            let dcd = crate::dcd::allowed(r.addr, r.width);
            assert_eq!(dcd, (0x020C_4000..0x020C_9000).contains(&r.addr) || r.addr == IOMUXC, "{}", r.name);
            assert!(!(GPMI..GPMI + 0x2000).contains(&r.addr) && !(0x021B_C000..0x021B_D000).contains(&r.addr));
            assert!(!(0x021A_0000..0x021B_0000).contains(&r.addr), "I2C: {}", r.name);
        }
        // SNVS: LPCR alone.
        let snvs: Vec<_> =
            MENU_WRITTEN.iter().chain(WRITTEN).filter(|r| (0x020C_C000..0x020D_0000).contains(&r.addr)).collect();
        assert_eq!(snvs.len(), 1);
        assert_eq!(snvs[0].addr, SNVS_LPCR);
        assert_eq!(LPCR_DP_EN | LPCR_TOP, 0x60);
        assert_eq!(crate::config::ResetSource::SrcSrsr.addr(), SRC_SRSR);
        assert_eq!(crate::config::ResetSource::SnvsHpsr.addr(), SNVS_HPSR);
        assert_eq!(crate::config::ResetSource::SnvsLpsr.addr(), SNVS_LPSR);
        assert_eq!(crate::display::lcdif::BASE, LCDIF);
        assert_eq!(crate::display::backlight::PWM7, PWM7_PWMCR);
        assert_eq!(crate::display::gpio::GPIO4 + crate::display::gpio::DR, GPIO4_DR);
        assert_eq!(KPP_PADS.iter().filter(|p| p.2 != 0).count(), 5);
        assert!(KPP_PADS.iter().all(|p| p.0 < 0x200 && (0x300..0x400).contains(&p.1)));
        // The NAND pads: none of the KPP's; the breadcrumb: SRC_GPR3..8, not GPR1/2 (the ROM's
        // resume entry) nor GPR9/10 (the ROM's boot mode).
        let nand = |i: usize| (NAND_PAD_MUX + 4 * i as u32, NAND_PAD_CTL + 4 * i as u32);
        assert!((0..NAND_PADS).all(|i| KPP_PADS.iter().all(|p| p.0 != nand(i).0 && p.1 != nand(i).1)));
        assert_eq!(nand(NAND_PADS - 1), (0x01b4, 0x0440)); // NAND_CLE
        assert_eq!(nand(NAND_PAD_READY), (0x01a8, 0x0434)); // NAND_READY_B
        for (k, a) in CRUMB_GPRS.iter().enumerate() {
            assert_eq!(*a, 0x020D_8020 + 4 * (k as u32 + 2), "SRC_GPR{}", k + 3);
        }
        assert!(!CRUMB_GPRS.contains(&SRC_GPR9) && !CRUMB_GPRS.contains(&SRC_GPR10));
    }

    #[test]
    fn the_ram_tests_gpmi_values_are_the_roms_or_the_reasoned_defaults() {
        // Only the fields of each register; DEV_RESET (the write-protect pin) is cleared by the
        // start-up whatever the ROM left.
        assert_eq!(RAMTEST_TIMING0 & 0xff00_0000, 0);
        assert_eq!(RAMTEST_TIMING1 & 0xffff, 0);
        assert_eq!(RAMTEST_ENFC & !CS2CDR_ENFC_MASK, 0);
        assert_eq!(RAMTEST_CTRL1 & 1, 0, "GPMI_MODE: NAND");
        if ROM_GPMI_CTRL1.is_none() {
            assert_eq!(RAMTEST_CTRL1, 0x010c_0004);
        }
        if ROM_GPMI_TIMING0.is_none() {
            assert_eq!((RAMTEST_TIMING0, RAMTEST_TIMING1), (0x0003_0204, 0xffff_0000));
        }
        if ROM_CS2CDR.is_none() {
            assert_eq!(RAMTEST_ENFC, CS2CDR_ENFC_22MHZ);
        }
        // The facts' registers (4 + RESET reads them: `tools/g2/check` holds gpmi_facts to reads),
        // and the RAM-test build's evidence registers.
        assert_eq!((GPMI_DEBUG2, GPMI_DEBUG3), (0x0180_60e0, 0x0180_60f0));
        assert_eq!(APBH_CTRL0 + 0x2000, GPMI);
        assert_eq!(GPMI_FACTS, [0x0180_6000, 0x0180_6060, 0x0180_6070, 0x0180_6080, 0x0180_4000, 0x020C_402C]);
    }

    /// RAM test 3 (install-design §9.7): every register of the start-up and its evidence lies in
    /// its block's window on the i.MX6ULL, and the start-up's gates cover every gate that block
    /// needs. 0x0180_0000 (U-Boot's GPU_ARB_BASE_ADDR) is none of them.
    #[test]
    fn the_nand_blocks_are_where_the_6ull_has_them_and_their_gates_are_turned_on() {
        let block = |a: u32| GPMI_BLOCKS.iter().find(|b| (b.1..b.1 + GPMI_BLOCK_SIZE).contains(&a));
        let regs = [
            ("APBH-DMA", APBH_CTRL0),
            ("APBH-DMA", APBH_CTRL0_SET),
            ("APBH-DMA", APBH_CTRL0_CLR),
            ("GPMI", GPMI_CTRL0_SET),
            ("GPMI", GPMI_CTRL0_CLR),
            ("GPMI", GPMI_ECCCTRL),
            ("GPMI", GPMI_CTRL1_SET),
            ("GPMI", GPMI_TIMING0),
            ("GPMI", GPMI_TIMING1),
            ("GPMI", GPMI_DATA),
            ("GPMI", GPMI_STAT),
            ("GPMI", GPMI_DEBUG2),
            ("GPMI", GPMI_DEBUG3),
            ("BCH", BCH_CTRL),
            ("BCH", BCH_CTRL_SET),
            ("BCH", BCH_CTRL_CLR),
        ];
        for (name, a) in regs {
            assert_eq!(block(a).map(|b| b.0), Some(name), "{a:#010x}");
        }
        assert!(block(0x0180_0000).is_none() && block(0x0180_0008).is_none());
        for (name, _, ccgr0, ccgr4) in GPMI_BLOCKS {
            assert_eq!(ccgr0 & CCGR0_APBHDMA, ccgr0, "{name}: CCGR0");
            assert_eq!(ccgr4 & CCGR4_GPMI, ccgr4, "{name}: CCGR4");
        }
        assert_eq!(GPMI_BLOCKS[0].2, CCGR0_APBHDMA);
        assert_eq!(GPMI_BLOCKS[1].3 | GPMI_BLOCKS[2].3, CCGR4_GPMI);
        for f in GPMI_FACTS[..5].iter() {
            assert!(block(*f).is_some(), "4 + RESET reads {f:#010x}: outside the NAND blocks");
        }
    }

    /// The menu's USB detach (`hw::usb_detach`): USB OTG1 (UOG1, 0x02184000) and USBPHY1
    /// (0x020C9000) of the i.MX6ULL, as Linux's `imx6ul.dtsi` (`usb@2184000`, `usbphy@20c9000`).
    #[test]
    fn the_usb_port_is_otg1_and_its_phy() {
        assert_eq!(USB_OTG1_USBCMD, 0x0218_4000 + 0x140);
        assert_eq!(USBPHY1_CTRL_SET, 0x020C_9000 + 0x30 + 4);
        assert_eq!(CCM_CCGR6, CCM_CCGR0 + 0x18);
        assert_eq!((USBCMD_RS, USBCMD_RST), (1, 2));
        assert_eq!(USBPHY_CTRL_SFTRST | USBPHY_CTRL_CLKGATE, 0xC000_0000);
        // Neither is a DCD target (the menu's DCD never touches the port) nor in any other block
        // the loader writes.
        assert!(!crate::dcd::allowed(USB_OTG1_USBCMD, 4) && !crate::dcd::allowed(USBPHY1_CTRL_SET, 4));
        assert!(MENU_WRITTEN.iter().any(|r| r.addr == USB_OTG1_USBCMD));
        assert!(MENU_WRITTEN.iter().any(|r| r.addr == USBPHY1_CTRL_SET));
        assert!(!WRITTEN.iter().any(|r| r.addr == USB_OTG1_USBCMD || r.addr == USBPHY1_CTRL_SET));
        const { assert!(USB_DETACH_MS >= 200) };
    }

    #[test]
    fn the_arm_clock() {
        // PLL1 at 792 MHz (DIV_SELECT 66), /2: 396 MHz (the ROM's); 66 /1: 792; bypassed: 24.
        assert_eq!(arm_mhz(66 | (1 << 13), 0, 1), 396);
        assert_eq!(arm_mhz(66 | (1 << 13), 0, 0), 792);
        assert_eq!(arm_mhz(66 | (1 << 16), 0, 0), 24);
        // The step clock: 24 MHz, PLL2's PFD2 (396), PLL2 (528).
        assert_eq!(arm_mhz(0, 1 << 2, 0), 24);
        assert_eq!(arm_mhz(0, (1 << 2) | (1 << 8), 0), 396);
        assert_eq!(arm_mhz(0, (1 << 2) | (1 << 8) | (1 << 3), 1), 264);
    }
}
