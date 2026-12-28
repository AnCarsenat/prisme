//! Every register the loader writes, in one list. The firmware (`firmware/src/hw.rs`) writes
//! memory-mapped registers only through its `Reg` enum, whose addresses are these constants
//! (`tools/g2/check`, `check_loader_source`, holds it to that), plus HP's DCD (only inside
//! [`crate::dcd::RANGES`]) and the copy of HP's image (only inside DRAM).
//!
//! Never written: the NAND (no program, erase, or any command but READ0/READSTART and their
//! address cycles; the write-protect pin is asserted while the loader reads), the fuses (OCOTP),
//! the PMIC (no I2C at all), the SNVS, the watchdog's timeout (it is never armed: its enable bit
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
pub const GPMI_ECCCTRL: u32 = GPMI + 0x20;
pub const GPMI_ECCCTRL_SET: u32 = GPMI + 0x24;
pub const GPMI_ECCCTRL_CLR: u32 = GPMI + 0x28;
pub const GPMI_CTRL1: u32 = GPMI + 0x60;
pub const GPMI_CTRL1_SET: u32 = GPMI + 0x64;
pub const GPMI_CTRL1_CLR: u32 = GPMI + 0x68;
pub const GPMI_DATA: u32 = GPMI + 0xa0;
pub const GPMI_STAT: u32 = GPMI + 0xb0;
/// SRC: control (warm reset enable), general purpose registers 9 and 10 (the ROM's boot-mode
/// override and persistent secondary-boot bit).
pub const SRC_SCR: u32 = 0x020D_8000;
pub const SRC_GPR9: u32 = 0x020D_8040;
pub const SRC_GPR10: u32 = 0x020D_8044;
/// WDOG1 control (16-bit): only to request the software reset.
pub const WDOG1_WCR: u32 = 0x020B_C000;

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
        why: "the write-protect pin asserted (DEV_RESET cleared) while the loader reads",
    },
    Reg {
        addr: GPMI_CTRL1_SET,
        width: 4,
        name: "GPMI_CTRL1_SET",
        why: "DEV_RESET put back if the ROM had left it set",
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
        addr: GPMI_CTRL0,
        width: 4,
        name: "GPMI_CTRL0",
        why: "one PIO transfer: CLE/ALE write of READ0, address, READSTART; wait for ready; read",
    },
    Reg {
        addr: GPMI_DATA,
        width: 4,
        name: "GPMI_DATA",
        why: "the command bytes 0x00 and 0x30 and the address bytes, nothing else",
    },
    Reg {
        addr: SRC_SCR,
        width: 4,
        name: "SRC_SCR",
        why: "warm_rst_enable (bit 0) before a reset that must keep GPR9/GPR10",
    },
    Reg {
        addr: SRC_GPR9,
        width: 4,
        name: "SRC_GPR9",
        why: "0x20, the serial downloader (USB loading mode only; U-Boot `bmode usb`)",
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
            assert_eq!(dcd, r.addr == CCM_CCGR5 || r.addr == IOMUXC, "{}", r.name);
        }
        assert_eq!(KPP_PADS.iter().filter(|p| p.2 != 0).count(), 5);
        assert!(KPP_PADS.iter().all(|p| p.0 < 0x200 && (0x300..0x400).contains(&p.1)));
    }
}
