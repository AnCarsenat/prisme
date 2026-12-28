//! Safety check of the HP Prime G2 RAM-boot kit (`tools/g2/ramboot`, milestone 1).
//!
//! The kit loads U-Boot, Linux, a device tree and an initramfs into the calculator's RAM over
//! USB. Nothing may be written to the calculator: not the NAND (HP's bootloader, HP OS and its
//! data), not the fuses (OCOTP: irreversible), not the PMIC's voltages. This crate reads the
//! **built files** — not the sources, not comments — and refuses the kit when any of them could
//! write there. `tools/image/build.sh g2` deletes a kit that fails; `ramboot.sh` will not run
//! one. The rules, by file:
//!
//! | File | Rules |
//! |---|---|
//! | `imx6ull-hp-prime-g2.dtb` (Linux), `u-boot.dtb` | the NAND controller (`gpmi`) exists and is disabled; no enabled node has `nand-on-flash-bbt`; no enabled SD/eMMC, QSPI or SPI-NOR controller; no enabled PF1550 PMIC node; Linux: the OCOTP (fuse) node disabled; on an SPI bus, only the G2 panel (`hp,prime-g2-panel`); a watchdog (`fsl,imx21-wdt`) enabled for the restart, none with `fsl,ext-reset-output`; exactly one SRC (`fsl,imx6ul-src`), at `0x020d8000`, not a `syscon`; no `syscon-reboot` or `*reboot-mode` node; Linux: no power key or power-off node but the SNVS's own (at `0x020cc000`): `snvs-powerkey` (`KEY_POWER`, no `power-off-time-sec`) and `syscon-poweroff` setting exactly `SNVS_LPCR` DP_EN\|TOP (offset `0x38`, mask and value `0x60`) |
//! | `linux.config` | no modules, no MTD at all, no OCOTP nvmem, no MMC, no PF1550 drivers, no cpufreq, no `/dev/mem`, no I2C or SPI userspace access, not mainline's ILI9322 panel driver; an initramfs and the USB serial gadget; the i.MX watchdog driver (restart), a watchdog left running before Linux fed until userspace takes it, forever (`WATCHDOG_OPEN_TIMEOUT=0`), no `WATCHDOG_NOWAYOUT`; `pr1sme-reboot-usb` (`reboot -s`), no `syscon-reboot` and no reboot-mode framework; the SNVS power key and the syscon power-off (On and Off) |
//! | `u-boot.config` | the `mx6ull_prime` board; environment in RAM only; the read-only command set (`PRISME_READONLY`); no NAND, MTD, UBI, MMC, SPI flash, fuse, DFU, fastboot, SDP, mass-storage, bmode, saveenv, PMIC, regulator or GPIO commands; no watchdog driver (nothing starts the watchdog before Linux) |
//!
//! **The watchdog.** "Restart to HP OS" (Settings) reboots through the i.MX watchdog's restart
//! handler (`imx2_wdt`): it resets the chip and the boot ROM starts again. The watchdog must
//! never reset the calculator by itself while Pr1sme runs. Nothing starts it: U-Boot has no
//! watchdog driver, Linux's driver only arms it to restart, and nothing in the image opens
//! `/dev/watchdog`. If something before Linux did leave it running (a fuse, the ROM), Linux
//! feeds it (`WATCHDOG_HANDLE_BOOT_ENABLED`) for as long as nobody opens it
//! (`WATCHDOG_OPEN_TIMEOUT=0`), so it never bites. `fsl,ext-reset-output` is refused: it makes
//! the reset go out on the WDOG_B pad, whose wiring on the G2 is unknown, instead of resetting
//! the chip.
//!
//! **`reboot -s`.** "Restart into USB loading mode" (Settings) restarts with the command
//! `usb`. The kernel's `pr1sme-reboot-usb` driver (`tools/image/external/board/common/linux/
//! patches`) then writes the System Reset Controller's boot-mode override and nothing else:
//! `SRC_GPR9 = 0x20` (the ROM's serial downloader, U-Boot's `bmode usb` on the 6UL/6ULL),
//! `SRC_GPR10 |= bit 28` (use GPR9) and `SRC_SCR |= bit 0` (a warm reset keeps them); any other
//! restart only clears GPR10 bit 28. Its addresses come from the device tree's SRC node, so the
//! tree must have exactly one, at `0x020d8000` (the driver refuses any other address too), and
//! it must not be a `syscon` (a generic regmap over the SRC). No restart may write a register
//! the device tree names (`syscon-reboot`, `syscon-reboot-mode`, `nvmem-reboot-mode`: nodes and
//! kernel options refused). [`check_reboot_usb_patch`] holds the driver to exactly those
//! writes (a repository test runs it on the shipped patch).
//!
//! **On and Off.** The G2's On key is the SNVS ON/OFF button (no PMIC driver: the PF1550 node
//! stays disabled), and Off is the SNVS power-off request. Only the SNVS's own two nodes may
//! be enabled, exactly as mainline's `imx6ul.dtsi` describes them: `snvs-powerkey` (writes
//! `SNVS_LPCR` DP_EN at probe and `SNVS_LPSR` SPO, its own write-1-to-clear flag; no
//! `power-off-time-sec`, which would rewrite LPCR's long-press time) and `syscon-poweroff`
//! (sets `SNVS_LPCR` DP_EN|TOP, bits 5 and 6, read-modify-write, at power-off). Any other power
//! key or power-off node (`gpio-poweroff`, `regulator-poweroff`, the PF1550 on-key) is refused.
//!
//! **The display and its tuning.** `panel-hp-prime-g2` writes the panel over SPI, and root may
//! tune it live (VCOM, VREG1OUT, contrast, brightness, gamma) and the LCDIF's serial timing
//! (`mxsfb.serial_*`). [`check_panel_patch`] holds the panel driver to one literal list of
//! registers without the OTP ones (0x42-0x44) nor anything from 0x40 up, and to a single bus
//! write behind that list; [`check_mxsfb_patch`] holds the timing parameters to LCDIF registers.
//! Repository tests run both on the shipped patches (`tools/image/external/board/g2/linux/
//! patches`).
//!
//! | `u-boot-dtb.imx` | an i.MX IVT without plugin; its DCD (run by the ROM) writes only the clock, pin and DRAM controllers; no help text of a command `PRISME_READONLY` compiles out |
//! | `ramboot.uu` | only `SDP: boot -nojump`, `SDP: write -addr` and `SDP: jump -ivt` lines (no `FB:`, `ucmd`, flash, NAND, fuse, burn, erase…); every write inside DRAM, below U-Boot's relocation area, overlapping neither U-Boot nor another write, at the address U-Boot's environment boots from |
//! | `zImage`, `rootfs.cpio.uboot` | a zImage within the size budget; a U-Boot ramdisk image whose CRC32 matches |

pub mod fdt;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// What a check found: one line per rule passed, one line per failure.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Rules that passed.
    pub passed: Vec<String>,
    /// Rules that failed: the kit must not be used.
    pub failures: Vec<String>,
}

