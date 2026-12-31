//! The display for the boot menu (phase 4b): DRAM, the panel, the LCDIF, the backlight, as
//! values and sequences the firmware plays back through its register list. Everything here is
//! data or pure logic, tested on the host; nothing touches a register.
//!
//! **Where the pixels live: DRAM** (install-design §8.2, option 2). The menu runs **Pr1sme's own
//! DRAM set-up** ([`PRISME_DCD`]: the RAM-boot kit's U-Boot DCD, which the ROM runs on this unit
//! at every RAM boot), then draws in a 320×240 XRGB8888 framebuffer at [`FB`] in DRAM, as the
//! Linux display does. HP's DCD never runs over it: choosing HP from the menu resets the chip
//! (a cold watchdog reset, the DRAM controller back in its reset state) and the loader then
//! starts HP on a clean chip, as at power-on. Nothing of this runs on the 4a paths.
//!
//! **The panel** (ILI9322 on a bit-banged, write-only 3-wire SPI bus): only the registers of
//! Pr1sme's kernel driver's allow-list ([`panel::ALLOWED`], `g2_panel_allowed_regs` in
//! `tools/image/external/board/g2/linux/patches/0002-*`; a test compares the two), with its
//! default values (zephray's VCOM and gamma, contrast and brightness 128). Never the OTP
//! registers 0x42..0x44, never any other: [`panel::write`] refuses them, the sequences are
//! checked against the list (tests and `tools/g2/check`).
//!
//! **The LCDIF**: 8-bit serial RGB exactly as Pr1sme's kernel patch `0001-*` programs it (three
//! dot clocks per pixel, 18 MHz dot clock, first pixel 241 dot clocks after the start of hsync,
//! first line 18 lines after vsync, input swizzle 1, byte packing 0x7): [`lcdif::REGS`].
//!
//! **The backlight**: PWM7 (pad CSI_VSYNC) and its enable GPIO2_IO21, as the device tree.

/// Screen size.
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
/// The framebuffer in DRAM: XRGB8888 (`0x00RRGGBB` per pixel), 320×240, 300 KiB, near the top
/// of the G2's 256 MiB (away from where the RAM-boot kit later loads anything; it is rewritten
/// by the next boot anyway).
pub const FB: u32 = 0x8F00_0000;
/// Its length in bytes.
pub const FB_BYTES: u32 = (WIDTH * HEIGHT * 4) as u32;

/// Pr1sme's DRAM set-up: the `DATA 4` lines of the RAM-boot kit's U-Boot DCD
/// (`tools/image/external/board/g2/uboot/0001-*`, `board/hp/mx6ull_prime/imximage.cfg`: zephray's
/// values, GPL-2.0+, measured on the hardware; the ROM runs them at every RAM boot on the owner's
/// unit). (address, value), 32-bit writes, in order; a test holds this table equal to the patch.
/// Clock gates (CCGR0..6 all on), the DRAM pads (IOMUXC), the MMDC. The firmware writes them
/// through the same refusing path as a DCD ([`crate::dcd::allowed`] ranges only).
pub const PRISME_DCD: [(u32, u32); 60] = [
    (0x020C4068, 0xFFFFFFFF),
    (0x020C406C, 0xFFFFFFFF),
    (0x020C4070, 0xFFFFFFFF),
    (0x020C4074, 0xFFFFFFFF),
    (0x020C4078, 0xFFFFFFFF),
    (0x020C407C, 0xFFFFFFFF),
    (0x020C4080, 0xFFFFFFFF),
    (0x020E04B4, 0x000C0000),
    (0x020E04AC, 0x00000000),
    (0x020E027C, 0x00000030),
    (0x020E0250, 0x00000030),
    (0x020E024C, 0x00000030),
    (0x020E0490, 0x00000030),
    (0x020E0288, 0x000C0030),
    (0x020E0270, 0x00000000),
    (0x020E0260, 0x00000030),
    (0x020E0264, 0x00000030),
    (0x020E04A0, 0x00000030),
    (0x020E0494, 0x00020000),
    (0x020E0280, 0x00000030),
    (0x020E0284, 0x00000030),
    (0x020E04B0, 0x00020000),
    (0x020E0498, 0x00000030),
    (0x020E04A4, 0x00000030),
    (0x020E0244, 0x00000030),
    (0x020E0248, 0x00000030),
    (0x021B001C, 0x00008000),
    (0x021B0800, 0xA1390003),
    (0x021B080C, 0x00150019),
    (0x021B083C, 0x41550153),
    (0x021B0848, 0x40403A3E),
    (0x021B0850, 0x40402F2A),
    (0x021B081C, 0x33333333),
    (0x021B0820, 0x33333333),
    (0x021B082C, 0xF3333333),
    (0x021B0830, 0xF3333333),
    (0x021B08C0, 0x00944009),
    (0x021B08B8, 0x00000800),
    (0x021B0004, 0x0002002D),
    (0x021B0008, 0x1B333030),
    (0x021B000C, 0x3F4354F3),
    (0x021B0010, 0xB66D0B63),
    (0x021B0014, 0x01FF00DB),
    (0x021B0018, 0x00211740),
    (0x021B001C, 0x00008000),
    (0x021B002C, 0x000026D2),
    (0x021B0030, 0x00431023),
    (0x021B0040, 0x00000047),
    (0x021B0000, 0x83180000),
    (0x021B0890, 0x00400A38),
    (0x021B001C, 0x02008032),
    (0x021B001C, 0x00008033),
    (0x021B001C, 0x00048031),
    (0x021B001C, 0x15208030),
    (0x021B001C, 0x04008040),
    (0x021B0020, 0x00007800),
    (0x021B0818, 0x00000227),
    (0x021B0004, 0x0002556D),
    (0x021B0404, 0x00011006),
    (0x021B001C, 0x00000000),
];

/// The ILI9322 panel: its allow-list, its sequences, its bit-banged bus.
pub mod panel {
    /// The only panel registers the loader may write: exactly the kernel driver's
    /// `g2_panel_allowed_regs` (a test compares them). Never the OTP registers 0x42..0x44
    /// (programming, status, key: a write could change the panel for good), never anything else.
    pub const ALLOWED: [u8; 15] =
        [0x01, 0x02, 0x03, 0x05, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x30];

    /// Whether the loader may write panel register `reg`.
    pub fn allowed(reg: u8) -> bool {
        ALLOWED.contains(&reg)
    }