impl Report {
    fn ok(&mut self, s: impl Into<String>) {
        self.passed.push(s.into());
    }
    fn fail(&mut self, s: impl Into<String>) {
        self.failures.push(s.into());
    }
    fn merge(&mut self, other: Report) {
        self.passed.extend(other.passed);
        self.failures.extend(other.failures);
    }
    /// True when nothing failed.
    pub fn is_ok(&self) -> bool {
        self.failures.is_empty()
    }
}

/// G2 DRAM: 256 MiB at 0x8000_0000.
pub const DRAM_START: u32 = 0x8000_0000;
/// End of DRAM (exclusive).
pub const DRAM_END: u64 = 0x9000_0000;
/// U-Boot relocates itself, its heap (16 MiB) and stack to the top of DRAM: loads must end
/// below this address.
pub const RELOC_LIMIT: u64 = 0x8E00_0000;
/// Size budget of the kernel image.
pub const ZIMAGE_MAX: usize = 6 * 1024 * 1024;

/// Which device tree is being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dtb {
    /// The kernel's.
    Linux,
    /// U-Boot's own (built into `u-boot-dtb.imx`).
    UBoot,
}

fn any_contains(list: &[String], needles: &[&str]) -> bool {
    list.iter().any(|c| needles.iter().any(|n| c.contains(n)))
}

/// The G2 panel's compatible (panel-hp-prime-g2: a fixed list of register writes, never the
/// ILI9322's OTP registers). The only device allowed on an SPI bus.
pub const G2_PANEL: &str = "hp,prime-g2-panel";

/// Check a device tree blob.
pub fn check_dtb(blob: &[u8], which: Dtb) -> Report {
    let mut r = Report::default();
    let tag = match which {
        Dtb::Linux => "Linux DTB",
        Dtb::UBoot => "U-Boot DTB",
    };
    let root = match fdt::parse(blob) {
        Ok(n) => n,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    let mut nand_nodes = 0;
    let mut ocotp_seen = false;
    let mut wdog_enabled = 0;
    let mut srcs = 0;
    // Enabled power-key and power-off nodes anywhere, and those found exactly as allowed.
    let mut power_nodes: Vec<String> = Vec::new();
    let mut power_allowed: Vec<String> = Vec::new();
    root.walk(&mut |path, node, enabled| {
        let compat = node.strings("compatible");
        if which == Dtb::Linux && enabled && any_contains(&compat, &["poweroff", "power-off", "pwrkey", "onkey"]) {
            power_nodes.push(path.to_string());
        }
        if which == Dtb::Linux && enabled && compat.iter().any(|c| c == "fsl,sec-v4.0-mon") {
            power_allowed.extend(check_snvs(&mut r, tag, path, node));
        }
        let is_nand = any_contains(&compat, &["gpmi-nand", "nand-controller"])
            || node.name.starts_with("nand-controller")
            || node.name.starts_with("gpmi");
        if is_nand {
            nand_nodes += 1;
            if enabled {
                r.fail(format!("{tag}: NAND controller {path} is enabled (must be status = \"disabled\")"));
            } else {
                r.ok(format!("{tag}: NAND controller {path} disabled"));
            }
        }
        if enabled && node.prop("nand-on-flash-bbt").is_some() {
            r.fail(format!("{tag}: {path} has nand-on-flash-bbt (Linux would write a bad-block table)"));
        }
        if enabled && any_contains(&compat, &["usdhc", "esdhc", "-mmc", "sdhci"]) {
            r.fail(format!("{tag}: SD/eMMC controller {path} is enabled"));
        }
        if enabled && any_contains(&compat, &["qspi", "spi-nor", "jedec,spi-nor", "ecspi-nor"]) {
            r.fail(format!("{tag}: flash controller {path} is enabled"));
        }
        if enabled && any_contains(&compat, &["pf1550", "pfuze"]) {
            r.fail(format!("{tag}: PMIC node {path} ({}) is enabled", compat.join(", ")));
        }
        // An SPI bus carries the G2 panel alone: no spidev, no other device, nothing that
        // could reach a flash or the panel's OTP through another driver.
        if which == Dtb::Linux && enabled && compat.iter().any(|c| c.contains("spi")) {
            for c in node.children.iter().filter(|c| c.own_status_okay() && c.prop("compatible").is_some()) {
                let cc = c.strings("compatible");
                if cc.iter().any(|x| x == G2_PANEL) {
                    r.ok(format!("{tag}: {path}/{}: the G2 panel ({G2_PANEL}), write-only driver", c.name));
                } else {
                    r.fail(format!(
                        "{tag}: SPI device {path}/{} ({}) is enabled: only {G2_PANEL} may sit on an SPI bus",
                        c.name,
                        cc.join(", ")
                    ));
                }
            }
        }
        if which == Dtb::Linux && enabled && any_contains(&compat, &["fsl,imx21-wdt"]) {
            if node.prop("fsl,ext-reset-output").is_some() {
                r.fail(format!(
                    "{tag}: watchdog {path} has fsl,ext-reset-output (the reset would go to the WDOG_B pad, \
                     unknown on the G2, not to the chip)"
                ));
            } else {
                wdog_enabled += 1;
                r.ok(format!("{tag}: watchdog {path} enabled, resets the chip itself (restart)"));
            }
        }
        if which == Dtb::Linux && enabled && any_contains(&compat, &["syscon-reboot", "reboot-mode"]) {
            r.fail(format!(
                "{tag}: {path} ({}) writes a register the device tree names at restart: only pr1sme-reboot-usb's \
                 fixed boot-mode override is allowed",
                compat.join(", ")
            ));
        }
        // Enabled or not: pr1sme-reboot-usb finds the SRC by its compatible.
        if which == Dtb::Linux && compat.iter().any(|c| c == "fsl,imx6ul-src") {
            srcs += 1;
            let base = node.prop("reg").filter(|v| v.len() == 8).and_then(|v| be32(v, 0));
            if base != Some(SRC_BASE) {
                r.fail(format!(
                    "{tag}: SRC {path} is not at {SRC_BASE:#010x} (one address cell, one size cell): `reboot -s` \
                     would write elsewhere"
                ));
            } else if compat.iter().any(|c| c == "syscon") {
                r.fail(format!("{tag}: SRC {path} is a syscon: a generic register map over the boot-mode override"));
            } else {
                r.ok(format!("{tag}: SRC {path} at {SRC_BASE:#010x}, not a syscon (`reboot -s` writes only there)"));
            }
        }
        if which == Dtb::Linux && any_contains(&compat, &["ocotp"]) {
            ocotp_seen = true;
            if enabled {
                r.fail(format!("{tag}: fuse controller (OCOTP) {path} is enabled"));
            } else {
                r.ok(format!("{tag}: fuse controller (OCOTP) {path} disabled"));
            }
        }
    });
    for p in power_nodes.iter().filter(|p| !power_allowed.contains(p)) {
        r.fail(format!(
            "{tag}: power key or power-off node {p} is enabled: only the SNVS's own snvs-powerkey and \
             snvs-poweroff (SNVS_LPCR DP_EN|TOP) are allowed"
        ));
    }
    if nand_nodes == 0 {
        r.fail(format!("{tag}: no NAND controller node found: is this the i.MX6ULL G2 device tree?"));
    }
    if which == Dtb::Linux && wdog_enabled == 0 {
        r.fail(format!("{tag}: no enabled i.MX watchdog (fsl,imx21-wdt): Linux could not restart into HP OS"));
    }
    if which == Dtb::Linux && srcs != 1 {
        r.fail(format!(
            "{tag}: {srcs} SRC nodes (fsl,imx6ul-src): exactly one, at {SRC_BASE:#010x}, is needed for `reboot -s`"
        ));
    }
    if which == Dtb::Linux && !ocotp_seen {
        r.fail(format!("{tag}: no OCOTP node found: is this the i.MX6ULL G2 device tree?"));
    }
    if r.is_ok() {
        r.ok(format!("{tag}: no enabled NAND, flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"));
    }
    r
}

/// The i.MX6UL/ULL SNVS (secure non-volatile storage: RTC, ON/OFF button, power-off request).
pub const SNVS_BASE: u32 = 0x020C_C000;
/// SNVS_LPCR, the low-power control register, offset in the SNVS.
pub const SNVS_LPCR: u32 = 0x38;
/// SNVS_LPCR DP_EN (bit 5, "dumb PMIC") | TOP (bit 6, turn off system power): the only bits the
/// power-off may set.
pub const SNVS_POWEROFF_BITS: u32 = 0x60;
/// `KEY_POWER`, the code the On key must send (crates/hal-linux keymap: On).
pub const KEY_POWER: u32 = 116;

/// The children of an enabled SNVS node that may be enabled, each with the only properties it
/// may have. `snvs_pwrkey` (the On key) writes LPCR DP_EN at probe and LPSR SPO (its own
/// write-1-to-clear flag); `power-off-time-sec` would also rewrite LPCR's long-press time, so
/// it is refused. `syscon-poweroff` sets exactly LPCR DP_EN|TOP.
const SNVS_PWRKEY_PROPS: &[&str] =
    &["compatible", "regmap", "interrupts", "linux,keycode", "wakeup-source", "status", "phandle"];
const SNVS_POWEROFF_PROPS: &[&str] = &["compatible", "regmap", "offset", "mask", "value", "status", "phandle"];

/// Check an enabled SNVS node (`fsl,sec-v4.0-mon`) and its power key and power-off children;
/// returns the paths of those that are exactly as allowed.
fn check_snvs(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) -> Vec<String> {
    let mut allowed = Vec::new();
    let base = node.prop("reg").filter(|v| v.len() == 8).and_then(|v| be32(v, 0));
    let phandle = node.prop("phandle").and_then(|v| be32(v, 0));
    let u32_prop = |n: &fdt::Node, name: &str| n.prop(name).filter(|v| v.len() == 4).and_then(|v| be32(v, 0));
    let (mut keys, mut offs) = (0, 0);
    for c in node.children.iter().filter(|c| c.own_status_okay()) {
        let cpath = format!("{path}/{}", c.name);
        let cc = c.strings("compatible");
        let (kind, props) = if cc == ["fsl,sec-v4.0-pwrkey"] {
            ("power key", SNVS_PWRKEY_PROPS)
        } else if cc == ["syscon-poweroff"] {
            ("power-off", SNVS_POWEROFF_PROPS)
        } else {
            continue;
        };
        let mut bad = Vec::new();
        if base != Some(SNVS_BASE) {
            bad.push(format!("the SNVS is not at {SNVS_BASE:#010x}"));
        }
        if let Some((n, _)) = c.props.iter().find(|(n, _)| !props.contains(&n.as_str())) {
            bad.push(format!("property {n} is not allowed"));
        }
        // The register map must be this SNVS (no regmap: the parent's, the same).
        if let Some(v) = c.prop("regmap") {
            if v.len() != 4 || be32(v, 0) != phandle {
                bad.push("its regmap is not this SNVS".to_string());
            }
        }
        if kind == "power key" {
            keys += 1;
            if u32_prop(c, "linux,keycode").unwrap_or(KEY_POWER) != KEY_POWER {
                bad.push(format!("linux,keycode is not KEY_POWER ({KEY_POWER})"));
            }
        } else {
            offs += 1;
            let (o, m, v) = (u32_prop(c, "offset"), u32_prop(c, "mask"), u32_prop(c, "value"));
            if (o, m, v) != (Some(SNVS_LPCR), Some(SNVS_POWEROFF_BITS), Some(SNVS_POWEROFF_BITS)) {
                bad.push(format!(
                    "it must set exactly SNVS_LPCR DP_EN|TOP: offset {SNVS_LPCR:#x}, mask and value \
                     {SNVS_POWEROFF_BITS:#x} (has offset {o:#x?}, mask {m:#x?}, value {v:#x?})"
                ));
            }
        }
        if bad.is_empty() {
            r.ok(format!(
                "{tag}: SNVS {kind} {cpath}: {}",
                if kind == "power key" {
                    "KEY_POWER from the ON/OFF button; writes only SNVS_LPCR DP_EN and SNVS_LPSR SPO"
                } else {
                    "sets only SNVS_LPCR DP_EN|TOP (asks the PMIC to turn off; no PMIC register written)"
                }
            ));
            allowed.push(cpath);
        } else {
            r.fail(format!("{tag}: SNVS {kind} {cpath}: {}", bad.join("; ")));
        }
    }
    if keys > 1 || offs > 1 {
        r.fail(format!("{tag}: SNVS {path}: more than one power key or power-off node"));
        allowed.clear();
    }
    allowed
}

/// Parse a Kconfig `.config`: symbol → value, for the lines `CONFIG_X=value` only.
pub fn parse_config(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("CONFIG_"))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn on(cfg: &BTreeMap<String, String>, sym: &str) -> bool {
    matches!(cfg.get(sym).map(String::as_str), Some("y") | Some("m"))
}

/// A symbol matches a pattern: exact, or `PREFIX*`.
fn matches_pat(sym: &str, pat: &str) -> bool {
    match pat.strip_suffix('*') {
        Some(prefix) => sym.starts_with(prefix),
        None => sym == pat,
    }
}

fn check_config(
    r: &mut Report,
    tag: &str,
    cfg: &BTreeMap<String, String>,
    forbidden: &[(&str, &str)],
    required: &[(&str, &str)],
) {
    for (pat, why) in forbidden {
        let hits: Vec<&String> = cfg.keys().filter(|k| matches_pat(k, pat) && on(cfg, k)).collect();
        if hits.is_empty() {
            r.ok(format!("{tag}: CONFIG_{pat} off ({why})"));
        } else {
            for h in hits {
                r.fail(format!("{tag}: CONFIG_{h}={} is forbidden ({why})", cfg[h]));
            }
        }
    }
    for (sym, why) in required {
        if cfg.get(*sym).map(String::as_str) == Some("y") {
            r.ok(format!("{tag}: CONFIG_{sym}=y ({why})"));
        } else {
            r.fail(format!("{tag}: CONFIG_{sym}=y is required ({why})"));
        }
    }
}

/// Kernel options that could write the NAND, the fuses or the PMIC, or expose such a path.
pub const KERNEL_FORBIDDEN: &[(&str, &str)] = &[
    ("USB_ZERO", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_AUDIO", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_ETH", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_NCM", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_GADGETFS", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_FUNCTIONFS", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_MASS_STORAGE", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_GADGET_TARGET", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_MIDI_GADGET", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_PRINTER", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_CDC_COMPOSITE", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_ACM_MS", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_MULTI", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_HID", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_DBGP", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_G_WEBCAM", "a second built-in USB gadget would take the port instead of the serial console"),
    ("USB_RAW_GADGET", "a second built-in USB gadget would take the port instead of the serial console"),
    ("MODULES", "no loadable module can add a driver"),
    ("MTD", "no MTD: no NAND driver, no bad-block-table writes"),
    ("MTD_*", "no MTD driver of any kind"),
    ("NVMEM_IMX_OCOTP", "no fuse access"),
    ("NVMEM_SNVS_LPGPR", "no SNVS general-purpose register writes"),
    ("MMC", "no SD/eMMC"),
    ("MFD_PF1550", "no PMIC driver"),
    ("REGULATOR_PF1550", "no PMIC voltage control"),
    ("CHARGER_PF1550", "no charger register writes"),
    ("REGULATOR_PFUZE100", "no PMIC voltage control"),
    ("CPU_FREQ", "cpufreq changes core voltages"),
    ("DEVMEM", "no /dev/mem: userspace cannot poke the fuse controller"),
    ("I2C_CHARDEV", "no userspace I2C: nothing can write the PMIC"),
    ("SPI_SPIDEV", "no userspace SPI"),
    (
        "DRM_PANEL_ILITEK_IL9322",
        "mainline's ILI9322 driver may write any panel register up to its OTP ones; the G2 uses panel-hp-prime-g2",
    ),
    ("WATCHDOG_NOWAYOUT", "a watchdog once opened could never be stopped"),
    ("SOFT_WATCHDOG", "no software watchdog that could reboot by itself"),
    ("POWER_RESET_SYSCON", "no restart writing a register the device tree names (syscon-reboot)"),
    ("REBOOT_MODE", "no reboot-mode framework: restart writes named by the device tree"),
    ("SYSCON_REBOOT_MODE", "no restart writes named by the device tree"),
    ("NVMEM_REBOOT_MODE", "no restart writes to an NVMEM cell"),
];

/// Kernel options the RAM boot needs.
pub const KERNEL_REQUIRED: &[(&str, &str)] = &[
    ("BLK_DEV_INITRD", "the root filesystem is an initramfs in RAM"),
    ("USB_G_SERIAL", "the console over the USB cable"),
    ("IMX2_WDT", "the i.MX watchdog's restart handler: Restart to HP OS"),
    ("WATCHDOG_HANDLE_BOOT_ENABLED", "a watchdog left running before Linux is fed, never bites"),
    ("PR1SME_REBOOT_USB", "`reboot -s`: the fixed SRC boot-mode override, Restart into USB loading mode"),
    ("KEYBOARD_SNVS_PWRKEY", "the On key: the SNVS ON/OFF button, without a PMIC driver"),
    ("POWER_RESET_SYSCON_POWEROFF", "Off: SNVS_LPCR DP_EN|TOP (without it, `poweroff` halts with the power on)"),
];

/// The System Reset Controller of the i.MX6UL/ULL, where `reboot -s` writes.
pub const SRC_BASE: u32 = 0x020D_8000;

/// The register writes `pr1sme-reboot-usb` may make, exactly as in its source: the boot-mode
/// override for `reboot -s` (GPR9 = serial downloader, GPR10 bit 28, SCR warm-reset enable)
/// and, on any other restart, GPR10 bit 28 cleared.
pub const REBOOT_USB_WRITES: &[&str] = &[
    "writel(BOOT_CFG_SERIAL_DOWNLOADER, src + SRC_GPR9);",
    "writel(v | SRC_GPR10_BMODE, src + SRC_GPR10);",
    "writel(v | SRC_SCR_WARM_RESET_ENABLE, src + SRC_SCR);",
    "writel(v & ~SRC_GPR10_BMODE, src + SRC_GPR10);",
];

/// The constants those writes use, with their only allowed values (U-Boot's `bmode usb` on
/// MX6UL/MX6ULL: GPR9 = `MAKE_CFGVAL(0x20, 0, 0, 0)`, GPR10 bit 28).
pub const REBOOT_USB_DEFINES: &[(&str, &str)] = &[
    ("SRC_BASE", "0x020d8000"),
    ("SRC_SCR", "0x00"),
    ("SRC_SCR_WARM_RESET_ENABLE", "BIT(0)"),
    ("SRC_GPR9", "0x40"),
    ("SRC_GPR10", "0x44"),
    ("SRC_GPR10_BMODE", "BIT(28)"),
    ("BOOT_CFG_SERIAL_DOWNLOADER", "0x00000020"),
];

/// Check the kernel patch adding `pr1sme-reboot-usb` (its added lines): it writes only
/// [`REBOOT_USB_WRITES`] with [`REBOOT_USB_DEFINES`], through no other write primitive, and
/// only to the SRC at [`SRC_BASE`].
pub fn check_reboot_usb_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-reboot-usb";
    let code: Vec<&str> = patch
        .lines()
        .filter_map(|l| l.strip_prefix('+'))
        .filter(|l| !l.starts_with("++"))
        .map(str::trim)
        .filter(|l| !l.starts_with('*') && !l.starts_with("/*") && !l.starts_with("//"))
        .collect();
    let writes: Vec<&str> = code.iter().copied().filter(|l| l.contains("writel(")).collect();
    if writes.is_empty() {
        r.fail(format!("{tag}: no register write found: is this the driver's patch?"));
    }
    for w in &writes {
        if !REBOOT_USB_WRITES.contains(w) {
            r.fail(format!("{tag}: unexpected register write `{w}`"));
        }
    }
    for want in REBOOT_USB_WRITES {
        if !writes.contains(want) {
            r.fail(format!("{tag}: the write `{want}` is missing"));
        }
    }
    for prim in
        ["writel_relaxed", "writew", "writeb", "writeq", "iowrite", "__raw_write", "regmap_", "syscon_", "ioremap("]
    {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: `{l}` uses {prim}: only the listed writel() calls are allowed"));
        }
    }
    for (name, value) in REBOOT_USB_DEFINES {
        let found: Vec<&str> = code
            .iter()
            .filter_map(|l| l.strip_prefix("#define "))
            .filter_map(|l| {
                let mut it = l.split_whitespace();
                (it.next() == Some(*name)).then(|| it.next().unwrap_or(""))
            })
            .collect();
        if found != [*value] {
            r.fail(format!("{tag}: #define {name} must be {value}, found {found:?}"));
        }
    }
    if !code.iter().any(|l| l.contains("res.start != SRC_BASE")) {
        r.fail(format!("{tag}: the driver does not refuse an SRC node at another address"));
    }
    if !code.iter().any(|l| l.contains(r#"!strcmp(cmd, "usb")"#)) {
        r.fail(format!("{tag}: the override is not tied to the restart command \"usb\""));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: writes only SRC_GPR9 = 0x20, SRC_GPR10 bit 28 and SRC_SCR bit 0 (\"usb\"), clears bit 28 otherwise"
        ));
    }
    r
}