    /// One step of a panel sequence.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Step {
        /// The reset line (GPIO3_IO04, active low) asserted / released.
        ResetAssert,
        ResetRelease,
        /// A pause of at least this many milliseconds.
        WaitMs(u32),
        /// One register write (only [`ALLOWED`] ones: [`write`] refuses the rest).
        Write(u8, u8),
    }
    use Step::*;

    /// The kernel driver's `g2_panel_prepare` with its default parameters: reset pulse (10 ms,
    /// then 120 ms), VCOM amplitude 0x14 and high level 0x3a (zephray's), gamma V1..V8
    /// (zephray's), contrast 128 and brightness 128 (chosen on the owner's G2, the driver's
    /// defaults); VREG1OUT left at the chip's default (not written), as the driver.
    pub const PREPARE: [Step; 17] = [
        ResetAssert,
        WaitMs(10),
        ResetRelease,
        WaitMs(120),
        Write(0x01, 0x14),
        Write(0x02, 0x3a),
        Write(0x10, 0xa7),
        Write(0x11, 0x55),
        Write(0x12, 0x71),
        Write(0x13, 0x71),
        Write(0x14, 0x73),
        Write(0x15, 0x55),
        Write(0x16, 0x18),
        Write(0x17, 0x62),
        Write(0x0e, 128),
        Write(0x0f, 128),
        WaitMs(1),
    ];
    /// `g2_panel_enable`: power on, 120 ms, display on.
    pub const ENABLE: [Step; 3] = [Write(0x05, 0xef), WaitMs(120), Write(0x30, 0x0d)];
    /// `g2_panel_disable`: display off, 10 ms, power off, 120 ms (before the loader resets the
    /// chip, so the panel is in standby when HP or the ROM takes over).
    pub const DISABLE: [Step; 4] = [Write(0x30, 0x09), WaitMs(10), Write(0x05, 0x00), WaitMs(120)];
    /// After [`DISABLE`], at the hand-over: the panel's reset asserted and **left asserted**
    /// (mainline `panel-ilitek-ili9322`'s power-off: the reset line held), at least the kernel
    /// driver's 10 ms pulse before anything else runs. The panel then waits for Linux in its
    /// hardware reset, not in a standby the menu programmed (the intermittent white screen,
    /// [`super::handover`]).
    pub const HOLD_RESET: [Step; 2] = [ResetAssert, WaitMs(10)];

    /// The three bus lines (GPIO4_IO21 SCK, GPIO4_IO22 CS active low, GPIO4_IO23 MOSI) and the
    /// bus's half period (100 kHz or slower).
    pub trait Pins {
        fn sck(&mut self, high: bool);
        /// `true` selects the panel (drives CS low).
        fn select(&mut self, on: bool);
        fn mosi(&mut self, high: bool);
        fn half_period(&mut self);
    }

    /// One register write, as the kernel's `spi_write` of `{reg, value}` on spi-gpio in mode 3
    /// (clock idle high, data set on the falling edge, sampled on the rising edge, MSB first;
    /// chip select held over both bytes). Bit 7 of the first byte clear: a write. Refuses
    /// (returns `false`, nothing on the bus) any register outside [`ALLOWED`].
    pub fn write<P: Pins>(p: &mut P, reg: u8, value: u8) -> bool {
        if !allowed(reg) {
            return false;
        }
        p.sck(true);
        p.select(true);
        p.half_period();
        for byte in [reg, value] {
            for bit in (0..8).rev() {
                p.sck(false);
                p.mosi(byte & (1 << bit) != 0);
                p.half_period();
                p.sck(true);
                p.half_period();
            }
        }
        p.select(false);
        p.half_period();
        true
    }

    /// Every register a sequence writes is allowed.
    pub fn sequence_allowed(seq: &[Step]) -> bool {
        seq.iter().all(|s| match s {
            Write(r, _) => allowed(*r),
            _ => true,
        })
    }
}

/// The LCDIF (`0x021C8000`) in 8-bit serial RGB: the values of Pr1sme's kernel patch for the
/// G2's mode (`g2_mode`: 320×240 at a 6 MHz pixel clock, horizontal 320+12+1+79 pixels,
/// vertical 240+6+1+17 lines, both syncs active low, data enable high, dot clock polarity bit
/// clear) with its default tuning (`serial_hshift` 1, `serial_vshift` 0, `serial_swizzle` 1).
pub mod lcdif {
    pub const BASE: u32 = 0x021C_8000;
    pub const CTRL: u32 = 0x00;
    pub const CTRL1: u32 = 0x10;
    pub const CTRL2: u32 = 0x20;
    pub const TRANSFER_COUNT: u32 = 0x30;
    pub const CUR_BUF: u32 = 0x40;
    pub const NEXT_BUF: u32 = 0x50;
    pub const VDCTRL0: u32 = 0x70;
    pub const VDCTRL1: u32 = 0x80;
    pub const VDCTRL2: u32 = 0x90;
    pub const VDCTRL3: u32 = 0xa0;
    pub const VDCTRL4: u32 = 0xb0;
    pub const AS_CTRL: u32 = 0x210;
    /// The set and clear aliases of a register.
    pub const SET: u32 = 4;
    pub const CLR: u32 = 8;

    pub const CTRL_SFTRST: u32 = 1 << 31;
    pub const CTRL_CLKGATE: u32 = 1 << 30;
    pub const CTRL_DOTCLK_MODE: u32 = 1 << 17;
    pub const CTRL_RUN: u32 = 1;
    pub const CTRL1_FIFO_CLEAR: u32 = 1 << 21;
    pub const CTRL2_OUTSTANDING_MASK: u32 = 7 << 21;
    pub const CTRL2_OUTSTANDING_16: u32 = 4 << 21;
    pub const VDCTRL4_SYNC_SIGNALS_ON: u32 = 1 << 18;

    /// Dot clocks per pixel (R, G, B).
    const DOTS: u32 = 3;
    const HDISPLAY: u32 = 320;
    const HSYNC_START: u32 = 320 + 12;
    const HSYNC_END: u32 = HSYNC_START + 1;
    const HTOTAL: u32 = HSYNC_END + 79;
    const VDISPLAY: u32 = 240;
    const VSYNC_START: u32 = 240 + 6;
    const VSYNC_END: u32 = VSYNC_START + 1;
    const VTOTAL: u32 = VSYNC_END + 17;
    /// `serial_hshift`'s default.
    const HSHIFT: u32 = 1;

    /// Sync start to the first pixel, in dot clocks: 241.
    pub const HSTART: u32 = (HTOTAL - HSYNC_START) * DOTS + HSHIFT;
    /// Line length in dot clocks: 1236.
    pub const HPERIOD: u32 = HTOTAL * DOTS;
    /// Sync start to the first line: 18.
    pub const VSTART: u32 = VTOTAL - VSYNC_START;
    /// Frame length in lines: 264.
    pub const VPERIOD: u32 = VTOTAL;
    const HSYNC_LEN: u32 = (HSYNC_END - HSYNC_START) * DOTS;
    const VSYNC_LEN: u32 = VSYNC_END - VSYNC_START;