/// The panel's OTP registers (programming, status, key): a write could change the panel for
/// good. `panel-hp-prime-g2` must never be able to write them.
pub const PANEL_OTP_REGS: std::ops::RangeInclusive<u8> = 0x42..=0x44;

/// The added C code of a kernel patch: `+` lines, without comments.
fn added_code(patch: &str) -> Vec<&str> {
    patch
        .lines()
        .filter_map(|l| l.strip_prefix('+'))
        .filter(|l| !l.starts_with("++"))
        .map(str::trim)
        .filter(|l| !l.starts_with('*') && !l.starts_with("/*") && !l.starts_with("//"))
        .collect()
}

/// Check the patch adding `panel-hp-prime-g2` (its added lines): the registers it may write
/// are one literal list, `g2_panel_allowed_regs`, without the OTP registers
/// ([`PANEL_OTP_REGS`]) nor anything at or above 0x40; its only bus write is the one in
/// `g2_panel_write`, after the list check; no other SPI or register primitive. Its tuning
/// parameters only feed values: no register number comes from them (the list check refuses
/// any register outside the list anyway).
pub fn check_panel_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "panel-hp-prime-g2";
    let code = added_code(patch);
    let Some(start) = code.iter().position(|l| l.starts_with("static const u8 g2_panel_allowed_regs[] = {")) else {
        r.fail(format!("{tag}: no g2_panel_allowed_regs list found: is this the panel's patch?"));
        return r;
    };
    let mut regs = Vec::new();
    let mut closed = false;
    for l in &code[start + 1..] {
        if *l == "};" {
            closed = true;
            break;
        }
        // Drop a trailing comment, then every entry must be a hex literal.
        let body = l.split("/*").next().unwrap_or("");
        for item in body.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            match item.strip_prefix("0x").and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => regs.push(v),
                None => r.fail(format!("{tag}: allowed register `{item}` is not a hex literal")),
            }
        }
    }
    if !closed || regs.is_empty() {
        r.fail(format!("{tag}: the g2_panel_allowed_regs list is empty or not closed"));
    }
    for v in &regs {
        if PANEL_OTP_REGS.contains(v) {
            r.fail(format!("{tag}: register 0x{v:02x} is an OTP register: never writable"));
        } else if *v >= 0x40 {
            r.fail(format!("{tag}: register 0x{v:02x} is at or above 0x40, next to the OTP registers"));
        }
    }
    if !code.iter().any(|l| l.contains("if (g2_panel_allowed_regs[i] == reg)")) {
        r.fail(format!("{tag}: g2_panel_allowed() does not compare with g2_panel_allowed_regs"));
    }
    if !code.iter().any(|l| l.contains("if (WARN_ON(!g2_panel_allowed(reg)))")) {
        r.fail(format!("{tag}: g2_panel_write() does not refuse a register outside the list"));
    }
    let writes = code.iter().filter(|l| l.contains("spi_write(")).count();
    if writes != 1 || !code.contains(&"return spi_write(g2->spi, buf, sizeof(buf));") {
        r.fail(format!("{tag}: expected exactly one bus write, g2_panel_write's, found {writes}"));
    }
    for prim in
        ["spi_sync", "spi_async", "spi_write_then_read", "spi_w8r8", "spi_w8r16", "regmap_", "writel", "ioremap"]
    {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: `{l}` uses {prim}: only g2_panel_write() may reach the panel"));
        }
    }
    if r.is_ok() {
        let list: Vec<String> = regs.iter().map(|v| format!("0x{v:02x}")).collect();
        r.ok(format!("{tag}: writes only registers {} (never the OTP 0x42-0x44)", list.join(" ")));
    }
    r
}