    /// CTRL: BYPASS_COUNT, MASTER, 8-bit words, 8-bit bus, input swizzle 1 (big-endian).
    pub const CTRL_VALUE: u32 = (1 << 19) | (1 << 5) | (1 << 8) | (1 << 10) | (1 << 14);
    /// CTRL1: byte packing 0x7 (the three low bytes of each pixel word), recover on underflow.
    pub const CTRL1_VALUE: u32 = (0x7 << 16) | (1 << 24);
    pub const TRANSFER_COUNT_VALUE: u32 = (VDISPLAY << 16) | (HDISPLAY * DOTS);
    /// VDCTRL0: ENABLE_PRESENT, vsync period and pulse in lines, pulse 1, data enable active
    /// high; syncs active low, DOTCLK_POL clear.
    pub const VDCTRL0_VALUE: u32 = (1 << 28) | (1 << 21) | (1 << 20) | (1 << 24) | VSYNC_LEN;
    pub const VDCTRL1_VALUE: u32 = VPERIOD;
    /// VDCTRL2: hsync pulse (3 dot clocks, bits 18..31 on this LCDIF) and line length.
    pub const VDCTRL2_VALUE: u32 = (HSYNC_LEN << 18) | HPERIOD;
    pub const VDCTRL3_VALUE: u32 = (HSTART << 16) | VSTART;
    /// VDCTRL4: 960 valid dot clocks per line, sync signals on.
    pub const VDCTRL4_VALUE: u32 = (HDISPLAY * DOTS) | VDCTRL4_SYNC_SIGNALS_ON;

    /// The timing and format registers, (offset, value), written after the block's reset and
    /// before RUN (CUR_BUF and NEXT_BUF get the framebuffer).
    pub const REGS: [(u32, u32); 7] = [
        (CTRL1, CTRL1_VALUE),
        (CTRL, CTRL_VALUE),
        (TRANSFER_COUNT, TRANSFER_COUNT_VALUE),
        (VDCTRL0, VDCTRL0_VALUE),
        (VDCTRL1, VDCTRL1_VALUE),
        (VDCTRL2, VDCTRL2_VALUE),
        (VDCTRL3, VDCTRL3_VALUE),
    ];
}

/// The LCDIF's pixel clock, 18 MHz from the video PLL as the device tree asks
/// (`assigned-clock-parents = <PLL5_VIDEO_DIV>`): PLL5 = 24 MHz × 36 = 864 MHz (inside its
/// 650..1300 MHz range), post divider /4 (216 MHz), video divider /1, LCDIF pre-divider /3
/// (72 MHz), post-divider /4 = 18 MHz exactly.
pub mod clock {
    /// CCM_ANALOG_PLL_VIDEO: DIV_SELECT 36, POST_DIV_SELECT 0 (/4), ENABLE (bit 13), BYPASS (bit
    /// 16) while it locks, POWERDOWN (bit 12) clear.
    pub const PLL_DIV_SELECT: u32 = 36;
    pub const PLL_ENABLE: u32 = 1 << 13;
    pub const PLL_POWERDOWN: u32 = 1 << 12;
    pub const PLL_BYPASS: u32 = 1 << 16;
    pub const PLL_LOCK: u32 = 1 << 31;
    pub const PLL_VALUE_BYPASSED: u32 = PLL_DIV_SELECT | PLL_ENABLE | PLL_BYPASS;
    /// CCM_ANALOG_MISC2 VIDEO_DIV (bits 30..31): 0 or 2 = /1; cleared through MISC2_CLR if not.
    pub const MISC2_VIDEO_DIV: u32 = 3 << 30;
    /// CCM_CSCDR2: LCDIF1_PRE_CLK_SEL (bits 15..17) = 2 (PLL5), LCDIF1_PRED (12..14) = 2 (/3),
    /// LCDIF1_CLK_SEL (9..11) = 0 (the pre-divided clock).
    pub const CSCDR2_MASK: u32 = 0x3_fe00;
    pub const CSCDR2_VALUE: u32 = (2 << 15) | (2 << 12);
    /// CCM_CBCMR: LCDIF1_PODF (bits 23..25) = 3 (/4).
    pub const CBCMR_MASK: u32 = 7 << 23;
    pub const CBCMR_VALUE: u32 = 3 << 23;

    /// The pixel (dot) clock these give, in Hz.
    pub const fn dot_clock() -> u32 {
        let pll = 24_000_000 * PLL_DIV_SELECT;
        pll / 4 / ((CSCDR2_VALUE >> 12 & 7) + 1) / ((CBCMR_VALUE >> 23 & 7) + 1)
    }
}

/// The backlight: PWM7 at about 200 Hz from the 32 kHz clock (so the frequency does not depend
/// on how the ROM left the peripheral clock), duty 50 % (the device tree's default level 128 of
/// 255), and its enable line GPIO2_IO21.
pub mod backlight {
    pub const PWM7: u32 = 0x020F_8000;
    pub const PWMCR: u32 = 0x00;
    pub const PWMSAR: u32 = 0x0c;
    pub const PWMPR: u32 = 0x10;
    /// Period 164 clocks of 32 768 Hz (≈ 200 Hz): PWMPR = period − 2.
    pub const PERIOD: u32 = 164;
    pub const PWMPR_VALUE: u32 = PERIOD - 2;
    pub const PWMSAR_VALUE: u32 = PERIOD * 128 / 255;
    /// PWMCR: EN, CLKSRC 3 (the 32 kHz clock), prescaler 1, output set at rollover and cleared
    /// at the compare (normal polarity).
    pub const PWMCR_VALUE: u32 = (3 << 16) | 1;
}

/// The pads (IOMUXC offsets from Linux `imx6ul-pinfunc.h`, values from the Pr1sme device tree):
/// (mux register, pad control register, mux mode, pad control).
pub const PADS: [(u32, u32, u32, u32); 17] = [
    (0x0104, 0x0390, 0, 0x79),    // LCD_CLK    LCDIF_CLK
    (0x0108, 0x0394, 0, 0x79),    // LCD_ENABLE LCDIF_ENABLE
    (0x010c, 0x0398, 0, 0x79),    // LCD_HSYNC  LCDIF_HSYNC
    (0x0110, 0x039c, 0, 0x79),    // LCD_VSYNC  LCDIF_VSYNC
    (0x0118, 0x03a4, 0, 0x79),    // LCD_DATA00
    (0x011c, 0x03a8, 0, 0x79),    // LCD_DATA01
    (0x0120, 0x03ac, 0, 0x79),    // LCD_DATA02
    (0x0124, 0x03b0, 0, 0x79),    // LCD_DATA03
    (0x0128, 0x03b4, 0, 0x79),    // LCD_DATA04
    (0x012c, 0x03b8, 0, 0x79),    // LCD_DATA05
    (0x0130, 0x03bc, 0, 0x79),    // LCD_DATA06
    (0x0134, 0x03c0, 0, 0x79),    // LCD_DATA07
    (0x0114, 0x03a0, 5, 0x17059), // LCD_RESET  GPIO3_IO04, the panel's reset
    (0x01e4, 0x0470, 5, 0x70a1),  // CSI_DATA00 GPIO4_IO21, SCK
    (0x01e8, 0x0474, 5, 0x70a1),  // CSI_DATA01 GPIO4_IO22, CS
    (0x01ec, 0x0478, 5, 0x70a1),  // CSI_DATA02 GPIO4_IO23, MOSI
    (0x01d0, 0x045c, 5, 0x17059), // SD1_DATA3  GPIO2_IO21, backlight enable
];
/// CSI_VSYNC as PWM7_OUT (mux mode 6, pad control 0x110b0): kept apart, written with the PWM.
pub const PWM_PAD: (u32, u32, u32, u32) = (0x01dc, 0x0468, 6, 0x110b0);
/// LCD_HSYNC's input select register (Linux writes 0 there for LCDIF_HSYNC).
pub const HSYNC_DAISY: u32 = 0x05dc;

/// GPIO lines: (bank base, bit).
pub mod gpio {
    pub const GPIO2: u32 = 0x020A_0000;
    pub const GPIO3: u32 = 0x020A_4000;
    pub const GPIO4: u32 = 0x020A_8000;
    pub const DR: u32 = 0;
    pub const GDIR: u32 = 4;
    pub const BACKLIGHT_EN: (u32, u32) = (GPIO2, 21);
    pub const PANEL_RESET: (u32, u32) = (GPIO3, 4);
    pub const SPI_SCK: (u32, u32) = (GPIO4, 21);
    pub const SPI_CS: (u32, u32) = (GPIO4, 22);
    pub const SPI_MOSI: (u32, u32) = (GPIO4, 23);
}

/// The display handed back (install-design §10; the white screen of the first NAND boot,
/// 2026-12-31): every way out of the menu (U-Boot for Pr1sme, the "HP once" and USB loading mode
/// resets, a CPU exception) first puts what [`super`]'s `display_on` changed back as the menu found
/// it, so the next system starts from the state the ROM leaves (as after a RAM boot over USB):
///
/// 1. the backlight off (its enable line low, PWM7 stopped);
/// 2. the panel to standby with the kernel driver's own `g2_panel_disable` ([`panel::DISABLE`]),
///    if the menu turned it on;
/// 3. the LCDIF stopped (RUN cleared) and put in its soft reset (SFTRST, which gates its clock):
///    its reset state, the one the ROM leaves;
/// 4. the pixel clock's fields (CBCMR LCDIF1_PODF, CSCDR2 LCDIF1_PRE_CLK_SEL / PRED / CLK_SEL),
///    MISC2 VIDEO_DIV, the video PLL and its fraction as [`save`] read them at the menu's start
///    (Linux then picks its dividers from the reset values, as after a RAM boot: `pll5_video_div`
///    54 MHz, not the menu's 216 MHz);
/// 5. the pads (the LCD, the panel's bus and reset, the backlight's), the LCD_HSYNC input select,
///    PWM7's period and sample, and the five GPIO lines' directions as found, the backlight's and
///    the backlight's level too; the panel bus's levels stay at its idle (clock high, not
///    selected, data low: only the bus's own functions drive GPIO4, `tools/g2/check`), harmless
///    once the lines are inputs again;
/// 6. **except the panel's reset line**: after the disable the reset is asserted
///    ([`panel::HOLD_RESET`]) and stays so: its pad stays GPIO3_IO04 (as the device tree's), the
///    line an output, low. The kernel driver releases it when it probes and pulses it again in
///    its prepare.
///
/// **Why the reset is held** (the intermittent white screen after #113: twice the loading bar,
/// then white while Linux ran, its panel driver probed and its clocks right, and minutes later
/// the picture on its own with no new panel set-up). The difference from a RAM boot, which never
/// showed it: the menu had powered the panel's charge pumps up and then put it in standby
/// (`g2_panel_disable`: power 0x00) seconds before Linux's prepare, and handed its reset line
/// back floating (an input, as found). The ILI9322's standby keeps its analog state; a start
/// from it (a reset pulse of 10 ms, then the power-on 0xef within ~250 ms) is not the start from
/// a long reset that every working boot had, and a picture that came back minutes later with no
/// register written fits an analog level that took that long to settle. Holding the controller
/// in its hardware reset from the menu's exit to Linux (U-Boot and the kernel's start: several
/// seconds), as mainline's ILI9322 driver does when it powers the panel off, gives Linux's
/// prepare the same start as a power-on. Confidence: medium (the panel's data sheet is not
/// available; no other hand-over state differs from a RAM boot's).
///
/// Pure logic over [`Hw`]: the firmware maps [`W`] to its register list (`hw.rs`), the host tests
/// run it against a simulated register file.
pub mod handover {
    use super::{backlight, clock, gpio, lcdif, panel, HSYNC_DAISY, PADS, PWM_PAD};