/// Check the mxsfb serial-RGB patch (its added lines): its tuning parameters are only the
/// `serial_*` ones, and every register it writes is the LCDIF's own (`mxsfb->base + ...`),
/// through no other primitive.
pub fn check_mxsfb_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "mxsfb serial RGB";
    let code = added_code(patch);
    let params: Vec<&str> = code
        .iter()
        .filter_map(|l| l.strip_prefix("module_param("))
        .map(|l| l.split(',').next().unwrap_or("").trim())
        .collect();
    if params.is_empty() {
        r.fail(format!("{tag}: no tuning parameter found: is this the mxsfb patch?"));
    }
    for p in &params {
        if !p.starts_with("serial_") {
            r.fail(format!("{tag}: parameter `{p}` is not a serial_* timing parameter"));
        }
    }
    if code.iter().any(|l| l.contains("module_param_")) {
        r.fail(format!("{tag}: only plain module_param() timing values are allowed"));
    }
    // Every write statement an added line starts (read on to its `;` in the patched file:
    // added and context lines) targets the LCDIF: `mxsfb->base + ...`.
    let post: Vec<(bool, &str)> = patch
        .lines()
        .filter(|l| !l.starts_with("+++"))
        .filter_map(|l| l.strip_prefix('+').map(|t| (true, t)).or_else(|| l.strip_prefix(' ').map(|t| (false, t))))
        .collect();
    let mut writes = 0;
    for (i, (added, l)) in post.iter().enumerate() {
        if !added || !l.contains("writel(") {
            continue;
        }
        writes += 1;
        let mut stmt = String::new();
        for (_, t) in &post[i..] {
            stmt.push_str(t.trim());
            stmt.push(' ');
            if t.trim_end().ends_with(';') {
                break;
            }
        }
        if !stmt.contains("mxsfb->base + ") {
            r.fail(format!("{tag}: `{}` does not write an LCDIF register", stmt.trim()));
        }
    }
    if writes == 0 {
        r.fail(format!("{tag}: no register write found: is this the mxsfb patch?"));
    }
    for prim in ["writel_relaxed", "writew", "writeb", "iowrite", "__raw_write", "regmap_", "syscon_", "ioremap"] {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: `{l}` uses {prim}"));
        }
    }
    if r.is_ok() {
        r.ok(format!("{tag}: tuning parameters {} change only LCDIF registers", params.join(", ")));
    }
    r
}