    /// The registers the hand-over writes (a subset of the menu's `regs::MENU_WRITTEN`, plus MISC2's
    /// set alias to put VIDEO_DIV back).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum W {
        PllVideo,
        PllVideoNum,
        PllVideoDenom,
        Misc2Set,
        Misc2Clr,
        Cscdr2,
        Cbcmr,
        /// Pad `i` of [`PADS`]: its mux, its pad control.
        PadMux(usize),
        PadCtl(usize),
        PwmPadMux,
        PwmPadCtl,
        HsyncDaisy,
        Gpio2Dr,
        Gpio2Gdir,
        Gpio3Dr,
        Gpio3Gdir,
        Gpio4Gdir,
        Pwm7Cr,
        Pwm7Sar,
        Pwm7Pr,
        /// An LCDIF register (offset).
        Lcdif(u32),
    }

    impl W {
        /// Its address.
        pub fn addr(self) -> u32 {
            use crate::regs;
            match self {
                W::PllVideo => regs::ANALOG_PLL_VIDEO,
                W::PllVideoNum => regs::ANALOG_PLL_VIDEO_NUM,
                W::PllVideoDenom => regs::ANALOG_PLL_VIDEO_DENOM,
                W::Misc2Set => regs::ANALOG_MISC2_SET,
                W::Misc2Clr => regs::ANALOG_MISC2_CLR,
                W::Cscdr2 => regs::CCM_CSCDR2,
                W::Cbcmr => regs::CCM_CBCMR,
                W::PadMux(i) => regs::IOMUXC + PADS[i].0,
                W::PadCtl(i) => regs::IOMUXC + PADS[i].1,
                W::PwmPadMux => regs::IOMUXC + PWM_PAD.0,
                W::PwmPadCtl => regs::IOMUXC + PWM_PAD.1,
                W::HsyncDaisy => regs::IOMUXC + HSYNC_DAISY,
                W::Gpio2Dr => regs::GPIO2_DR,
                W::Gpio2Gdir => regs::GPIO2_GDIR,
                W::Gpio3Dr => regs::GPIO3_DR,
                W::Gpio3Gdir => regs::GPIO3_GDIR,
                W::Gpio4Gdir => regs::GPIO4_GDIR,
                W::Pwm7Cr => regs::PWM7_PWMCR,
                W::Pwm7Sar => regs::PWM7_PWMSAR,
                W::Pwm7Pr => regs::PWM7_PWMPR,
                W::Lcdif(off) => lcdif::BASE + (off & 0x3fc),
            }
        }
    }

    /// The hardware, as the firmware gives it.
    pub trait Hw {
        fn rd(&mut self, addr: u32) -> u32;
        fn wr(&mut self, w: W, v: u32);
        /// Plays a panel sequence (only allow-listed registers: `panel::write`).
        fn panel(&mut self, seq: &[panel::Step]);
    }

    /// The GPIO lines the display uses: (data register if its levels are put back, direction
    /// register, the bank's address, the bits).
    /// (The panel's reset line is not one of them: held asserted, the module's notes, 6.)
    const LINES: [(Option<W>, W, u32, u32); 2] = [
        (Some(W::Gpio2Dr), W::Gpio2Gdir, gpio::GPIO2, 1 << gpio::BACKLIGHT_EN.1),
        (None, W::Gpio4Gdir, gpio::GPIO4, (1 << gpio::SPI_SCK.1) | (1 << gpio::SPI_CS.1) | (1 << gpio::SPI_MOSI.1)),
    ];

    /// Polls of the LCDIF's CTRL before a wait gives up.
    pub const TIMEOUT: u32 = 200_000;

    /// Everything the display's start changes, as found (read only).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Saved {
        pub pll: u32,
        pub num: u32,
        pub denom: u32,
        /// MISC2's VIDEO_DIV bits (the rest of MISC2 is never written).
        pub video_div: u32,
        /// CSCDR2's and CBCMR's LCDIF fields (the rest is never written).
        pub cscdr2: u32,
        pub cbcmr: u32,
        /// (mux, pad control) of each of [`PADS`], then [`PWM_PAD`]'s.
        pub pads: [(u32, u32); PADS.len()],
        pub pwm_pad: (u32, u32),
        pub daisy: u32,
        /// (data, direction) of each GPIO bank's display lines (only those bits).
        pub lines: [(u32, u32); 2],
        /// PWM7's control, sample, period.
        pub pwm: [u32; 3],
    }

    /// Reads what the display's start will change. Before `display_on` (the menu's start).
    pub fn save<H: Hw>(h: &mut H) -> Saved {
        use crate::regs;
        let mut pads = [(0, 0); PADS.len()];
        for (i, p) in PADS.iter().enumerate() {
            pads[i] = (h.rd(regs::IOMUXC + p.0), h.rd(regs::IOMUXC + p.1));
        }
        let mut lines = [(0, 0); 2];
        for (k, &(_, _, base, bits)) in LINES.iter().enumerate() {
            lines[k] = (h.rd(base + gpio::DR) & bits, h.rd(base + gpio::GDIR) & bits);
        }
        Saved {
            pll: h.rd(regs::ANALOG_PLL_VIDEO),
            num: h.rd(regs::ANALOG_PLL_VIDEO_NUM),
            denom: h.rd(regs::ANALOG_PLL_VIDEO_DENOM),
            video_div: h.rd(regs::ANALOG_MISC2) & clock::MISC2_VIDEO_DIV,
            cscdr2: h.rd(regs::CCM_CSCDR2) & clock::CSCDR2_MASK,
            cbcmr: h.rd(regs::CCM_CBCMR) & clock::CBCMR_MASK,
            pads,
            pwm_pad: (h.rd(regs::IOMUXC + PWM_PAD.0), h.rd(regs::IOMUXC + PWM_PAD.1)),
            daisy: h.rd(regs::IOMUXC + HSYNC_DAISY),
            lines,
            pwm: [
                h.rd(backlight::PWM7 + backlight::PWMCR),
                h.rd(backlight::PWM7 + backlight::PWMSAR),
                h.rd(backlight::PWM7 + backlight::PWMPR),
            ],
        }
    }

    /// Hands the display back (the module's notes): `on` if the menu's `display_on` ran (else
    /// nothing was changed and nothing is written). Bounded; always completes.
    pub fn release<H: Hw>(h: &mut H, s: &Saved, on: bool) {
        use crate::regs;
        if !on {
            return;
        }
        // 1. The backlight off.
        let v = h.rd(gpio::GPIO2 + gpio::DR);
        h.wr(W::Gpio2Dr, v & !(1 << gpio::BACKLIGHT_EN.1));
        h.wr(W::Pwm7Cr, 0);
        // 2. The panel to standby (display off, power off), its bus still set up; then held in
        //    its hardware reset (6.).
        h.panel(&panel::DISABLE);
        h.panel(&panel::HOLD_RESET);
        // 3. The LCDIF stopped, then in its soft reset (its clock gated by it): the reset state.
        h.wr(W::Lcdif(lcdif::CTRL + lcdif::CLR), lcdif::CTRL_RUN);
        let _ = (0..TIMEOUT).any(|_| h.rd(lcdif::BASE + lcdif::CTRL) & lcdif::CTRL_RUN == 0);
        h.wr(W::Lcdif(lcdif::CTRL + lcdif::SET), lcdif::CTRL_SFTRST);
        let _ = (0..TIMEOUT).any(|_| h.rd(lcdif::BASE + lcdif::CTRL) & lcdif::CTRL_CLKGATE != 0);
        // 4. The pixel clock as found: the dividers and the source, VIDEO_DIV, the PLL.
        let v = h.rd(regs::CCM_CBCMR);
        h.wr(W::Cbcmr, (v & !clock::CBCMR_MASK) | s.cbcmr);
        let v = h.rd(regs::CCM_CSCDR2);
        h.wr(W::Cscdr2, (v & !clock::CSCDR2_MASK) | s.cscdr2);
        h.wr(W::Misc2Clr, clock::MISC2_VIDEO_DIV);
        if s.video_div != 0 {
            h.wr(W::Misc2Set, s.video_div);
        }
        h.wr(W::PllVideo, s.pll);
        h.wr(W::PllVideoNum, s.num);
        h.wr(W::PllVideoDenom, s.denom);
        // 5. PWM7, the pads, the GPIO lines as found.
        h.wr(W::Pwm7Pr, s.pwm[2]);
        h.wr(W::Pwm7Sar, s.pwm[1]);
        h.wr(W::Pwm7Cr, s.pwm[0]);
        h.wr(W::PwmPadMux, s.pwm_pad.0);
        h.wr(W::PwmPadCtl, s.pwm_pad.1);
        for (i, p) in s.pads.iter().enumerate() {
            // 6. The reset's pad stays the menu's (GPIO3_IO04, as the device tree).
            if i == RESET_PAD {
                continue;
            }
            h.wr(W::PadMux(i), p.0);
            h.wr(W::PadCtl(i), p.1);
        }
        h.wr(W::HsyncDaisy, s.daisy);
        for (k, &(dr, gdir, base, bits)) in LINES.iter().enumerate() {
            if let Some(dr) = dr {
                let v = h.rd(base + gpio::DR);
                h.wr(dr, (v & !bits) | s.lines[k].0);
            }
            let v = h.rd(base + gpio::GDIR);
            h.wr(gdir, (v & !bits) | s.lines[k].1);
        }
    }

    /// The index of the panel's reset pad (LCD_RESET) in [`PADS`].
    pub const RESET_PAD: usize = 12;
    const _: () = assert!(PADS[RESET_PAD].0 == 0x0114 && PADS[RESET_PAD].2 == 5);
}

#[cfg(test)]
mod tests {
    use super::panel::{Step, ALLOWED};
    use super::*;

    fn patch(name: &str) -> String {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/image/external/board/g2");
        let p = std::fs::read_dir(format!("{dir}/{name}"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().ends_with(".patch"))
            .collect::<Vec<_>>();
        let mut p = p;
        p.sort();
        p.iter().map(|f| std::fs::read_to_string(f).unwrap()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn the_dcd_is_the_ram_boot_kits() {
        let want: Vec<(u32, u32)> = patch("uboot")
            .lines()
            .filter_map(|l| l.strip_prefix("+DATA 4 "))
            .map(|l| {
                let mut it = l.split_whitespace().map(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).unwrap());
                (it.next().unwrap(), it.next().unwrap())
            })
            .collect();
        assert_eq!(PRISME_DCD.to_vec(), want);
        assert!(patch("uboot").lines().all(|l| !l.starts_with("+CHECK") && !l.starts_with("+DATA 1")));
        for (a, _) in PRISME_DCD {
            assert!(crate::dcd::allowed(a, 4), "{a:#x}");
            // Clock gates, DRAM pads and the MMDC only: no PLL, no PMU, no DRAM content.
            assert!(
                (0x020C_4068..=0x020C_4080).contains(&a)
                    || (0x020E_0000..0x020E_4000).contains(&a)
                    || (0x021B_0000..0x021B_4000).contains(&a),
                "{a:#x}"
            );
        }
    }

    /// The loader's allow-list is exactly the kernel driver's.
    #[test]
    fn the_allow_list_is_the_kernel_drivers() {
        let p = patch("linux/patches");
        let list = p.split("static const u8 g2_panel_allowed_regs[] = {").nth(1).unwrap().split("};").next().unwrap();
        let mut regs = Vec::new();
        for l in list.lines() {
            let body = l.trim_start_matches('+').split("/*").next().unwrap();
            for item in body.split(',').map(str::trim).filter(|i| !i.is_empty()) {
                regs.push(u8::from_str_radix(item.trim_start_matches("0x"), 16).unwrap());
            }
        }
        assert_eq!(ALLOWED.to_vec(), regs);
        for otp in 0x42..=0x44 {
            assert!(!panel::allowed(otp));
        }
        assert!(ALLOWED.iter().all(|r| *r < 0x40));
    }

    /// The sequences write only allowed registers, with the kernel driver's defaults.
    #[test]
    fn the_sequences() {
        for s in [&panel::PREPARE[..], &panel::ENABLE[..], &panel::DISABLE[..], &panel::HOLD_RESET[..]] {
            assert!(panel::sequence_allowed(s));
        }
        let p = patch("linux/patches");
        // The reset the hand-over holds (HOLD_RESET) is the driver's to release: it takes the line
        // at probe (released) and pulses it again at every prepare, before any register write.
        assert!(p.contains("g2->reset = devm_gpiod_get(dev, \"reset\", GPIOD_OUT_LOW);"));
        let prep = &p[p.find("static int g2_panel_prepare(").unwrap()..];
        let pulse = prep.find("gpiod_set_value_cansleep(g2->reset, 1);").unwrap();
        assert!(pulse < prep.find("gpiod_set_value_cansleep(g2->reset, 0);").unwrap());
        assert!(pulse < prep.find("g2_panel_setup(g2)").unwrap());
        // The driver's default gamma, VCOM, contrast and brightness, and the on/off values.
        assert!(p.contains("static int gamma[8] = { 0xa7, 0x55, 0x71, 0x71, 0x73, 0x55, 0x18, 0x62 };"));
        assert!(p.contains("static int vcom_amp = 0x14;") && p.contains("static int vcom_high = 0x3a;"));
        assert!(p.contains("static int contrast = 128;") && p.contains("static int brightness = 128;"));
        assert!(p.contains("static int vreg1out = -1;"));
        assert!(
            p.contains("g2_panel_write(g2, G2_POWER, 0xef);") && p.contains("g2_panel_write(g2, G2_DISPLAY, 0x0d);")
        );
        assert!(
            p.contains("g2_panel_write(g2, G2_DISPLAY, 0x09);") && p.contains("g2_panel_write(g2, G2_POWER, 0x00);")
        );
        let writes: Vec<(u8, u8)> = panel::PREPARE
            .iter()
            .filter_map(|s| if let Step::Write(r, v) = s { Some((*r, *v)) } else { None })
            .collect();
        assert_eq!(
            writes,
            [
                (0x01, 0x14),
                (0x02, 0x3a),
                (0x10, 0xa7),
                (0x11, 0x55),
                (0x12, 0x71),
                (0x13, 0x71),
                (0x14, 0x73),
                (0x15, 0x55),
                (0x16, 0x18),
                (0x17, 0x62),
                (0x0e, 128),
                (0x0f, 128)
            ]
        );
    }

    /// A recording bus: decodes mode-3 SPI from the line changes.
    #[derive(Default)]
    struct Rec {
        sck: bool,
        cs: bool,
        mosi: bool,
        bits: Vec<bool>,
        frames: Vec<Vec<u8>>,
    }
    impl panel::Pins for Rec {
        fn sck(&mut self, high: bool) {
            if high && !self.sck && self.cs {
                self.bits.push(self.mosi); // sampled on the rising edge
            }
            self.sck = high;
        }
        fn select(&mut self, on: bool) {
            assert!(self.sck, "chip select changes only with the clock idle (high)");
            if !on && self.cs {
                let bytes = self.bits.chunks(8).map(|c| c.iter().fold(0u8, |b, x| b << 1 | *x as u8)).collect();
                assert_eq!(self.bits.len() % 8, 0);
                self.frames.push(bytes);
                self.bits.clear();
            }
            self.cs = on;
        }
        fn mosi(&mut self, high: bool) {
            assert!(!self.sck, "data changes only while the clock is low");
            self.mosi = high;
        }
        fn half_period(&mut self) {}
    }

    #[test]
    fn the_bus_and_the_refusal() {
        let mut r = Rec { sck: true, ..Rec::default() };
        assert!(panel::write(&mut r, 0x0e, 0x80));
        assert!(panel::write(&mut r, 0x30, 0x0d));
        assert_eq!(r.frames, vec![vec![0x0e, 0x80], vec![0x30, 0x0d]]);
        // Every register outside the list: refused, nothing on the bus.
        for reg in 0..=255u8 {
            if ALLOWED.contains(&reg) {
                continue;
            }
            let mut r = Rec { sck: true, ..Rec::default() };
            assert!(!panel::write(&mut r, reg, 0));
            assert!(r.frames.is_empty() && !r.cs);
        }
    }

    #[test]
    fn the_lcdif_values_are_the_kernels() {
        use lcdif::*;
        assert_eq!(HSTART, 241);
        assert_eq!(HPERIOD, 1236);
        assert_eq!(VSTART, 18);
        assert_eq!(VPERIOD, 264);
        assert_eq!(CTRL_VALUE, 0x0008_4520);
        assert_eq!(CTRL1_VALUE, 0x0107_0000);
        assert_eq!(TRANSFER_COUNT_VALUE, 0x00F0_03C0);
        assert_eq!(VDCTRL0_VALUE, 0x1130_0001);
        assert_eq!(VDCTRL2_VALUE, 0x000C_04D4);
        assert_eq!(VDCTRL3_VALUE, 0x00F1_0012);
        assert_eq!(VDCTRL4_VALUE, 0x0004_03C0);
        // 18 MHz dot clock, 55 frames a second.
        assert_eq!(clock::dot_clock(), 18_000_000);
        assert_eq!(clock::dot_clock() / (HPERIOD * VPERIOD), 55);
        // The kernel patch's statements the values follow.
        let p = patch("linux/patches");
        for s in [
            "static int serial_hshift = 1;",
            "static int serial_swizzle = 1;",
            ".hsync_start = 320 + 12,",
            ".htotal = 320 + 12 + 1 + 79,",
            ".vtotal = 240 + 6 + 1 + 17,",
            ".clock = 6000,",
        ] {
            assert!(p.contains(s), "{s}");
        }
        assert!(FB >= crate::image::DRAM_START && u64::from(FB + FB_BYTES) <= crate::image::DRAM_END);
        assert_eq!(backlight::PWMSAR_VALUE, 82);
    }

    #[test]
    fn the_pads_are_the_device_trees() {
        let dts = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts"
        ))
        .unwrap();
        for (pad, ctl) in [
            ("MX6UL_PAD_LCD_CLK__LCDIF_CLK", 0x79),
            ("MX6UL_PAD_LCD_DATA07__LCDIF_DATA07", 0x79),
            ("MX6UL_PAD_LCD_RESET__GPIO3_IO04", 0x17059),
            ("MX6UL_PAD_CSI_DATA00__GPIO4_IO21", 0x70a1),
            ("MX6UL_PAD_CSI_DATA02__GPIO4_IO23", 0x70a1),
            ("MX6UL_PAD_SD1_DATA3__GPIO2_IO21", 0x17059),
            ("MX6UL_PAD_CSI_VSYNC__PWM7_OUT", 0x110b0),
        ] {
            let l = dts.lines().find(|l| l.contains(pad)).unwrap_or_else(|| panic!("{pad}"));
            let v = u32::from_str_radix(l.split_whitespace().nth(1).unwrap().trim_start_matches("0x"), 16).unwrap();
            assert_eq!(v, ctl, "{pad}");
        }
        assert!(dts.contains("pwms = <&pwm7 0 5000000 0>;") && dts.contains("default-brightness-level = <128>;"));
        assert!(dts.contains("sck-gpios = <&gpio4 21") && dts.contains("cs-gpios = <&gpio4 22 GPIO_ACTIVE_LOW>"));
        assert!(dts.contains("mosi-gpios = <&gpio4 23") && dts.contains("reset-gpios = <&gpio3 4 GPIO_ACTIVE_LOW>"));
        assert!(dts.contains("enable-gpios = <&gpio2 21 GPIO_ACTIVE_HIGH>"));
        // Every pad in the IOMUXC's mux/pad-control areas.
        for p in PADS.iter().chain([&PWM_PAD]) {
            assert!(p.0 < 0x300 && (0x300..0x500).contains(&p.1));
        }
    }