/// Check the kernel `.config`.
pub fn check_kernel_config(text: &str) -> Report {
    let mut r = Report::default();
    let cfg = parse_config(text);
    if cfg.get("ARM").map(String::as_str) != Some("y") || !cfg.contains_key("SOC_IMX6UL") {
        r.fail("linux.config: not an i.MX6UL/ULL ARM kernel configuration".to_string());
    }
    check_config(&mut r, "linux.config", &cfg, KERNEL_FORBIDDEN, KERNEL_REQUIRED);
    // Not a y/n option: 0 means fed until userspace opens it, however long that takes.
    match cfg.get("WATCHDOG_OPEN_TIMEOUT").map(String::as_str) {
        Some("0") | None => {
            r.ok("linux.config: CONFIG_WATCHDOG_OPEN_TIMEOUT=0 (Linux feeds a running watchdog forever)")
        }
        Some(v) => r.fail(format!(
            "linux.config: CONFIG_WATCHDOG_OPEN_TIMEOUT={v}: Linux would stop feeding a running watchdog after {v} s \
             and it would reset the calculator (must be 0)"
        )),
    }
    r
}

/// U-Boot options (and command families) that write storage, fuses, the PMIC or the
/// environment, or that would let a host flash the calculator.
pub const UBOOT_FORBIDDEN: &[(&str, &str)] = &[
    ("CMD_NAND*", "NAND commands"),
    ("NAND*", "NAND drivers"),
    ("MTD*", "MTD drivers"),
    ("CMD_MTD*", "MTD commands"),
    ("CMD_UBI*", "UBI commands"),
    ("CMD_SF*", "SPI flash commands"),
    ("SPI_FLASH*", "SPI flash drivers"),
    ("CMD_MMC*", "SD/eMMC commands"),
    ("MMC", "SD/eMMC drivers"),
    ("DM_MMC", "SD/eMMC drivers"),
    ("CMD_FUSE*", "fuse commands (OCOTP writes are irreversible)"),
    ("CMD_BMODE", "boot-mode override writes"),
    ("CMD_DFU", "DFU"),
    ("DFU*", "DFU"),
    ("CMD_FASTBOOT", "fastboot"),
    ("FASTBOOT*", "fastboot"),
    ("USB_FUNCTION_FASTBOOT", "fastboot"),
    ("USB_FUNCTION_SDP", "U-Boot SDP downloads"),
    ("CMD_USB_SDP", "U-Boot SDP downloads"),
    ("USB_FUNCTION_MASS_STORAGE", "USB mass storage"),
    ("CMD_USB_MASS_STORAGE", "USB mass storage"),
    ("USB_FUNCTION_THOR", "Thor downloads"),
    ("CMD_SAVEENV", "saving the environment"),
    ("CMD_ERASEENV", "erasing the environment"),
    ("ENV_IS_IN_*", "the environment must live in RAM only"),
    ("CMD_PMIC", "PMIC commands"),
    ("CMD_REGULATOR", "regulator commands"),
    ("CMD_GPIO", "GPIO writes"),
    ("CMD_GPT", "partition-table writes"),
    ("CMD_EEPROM", "EEPROM writes"),
    ("CMD_SPI", "raw SPI transfers"),
    ("CMD_EXT4_WRITE", "filesystem writes"),
    ("FAT_WRITE", "filesystem writes"),
    ("WATCHDOG", "no watchdog started before Linux"),
    ("WATCHDOG_AUTOSTART", "no watchdog started before Linux"),
    ("HW_WATCHDOG", "no watchdog started before Linux"),
    ("IMX_WATCHDOG", "no watchdog started before Linux"),
    ("WDT", "no watchdog started before Linux"),
    ("WDT_*", "no watchdog driver"),
];

/// U-Boot options the RAM boot needs.
pub const UBOOT_REQUIRED: &[(&str, &str)] = &[
    ("TARGET_MX6ULL_PRIME", "the HP Prime G2 board"),
    ("ENV_IS_NOWHERE", "the environment lives in RAM only"),
    ("PRISME_READONLY", "mw, mm, nm, cp and i2c write commands compiled out"),
    ("CMD_BOOTZ", "boots the zImage from RAM"),
];

/// Check U-Boot's `.config`.
pub fn check_uboot_config(text: &str) -> Report {
    let mut r = Report::default();
    let cfg = parse_config(text);
    check_config(&mut r, "u-boot.config", &cfg, UBOOT_FORBIDDEN, UBOOT_REQUIRED);
    r
}

/// Help text of the commands `PRISME_READONLY` compiles out (`mm`, `nm`, `mw`, `cp`,
/// `i2c mm/mw/nm/write`): none may remain in U-Boot's image, so that `help` lists only what the
/// prompt accepts and a build where the patch did not apply (the commands still there, with
/// their help) is caught on the built file, not only in `.config`.
pub const UBOOT_REMOVED_HELP: &[(&str, &str)] = &[
    ("memory modify (auto-incrementing address)", "mm"),
    ("memory modify (constant address)", "nm"),
    ("memory write (fill)", "mw"),
    ("memory copy", "cp"),
    ("i2c mm chip", "i2c mm"),
    ("i2c mw chip", "i2c mw"),
    ("i2c nm chip", "i2c nm"),
    ("write to I2C device", "i2c mm/mw/nm"),
    ("i2c write memaddress", "i2c write"),
    ("to I2C; the -s option", "i2c write"),
];

/// Help text that must be present: `md`'s (a kept command). Without it the search above
/// would prove nothing (help text missing or not stored as plain text).
pub const UBOOT_KEPT_HELP: &str = "memory display";

fn find(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Check U-Boot's image (`u-boot-dtb.imx`) for the help text of compiled-out commands.
pub fn check_uboot_help(img: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "u-boot-dtb.imx";
    if !find(img, UBOOT_KEPT_HELP.as_bytes()) {
        r.fail(format!("{tag}: no \"{UBOOT_KEPT_HELP}\" (md's help): U-Boot's help text not found"));
        return r;
    }
    for (text, cmd) in UBOOT_REMOVED_HELP {
        if find(img, text.as_bytes()) {
            r.fail(format!("{tag}: help text \"{text}\" of the compiled-out {cmd} is present"));
        }
    }
    if r.is_ok() {
        r.ok(format!("{tag}: no help text of mm, nm, mw, cp, i2c mm/mw/nm/write"));
    }
    r
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}
fn be16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
}

/// What the ROM loads: U-Boot's place in RAM, from its i.MX image header (IVT + boot data).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImxImage {
    /// Address of the first byte of the file once loaded.
    pub start: u32,
    /// Bytes the ROM copies.
    pub length: u32,
    /// Entry point.
    pub entry: u32,
}

/// Registers the DCD may write: CCM (clock gates), IOMUXC (DDR pads), MMDC (DRAM controller).
pub const DCD_ALLOWED: &[(u32, u32, &str)] =
    &[(0x020C_4000, 0x020C_8000, "CCM"), (0x020E_0000, 0x020E_4000, "IOMUXC"), (0x021B_0000, 0x021B_4000, "MMDC")];

/// Check `u-boot-dtb.imx`: the IVT, no plugin, and every DCD write.
pub fn check_imx(img: &[u8]) -> (Report, Option<ImxImage>) {
    let mut r = Report::default();
    let tag = "u-boot-dtb.imx";
    // IVT: tag 0xD1, length 0x0020 (big-endian), version 0x40..0x43.
    if img.len() < 0x20 || img[0] != 0xD1 || be16(img, 1) != Some(0x20) || !(0x40..=0x43).contains(&img[3]) {
        r.fail(format!("{tag}: no i.MX IVT at offset 0"));
        return (r, None);
    }
    let entry = le32(img, 4).unwrap_or(0);
    let dcd = le32(img, 12).unwrap_or(0);
    let boot_data = le32(img, 16).unwrap_or(0);
    let self_addr = le32(img, 20).unwrap_or(0);
    let off = |ptr: u32| ptr.checked_sub(self_addr).map(|o| o as usize);
    let Some(bd) = off(boot_data) else {
        r.fail(format!("{tag}: boot data pointer before the IVT"));
        return (r, None);
    };
    let (Some(start), Some(length), Some(plugin)) = (le32(img, bd), le32(img, bd + 4), le32(img, bd + 8)) else {
        r.fail(format!("{tag}: boot data truncated"));
        return (r, None);
    };
    if plugin != 0 {
        r.fail(format!("{tag}: plugin image (code run by the ROM before DRAM): refused"));
    } else {
        r.ok(format!("{tag}: IVT, no plugin; loads {length:#x} bytes at {start:#x}, entry {entry:#x}"));
    }
    let image = ImxImage { start, length, entry };
    if u64::from(start) < u64::from(DRAM_START) || u64::from(start) + u64::from(length) > RELOC_LIMIT {
        r.fail(format!("{tag}: loads outside DRAM below {RELOC_LIMIT:#x}"));
    }
    if dcd == 0 {
        r.fail(format!("{tag}: no DCD: the DRAM would not be set up"));
        return (r, Some(image));
    }
    let Some(d) = off(dcd) else {
        r.fail(format!("{tag}: DCD pointer before the IVT"));
        return (r, Some(image));
    };
    if img.get(d) != Some(&0xD2) {
        r.fail(format!("{tag}: no DCD header at {dcd:#x}"));
        return (r, Some(image));
    }
    let dlen = be16(img, d + 1).unwrap_or(0) as usize;
    let end = d + dlen;
    if dlen < 4 || end > img.len() {
        r.fail(format!("{tag}: DCD length {dlen} out of range"));
        return (r, Some(image));
    }
    let mut p = d + 4;
    let mut writes = 0;
    let mut bad = 0;
    while p < end {
        let ctag = img[p];
        let clen = be16(img, p + 1).unwrap_or(0) as usize;
        if clen < 4 || p + clen > end {
            r.fail(format!("{tag}: DCD command at +{:#x} has a bad length", p - d));
            return (r, Some(image));
        }
        match ctag {
            0xCC => {
                let mut q = p + 4;
                while q + 8 <= p + clen {
                    let addr = be32(img, q).unwrap_or(0);
                    writes += 1;
                    if !DCD_ALLOWED.iter().any(|&(lo, hi, _)| (lo..hi).contains(&addr)) {
                        bad += 1;
                        r.fail(format!("{tag}: DCD writes {addr:#010x}, outside CCM/IOMUXC/MMDC"));
                    }
                    q += 8;
                }
            }
            0xCF | 0xC0 => {} // check (poll a register) and NOP: no write
            t => {
                bad += 1;
                r.fail(format!("{tag}: DCD command {t:#04x} refused (only write, check and NOP)"));
            }
        }
        p += clen;
    }
    if bad == 0 {
        r.ok(format!("{tag}: DCD makes {writes} register writes, all in CCM, IOMUXC or MMDC"));
    }
    (r, Some(image))
}

/// CRC-32 (IEEE 802.3), as in U-Boot's image headers.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Check `rootfs.cpio.uboot`: a legacy U-Boot image of type ramdisk, for ARM, whose data CRC
/// matches (bootz checks it again on the calculator).
pub fn check_ramdisk(img: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs.cpio.uboot";
    if img.len() < 64 || be32(img, 0) != Some(0x2705_1956) {
        r.fail(format!("{tag}: not a U-Boot image"));
        return r;
    }
    let size = be32(img, 12).unwrap_or(0) as usize;
    let dcrc = be32(img, 24).unwrap_or(0);
    let (arch, kind) = (img[29], img[30]);
    if arch != 2 || kind != 3 {
        r.fail(format!("{tag}: arch {arch}, type {kind}: expected ARM (2) ramdisk (3)"));
    }
    if 64 + size != img.len() {
        r.fail(format!("{tag}: header says {size} bytes of data, file has {}", img.len() - 64));
        return r;
    }
    if crc32(&img[64..]) != dcrc {
        r.fail(format!("{tag}: data CRC32 does not match the header"));
    } else {
        r.ok(format!("{tag}: ARM ramdisk, {size} bytes, CRC32 {dcrc:#010x} matches"));
    }
    r
}

/// Check `zImage`: the ARM zImage magic, and the size budget.
pub fn check_zimage(img: &[u8]) -> Report {
    let mut r = Report::default();
    if le32(img, 0x24) != Some(0x016F_2818) {
        r.fail("zImage: no ARM zImage magic at 0x24".to_string());
    } else if img.len() > ZIMAGE_MAX {
        r.fail(format!("zImage: {} bytes, over the {ZIMAGE_MAX}-byte budget", img.len()));
    } else {
        r.ok(format!("zImage: {} bytes (budget {ZIMAGE_MAX})", img.len()));
    }
    r
}

/// One `SDP:` command of the uuu script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sdp {
    /// `SDP: boot -f FILE -nojump`: the ROM runs the DCD and loads FILE; no jump yet.
    Boot(String),
    /// `SDP: write -f FILE -addr ADDR`: FILE copied into RAM at ADDR.
    Write(String, u32),
    /// `SDP: jump -f FILE -ivt`: start the image loaded by `boot`.
    Jump(String),
}

/// Words that never belong in a RAM-only script (on a non-comment line, any case).
pub const UUU_FORBIDDEN_WORDS: &[&str] = &[
    "fb:",
    "fbk:",
    "fastboot",
    "ucmd",
    "acmd",
    "flash",
    "nand",
    "fuse",
    "otp",
    "burn",
    "erase",
    "mmc",
    "emmc",
    "mtd",
    "ubi",
    "kobs",
    "qspi",
    "spinor",
    "nor:",
    "bmode",
    "sdpu:",
    "sdpv:",
    "sdps:",
    "_flash",
    "-scanterm",
    "-dcdaddr",
];