    /// The hand-over against a register file: whatever the menu's start found, the display's
    /// registers come back to it, the panel goes to standby first, the LCDIF ends in reset.
    mod handover_tests {
        use super::super::handover::{self, Hw, W};
        use super::super::*;
        use std::collections::HashMap;

        #[derive(Default)]
        struct Sim {
            r: HashMap<u32, u32>,
            log: Vec<String>,
            panel: Vec<Vec<panel::Step>>,
        }
        impl Hw for Sim {
            fn rd(&mut self, addr: u32) -> u32 {
                *self.r.get(&addr).unwrap_or(&0)
            }
            fn wr(&mut self, w: W, v: u32) {
                let a = w.addr();
                self.log.push(format!("{w:?}"));
                let base = lcdif::BASE + lcdif::CTRL;
                let old = self.rd(a & !0xf);
                match (a, w) {
                    (_, W::Misc2Set) => {
                        *self.r.entry(crate::regs::ANALOG_MISC2).or_default() |= v;
                    }
                    (_, W::Misc2Clr) => {
                        *self.r.entry(crate::regs::ANALOG_MISC2).or_default() &= !v;
                    }
                    _ if a == base + lcdif::SET => {
                        let mut n = old | v;
                        if n & lcdif::CTRL_SFTRST != 0 {
                            n = lcdif::CTRL_SFTRST | lcdif::CTRL_CLKGATE;
                        }
                        self.r.insert(base, n);
                    }
                    _ if a == base + lcdif::CLR => {
                        self.r.insert(base, old & !v);
                    }
                    _ => {
                        self.r.insert(a, v);
                    }
                }
            }
            fn panel(&mut self, seq: &[panel::Step]) {
                self.log.push("panel".into());
                self.panel.push(seq.to_vec());
                // The reset line, as the firmware's panel_run drives it (GPIO3_DR bit 4).
                for st in seq {
                    let v = self.rd(crate::regs::GPIO3_DR);
                    match st {
                        panel::Step::ResetAssert => {
                            self.r.insert(crate::regs::GPIO3_DR, v & !(1 << gpio::PANEL_RESET.1));
                        }
                        panel::Step::ResetRelease => {
                            self.r.insert(crate::regs::GPIO3_DR, v | (1 << gpio::PANEL_RESET.1));
                        }
                        _ => {}
                    }
                }
            }
        }

        fn regs_of(s: &Sim) -> Vec<(u32, u32)> {
            let mut v: Vec<(u32, u32)> = s.r.iter().map(|(a, b)| (*a, *b)).collect();
            v.sort();
            v
        }