/// Parse and check a uuu script: only RAM loads and the jump.
pub fn parse_uuu(text: &str) -> (Report, Vec<Sdp>) {
    let mut r = Report::default();
    let mut cmds = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(w) = UUU_FORBIDDEN_WORDS.iter().find(|w| lower.contains(*w)) {
            r.fail(format!("ramboot.uu line {n}: \"{line}\": forbidden word {w:?}"));
            continue;
        }
        if lower.starts_with("uuu_version ") {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let parsed = match words.as_slice() {
            ["SDP:", "boot", "-f", f, "-nojump"] => Some(Sdp::Boot(f.to_string())),
            ["SDP:", "write", "-f", f, "-addr", a] => parse_addr(a).map(|a| Sdp::Write(f.to_string(), a)),
            ["SDP:", "jump", "-f", f, "-ivt"] => Some(Sdp::Jump(f.to_string())),
            _ => None,
        };
        match parsed {
            Some(c) => cmds.push(c),
            None => r.fail(format!(
                "ramboot.uu line {n}: \"{line}\": not one of the allowed RAM-only commands \
                 (SDP: boot -f F -nojump | SDP: write -f F -addr A | SDP: jump -f F -ivt)"
            )),
        }
    }
    let boots: Vec<&String> = cmds.iter().filter_map(|c| if let Sdp::Boot(f) = c { Some(f) } else { None }).collect();
    let jumps: Vec<&String> = cmds.iter().filter_map(|c| if let Sdp::Jump(f) = c { Some(f) } else { None }).collect();
    if boots.len() != 1 || jumps.len() != 1 || boots[0] != jumps[0] {
        r.fail("ramboot.uu: needs exactly one SDP: boot and one SDP: jump, of the same file".to_string());
    } else if !matches!(cmds.first(), Some(Sdp::Boot(_))) || !matches!(cmds.last(), Some(Sdp::Jump(_))) {
        r.fail("ramboot.uu: must start with SDP: boot and end with SDP: jump".to_string());
    } else {
        r.ok(format!("ramboot.uu: {} commands, all RAM loads (SDP boot, write, jump)", cmds.len()));
    }
    (r, cmds)
}

fn parse_addr(s: &str) -> Option<u32> {
    let h = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    u32::from_str_radix(h, 16).ok()
}

/// Read `name=0x...` from U-Boot's built-in environment (a NUL-separated text in the image).
pub fn uboot_env_addr(img: &[u8], name: &str) -> Option<u32> {
    let key = format!("{name}=");
    img.split(|&b| b == 0).find_map(|s| {
        let s = std::str::from_utf8(s).ok()?;
        parse_addr(s.strip_prefix(&key)?.trim())
    })
}

/// The U-Boot environment variable a loaded file must sit at.
fn env_var_for(file: &str) -> Option<&'static str> {
    if file.ends_with("zImage") {
        Some("kernel_addr_r")
    } else if file.ends_with(".dtb") {
        Some("fdt_addr_r")
    } else if file.ends_with(".uboot") {
        Some("ramdisk_addr_r")
    } else {
        None
    }
}

/// Check the RAM layout: every write inside DRAM, below the relocation area, no overlap with
/// U-Boot or with another write, at the address U-Boot's environment uses.
pub fn check_layout(cmds: &[Sdp], sizes: &BTreeMap<String, u64>, uboot: Option<ImxImage>, uboot_img: &[u8]) -> Report {
    let mut r = Report::default();
    let mut regions: Vec<(u64, u64, String)> = Vec::new();
    if let Some(u) = uboot {
        regions.push((u64::from(u.start), u64::from(u.start) + u64::from(u.length), "U-Boot".into()));
    }
    for c in cmds {
        let Sdp::Write(f, a) = c else { continue };
        let Some(&size) = sizes.get(f) else {
            r.fail(format!("ramboot.uu: {f} is not in the kit"));
            continue;
        };
        let (lo, hi) = (u64::from(*a), u64::from(*a) + size);
        if lo < u64::from(DRAM_START) || hi > RELOC_LIMIT {
            r.fail(format!("ramboot.uu: {f} at {lo:#x}..{hi:#x} is outside DRAM below {RELOC_LIMIT:#x}"));
        }
        for (plo, phi, pn) in &regions {
            if lo < *phi && *plo < hi {
                r.fail(format!("ramboot.uu: {f} at {lo:#x}..{hi:#x} overlaps {pn} at {plo:#x}..{phi:#x}"));
            }
        }
        match env_var_for(f) {
            Some(var) => match uboot_env_addr(uboot_img, var) {
                Some(e) if e == *a => r.ok(format!("ramboot.uu: {f} at {a:#x} = U-Boot's {var}")),
                Some(e) => r.fail(format!("ramboot.uu: {f} at {a:#x} but U-Boot's {var} is {e:#x}")),
                None => r.fail(format!("ramboot.uu: U-Boot's environment has no {var}")),
            },
            None => r.fail(format!("ramboot.uu: {f}: unknown kind of file")),
        }
        regions.push((lo, hi, f.clone()));
    }
    if r.is_ok() {
        r.ok(format!("ramboot.uu: {} loads in DRAM, no overlap, below {RELOC_LIMIT:#x}", regions.len()));
    }
    r
}

/// The files of a kit.
pub const KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    "imx6ull-hp-prime-g2.dtb",
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
];

/// Check a whole kit directory.
pub fn check_kit(dir: &Path) -> Report {
    let mut r = Report::default();
    let mut data: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for f in KIT_FILES {
        match fs::read(dir.join(f)) {
            Ok(b) => {
                data.insert((*f).to_string(), b);
            }
            Err(e) => r.fail(format!("{f}: cannot read: {e}")),
        }
    }
    if !r.is_ok() {
        return r;
    }
    let text = |f: &str| String::from_utf8_lossy(&data[f]).into_owned();
    r.merge(check_dtb(&data["imx6ull-hp-prime-g2.dtb"], Dtb::Linux));
    r.merge(check_dtb(&data["u-boot.dtb"], Dtb::UBoot));
    r.merge(check_kernel_config(&text("linux.config")));
    r.merge(check_uboot_config(&text("u-boot.config")));
    let (imx, uboot) = check_imx(&data["u-boot-dtb.imx"]);
    r.merge(imx);
    r.merge(check_uboot_help(&data["u-boot-dtb.imx"]));
    r.merge(check_zimage(&data["zImage"]));
    r.merge(check_ramdisk(&data["rootfs.cpio.uboot"]));
    let (uuu, cmds) = parse_uuu(&text("ramboot.uu"));
    r.merge(uuu);
    for c in &cmds {
        let f = match c {
            Sdp::Boot(f) | Sdp::Jump(f) | Sdp::Write(f, _) => f,
        };
        if !KIT_FILES.contains(&f.as_str()) || f.ends_with(".config") || f == "ramboot.uu" {
            r.fail(format!("ramboot.uu: loads {f}, which is not a kit image"));
        }
    }
    if let Some(Sdp::Boot(f)) = cmds.first() {
        if f != "u-boot-dtb.imx" {
            r.fail(format!("ramboot.uu: boots {f}, expected u-boot-dtb.imx"));
        }
    }
    let sizes = data.iter().map(|(k, v)| (k.clone(), v.len() as u64)).collect();
    r.merge(check_layout(&cmds, &sizes, uboot, &data["u-boot-dtb.imx"]));
    r
}