        /// What `display_on` leaves (its values, written over whatever was there).
        fn display_on(s: &mut Sim) {
            use crate::regs::*;
            for (i, p) in PADS.iter().enumerate() {
                s.wr(W::PadCtl(i), p.3);
                s.wr(W::PadMux(i), p.2);
            }
            s.wr(W::HsyncDaisy, 0);
            s.wr(W::PwmPadMux, PWM_PAD.2);
            s.wr(W::PwmPadCtl, PWM_PAD.3);
            for (dr, gdir, bits) in [(GPIO2_DR, GPIO2_GDIR, 1 << 21), (GPIO3_DR, GPIO3_GDIR, 1 << 4)] {
                *s.r.entry(dr).or_default() |= bits;
                *s.r.entry(gdir).or_default() |= bits;
            }
            // The panel's bus at its idle levels, outputs.
            let v = s.rd(GPIO4_DR);
            s.r.insert(GPIO4_DR, (v & !(7 << 21)) | (3 << 21));
            *s.r.entry(GPIO4_GDIR).or_default() |= 7 << 21;
            s.r.insert(ANALOG_PLL_VIDEO, clock::PLL_DIV_SELECT | clock::PLL_ENABLE | clock::PLL_LOCK);
            s.r.insert(ANALOG_PLL_VIDEO_NUM, 0);
            s.r.insert(ANALOG_PLL_VIDEO_DENOM, 1);
            *s.r.entry(ANALOG_MISC2).or_default() &= !clock::MISC2_VIDEO_DIV;
            let v = s.rd(CCM_CSCDR2);
            s.r.insert(CCM_CSCDR2, (v & !clock::CSCDR2_MASK) | clock::CSCDR2_VALUE);
            let v = s.rd(CCM_CBCMR);
            s.r.insert(CCM_CBCMR, (v & !clock::CBCMR_MASK) | clock::CBCMR_VALUE);
            s.r.insert(lcdif::BASE, lcdif::CTRL_VALUE | lcdif::CTRL_DOTCLK_MODE | lcdif::CTRL_RUN);
            s.r.insert(PWM7_PWMCR, backlight::PWMCR_VALUE);
            s.r.insert(PWM7_PWMSAR, backlight::PWMSAR_VALUE);
            s.r.insert(PWM7_PWMPR, backlight::PWMPR_VALUE);
        }

        #[test]
        fn everything_comes_back_as_found_and_the_lcdif_ends_in_reset() {
            use crate::regs::*;
            for seed in 0..8u32 {
                let mut s = Sim::default();
                // The start as the ROM may leave it: arbitrary values in every register touched
                // (the LCDIF in its reset state).
                let mut x = 0x9e37_79b9u32.wrapping_mul(seed + 1);
                let mut next = || {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x
                };
                let mut addrs = vec![
                    ANALOG_PLL_VIDEO,
                    ANALOG_PLL_VIDEO_NUM,
                    ANALOG_PLL_VIDEO_DENOM,
                    ANALOG_MISC2,
                    CCM_CSCDR2,
                    CCM_CBCMR,
                    GPIO2_DR,
                    GPIO2_GDIR,
                    GPIO3_DR,
                    GPIO3_GDIR,
                    GPIO4_DR,
                    GPIO4_GDIR,
                    PWM7_PWMCR,
                    PWM7_PWMSAR,
                    PWM7_PWMPR,
                    IOMUXC + HSYNC_DAISY,
                    IOMUXC + PWM_PAD.0,
                    IOMUXC + PWM_PAD.1,
                ];
                addrs.extend(PADS.iter().flat_map(|p| [IOMUXC + p.0, IOMUXC + p.1]));
                for a in addrs {
                    s.r.insert(a, next());
                }
                s.r.insert(lcdif::BASE, lcdif::CTRL_SFTRST | lcdif::CTRL_CLKGATE);
                let before = regs_of(&s);
                let saved = handover::save(&mut s);
                display_on(&mut s);
                assert_ne!(regs_of(&s), before);
                s.log.clear();
                handover::release(&mut s, &saved, true);
                // GPIO4's data bits of the panel's bus stay at the bus's idle levels (clock high,
                // not selected, data low); the lines are inputs again.
                let bus = 7 << 21;
                assert_eq!(s.rd(GPIO4_DR) & bus, (1 << 21) | (1 << 22), "seed {seed}");
                let b4 = before.iter().find(|r| r.0 == GPIO4_DR).unwrap().1;
                let now = s.rd(GPIO4_DR);
                s.r.insert(GPIO4_DR, (now & !bus) | (b4 & bus));
                // The panel held in its reset: the line an output, low; its pad GPIO3_IO04 with
                // the device tree's pad control (handover's notes, 6.).
                let rst = 1 << gpio::PANEL_RESET.1;
                assert_eq!(s.rd(GPIO3_DR) & rst, 0, "seed {seed}: the panel's reset asserted");
                assert_eq!(s.rd(GPIO3_GDIR) & rst, rst, "seed {seed}: the reset line an output");
                let p = PADS[handover::RESET_PAD];
                assert_eq!((s.rd(IOMUXC + p.0), s.rd(IOMUXC + p.1)), (5, 0x17059), "seed {seed}");
                for a in [GPIO3_DR, GPIO3_GDIR] {
                    let b = before.iter().find(|r| r.0 == a).unwrap().1;
                    let now = s.rd(a);
                    s.r.insert(a, (now & !rst) | (b & rst));
                }
                for a in [IOMUXC + p.0, IOMUXC + p.1] {
                    s.r.insert(a, before.iter().find(|r| r.0 == a).unwrap().1);
                }
                assert_eq!(regs_of(&s), before, "seed {seed}: every other register as found");
                // The order: backlight off, the panel's disable, its reset held, the LCDIF
                // stopped and reset, then the clocks, then the pads.
                let at = |n: &str| s.log.iter().position(|l| l == n).unwrap();
                assert_eq!(s.panel, vec![panel::DISABLE.to_vec(), panel::HOLD_RESET.to_vec()]);
                assert_eq!(panel::HOLD_RESET, [panel::Step::ResetAssert, panel::Step::WaitMs(10)]);
                assert!(at("Gpio2Dr") < at("panel") && at("Pwm7Cr") < at("panel"));
                assert!(at("panel") < at(&format!("{:?}", W::Lcdif(lcdif::CTRL + lcdif::CLR))));
                assert!(
                    at(&format!("{:?}", W::Lcdif(lcdif::CTRL + lcdif::SET))) < at("Cscdr2")
                        && at("Cscdr2") < at("PllVideo")
                        && at("PllVideo") < at("PadMux(0)")
                );
            }
        }

        #[test]
        fn nothing_written_if_the_display_was_never_turned_on() {
            let mut s = Sim::default();
            let saved = handover::save(&mut s);
            handover::release(&mut s, &saved, false);
            assert!(s.log.is_empty());
        }

        #[test]
        fn the_handover_writes_only_the_menus_registers() {
            use crate::regs::*;
            let menu: Vec<u32> = MENU_WRITTEN.iter().map(|r| r.addr).collect();
            let mut s = Sim::default();
            let saved = handover::save(&mut s);
            handover::release(&mut s, &saved, true);
            for w in [
                W::PllVideo,
                W::PllVideoNum,
                W::PllVideoDenom,
                W::Misc2Set,
                W::Misc2Clr,
                W::Cscdr2,
                W::Cbcmr,
                W::Pwm7Cr,
                W::Gpio2Dr,
                W::Gpio3Dr,
            ] {
                assert!(menu.contains(&w.addr()), "{w:?}");
            }
            assert!((LCDIF..LCDIF + 0x400).contains(&W::Lcdif(lcdif::CTRL + lcdif::SET).addr()));
            assert_eq!(W::Misc2Set.addr(), 0x020C_8174);
        }
    }
}
