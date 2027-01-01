//! Safety check of the HP Prime G2 RAM-boot kit (`tools/g2/ramboot`, milestone 1) and of the
//! read-only NAND backup kit (`tools/g2/backup`, below).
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
//! | `imx6ull-hp-prime-g2.dtb` (Linux), `u-boot.dtb` | the NAND controller (`gpmi`) exists and is disabled; no enabled node has `nand-on-flash-bbt`; no enabled SD/eMMC, QSPI or SPI-NOR controller; no enabled PF1550 PMIC node but Linux's charger driver (`pr1sme,pf1550-charger`: on I2C1 at 0x08, its `usb-phy`, no other property, no child); Linux: the OCOTP (fuse) node disabled; on an SPI bus, only the G2 panel (`hp,prime-g2-panel`); a watchdog (`fsl,imx21-wdt`) enabled for the restart, none with `fsl,ext-reset-output`; exactly one SRC (`fsl,imx6ul-src`), at `0x020d8000`, not a `syscon`; no `syscon-reboot` or `*reboot-mode` node; Linux: no power key or power-off node but the SNVS's own (at `0x020cc000`): `snvs-powerkey` (`KEY_POWER`, no `power-off-time-sec`) and `syscon-poweroff` setting exactly `SNVS_LPCR` DP_EN\|TOP (offset `0x38`, mask and value `0x60`); Linux: an enabled keypad (`fsl,imx21-kpp`) carries the G2 scan timing, inside bounds ([`keypad_timing_problems`]) |
//! | `linux.config` | no modules, no MTD at all, no OCOTP nvmem, no MMC, no PF1550 drivers (mainline's MFD, regulator and charger), the Pr1sme charger driver (`CHARGER_PR1SME_PF1550`, its writes pinned), no cpufreq, no `/dev/mem`, no I2C or SPI userspace access, not mainline's ILI9322 panel driver; an initramfs and the USB serial gadget; the i.MX watchdog driver (restart), a watchdog left running before Linux fed until userspace takes it, forever (`WATCHDOG_OPEN_TIMEOUT=0`), no `WATCHDOG_NOWAYOUT`; `pr1sme-reboot-usb` (`reboot -s`), no `syscon-reboot` and no reboot-mode framework; the SNVS power key and the syscon power-off (On and Off) |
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
//! **Charging.** U-Boot turns the PF1550's charger on ([`check_uboot_pmic`]); Linux sets the charge
//! current for the source: the one PMIC node a Linux tree may enable is [`PF1550_CHARGER`] (I2C1,
//! 0x08, its `usb-phy`, nothing else), its driver must be built, and [`check_charger_patch`] holds
//! the driver to reads of [`PF1550_CHARGER_REGS`] and writes of [`PF1550_CHARGER_WRITES`] under
//! [`PF1550_CHARGER_RULES`] (a repository test runs it on the shipped patch).
//!
//! **On and Off.** The G2's On key is the SNVS ON/OFF button (no PMIC driver that writes: no
//! PF1550 on-key), and Off is the SNVS power-off request. Only the SNVS's own two nodes may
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
//! **The keypad's scan timing.** Mainline `imx_keypad` scans on a jiffies timer (10 ms at
//! HZ=100) and accepts a state after 3 identical scans: fast taps on the G2 were lost. The G2
//! patch (`patches/0003`) scans from a high-resolution timer with the timing from the device
//! tree; the Linux trees must set it, inside [`KEYPAD_SCAN_PERIOD_US`], [`KEYPAD_STABLE_SCANS`],
//! [`KEYPAD_HELD_PERIOD_US`] and a debounce time inside [`KEYPAD_DEBOUNCE_US`];
//! [`check_keypad_patch`] holds the patch to that file and those bounds, with no register write
//! added (a repository test runs it on the shipped patch), and `check.sh` finds the
//! properties' names in the kit's kernel.
//!
//! | `u-boot-dtb.imx` | an i.MX IVT without plugin; its DCD (run by the ROM) writes only the clock, pin and DRAM controllers; no help text of a command `PRISME_READONLY` compiles out |
//! | `ramboot.uu` | only `SDP: boot -nojump`, `SDP: write -addr` and `SDP: jump -ivt` lines (no `FB:`, `ucmd`, flash, NAND, fuse, burn, erase…); every write inside DRAM, below U-Boot's relocation area, overlapping neither U-Boot nor another write, at the address U-Boot's environment boots from |
//! | `zImage`, `rootfs.cpio.uboot` | a zImage within the size budget; a U-Boot ramdisk image whose CRC32 matches |
//!
//! **The NAND backup kit** (`tools/g2/backup`, [`Kind::Backup`]: the kit holding
//! `imx6ull-hp-prime-g2-backup.dtb` instead of `imx6ull-hp-prime-g2.dtb`) reads the NAND and
//! writes nothing. Every rule above holds for it, except "no NAND" and "no MTD", replaced by:
//!
//! | File | Rules |
//! |---|---|
//! | `imx6ull-hp-prime-g2-backup.dtb` | exactly one NAND controller, enabled: the GPMI at `0x01806000`, whose only child is one `fixed-partitions` node with one partition, `reg = <0 0x20000000>`, `read-only` ([`check_backup_nand`]); no `nand-on-flash-bbt` anywhere. U-Boot's tree: NAND disabled, as before |
//! | `linux.config` | `MTD` (with its character device), `MTD_OF_PARTS`, `MTD_RAW_NAND`, `MTD_NAND_GPMI_NAND`, `MXS_DMA`, `PR1SME_NAND_READONLY`; no other MTD option than [`BACKUP_MTD_ALLOWED`]; none of [`BACKUP_KERNEL_FORBIDDEN`] (UBI, UBIFS, JFFS2, mtdblock, MTD tests, oops/pstore, nandsim, command-line partitions, partitioned master) |
//! | `nand-readonly.patch` | the kernel patch, as text ([`check_nand_readonly_patch`]): each write, erase, lock and bad-block path returns `-EROFS` first, only [`READONLY_OPCODES`] reach the chip and no data is sent, timing mode 0, the write-protect pin never released, raw reads as stored, no write added (`build.sh` checks the same guards in the built kernel's source) |
//! | `busybox.config`, the root filesystem | no MTD/UBI writing applet ([`check_busybox_config`]); the unpacked cpio ([`check_backup_rootfs`]): no file or applet named as a NAND writing tool, no module, `pr1sme-nanddump` started on `ttyGS1` |
//! | `ramboot.uu` | as above, loading `imx6ull-hp-prime-g2-backup.dtb` |
//!
//! The reader's MTD code itself (`tools/g2/backup/src/mtd.rs`) is held to read-only ioctls by a
//! repository test ([`check_nanddump_source`]).
//!
//! **The NAND restore kit** ([`Kind::Restore`], phase 3) writes block 3 alone; **the NAND install
//! kit** ([`Kind::Install`], phase 4a, the kit holding `imx6ull-hp-prime-g2-install.dtb`) writes
//! blocks 0..3 alone: its tree adds one writeable partition of blocks 0..3
//! ([`check_install_nand`]), its kernel has the window 0..3 ([`INSTALL_WINDOW_VALUES`]) from the
//! restore kit's patch plus a second one that changes only the window's bounds
//! ([`check_nand_install_patch`]), its root filesystem `pr1sme-nandinstall` alone
//! ([`check_install_rootfs`]). The restore kit keeps 3..3 and refuses every install part; the
//! backup and RAM-boot kits refuse both. Repository tests hold the install tool's MTD code
//! ([`check_nandinstall_source`]) and the NAND chain-loader's hardware writes
//! ([`check_loader_source`]; its boot menu's panel and SNVS writes, phase 4b:
//! [`check_loader_display`]) to their rules; U-Boot's board code its PMIC writes, the panel's
//! LDO1 to 3.3 V and the charger's mode to charge ([`check_uboot_pmic`], the owner's exceptions
//! of 2026-12-31 and 2027-01-01).
//!
//! **Every NAND kit** (backup, restore, install, HP restore, Pr1sme install) runs a long job
//! driven from the computer while nobody touches the calculator, so its root filesystem must turn
//! pr1sme's idle power-off off ([`check_no_idle_poweroff`]): `/etc/default/pr1sme-kit` sets
//! `PRISME_IDLE_OFF=0` and the inhibit file, read by `pr1sme-session` after the board's defaults,
//! and `/etc/inittab` creates [`IDLE_INHIBIT`]. The RAM-boot kit keeps its 15-minute power-off.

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
    /// The NAND backup kit's kernel tree: as [`Dtb::Linux`], but the NAND controller enabled,
    /// read-only ([`check_backup_nand`]).
    LinuxBackup,
    /// The NAND restore kit's kernel tree (phase 3): as [`Dtb::LinuxBackup`], plus one writeable
    /// partition, block 3 alone ([`check_restore_nand`]).
    LinuxRestore,
    /// The NAND install kit's kernel tree (phase 4a): as [`Dtb::LinuxBackup`], plus one writeable
    /// partition, blocks 0..3 ([`check_install_nand`]).
    LinuxInstall,
    /// The HP restore kit's kernel tree: as [`Dtb::LinuxBackup`], plus one writeable partition,
    /// blocks 4..4095 ([`check_hprestore_nand`]).
    LinuxHpRestore,
    /// The Pr1sme install kit's kernel tree: as [`Dtb::LinuxBackup`], plus one writeable partition,
    /// blocks 12..4095 ([`check_osinstall_nand`]).
    LinuxOsInstall,
    /// The G2 kit's NAND boot tree (in the NAND image only): as [`Dtb::Linux`], but the NAND
    /// controller enabled with one partition, blocks 512..4095, writeable ([`check_storage_nand`]).
    LinuxStorage,
}

fn any_contains(list: &[String], needles: &[&str]) -> bool {
    list.iter().any(|c| needles.iter().any(|n| c.contains(n)))
}

/// The G2 panel's compatible (panel-hp-prime-g2: a fixed list of register writes, never the
/// ILI9322's OTP registers). The only device allowed on an SPI bus.
pub const G2_PANEL: &str = "hp,prime-g2-panel";

/// The PF1550 charger driver's compatible (`pr1sme-pf1550-charger`, kernel patch `0004`): the only
/// PMIC node a Linux tree may enable.
pub const PF1550_CHARGER: &str = "pr1sme,pf1550-charger";

/// The charger node: on I2C1 (`0x021a0000`) at the PF1550's address 0x08, with its `usb-phy`
/// (one phandle: the USB PHY whose charger detection sets the input limit), nothing else (no
/// interrupt, no regulator, no setting for the driver to write), no child.
fn check_charger_node(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let mut bad = Vec::new();
    if !path.contains("/i2c@21a0000/") {
        bad.push("not on I2C1 (i2c@21a0000)".to_string());
    }
    if node.prop("reg") != Some(&[0, 0, 0, 8][..]) {
        bad.push("reg is not <0x08>".to_string());
    }
    if node.prop("usb-phy").map(<[u8]>::len) != Some(4) {
        bad.push("no usb-phy (one phandle)".to_string());
    }
    for (name, _) in &node.props {
        if !matches!(name.as_str(), "compatible" | "reg" | "status" | "phandle" | "usb-phy") {
            bad.push(format!("has {name}"));
        }
    }
    if !node.children.is_empty() {
        bad.push("has child nodes".to_string());
    }
    if bad.is_empty() {
        r.ok(format!("{tag}: {path}: the PF1550 charger ({PF1550_CHARGER}, its usb-phy), nothing else of the PMIC"));
    } else {
        r.fail(format!("{tag}: {path} ({PF1550_CHARGER}): {}", bad.join(", ")));
    }
}

/// Check a device tree blob.
pub fn check_dtb(blob: &[u8], which: Dtb) -> Report {
    let mut r = Report::default();
    let tag = match which {
        Dtb::Linux => "Linux DTB",
        Dtb::UBoot => "U-Boot DTB",
        Dtb::LinuxBackup => "Linux DTB (backup)",
        Dtb::LinuxRestore => "Linux DTB (restore)",
        Dtb::LinuxInstall => "Linux DTB (install)",
        Dtb::LinuxHpRestore => "Linux DTB (HP restore)",
        Dtb::LinuxOsInstall => "Linux DTB (Pr1sme install)",
        Dtb::LinuxStorage => "Linux DTB (NAND boot, storage)",
    };
    let nand_kit = matches!(
        which,
        Dtb::LinuxBackup
            | Dtb::LinuxRestore
            | Dtb::LinuxInstall
            | Dtb::LinuxHpRestore
            | Dtb::LinuxOsInstall
            | Dtb::LinuxStorage
    );
    let linux = which != Dtb::UBoot;
    let mut nand_enabled = 0;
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
        if linux && enabled && any_contains(&compat, &["poweroff", "power-off", "pwrkey", "onkey"]) {
            power_nodes.push(path.to_string());
        }
        if linux && enabled && compat.iter().any(|c| c == "fsl,sec-v4.0-mon") {
            power_allowed.extend(check_snvs(&mut r, tag, path, node));
        }
        let is_nand = any_contains(&compat, &["gpmi-nand", "nand-controller"])
            || node.name.starts_with("nand-controller")
            || node.name.starts_with("gpmi");
        if is_nand {
            nand_nodes += 1;
            if nand_kit {
                if enabled {
                    nand_enabled += 1;
                    if which == Dtb::LinuxRestore {
                        check_restore_nand(&mut r, tag, path, node);
                    } else if which == Dtb::LinuxInstall {
                        check_install_nand(&mut r, tag, path, node);
                    } else if which == Dtb::LinuxHpRestore {
                        check_hprestore_nand(&mut r, tag, path, node);
                    } else if which == Dtb::LinuxOsInstall {
                        check_osinstall_nand(&mut r, tag, path, node);
                    } else if which == Dtb::LinuxStorage {
                        check_storage_nand(&mut r, tag, path, node);
                    } else {
                        check_backup_nand(&mut r, tag, path, node);
                    }
                } else {
                    r.fail(format!("{tag}: NAND controller {path} is disabled: the backup kit has nothing to read"));
                }
            } else if enabled {
                r.fail(format!("{tag}: NAND controller {path} is enabled (must be status = \"disabled\")"));
            } else {
                r.ok(format!("{tag}: NAND controller {path} disabled"));
            }
        }
        // The backup and restore kits: not even on a disabled node.
        if (enabled || nand_kit) && node.prop("nand-on-flash-bbt").is_some() {
            r.fail(format!("{tag}: {path} has nand-on-flash-bbt (Linux would write a bad-block table)"));
        }
        if enabled && any_contains(&compat, &["usdhc", "esdhc", "-mmc", "sdhci"]) {
            r.fail(format!("{tag}: SD/eMMC controller {path} is enabled"));
        }
        if enabled && any_contains(&compat, &["qspi", "spi-nor", "jedec,spi-nor", "ecspi-nor"]) {
            r.fail(format!("{tag}: flash controller {path} is enabled"));
        }
        if enabled && any_contains(&compat, &["pf1550", "pfuze"]) {
            if linux && compat == [PF1550_CHARGER] {
                check_charger_node(&mut r, tag, path, node);
            } else {
                r.fail(format!("{tag}: PMIC node {path} ({}) is enabled", compat.join(", ")));
            }
        }
        // An SPI bus carries the G2 panel alone: no spidev, no other device, nothing that
        // could reach a flash or the panel's OTP through another driver.
        if linux && enabled && compat.iter().any(|c| c.contains("spi")) {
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
        if linux && enabled && compat.iter().any(|c| c == "fsl,imx21-kpp") {
            check_keypad(&mut r, tag, path, node);
        }
        if linux && enabled && any_contains(&compat, &["fsl,imx21-wdt"]) {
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
        if linux && enabled && any_contains(&compat, &["syscon-reboot", "reboot-mode"]) {
            r.fail(format!(
                "{tag}: {path} ({}) writes a register the device tree names at restart: only pr1sme-reboot-usb's \
                 fixed boot-mode override is allowed",
                compat.join(", ")
            ));
        }
        // Enabled or not: pr1sme-reboot-usb finds the SRC by its compatible.
        if linux && compat.iter().any(|c| c == "fsl,imx6ul-src") {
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
        if linux && any_contains(&compat, &["ocotp"]) {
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
    if nand_kit && nand_enabled != 1 {
        r.fail(format!("{tag}: {nand_enabled} enabled NAND controllers: the backup kit reads exactly one"));
    }
    if linux && wdog_enabled == 0 {
        r.fail(format!("{tag}: no enabled i.MX watchdog (fsl,imx21-wdt): Linux could not restart into HP OS"));
    }
    if linux && srcs != 1 {
        r.fail(format!(
            "{tag}: {srcs} SRC nodes (fsl,imx6ul-src): exactly one, at {SRC_BASE:#010x}, is needed for `reboot -s`"
        ));
    }
    if linux && !ocotp_seen {
        r.fail(format!("{tag}: no OCOTP node found: is this the i.MX6ULL G2 device tree?"));
    }
    if r.is_ok() {
        if which == Dtb::LinuxBackup {
            r.ok(format!(
                "{tag}: the NAND controller alone, read-only; no flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"
            ));
        } else if which == Dtb::LinuxRestore {
            r.ok(format!(
                "{tag}: the NAND controller alone, read-only but block 3; no flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"
            ));
        } else if which == Dtb::LinuxInstall {
            r.ok(format!(
                "{tag}: the NAND controller alone, read-only but blocks 0..3; no flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"
            ));
        } else if which == Dtb::LinuxHpRestore {
            r.ok(format!(
                "{tag}: the NAND controller alone, read-only but blocks 4..4095; no flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"
            ));
        } else if which == Dtb::LinuxOsInstall {
            r.ok(format!(
                "{tag}: the NAND controller alone, read-only but blocks 12..4095; no flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"
            ));
        } else if which == Dtb::LinuxStorage {
            r.ok(format!(
                "{tag}: the NAND controller alone, blocks 512..4095 only (no device elsewhere); no flash, SD/eMMC or PMIC node, \
                 no nand-on-flash-bbt"
            ));
        } else {
            r.ok(format!("{tag}: no enabled NAND, flash, SD/eMMC or PMIC node, no nand-on-flash-bbt"));
        }
    }
    r
}

/// The NAND of the G2: 512 MiB. The backup kit's one partition covers it all.
pub const NAND_SIZE: u32 = 0x2000_0000;

/// The backup kit's enabled NAND controller: the i.MX GPMI at `0x01806000`, whose only child
/// is a `fixed-partitions` node holding exactly one partition, the whole chip, `read-only`
/// (Linux then registers no writeable device: no partitioned master, no command-line
/// partitions, both refused in the kernel configuration).
pub fn check_backup_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 1 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly one, the whole chip, read-only",
            parts.children.len()
        ));
        return;
    }
    let p = &parts.children[0];
    if p.prop("read-only").is_none() {
        r.fail(format!("{tag}: {path}/partitions/{} is not read-only", p.name));
    }
    let reg = p.prop("reg");
    if reg.map(<[u8]>::len) != Some(8)
        || reg.and_then(|v| be32(v, 0)) != Some(0)
        || reg.and_then(|v| be32(v, 4)) != Some(NAND_SIZE)
    {
        r.fail(format!("{tag}: {path}/partitions/{} must be reg = <0x0 {NAND_SIZE:#x}> (the whole chip)", p.name));
    }
    if !p.children.is_empty() {
        r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with one partition, {}, the whole chip, read-only",
            p.name
        ));
    }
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

/// The keypad's scan timing properties (`board/g2/linux/patches/0003`, `imx_keypad`): the
/// period between two debounce scans, the identical scans that accept a state, the rescan
/// period while a key is held. The bounds are the driver's own clamps.
pub const KEYPAD_SCAN_PERIOD_US: (&str, u32, u32) = ("pr1sme,scan-period-us", 1000, 10000);
/// See [`KEYPAD_SCAN_PERIOD_US`].
pub const KEYPAD_STABLE_SCANS: (&str, u32, u32) = ("pr1sme,stable-scans", 2, 5);
/// See [`KEYPAD_SCAN_PERIOD_US`].
pub const KEYPAD_HELD_PERIOD_US: (&str, u32, u32) = ("pr1sme,held-scan-period-us", 1000, 60000);
/// The debounce time (scan period × stable scans), in µs: long enough to filter contact
/// bounce (at least 4 ms), short enough that a quick tap and the gap between two taps are seen
/// (at most the driver's historical 30 ms).
pub const KEYPAD_DEBOUNCE_US: (u32, u32) = (4000, 30000);

/// The problems with a keypad scan timing (each value `None` when the property is absent):
/// every property present, inside its bounds, and the debounce time inside
/// [`KEYPAD_DEBOUNCE_US`]. Empty: the timing is sane.
pub fn keypad_timing_problems(scan: Option<u32>, stable: Option<u32>, held: Option<u32>) -> Vec<String> {
    let mut bad = Vec::new();
    for ((name, lo, hi), v) in
        [(KEYPAD_SCAN_PERIOD_US, scan), (KEYPAD_STABLE_SCANS, stable), (KEYPAD_HELD_PERIOD_US, held)]
    {
        match v {
            None => bad.push(format!("no {name} (one u32 cell)")),
            Some(v) if v < lo || v > hi => bad.push(format!("{name} = {v}, outside {lo}..={hi}")),
            Some(_) => {}
        }
    }
    if let (Some(p), Some(n)) = (scan, stable) {
        let (lo, hi) = KEYPAD_DEBOUNCE_US;
        let d = u64::from(p) * u64::from(n);
        if d < u64::from(lo) || d > u64::from(hi) {
            bad.push(format!("debounce {d} us (scan period × stable scans), outside {lo}..={hi}"));
        }
    }
    bad
}

/// An enabled i.MX keypad (`fsl,imx21-kpp`) in a Linux tree: the G2's scan timing, every
/// property present and sane ([`keypad_timing_problems`]). Without it the driver falls back to
/// its historical timing, which loses fast taps on the G2.
fn check_keypad(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let u32_prop = |name: &str| node.prop(name).filter(|v| v.len() == 4).and_then(|v| be32(v, 0));
    let (scan, stable, held) =
        (u32_prop(KEYPAD_SCAN_PERIOD_US.0), u32_prop(KEYPAD_STABLE_SCANS.0), u32_prop(KEYPAD_HELD_PERIOD_US.0));
    let bad = keypad_timing_problems(scan, stable, held);
    if bad.is_empty() {
        r.ok(format!(
            "{tag}: keypad {path}: a scan every {} us, {} stable scans, held-key rescan every {} us",
            scan.unwrap_or(0),
            stable.unwrap_or(0),
            held.unwrap_or(0)
        ));
    } else {
        r.fail(format!("{tag}: keypad {path}: {}", bad.join("; ")));
    }
}

/// The added lines of the keypad patch (`board/g2/linux/patches/0003`, `imx_keypad`): it
/// changes `drivers/input/keyboard/imx_keypad.c` alone; it reads the three timing properties
/// with the bounds of [`KEYPAD_SCAN_PERIOD_US`], [`KEYPAD_STABLE_SCANS`] and
/// [`KEYPAD_HELD_PERIOD_US`] as its clamps; it scans from a soft high-resolution timer; it adds
/// no register write nor any way to reach other hardware (the scan and its register accesses are
/// mainline's, unchanged).
pub fn check_keypad_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "imx_keypad scan timing";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ ")).collect();
    if files.is_empty() {
        r.fail(format!("{tag}: no file changed: is this the keypad patch?"));
        return r;
    }
    if let Some(f) = files.iter().find(|f| **f != "b/drivers/input/keyboard/imx_keypad.c") {
        r.fail(format!("{tag}: changes {f}: only drivers/input/keyboard/imx_keypad.c may change"));
    }
    let code = added_code(patch);
    let define = |name: &str| -> Option<u32> {
        code.iter().find_map(|l| {
            let rest = l.strip_prefix("#define ")?.trim_start();
            let v = rest.strip_prefix(name)?;
            if !v.starts_with(char::is_whitespace) {
                return None;
            }
            v.trim().parse().ok()
        })
    };
    for ((prop, lo, hi), macro_) in [
        (KEYPAD_SCAN_PERIOD_US, "IMX_KEYPAD_SCAN_PERIOD"),
        (KEYPAD_STABLE_SCANS, "IMX_KEYPAD_STABLE_SCANS"),
        (KEYPAD_HELD_PERIOD_US, "IMX_KEYPAD_HELD_PERIOD"),
    ] {
        if !code.iter().any(|l| l.contains(&format!("\"{prop}\""))) {
            r.fail(format!("{tag}: {prop} is not read"));
        }
        let unit = if macro_ == "IMX_KEYPAD_STABLE_SCANS" { "" } else { "_US" };
        let (min, max) = (define(&format!("{macro_}_MIN{unit}")), define(&format!("{macro_}_MAX{unit}")));
        if (min, max) != (Some(lo), Some(hi)) {
            r.fail(format!("{tag}: the driver clamps {prop} to {min:?}..={max:?}, the check's bounds are {lo}..={hi}"));
        }
    }
    if !code.iter().any(|l| l.contains("val = clamp(val, min, max);")) {
        r.fail(format!("{tag}: the timing properties are not clamped"));
    }
    if !code.iter().any(|l| l.contains("HRTIMER_MODE_REL_SOFT")) {
        r.fail(format!("{tag}: the scans do not run from a soft (softirq) high-resolution timer"));
    }
    for prim in ["writew", "writel", "writeb", "iowrite", "ioremap", "regmap_"] {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: `{l}` adds {prim}: the patch may change only the scan timing"));
        }
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: imx_keypad.c alone, the three timing properties clamped to the check's bounds, no register write added"
        ));
    }
    r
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
    ("CHARGER_PR1SME_PF1550", "the PF1550 charger: status, and the charge current for the source (pinned writes)"),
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

/// Check the kernel `.config` of the RAM-boot kit.
pub fn check_kernel_config(text: &str) -> Report {
    check_kernel_config_of(text, Kind::RamBoot)
}

/// Check the kernel `.config` of a kit of this kind. The backup kit's: every rule of the
/// RAM-boot kit's but "no MTD"; instead the MTD options on are exactly
/// [`BACKUP_MTD_ALLOWED`], [`BACKUP_KERNEL_FORBIDDEN`] are off and [`BACKUP_KERNEL_REQUIRED`]
/// on (`CONFIG_PR1SME_NAND_READONLY`).
pub fn check_kernel_config_of(text: &str, kind: Kind) -> Report {
    let mut r = Report::default();
    let cfg = parse_config(text);
    if cfg.get("ARM").map(String::as_str) != Some("y") || !cfg.contains_key("SOC_IMX6UL") {
        r.fail("linux.config: not an i.MX6UL/ULL ARM kernel configuration".to_string());
    }
    match kind {
        Kind::RamBoot => check_config(&mut r, "linux.config", &cfg, KERNEL_FORBIDDEN, KERNEL_REQUIRED),
        Kind::Backup => {
            let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
                .iter()
                .copied()
                .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
                .chain(BACKUP_KERNEL_FORBIDDEN.iter().copied())
                .collect();
            let required: Vec<(&str, &str)> =
                KERNEL_REQUIRED.iter().copied().chain(BACKUP_KERNEL_REQUIRED.iter().copied()).collect();
            check_config(&mut r, "linux.config", &cfg, &forbidden, &required);
            let extra: Vec<&String> = cfg
                .keys()
                .filter(|k| k.starts_with("MTD") && on(&cfg, k) && !BACKUP_MTD_ALLOWED.contains(&k.as_str()))
                .collect();
            if extra.is_empty() {
                r.ok(format!("linux.config: the MTD options on are only {}", BACKUP_MTD_ALLOWED.join(", ")));
            }
            for k in extra {
                r.fail(format!(
                    "linux.config: CONFIG_{k}={} is not one of the backup kit's read-only MTD options",
                    cfg[k]
                ));
            }
        }
        Kind::Restore => check_restore_kernel_config(&mut r, &cfg),
        Kind::Install => check_install_kernel_config(&mut r, &cfg),
        Kind::HpRestore => check_hprestore_kernel_config(&mut r, &cfg),
        Kind::OsInstall => check_osinstall_kernel_config(&mut r, &cfg),
        Kind::Storage => check_storage_kernel_config(&mut r, &cfg),
    }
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

/// The MTD options the backup kit may have on: MTD (its character device, read through ioctls,
/// is part of the core), device-tree partitions, the raw NAND core with its ECC framework (and
/// the software Hamming code it selects: a computation), the i.MX GPMI driver, and the CFI
/// geometry defaults that are on whenever MTD is (no CFI driver). Every other `CONFIG_MTD*` (block devices, UBI, tests, oops/pstore writers, other
/// chips, nandsim, command-line partitions, the partitioned master...) is refused.
pub const BACKUP_MTD_ALLOWED: &[&str] = &[
    "MTD",
    "MTD_OF_PARTS",
    "MTD_RAW_NAND",
    "MTD_NAND_CORE",
    "MTD_NAND_ECC",
    "MTD_NAND_ECC_SW_HAMMING",
    "MTD_NAND_GPMI_NAND",
    "MTD_MAP_BANK_WIDTH_1",
    "MTD_MAP_BANK_WIDTH_2",
    "MTD_MAP_BANK_WIDTH_4",
    "MTD_CFI_I1",
    "MTD_CFI_I2",
];

/// Kernel options the backup kit must not have (beyond the RAM-boot kit's list).
pub const BACKUP_KERNEL_FORBIDDEN: &[(&str, &str)] = &[
    ("PR1SME_NAND_WRITE_WINDOW", "the restore kit's write window: never in the read-only backup kit"),
    ("MTD_PARTITIONED_MASTER", "the whole chip registered again beside the read-only partition, writeable"),
    ("MTD_CMDLINE_PARTS", "partitions from the command line would replace the device tree's read-only one"),
    ("MTD_TESTS", "the MTD tests erase and write"),
    ("MTD_NAND_NANDSIM", "a simulated NAND (QEMU test image only)"),
    ("MTD_BLOCK", "no MTD block device"),
    ("MTD_BLOCK_RO", "no MTD block device"),
    ("MTD_OOPS", "mtdoops writes panic logs to flash"),
    ("MTD_PSTORE", "mtdpstore writes to flash"),
    ("MTD_SWAP", "swap on flash"),
    ("MTD_UBI*", "no UBI: it writes (wear levelling, scrubbing)"),
    ("UBIFS_FS", "no UBIFS"),
    ("JFFS2_FS", "no JFFS2: it writes (garbage collection)"),
    ("PSTORE*", "no persistent store"),
    ("FTL", "no flash translation layer"),
    ("NFTL", "no flash translation layer"),
    ("INFTL", "no flash translation layer"),
    ("RFD_FTL", "no flash translation layer"),
    ("SSFDC", "no flash translation layer"),
    ("SM_FTL", "no flash translation layer"),
];

/// Kernel options the backup kit needs.
pub const BACKUP_KERNEL_REQUIRED: &[(&str, &str)] = &[
    ("MTD", "reading the NAND; /dev/mtd0 (mtdchar is part of the MTD core)"),
    ("MTD_OF_PARTS", "the device tree's read-only partition"),
    ("MTD_RAW_NAND", "the raw NAND core"),
    ("MTD_NAND_GPMI_NAND", "the i.MX NAND controller"),
    ("MXS_DMA", "the GPMI's DMA"),
    ("PR1SME_NAND_READONLY", "every write, erase and bad-block mark refused (nand-readonly.patch)"),
];

/// Functions of the read-only patch that must start by refusing: `if
/// (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY)) return -EROFS;` (file, function).
pub const READONLY_GUARDS: &[(&str, &str)] = &[
    ("drivers/mtd/mtdcore.c", "mtd_erase"),
    ("drivers/mtd/mtdcore.c", "mtd_panic_write"),
    ("drivers/mtd/mtdcore.c", "mtd_write_oob"),
    ("drivers/mtd/mtdcore.c", "mtd_write_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_lock_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_erase_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_lock"),
    ("drivers/mtd/mtdcore.c", "mtd_unlock"),
    ("drivers/mtd/mtdcore.c", "mtd_block_markbad"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_do_write_oob"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_markbad_bbm"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_block_markbad_lowlevel"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_do_write_ops"),
    ("drivers/mtd/nand/raw/nand_base.c", "panic_nand_write"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_write_oob"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_erase_nand"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_block_markbad"),
    ("drivers/mtd/nand/raw/nand_bbt.c", "write_bbt"),
    ("drivers/mtd/nand/raw/nand_bbt.c", "nand_update_bbt"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_write_page"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_write_oob"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_write_page_raw"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_block_markbad"),
];

/// The only NAND commands the patched `nand_exec_op()` lets reach the chip: reads, status,
/// identification, parameter page, GET_FEATURES, RESET. No program, erase, SET_FEATURES,
/// lock or OTP command; no data sent to the chip at all.
pub const READONLY_OPCODES: &[&str] = &[
    "NAND_CMD_READ0",
    "NAND_CMD_READSTART",
    "NAND_CMD_READCACHESEQ",
    "NAND_CMD_READCACHEEND",
    "NAND_CMD_RNDOUT",
    "NAND_CMD_RNDOUTSTART",
    "NAND_CMD_STATUS",
    "NAND_CMD_READID",
    "NAND_CMD_PARAM",
    "NAND_CMD_GET_FEATURES",
    "NAND_CMD_RESET",
];

/// One guard found in a patch: an added `if (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY)...)`
/// and the added statement right after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// File (`b/` path without the prefix).
    pub file: String,
    /// Enclosing function.
    pub function: String,
    /// The condition, its lines joined.
    pub condition: String,
    /// The statement it guards.
    pub then: String,
}

/// The function a definition line names: `static int foo(struct x *y,` → `foo`.
fn function_name(line: &str) -> Option<String> {
    let first = line.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') || line.trim_end().ends_with(';') {
        return None;
    }
    let head = line.split('(').next()?;
    if head.len() == line.len() || head.contains('=') {
        return None;
    }
    let name = head.split_whitespace().last()?.trim_start_matches('*');
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| name.to_string())
}

/// Every guard a patch adds, with its file and enclosing function (the last function
/// definition before it in its hunk, or the hunk header's).
pub fn patch_guards(patch: &str) -> Vec<Guard> {
    patch_guards_of(patch, "CONFIG_PR1SME_NAND_READONLY")
}

/// Every `if (...IS_ENABLED(symbol)...)` a patch adds (`!IS_ENABLED` too), with its file,
/// enclosing function and the statement after it.
pub fn patch_guards_of(patch: &str, symbol: &str) -> Vec<Guard> {
    let needle = format!("IS_ENABLED({symbol})");
    let mut out = Vec::new();
    let mut file = String::new();
    let mut func = String::new();
    let lines: Vec<&str> = patch.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if let Some(f) = l.strip_prefix("+++ b/") {
            file = f.to_string();
            func.clear();
        } else if let Some(rest) = l.strip_prefix("@@") {
            func = rest.split("@@").nth(1).map(str::trim).and_then(function_name).unwrap_or_default();
        } else if let Some(body) = l.strip_prefix(' ').or_else(|| l.strip_prefix('+')) {
            if let Some(f) = function_name(body) {
                func = f;
            }
            let t = body.trim();
            if l.starts_with('+') && t.starts_with("if (") && t.contains(&needle) {
                let mut cond = t.to_string();
                let mut j = i + 1;
                while !cond.ends_with(')') && !cond.ends_with('{') && j < lines.len() && lines[j].starts_with('+') {
                    cond.push(' ');
                    cond.push_str(lines[j][1..].trim());
                    j += 1;
                }
                let then = lines.get(j).and_then(|x| x.strip_prefix('+')).map(str::trim).unwrap_or("").to_string();
                out.push(Guard { file: file.clone(), function: func.clone(), condition: cond, then });
            }
        }
        i += 1;
    }
    out
}

/// Check the kernel patch adding `CONFIG_PR1SME_NAND_READONLY` (`nand-readonly.patch` in the
/// backup kit, `board/g2-backup/linux/patches/0001-…` in the repository):
/// - every function of [`READONLY_GUARDS`] starts with the guard returning `-EROFS`;
/// - `nand_exec_op()` refuses (`-EROFS`) any operation [`READONLY_OPCODES`] does not allow,
///   and any data sent to the chip (`NAND_OP_DATA_OUT_INSTR`); `nand_scan_with_ids()` refuses a
///   driver without `->exec_op()`; `nand_setup_interface()` returns at once (no SET_FEATURES);
/// - GPMI: the write-protect pin is never released (`BM_GPMI_CTRL1_DEV_RESET` written only
///   when the option is off), raw reads return the stored bytes;
/// - the option is a plain `bool` without `default y`, and the patch adds no write: no
///   program, erase, SET_FEATURES or bad-block call, no register write but that one.
pub fn check_nand_readonly_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-readonly.patch";
    let guards = patch_guards(patch);
    let plain = "if (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))";
    for (file, func) in READONLY_GUARDS {
        let ok = guards.iter().any(|g| {
            g.file == *file && g.function == *func && g.condition == plain && g.then.starts_with("return -EROFS;")
        });
        if !ok {
            r.fail(format!("{tag}: {file}: {func}() does not start by returning -EROFS"));
        }
    }
    let has = |file: &str, func: &str, cond: &str, then: &str| {
        guards
            .iter()
            .any(|g| g.file == file && g.function == func && g.condition.contains(cond) && g.then.starts_with(then))
    };
    if !has("drivers/mtd/nand/raw/internals.h", "nand_exec_op", "!pr1sme_nand_op_reads_only(op))", "return -EROFS;") {
        r.fail(format!("{tag}: nand_exec_op() does not refuse the operations that are not reads"));
    }
    if !has("drivers/mtd/nand/raw/nand_base.c", "nand_scan_with_ids", "!nand_has_exec_op(chip))", "return -EROFS;") {
        r.fail(format!("{tag}: nand_scan_with_ids() does not refuse a driver without ->exec_op()"));
    }
    if !has("drivers/mtd/nand/raw/nand_base.c", "nand_setup_interface", plain, "return 0;") {
        r.fail(format!("{tag}: nand_setup_interface() does not stay in timing mode 0 (SET_FEATURES)"));
    }
    if !has(
        "drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c",
        "gpmi_ecc_read_page_raw",
        "if (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY)) {",
        "if (buf)",
    ) {
        r.fail(format!("{tag}: gpmi_ecc_read_page_raw() does not return the stored bytes"));
    }
    // The opcode allow-list, exactly; data out refused.
    let code = added_code(patch);
    let start = code.iter().position(|l| l.starts_with("static inline bool pr1sme_nand_op_reads_only("));
    match start {
        None => r.fail(format!("{tag}: no pr1sme_nand_op_reads_only() filter")),
        Some(s) => {
            let body: Vec<&str> = code[s..].iter().copied().take_while(|l| *l != "}").collect();
            let cases: Vec<&str> =
                body.iter().filter_map(|l| l.strip_prefix("case ")).map(|l| l.trim_end_matches(':')).collect();
            if cases != READONLY_OPCODES {
                r.fail(format!(
                    "{tag}: the commands allowed to reach the chip are {cases:?}, expected {READONLY_OPCODES:?}"
                ));
            }
            let w = body
                .windows(2)
                .any(|w| w[0] == "if (instr->type == NAND_OP_DATA_OUT_INSTR)" && w[1] == "return false;");
            if !w {
                r.fail(format!("{tag}: pr1sme_nand_op_reads_only() does not refuse data sent to the chip"));
            }
            if !body.windows(2).any(|w| w[0] == "default:" && w[1] == "return false;") {
                r.fail(format!("{tag}: pr1sme_nand_op_reads_only() does not refuse unknown commands"));
            }
        }
    }
    // GPMI's write-protect pin.
    let dev_reset: Vec<usize> =
        code.iter().enumerate().filter(|(_, l)| l.contains("BM_GPMI_CTRL1_DEV_RESET")).map(|(i, _)| i).collect();
    let wp_ok = dev_reset.len() == 1
        && dev_reset[0] > 0
        && code[dev_reset[0] - 1] == "if (!IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))"
        && patch.lines().any(|l| l == "-\twritel(BM_GPMI_CTRL1_DEV_RESET, r->gpmi_regs + HW_GPMI_CTRL1_SET);");
    if !wp_ok {
        r.fail(format!("{tag}: gpmi_init() may still release the write-protect pin (BM_GPMI_CTRL1_DEV_RESET)"));
    }
    // The option.
    let kconfig: Vec<&str> =
        patch.lines().skip_while(|l| *l != "+config PR1SME_NAND_READONLY").take_while(|l| l.starts_with('+')).collect();
    if kconfig.is_empty() || !kconfig.iter().any(|l| l.trim_start_matches('+').trim().starts_with("bool ")) {
        r.fail(format!("{tag}: no `config PR1SME_NAND_READONLY` bool option"));
    } else if kconfig.iter().any(|l| l.trim_start_matches('+').trim().starts_with("default")) {
        r.fail(format!("{tag}: PR1SME_NAND_READONLY must have no default (set only by the backup kit)"));
    }
    // No write added.
    for prim in [
        "nand_prog_page",
        "nand_erase_op",
        "nand_set_features",
        "nand_write_data_op",
        "->_write",
        "->_erase",
        "block_markbad(",
        "mtd_write",
        "mtd_erase",
        "writel_relaxed",
        "iowrite",
        "writeb",
        "writew",
    ] {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: the patch adds `{l}` ({prim})"));
        }
    }
    let writes: Vec<&&str> = code.iter().filter(|l| l.contains("writel(")).collect();
    if writes.len() != 1 || !writes[0].contains("BM_GPMI_CTRL1_DEV_RESET") {
        r.fail(format!("{tag}: register writes added: {writes:?} (only the guarded DEV_RESET one is allowed)"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} write, erase, lock and bad-block paths return -EROFS; only {} commands reach the chip; \
             timing mode 0; write-protect pin kept asserted; raw reads as stored",
            READONLY_GUARDS.len(),
            READONLY_OPCODES.len()
        ));
    }
    r
}

/// BusyBox applets that write, erase, lock or mark MTD or UBI devices: off in the backup kit.
pub const BUSYBOX_FORBIDDEN: &[(&str, &str)] = &[
    ("NANDWRITE", "writes NAND pages"),
    ("FLASHCP", "writes flash"),
    ("FLASH_ERASEALL", "erases flash"),
    ("FLASH_LOCK", "locks flash"),
    ("FLASH_UNLOCK", "unlocks flash"),
    ("UBI*", "UBI tools"),
];

/// Check BusyBox's `.config` (the backup kit's `busybox.config`).
pub fn check_busybox_config(text: &str) -> Report {
    let mut r = Report::default();
    let cfg = parse_config(text);
    if !on(&cfg, "BUSYBOX") && !cfg.contains_key("HAVE_DOT_CONFIG") {
        r.fail("busybox.config: not a BusyBox configuration".to_string());
    }
    check_config(&mut r, "busybox.config", &cfg, BUSYBOX_FORBIDDEN, &[]);
    r
}

/// File names that never belong in the backup kit's root filesystem: NAND, MTD and UBI
/// writing tools (mtd-utils, BusyBox applets, NXP's kobs-ng), the QEMU test's write prober.
pub const ROOTFS_FORBIDDEN: &[&str] = &[
    "nandwrite",
    "nanddump",
    "nandtest",
    "nandflipbits",
    "flashcp",
    "flash_erase",
    "flash_eraseall",
    "flash_lock",
    "flash_unlock",
    "flash_otp_write",
    "flash_otp_lock",
    "flash_otp_erase",
    "mtd_debug",
    "mtdpart",
    "kobs-ng",
    "ubiformat",
    "ubiattach",
    "ubidetach",
    "ubimkvol",
    "ubirmvol",
    "ubirsvol",
    "ubiupdatevol",
    "ubirename",
    "ubinize",
    "mkfs.ubifs",
    "mkfs.jffs2",
    "mtd-rotest",
    "mtd-windowtest",
    "mtd-installtest",
    "mtd-hprestoretest",
    "mtd-osinstalltest",
    "mtd-storagetest",
];

/// The files of a `newc` cpio archive: (name, data).
pub fn parse_cpio(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut p = 0usize;
    let hexn = |b: &[u8]| std::str::from_utf8(b).ok().and_then(|s| usize::from_str_radix(s, 16).ok());
    loop {
        let h = data.get(p..p + 110).ok_or("cpio: truncated header")?;
        if &h[..6] != b"070701" && &h[..6] != b"070702" {
            return Err(format!("cpio: no newc header at {p}"));
        }
        let field = |i: usize| hexn(&h[6 + i * 8..14 + i * 8]).ok_or("cpio: bad header field");
        let filesize = field(6)?;
        let namesize = field(11)?;
        let name_end = p + 110 + namesize;
        let name = data.get(p + 110..name_end.saturating_sub(1)).ok_or("cpio: truncated name")?;
        let name = String::from_utf8_lossy(name).into_owned();
        let dstart = (name_end + 3) & !3;
        let dend = dstart + filesize;
        let body = data.get(dstart..dend).ok_or("cpio: truncated data")?.to_vec();
        p = (dend + 3) & !3;
        if name == "TRAILER!!!" {
            return Ok(out);
        }
        out.push((name.trim_start_matches("./").to_string(), body));
    }
}

/// Check the backup kit's root filesystem (the cpio inside `rootfs.cpio.uboot`, unpacked by
/// `check.sh`): no file named as a NAND writing tool, no kernel module, no such applet in
/// BusyBox's applet table; the reader and its init line present.
pub fn check_backup_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    for (name, _) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        if ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi") {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    if !files.iter().any(|(n, d)| n == "usr/sbin/pr1sme-nanddump" && d.starts_with(b"\x7fELF")) {
        r.fail(format!("{tag}: no /usr/sbin/pr1sme-nanddump"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-nandrestore")) {
        r.fail(format!("{tag}: the restore kit's writer pr1sme-nandrestore in the read-only backup kit"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-nandinstall")) {
        r.fail(format!("{tag}: the install kit's writer pr1sme-nandinstall in the read-only backup kit"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-hprestore")) {
        r.fail(format!("{tag}: the HP restore kit's writer pr1sme-hprestore in the read-only backup kit"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-osinstall")) {
        r.fail(format!("{tag}: the Pr1sme install kit's writer pr1sme-osinstall in the read-only backup kit"));
    }
    let inittab = files.iter().find(|(n, _)| n == "etc/inittab").map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    if !inittab
        .is_some_and(|t| t.lines().any(|l| l == "::respawn:/usr/sbin/pr1sme-nanddump serve /dev/ttyGS1 /dev/mtd0"))
    {
        r.fail(format!("{tag}: /etc/inittab does not start pr1sme-nanddump on ttyGS1 for /dev/mtd0"));
    }
    check_no_idle_poweroff(&mut r, tag, &files);
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool or applet, no module; pr1sme-nanddump on ttyGS1",
            files.len()
        ));
    }
    r
}

/// The idle inhibit file every NAND kit's `/etc/inittab` creates (pr1sme's `PRISME_IDLE_INHIBIT`,
/// `crates/hal-linux`): while it exists, pr1sme's idle power-off waits.
pub const IDLE_INHIBIT: &str = "/run/pr1sme-idle-inhibit";
/// The kit's settings, read by `/usr/sbin/pr1sme-session` after the board's.
pub const KIT_DEFAULTS: &str = "etc/default/pr1sme-kit";

/// The last value given to `name` in a shell settings file (`name=v` or `export name=v`, quotes
/// stripped), or why it cannot be trusted: a line that names it any other way (`unset`, a
/// `${…}` default, a condition) is refused, since its outcome is not a plain constant.
fn shell_setting(text: &str, name: &str) -> Result<Option<String>, String> {
    let mut last = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') || !mentions(line, name) {
            continue;
        }
        let assign = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some(v) = assign.strip_prefix(name).and_then(|r| r.strip_prefix('=')) else {
            return Err(format!("{name} set other than by a plain assignment: {line:?}"));
        };
        let v = v
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(v);
        if v.chars().any(|c| matches!(c, '$' | '`' | ';' | '&' | '|' | ' ' | '"' | '\'')) {
            return Err(format!("{name} set to an expression, not a constant: {line:?}"));
        }
        last = Some(v.to_string());
    }
    Ok(last)
}

/// `name` appears in `line` as a whole word (not inside `PRISME_IDLE_OFF_CMD`, say).
fn mentions(line: &str, name: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices(name).any(|(i, _)| {
        !line[..i].chars().next_back().is_some_and(ident) && !line[i + name.len()..].chars().next().is_some_and(ident)
    })
}

/// A kit that reads or writes the NAND as a long job driven from the computer (backup, restore,
/// install, HP restore, Pr1sme install) must never power off on idle meanwhile: nobody presses a
/// key, and the RAM-boot default (15 minutes) cut a G2 off mid-write. Two independent holds,
/// both required: `/etc/default/pr1sme-kit` sets `PRISME_IDLE_OFF=0` and the inhibit path, and
/// `/usr/sbin/pr1sme-session` reads it after the board's defaults (so the kernel command line
/// cannot turn the power-off back on); `/etc/inittab` creates [`IDLE_INHIBIT`] at boot.
pub fn check_no_idle_poweroff(r: &mut Report, tag: &str, files: &[(String, Vec<u8>)]) {
    let file = |n: &str| files.iter().find(|(f, _)| f == n).map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    let before = r.failures.len();
    match file(KIT_DEFAULTS) {
        None => r.fail(format!(
            "{tag}: no /{KIT_DEFAULTS}: a NAND kit with the idle power-off on (it must set PRISME_IDLE_OFF=0)"
        )),
        Some(t) => {
            match shell_setting(&t, "PRISME_IDLE_OFF") {
                Ok(Some(v)) if v == "0" => {}
                Ok(Some(v)) => r.fail(format!(
                    "{tag}: /{KIT_DEFAULTS}: PRISME_IDLE_OFF={v}: a NAND kit with the idle power-off on (must be 0)"
                )),
                Ok(None) => r.fail(format!(
                    "{tag}: /{KIT_DEFAULTS} does not set PRISME_IDLE_OFF=0: a NAND kit with the idle power-off on"
                )),
                Err(e) => r.fail(format!("{tag}: /{KIT_DEFAULTS}: {e}")),
            }
            match shell_setting(&t, "PRISME_IDLE_INHIBIT") {
                Ok(Some(v)) if v == IDLE_INHIBIT => {}
                Ok(v) => r.fail(format!(
                    "{tag}: /{KIT_DEFAULTS}: PRISME_IDLE_INHIBIT is {v:?}, must be {IDLE_INHIBIT} (the file inittab creates)"
                )),
                Err(e) => r.fail(format!("{tag}: /{KIT_DEFAULTS}: {e}")),
            }
        }
    }
    let session = file("usr/sbin/pr1sme-session").unwrap_or_default();
    let code: Vec<&str> = session.lines().map(str::trim).filter(|l| !l.starts_with('#')).collect();
    let board = code.iter().position(|l| *l == ". /etc/default/pr1sme");
    let kit = code.iter().rposition(|l| *l == format!(". /{KIT_DEFAULTS}"));
    match kit {
        Some(k) if board.map_or(true, |b| b < k) => {
            if code[k + 1..].iter().any(|l| l.contains("PRISME_IDLE")) {
                r.fail(format!("{tag}: /usr/sbin/pr1sme-session changes PRISME_IDLE_* after reading /{KIT_DEFAULTS}"));
            }
        }
        Some(_) => r.fail(format!(
            "{tag}: /usr/sbin/pr1sme-session reads /{KIT_DEFAULTS} before the board's defaults (they would win)"
        )),
        None => r.fail(format!(
            "{tag}: /usr/sbin/pr1sme-session does not read /{KIT_DEFAULTS}: a NAND kit with the idle power-off on"
        )),
    }
    let inittab = file("etc/inittab").unwrap_or_default();
    let want = format!("::sysinit:/bin/touch {IDLE_INHIBIT}");
    if !inittab.lines().any(|l| l.trim() == want) {
        r.fail(format!("{tag}: /etc/inittab does not create {IDLE_INHIBIT}: a NAND kit with the idle power-off on"));
    }
    if r.failures.len() == before {
        r.ok(format!("{tag}: no idle power-off (PRISME_IDLE_OFF=0 in /{KIT_DEFAULTS}, {IDLE_INHIBIT} held from boot)"));
    }
}

/// Which kit a directory holds: the backup kit has the backup device tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The RAM-boot kit (`tools/g2/ramboot`): no NAND access at all.
    RamBoot,
    /// The read-only NAND backup kit (`tools/g2/backup`).
    Backup,
    /// The NAND restore kit (phase 3, `tools/recovery/g2-restore`): writes block 3 only.
    Restore,
    /// The NAND install kit (phase 4a, `tools/recovery/g2-install`): writes blocks 0..3 only.
    Install,
    /// The HP restore kit (`tools/recovery/g2-hprestore`): writes blocks 4..4095 only.
    HpRestore,
    /// The Pr1sme install kit (`tools/recovery/g2-osinstall`): writes blocks 12..4095 only.
    OsInstall,
    /// The G2 kit with Pr1sme's storage (`tools/image/build.sh g2`, the kit holding
    /// [`STORAGE_DTB`]): the RAM-boot kit's rules for its RAM boot (its tree's NAND controller
    /// disabled, `ramboot.uu` loading that tree), and a NAND boot tree whose only partition,
    /// blocks 512..4095, the kernel's window lets UBI write.
    Storage,
}

/// The RAM-boot kit's Linux device tree.
pub const LINUX_DTB: &str = "imx6ull-hp-prime-g2.dtb";
/// The backup kit's.
pub const BACKUP_DTB: &str = "imx6ull-hp-prime-g2-backup.dtb";

/// The restore kit's.
pub const RESTORE_DTB: &str = "imx6ull-hp-prime-g2-restore.dtb";

/// The install kit's.
pub const INSTALL_DTB: &str = "imx6ull-hp-prime-g2-install.dtb";

/// The HP restore kit's.
pub const HPRESTORE_DTB: &str = "imx6ull-hp-prime-g2-hprestore.dtb";

/// The Pr1sme install kit's.
pub const OSINSTALL_DTB: &str = "imx6ull-hp-prime-g2-osinstall.dtb";

/// The kind of the kit in `dir` (the install kit's tree first, then the restore kit's: the ones
/// that can write).
pub fn kit_kind(dir: &Path) -> Kind {
    if dir.join(OSINSTALL_DTB).exists() {
        Kind::OsInstall
    } else if dir.join(HPRESTORE_DTB).exists() {
        Kind::HpRestore
    } else if dir.join(INSTALL_DTB).exists() {
        Kind::Install
    } else if dir.join(RESTORE_DTB).exists() {
        Kind::Restore
    } else if dir.join(BACKUP_DTB).exists() {
        Kind::Backup
    } else if dir.join(STORAGE_DTB).exists() {
        Kind::Storage
    } else {
        Kind::RamBoot
    }
}

/// The files of a backup kit.
pub const BACKUP_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    BACKUP_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-readonly.patch",
];

/// The files of a restore kit.
pub const RESTORE_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    RESTORE_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-write-window.patch",
];

/// The files of an install kit.
pub const INSTALL_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    INSTALL_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-write-window.patch",
    "nand-install-window.patch",
];

/// The files of an HP restore kit.
pub const HPRESTORE_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    HPRESTORE_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-write-window.patch",
    "nand-hprestore-window.patch",
];

/// The files of a Pr1sme install kit.
pub const OSINSTALL_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    OSINSTALL_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-write-window.patch",
    "nand-osinstall-window.patch",
];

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

/// Check a whole kit directory (a backup kit without its root filesystem's contents: see
/// [`check_kit_with`]).
pub fn check_kit(dir: &Path) -> Report {
    check_kit_with(dir, None)
}

/// Check a whole kit directory; `rootfs_cpio`: the unpacked cpio of `rootfs.cpio.uboot`
/// (required for a backup kit, whose root filesystem is checked too).
pub fn check_kit_with(dir: &Path, rootfs_cpio: Option<&[u8]>) -> Report {
    let mut r = Report::default();
    let kind = kit_kind(dir);
    let (files, dtb) = match kind {
        Kind::RamBoot => (KIT_FILES, LINUX_DTB),
        Kind::Backup => (BACKUP_KIT_FILES, BACKUP_DTB),
        Kind::Restore => (RESTORE_KIT_FILES, RESTORE_DTB),
        Kind::Install => (INSTALL_KIT_FILES, INSTALL_DTB),
        Kind::HpRestore => (HPRESTORE_KIT_FILES, HPRESTORE_DTB),
        Kind::OsInstall => (OSINSTALL_KIT_FILES, OSINSTALL_DTB),
        Kind::Storage => (STORAGE_KIT_FILES, LINUX_DTB),
    };
    r.ok(match kind {
        Kind::RamBoot => "kit: the RAM-boot kit (no NAND access)".to_string(),
        Kind::Backup => "kit: the NAND backup kit (read-only)".to_string(),
        Kind::Restore => "kit: the NAND restore kit (phase 3: writes block 3 only)".to_string(),
        Kind::Install => "kit: the NAND install kit (phase 4a: writes blocks 0..3 only)".to_string(),
        Kind::HpRestore => "kit: the HP restore kit (writes blocks 4..4095 only)".to_string(),
        Kind::OsInstall => "kit: the Pr1sme install kit (writes blocks 12..4095 only)".to_string(),
        Kind::Storage => {
            "kit: the G2 kit (RAM boot: no NAND access; NAND boot: Pr1sme's storage, blocks 512..4095)".to_string()
        }
    });
    if kind == Kind::Backup && dir.join(LINUX_DTB).exists() {
        r.fail(format!("kit: a backup kit with the RAM-boot kit's {LINUX_DTB} too: one tree per kit"));
    }
    if kind == Kind::Restore {
        for other in [
            LINUX_DTB,
            STORAGE_DTB,
            "nand-storage-window.patch",
            BACKUP_DTB,
            INSTALL_DTB,
            HPRESTORE_DTB,
            OSINSTALL_DTB,
            "nand-readonly.patch",
            "nand-install-window.patch",
            "nand-hprestore-window.patch",
            "nand-osinstall-window.patch",
        ] {
            if dir.join(other).exists() {
                r.fail(format!("kit: a restore kit with {other} too: one tree and one NAND patch per kit"));
            }
        }
    }
    if kind == Kind::Install {
        for other in [
            LINUX_DTB,
            STORAGE_DTB,
            "nand-storage-window.patch",
            BACKUP_DTB,
            RESTORE_DTB,
            OSINSTALL_DTB,
            "nand-readonly.patch",
            "nand-hprestore-window.patch",
            "nand-osinstall-window.patch",
        ] {
            if dir.join(other).exists() {
                r.fail(format!("kit: an install kit with {other} too: one tree and one set of NAND patches per kit"));
            }
        }
    }
    if kind == Kind::HpRestore {
        for other in [
            LINUX_DTB,
            STORAGE_DTB,
            "nand-storage-window.patch",
            BACKUP_DTB,
            RESTORE_DTB,
            INSTALL_DTB,
            OSINSTALL_DTB,
            "nand-readonly.patch",
            "nand-install-window.patch",
            "nand-osinstall-window.patch",
        ] {
            if dir.join(other).exists() {
                r.fail(format!(
                    "kit: an HP restore kit with {other} too: one tree and one set of NAND patches per kit"
                ));
            }
        }
    }
    if kind == Kind::OsInstall {
        for other in [
            LINUX_DTB,
            STORAGE_DTB,
            "nand-storage-window.patch",
            BACKUP_DTB,
            RESTORE_DTB,
            INSTALL_DTB,
            HPRESTORE_DTB,
            "nand-readonly.patch",
            "nand-install-window.patch",
            "nand-hprestore-window.patch",
        ] {
            if dir.join(other).exists() {
                r.fail(format!(
                    "kit: a Pr1sme install kit with {other} too: one tree and one set of NAND patches per kit"
                ));
            }
        }
    }
    if matches!(kind, Kind::RamBoot | Kind::Backup) {
        for other in [HPRESTORE_DTB, OSINSTALL_DTB, "nand-hprestore-window.patch", "nand-osinstall-window.patch"] {
            if dir.join(other).exists() {
                r.fail(format!("kit: {other} in a kit that does not write the NAND"));
            }
        }
    }
    if kind == Kind::Backup {
        for other in [STORAGE_DTB, "nand-storage-window.patch", "nand-write-window.patch"] {
            if dir.join(other).exists() {
                r.fail(format!("kit: {other} in the read-only backup kit"));
            }
        }
    }
    if kind == Kind::RamBoot {
        for other in ["nand-storage-window.patch", "nand-write-window.patch", "busybox.config"] {
            if dir.join(other).exists() {
                r.fail(format!("kit: {other} in a RAM-boot kit without the storage's tree ({STORAGE_DTB})"));
            }
        }
    }
    if kind == Kind::Storage {
        for other in [
            BACKUP_DTB,
            RESTORE_DTB,
            INSTALL_DTB,
            HPRESTORE_DTB,
            OSINSTALL_DTB,
            "nand-readonly.patch",
            "nand-install-window.patch",
            "nand-hprestore-window.patch",
            "nand-osinstall-window.patch",
        ] {
            if dir.join(other).exists() {
                r.fail(format!("kit: the G2 kit with {other}: one set of NAND patches, no NAND kit's tree"));
            }
        }
    }
    let mut data: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for f in files {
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
    match kind {
        Kind::RamBoot => r.merge(check_dtb(&data[dtb], Dtb::Linux)),
        Kind::Storage => {
            r.merge(check_dtb(&data[dtb], Dtb::Linux));
            r.merge(check_dtb(&data[STORAGE_DTB], Dtb::LinuxStorage));
            r.merge(check_nand_window_patch(&text("nand-write-window.patch")));
            r.merge(check_nand_storage_patch(&text("nand-storage-window.patch")));
            r.merge(check_storage_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_storage_rootfs(c)),
                None => {
                    r.fail("rootfs: the G2 kit's root filesystem must be checked (check.sh unpacks it)".to_string())
                }
            }
        }
        Kind::Backup => {
            r.merge(check_dtb(&data[dtb], Dtb::LinuxBackup));
            r.merge(check_nand_readonly_patch(&text("nand-readonly.patch")));
            r.merge(check_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_backup_rootfs(c)),
                None => {
                    r.fail("rootfs: a backup kit's root filesystem must be checked (check.sh unpacks it)".to_string())
                }
            }
        }
        Kind::Restore => {
            r.merge(check_dtb(&data[dtb], Dtb::LinuxRestore));
            r.merge(check_nand_window_patch(&text("nand-write-window.patch")));
            r.merge(check_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_restore_rootfs(c)),
                None => {
                    r.fail("rootfs: a restore kit's root filesystem must be checked (check.sh unpacks it)".to_string())
                }
            }
        }
        Kind::Install => {
            r.merge(check_dtb(&data[dtb], Dtb::LinuxInstall));
            r.merge(check_nand_window_patch(&text("nand-write-window.patch")));
            r.merge(check_nand_install_patch(&text("nand-install-window.patch")));
            r.merge(check_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_install_rootfs(c)),
                None => {
                    r.fail("rootfs: an install kit's root filesystem must be checked (check.sh unpacks it)".to_string())
                }
            }
        }
        Kind::OsInstall => {
            r.merge(check_dtb(&data[dtb], Dtb::LinuxOsInstall));
            r.merge(check_nand_window_patch(&text("nand-write-window.patch")));
            r.merge(check_nand_osinstall_patch(&text("nand-osinstall-window.patch")));
            r.merge(check_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_osinstall_rootfs(c)),
                None => r.fail(
                    "rootfs: a Pr1sme install kit's root filesystem must be checked (check.sh unpacks it)".to_string(),
                ),
            }
        }
        Kind::HpRestore => {
            r.merge(check_dtb(&data[dtb], Dtb::LinuxHpRestore));
            r.merge(check_nand_window_patch(&text("nand-write-window.patch")));
            r.merge(check_nand_hprestore_patch(&text("nand-hprestore-window.patch")));
            r.merge(check_busybox_config(&text("busybox.config")));
            match rootfs_cpio {
                Some(c) => r.merge(check_hprestore_rootfs(c)),
                None => r.fail(
                    "rootfs: an HP restore kit's root filesystem must be checked (check.sh unpacks it)".to_string(),
                ),
            }
        }
    }
    r.merge(check_dtb(&data["u-boot.dtb"], Dtb::UBoot));
    r.merge(check_kernel_config_of(&text("linux.config"), kind));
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
        if !files.contains(&f.as_str()) || f.ends_with(".config") || f.ends_with(".patch") || f == "ramboot.uu" {
            r.fail(format!("ramboot.uu: loads {f}, which is not a kit image"));
        }
    }
    if let Some(Sdp::Boot(f)) = cmds.first() {
        if f != "u-boot-dtb.imx" {
            r.fail(format!("ramboot.uu: boots {f}, expected u-boot-dtb.imx"));
        }
    }
    // The NAND boot's tree is for the NAND image: a RAM boot never gets the NAND controller.
    if kind == Kind::Storage {
        let trees: Vec<&String> = cmds
            .iter()
            .filter_map(|c| match c {
                Sdp::Write(f, _) if f.ends_with(".dtb") => Some(f),
                _ => None,
            })
            .collect();
        if trees != [LINUX_DTB] {
            r.fail(format!(
                "ramboot.uu: loads the trees {trees:?}: the RAM boot loads {LINUX_DTB} alone (NAND disabled), never \
                 {STORAGE_DTB}"
            ));
        } else {
            r.ok(format!("ramboot.uu: the RAM boot loads {LINUX_DTB} (NAND disabled), never {STORAGE_DTB}"));
        }
    }
    let sizes = data.iter().map(|(k, v)| (k.clone(), v.len() as u64)).collect();
    r.merge(check_layout(&cmds, &sizes, uboot, &data["u-boot-dtb.imx"]));
    r
}

/// The MTD ioctls the backup kit's reader (`tools/g2/backup/src/mtd.rs`) may make: all of the
/// kind mtdchar allows on a read-only file descriptor.
pub const NANDDUMP_IOCTLS: &[&str] = &["MEMGETINFO", "MEMGETBADBLOCK", "MEMREAD"];

/// MTD ioctls that write, erase, lock or mark: never named in the reader.
pub const NANDDUMP_FORBIDDEN: &[&str] = &[
    "MEMERASE",
    "MEMWRITE",
    "MEMWRITEOOB",
    "MEMSETBADBLOCK",
    "MEMLOCK",
    "MEMUNLOCK",
    "OTPLOCK",
    "OTPERASE",
    "OTPSELECT",
    "MTDFILEMODE",
    "BLKPG",
];

/// Check the reader's MTD access code: every `ioctl(fd, REQ, ...)` call uses one of
/// [`NANDDUMP_IOCTLS`], none of [`NANDDUMP_FORBIDDEN`] is named, the device is opened with
/// `.read(true)` only and refused when `MTD_WRITEABLE`.
pub fn check_nanddump_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-nanddump (mtd.rs)";
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let mut calls = 0;
    for l in &code {
        for (i, _) in l.match_indices("ioctl(") {
            // `libc::ioctl(` is the one wrapper; `fn ioctl<` its definition.
            if l[..i].ends_with("libc::") || l[..i].ends_with("fn ") {
                continue;
            }
            calls += 1;
            let arg = l[i + 6..].split(',').nth(1).map(str::trim).unwrap_or("");
            if !NANDDUMP_IOCTLS.contains(&arg) {
                r.fail(format!("{tag}: `{l}` makes the ioctl {arg:?}: only {NANDDUMP_IOCTLS:?}"));
            }
        }
        for w in NANDDUMP_FORBIDDEN {
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == *w) {
                r.fail(format!("{tag}: `{l}` names {w}"));
            }
        }
        if l.contains(".write(true)") || l.contains("O_RDWR") || l.contains("O_WRONLY") {
            r.fail(format!("{tag}: `{l}` opens for writing"));
        }
    }
    if calls == 0 {
        r.fail(format!("{tag}: no ioctl call found: is this the reader's MTD code?"));
    }
    if !code.iter().any(|l| l.contains("OpenOptions::new().read(true).open(path)")) {
        r.fail(format!("{tag}: the MTD device is not opened read-only"));
    }
    if !code.iter().any(|l| l.contains("if info.flags & MTD_WRITEABLE != 0 {")) {
        r.fail(format!("{tag}: a writeable MTD device is not refused"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: opens the NAND read-only, refuses a writeable one, {calls} ioctl calls, all {NANDDUMP_IOCTLS:?}"
        ));
    }
    r
}

// --- The NAND restore kit (phase 3: block 3 alone) ---------------------------------------------

/// The one block the restore kit may write: block 3, the fourth copy of the boot ROM's FCB.
pub const WINDOW_BLOCK: u32 = 3;
/// The G2's NAND block (erase unit): 128 KiB.
pub const NAND_BLOCK: u32 = 0x2_0000;
/// The window partition's label in the restore tree (`/dev/mtd1`).
pub const WINDOW_LABEL: &str = "fcb3";

/// The restore kit's enabled NAND controller: as [`check_backup_nand`]'s, but `partitions`
/// holds exactly two partitions, in this order: the whole chip, `read-only` (`/dev/mtd0`), and
/// block [`WINDOW_BLOCK`] alone (`reg = <0x60000 0x20000>`, label [`WINDOW_LABEL`]), the only
/// one without `read-only` (`/dev/mtd1`).
pub fn check_restore_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 2 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly two, the whole chip read-only, then block \
             {WINDOW_BLOCK} alone",
            parts.children.len()
        ));
        return;
    }
    let reg = |p: &fdt::Node| {
        let v = p.prop("reg")?;
        (v.len() == 8).then(|| (be32(v, 0), be32(v, 4)))
    };
    let whole = &parts.children[0];
    if reg(whole) != Some((Some(0), Some(NAND_SIZE))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the first partition must be reg = <0x0 {NAND_SIZE:#x}> (the whole chip)",
            whole.name
        ));
    }
    if whole.prop("read-only").is_none() {
        r.fail(format!("{tag}: {path}/partitions/{} (the whole chip) is not read-only", whole.name));
    }
    let win = &parts.children[1];
    let start = WINDOW_BLOCK * NAND_BLOCK;
    if reg(win) != Some((Some(start), Some(NAND_BLOCK))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the write window must be reg = <{start:#x} {NAND_BLOCK:#x}> \
             (block {WINDOW_BLOCK} alone)",
            win.name
        ));
    }
    if win.strings("label") != [WINDOW_LABEL] {
        r.fail(format!("{tag}: {path}/partitions/{}: the write window must be labelled \"{WINDOW_LABEL}\"", win.name));
    }
    if win.prop("read-only").is_some() {
        r.fail(format!("{tag}: {path}/partitions/{}: the write window is read-only: nothing to restore", win.name));
    }
    for p in [whole, win] {
        if !p.children.is_empty() {
            r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
        }
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with two partitions: {}, the whole chip, read-only; {}, block \
             {WINDOW_BLOCK} alone ({start:#x}..{:#x}), the only writeable one",
            whole.name,
            win.name,
            start + NAND_BLOCK - 1
        ));
    }
}

/// Kernel options the restore kit needs (beyond the RAM-boot kit's): the backup kit's, with
/// the write window instead of the read-only option.
pub const RESTORE_KERNEL_REQUIRED: &[(&str, &str)] = &[
    ("MTD", "the NAND; /dev/mtd0 and /dev/mtd1 (mtdchar is part of the MTD core)"),
    ("MTD_OF_PARTS", "the device tree's two partitions"),
    ("MTD_RAW_NAND", "the raw NAND core"),
    ("MTD_NAND_GPMI_NAND", "the i.MX NAND controller"),
    ("MXS_DMA", "the GPMI's DMA"),
    ("PR1SME_NAND_WRITE_WINDOW", "every erase and program outside block 3 refused (nand-write-window.patch)"),
];

/// The window's integer options and the only value each may have.
pub const RESTORE_WINDOW_VALUES: &[(&str, &str)] =
    &[("PR1SME_NAND_WINDOW_FIRST", "3"), ("PR1SME_NAND_WINDOW_LAST", "3")];

fn check_restore_kernel_config(r: &mut Report, cfg: &BTreeMap<String, String>) {
    let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
        .chain(BACKUP_KERNEL_FORBIDDEN.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([("PR1SME_NAND_READONLY", "the backup kit's read-only patch: not in the restore kernel")])
        .collect();
    let required: Vec<(&str, &str)> =
        KERNEL_REQUIRED.iter().copied().chain(RESTORE_KERNEL_REQUIRED.iter().copied()).collect();
    check_config(r, "linux.config", cfg, &forbidden, &required);
    for (sym, want) in RESTORE_WINDOW_VALUES {
        match cfg.get(*sym).map(String::as_str) {
            Some(v) if v == *want => r.ok(format!("linux.config: CONFIG_{sym}={v} (the window is block 3 alone)")),
            v => r.fail(format!(
                "linux.config: CONFIG_{sym}={} must be {want}: the write window is block 3 alone",
                v.unwrap_or("(unset)")
            )),
        }
    }
    let extra: Vec<&String> = cfg
        .keys()
        .filter(|k| k.starts_with("MTD") && on(cfg, k) && !BACKUP_MTD_ALLOWED.contains(&k.as_str()))
        .collect();
    if extra.is_empty() {
        r.ok(format!("linux.config: the MTD options on are only {}", BACKUP_MTD_ALLOWED.join(", ")));
    }
    for k in extra {
        r.fail(format!("linux.config: CONFIG_{k}={} is not one of the restore kit's MTD options", cfg[k]));
    }
}

/// Functions of the window patch that always refuse: `if
/// (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW)) return -EROFS;` (file, function).
pub const WINDOW_REFUSE_GUARDS: &[(&str, &str)] = &[
    ("drivers/mtd/mtdcore.c", "mtd_panic_write"),
    ("drivers/mtd/mtdcore.c", "mtd_write_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_lock_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_erase_user_prot_reg"),
    ("drivers/mtd/mtdcore.c", "mtd_lock"),
    ("drivers/mtd/mtdcore.c", "mtd_unlock"),
    ("drivers/mtd/mtdcore.c", "mtd_block_markbad"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_do_write_oob"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_markbad_bbm"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_block_markbad_lowlevel"),
    ("drivers/mtd/nand/raw/nand_base.c", "panic_nand_write"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_block_markbad"),
    ("drivers/mtd/nand/raw/nand_bbt.c", "write_bbt"),
    ("drivers/mtd/nand/raw/nand_bbt.c", "nand_update_bbt"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_write_page"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_write_oob"),
    ("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_block_markbad"),
];

/// Functions of the window patch that refuse anything outside the window: (file, function,
/// the condition's window test). Each is followed by `return -EROFS;`.
pub const WINDOW_CHECK_GUARDS: &[(&str, &str, &str)] = &[
    ("drivers/mtd/mtdcore.c", "mtd_erase", "!pr1sme_nand_window_ok(master, mst_ofs + instr->addr, instr->len))"),
    (
        "drivers/mtd/mtdcore.c",
        "mtd_write_oob",
        "(ops->mode != MTD_OPS_RAW || !ops->datbuf || !pr1sme_nand_window_ok(master, mtd_get_master_ofs(mtd, to), ops->len)))",
    ),
    (
        "drivers/mtd/nand/raw/nand_base.c",
        "nand_do_write_ops",
        "(ops->mode != MTD_OPS_RAW || !pr1sme_nand_window_ok(mtd, to, ops->len)))",
    ),
    (
        "drivers/mtd/nand/raw/nand_base.c",
        "nand_erase_nand",
        "!pr1sme_nand_window_ok(nand_to_mtd(chip), instr->addr, instr->len))",
    ),
    ("drivers/mtd/nand/raw/internals.h", "nand_exec_op", "!pr1sme_nand_op_allowed(chip, op))"),
    ("drivers/mtd/nand/raw/nand_base.c", "nand_scan_with_ids", "!nand_has_exec_op(chip))"),
];

/// The commands the window filter lets reach the chip whatever the address: the backup kit's
/// read-only list, minus nothing.
pub const WINDOW_READ_OPCODES: &[&str] = READONLY_OPCODES;
/// The four commands it lets reach the chip only inside the window.
pub const WINDOW_WRITE_OPCODES: &[&str] =
    &["NAND_CMD_SEQIN", "NAND_CMD_ERASE1", "NAND_CMD_PAGEPROG", "NAND_CMD_ERASE2"];

/// The lines of `body` (trimmed added code) following the first that equals `start`, up to
/// the first equal to `end` (excluded).
fn block_after<'a>(code: &[&'a str], start: &str, end: &str) -> Option<Vec<&'a str>> {
    let s = code.iter().position(|l| *l == start)?;
    Some(code[s + 1..].iter().copied().take_while(|l| *l != end).collect())
}

/// `lines` contains `seq` as consecutive lines.
fn has_seq(lines: &[&str], seq: &[&str]) -> bool {
    lines.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(a, b)| a.starts_with(b)))
}

/// Check the kernel patch adding `CONFIG_PR1SME_NAND_WRITE_WINDOW` (`nand-write-window.patch`
/// in the restore kit, `platform/nand/g2-write-window/linux/patches/0001-…` in the repository):
/// - the window is block 3 alone: both Kconfig integers `range 3 3`, a `static_assert` that
///   both are 3, the byte and row tests built from them exactly;
/// - every function of [`WINDOW_REFUSE_GUARDS`] refuses (`-EROFS`), every one of
///   [`WINDOW_CHECK_GUARDS`] refuses outside the window (and the writes anything but raw);
/// - `nand_exec_op()`'s filter: the read commands, and [`WINDOW_WRITE_OPCODES`] only with a row
///   address in the window (SEQIN, ERASE1) or right after one (PAGEPROG, ERASE2, data out);
///   anything else refused; the filter is not built when the option is off (its stub refuses);
/// - timing mode 0 (no SET_FEATURES), a driver without `->exec_op()` refused at scan;
/// - GPMI: the write-protect pin not released at init, released only for an operation that
///   programs or erases and asserted again after it on every path; `controller_wp`; raw writes
///   of a whole window page as given; raw reads as stored;
/// - the erase's bad-block check skipped only under the option (blocks 0..3 of a stock G2 read
///   "bad": HP's 0x00 marker byte), after the window check;
/// - the option is a plain `bool` without `default y`; the patch adds no other write path.
pub fn check_nand_window_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-write-window.patch";
    let sym = "CONFIG_PR1SME_NAND_WRITE_WINDOW";
    let guards = patch_guards_of(patch, sym);
    let plain = format!("if (IS_ENABLED({sym}))");
    for (file, func) in WINDOW_REFUSE_GUARDS {
        let ok = guards.iter().any(|g| {
            g.file == *file && g.function == *func && g.condition == plain && g.then.starts_with("return -EROFS;")
        });
        if !ok {
            r.fail(format!("{tag}: {file}: {func}() does not refuse (-EROFS)"));
        }
    }
    for (file, func, test) in WINDOW_CHECK_GUARDS {
        let want = format!("if (IS_ENABLED({sym}) && {test}");
        let ok = guards.iter().any(|g| {
            g.file == *file && g.function == *func && g.condition == want && g.then.starts_with("return -EROFS;")
        });
        if !ok {
            r.fail(format!("{tag}: {file}: {func}() does not refuse outside the window ({test})"));
        }
    }
    let has = |file: &str, func: &str, cond: &str, then: &str| {
        guards.iter().any(|g| g.file == file && g.function == func && g.condition == cond && g.then.starts_with(then))
    };
    if !has("drivers/mtd/nand/raw/nand_base.c", "nand_setup_interface", &plain, "return 0;") {
        r.fail(format!("{tag}: nand_setup_interface() does not stay in timing mode 0 (SET_FEATURES)"));
    }
    if !has("drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c", "gpmi_ecc_read_page_raw", &format!("{plain} {{"), "if (buf)")
    {
        r.fail(format!("{tag}: gpmi_ecc_read_page_raw() does not return the stored bytes"));
    }
    // The bad-block check of the erase: skipped only under the option, after the window check.
    let checkbad = guards.iter().any(|g| {
        g.file == "drivers/mtd/nand/raw/nand_base.c"
            && g.function == "nand_erase_nand"
            && g.condition == format!("if (!IS_ENABLED({sym}) && nand_block_checkbad(chip, ((loff_t) page) <<")
    });
    if !checkbad {
        r.fail(format!(
            "{tag}: nand_erase_nand(): the bad-block check is changed otherwise than skipped under the option"
        ));
    }
    let code = added_code(patch);

    // The window: block 3 alone, everywhere.
    let kconfig = |name: &str| -> Vec<&str> {
        patch
            .lines()
            .skip_while(|l| *l != format!("+config {name}"))
            .skip(1)
            .take_while(|l| l.starts_with('+') && !l.starts_with("+config "))
            .map(|l| l[1..].trim())
            .collect()
    };
    for name in ["PR1SME_NAND_WINDOW_FIRST", "PR1SME_NAND_WINDOW_LAST"] {
        let k = kconfig(name);
        let ranges: Vec<&&str> = k.iter().filter(|l| l.starts_with("range")).collect();
        let defaults: Vec<&&str> = k.iter().filter(|l| l.starts_with("default")).collect();
        if k.first().map(|l| l.starts_with("int ")) != Some(true)
            || ranges != [&"range 3 3"]
            || defaults != [&"default 3"]
            || !k.contains(&"depends on PR1SME_NAND_WRITE_WINDOW")
        {
            r.fail(format!("{tag}: config {name} must be an int, range 3 3, default 3, depending on the option"));
        }
    }
    let k = kconfig("PR1SME_NAND_WRITE_WINDOW");
    if !k.iter().any(|l| l.starts_with("bool ")) {
        r.fail(format!("{tag}: no `config PR1SME_NAND_WRITE_WINDOW` bool option"));
    } else if k.iter().any(|l| l.starts_with("default")) {
        r.fail(format!("{tag}: PR1SME_NAND_WRITE_WINDOW must have no default (set only by the restore kit)"));
    }
    if !has_seq(
        &code,
        &["static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 3 &&", "CONFIG_PR1SME_NAND_WINDOW_LAST == 3,"],
    ) {
        r.fail(format!("{tag}: no static_assert that the window is block 3 alone"));
    }
    let ok_body = block_after(&code, "static inline bool pr1sme_nand_window_ok(const struct mtd_info *master,", "}");
    let want_body = [
        "u64 ofs, u64 len)",
        "{",
        "u64 start = (u64)CONFIG_PR1SME_NAND_WINDOW_FIRST * master->erasesize;",
        "u64 end = (u64)(CONFIG_PR1SME_NAND_WINDOW_LAST + 1) * master->erasesize;",
        "",
        "return master->erasesize && len && ofs >= start && ofs < end &&",
        "len <= end - ofs;",
    ];
    if ok_body.as_deref() != Some(&want_body[..]) {
        r.fail(format!("{tag}: pr1sme_nand_window_ok() is not exactly the block-range test: {ok_body:?}"));
    }
    // Its stub (option off) and the filter's stub refuse.
    let stubs = code
        .windows(4)
        .filter(|w| w[0].starts_with("static inline bool pr1sme_nand_") && w[2] == "{" && w[3] == "return false;")
        .count();
    if stubs != 2 {
        r.fail(format!("{tag}: the stubs of pr1sme_nand_window_ok() and pr1sme_nand_op_allowed() must return false"));
    }
    if !has_seq(
        &code,
        &[
            "return ppb && row >= CONFIG_PR1SME_NAND_WINDOW_FIRST * ppb &&",
            "row < (CONFIG_PR1SME_NAND_WINDOW_LAST + 1) * ppb;",
        ],
    ) {
        r.fail(format!("{tag}: pr1sme_nand_row_in_window() is not exactly the window's pages"));
    }

    // The command filter.
    match block_after(&code, "static inline bool pr1sme_nand_op_allowed(struct nand_chip *chip,", "#else") {
        None => r.fail(format!("{tag}: no pr1sme_nand_op_allowed() filter")),
        Some(body) => {
            let cases: Vec<&str> =
                body.iter().filter_map(|l| l.strip_prefix("case ")).map(|l| l.trim_end_matches(':')).collect();
            let mut want: Vec<&str> = WINDOW_READ_OPCODES.iter().chain(WINDOW_WRITE_OPCODES).copied().collect();
            let mut got = cases.clone();
            want.sort_unstable();
            got.sort_unstable();
            if got != want {
                r.fail(format!("{tag}: the commands allowed to reach the chip are {cases:?}, expected {want:?}"));
            }
            let reads: Vec<&str> = body
                .iter()
                .skip_while(|l| **l != "case NAND_CMD_READ0:")
                .take_while(|l| l.starts_with("case "))
                .map(|l| l.trim_start_matches("case ").trim_end_matches(':'))
                .collect();
            let after_reads = body.iter().skip_while(|l| **l != "case NAND_CMD_READ0:").nth(reads.len());
            let mut reads_sorted = reads.clone();
            reads_sorted.push("NAND_CMD_STATUS");
            reads_sorted.sort_unstable();
            let mut ro: Vec<&str> = WINDOW_READ_OPCODES.to_vec();
            ro.sort_unstable();
            if reads_sorted != ro || after_reads != Some(&"armed = PR1SME_ARMED_NONE;") {
                r.fail(format!("{tag}: the read commands {reads:?} do not all end a program or erase"));
            }
            if !has_seq(&body, &["case NAND_CMD_STATUS:", "break;"]) {
                r.fail(format!("{tag}: STATUS must change nothing"));
            }
            let seqs: [(&str, &[&str]); 6] = [
                (
                    "SEQIN only with a row address in the window",
                    &[
                        "case NAND_CMD_SEQIN:",
                        "if (op->cs != 0 || nand_to_mtd(chip)->writesize <= 512 ||",
                        "!pr1sme_nand_row(chip, next, 2, &row) ||",
                        "!pr1sme_nand_row_in_window(chip, row))",
                        "goto refuse;",
                        "armed = PR1SME_ARMED_PROG;",
                    ],
                ),
                (
                    "ERASE1 only with a row address in the window",
                    &[
                        "case NAND_CMD_ERASE1:",
                        "if (op->cs != 0 || !pr1sme_nand_row(chip, next, 0, &row) ||",
                        "!pr1sme_nand_row_in_window(chip, row))",
                        "goto refuse;",
                        "armed = PR1SME_ARMED_ERASE;",
                    ],
                ),
                (
                    "PAGEPROG only after an in-window SEQIN",
                    &["case NAND_CMD_PAGEPROG:", "if (armed != PR1SME_ARMED_PROG)", "goto refuse;"],
                ),
                (
                    "ERASE2 only after an in-window ERASE1",
                    &["case NAND_CMD_ERASE2:", "if (armed != PR1SME_ARMED_ERASE)", "goto refuse;"],
                ),
                (
                    "data sent to the chip only after an in-window SEQIN",
                    &["if (instr->type == NAND_OP_DATA_OUT_INSTR && armed != PR1SME_ARMED_PROG)", "goto refuse;"],
                ),
                ("unknown commands refused", &["default:", "goto refuse;"]),
            ];
            for (what, seq) in seqs {
                if !has_seq(&body, seq) {
                    r.fail(format!("{tag}: pr1sme_nand_op_allowed(): {what} is not enforced"));
                }
            }
            if !has_seq(&body, &["refuse:", "chip->pr1sme_window_armed = PR1SME_ARMED_NONE;", "return false;"]) {
                r.fail(format!("{tag}: pr1sme_nand_op_allowed(): a refusal must forget any program or erase"));
            }
        }
    }
    if !has_seq(
        &code,
        &["if (addr->type != NAND_OP_ADDR_INSTR ||", "addr->ctx.addr.naddrs != col + rows)", "return false;"],
    ) && !has_seq(
        &code,
        &["if (!addr || addr->type != NAND_OP_ADDR_INSTR ||", "addr->ctx.addr.naddrs != col + rows)", "return false;"],
    ) {
        r.fail(format!("{tag}: pr1sme_nand_row() does not insist on exactly the column and row cycles"));
    }

    // GPMI: raw writes of a whole window page, as given.
    if !has_seq(
        &code,
        &[
            "if (!buf || !oob_required ||",
            "!pr1sme_nand_window_ok(mtd, (u64)page * mtd->writesize, mtd->writesize))",
            "return -EROFS;",
            "memcpy(tmp_buf, buf, mtd->writesize);",
            "memcpy(tmp_buf + mtd->writesize, oob, mtd->oobsize);",
            "goto program;",
        ],
    ) || !has(
        "drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c",
        "gpmi_ecc_write_page_raw",
        &format!("{plain} {{"),
        "if (!buf || !oob_required ||",
    ) || !patch.contains("+program:\n \treturn nand_prog_page_op(chip, page, 0, tmp_buf,\n")
    {
        r.fail(format!("{tag}: gpmi_ecc_write_page_raw() does not write only whole window pages, as given"));
    }
    // The write-protect pin.
    let dev_reset: Vec<usize> =
        code.iter().enumerate().filter(|(_, l)| l.contains("BM_GPMI_CTRL1_DEV_RESET")).map(|(i, _)| i).collect();
    let at = |i: usize, back: usize| if i >= back { code[i - back] } else { "" };
    let init_ok =
        dev_reset.iter().any(|&i| {
            code[i] == "writel(BM_GPMI_CTRL1_DEV_RESET, r->gpmi_regs + HW_GPMI_CTRL1_SET);"
                && at(i, 1) == format!("if (!IS_ENABLED({sym}))")
        }) && patch.lines().any(|l| l == "-\twritel(BM_GPMI_CTRL1_DEV_RESET, r->gpmi_regs + HW_GPMI_CTRL1_SET);");
    let release_ok = dev_reset.iter().any(|&i| {
        code[i] == "writel(BM_GPMI_CTRL1_DEV_RESET, this->resources.gpmi_regs + HW_GPMI_CTRL1_SET);"
            && at(i, 1) == "pr1sme_wp = true;"
            && at(i, 2) == format!("if (IS_ENABLED({sym}) && pr1sme_gpmi_op_writes(op)) {{")
    });
    let assert_ok = dev_reset.iter().any(|&i| {
        code[i] == "writel(BM_GPMI_CTRL1_DEV_RESET, this->resources.gpmi_regs + HW_GPMI_CTRL1_CLR);"
            && at(i, 1) == "if (pr1sme_wp)"
    }) && patch.contains(
        " out_pm:\n+\t/* Pr1sme restore kit: WP# asserted again, whatever happened. */\n+\tif (pr1sme_wp)\n+\t\twritel(BM_GPMI_CTRL1_DEV_RESET, this->resources.gpmi_regs + HW_GPMI_CTRL1_CLR);\n",
    );
    let wp_cases =
        block_after(&code, "static bool pr1sme_gpmi_op_writes(const struct nand_operation *op)", "return false;").map(
            |b| b.iter().filter_map(|l| l.strip_prefix("case ")).map(|l| l.trim_end_matches(':')).collect::<Vec<_>>(),
        );
    let mut want_wp = WINDOW_WRITE_OPCODES.to_vec();
    want_wp.sort_unstable();
    let wp_cases_ok = wp_cases.map(|mut c| {
        c.sort_unstable();
        c == want_wp
    });
    if dev_reset.len() != 3 || !init_ok || !release_ok || !assert_ok || wp_cases_ok != Some(true) {
        r.fail(format!(
            "{tag}: the write-protect pin (BM_GPMI_CTRL1_DEV_RESET) must stay asserted at init, be released only for \
             a program or erase and asserted again at out_pm"
        ));
    }
    if !has_seq(&code, &[&format!("if (IS_ENABLED({sym}))"), "this->base.controller_wp = true;"]) {
        r.fail(format!("{tag}: the GPMI controller must hold WP# itself (controller_wp)"));
    }
    // No other write.
    for prim in [
        "nand_prog_page",
        "nand_erase_op",
        "nand_set_features",
        "nand_write_data_op",
        "->_write",
        "->_erase",
        "block_markbad(",
        "mtd_write",
        "mtd_erase",
        "writel_relaxed",
        "iowrite",
        "writeb",
        "writew",
    ] {
        if let Some(l) = code.iter().find(|l| l.contains(prim)) {
            r.fail(format!("{tag}: the patch adds `{l}` ({prim})"));
        }
    }
    let writes: Vec<&&str> = code.iter().filter(|l| l.contains("writel(")).collect();
    if writes.len() != 3 || !writes.iter().all(|l| l.contains("BM_GPMI_CTRL1_DEV_RESET")) {
        r.fail(format!("{tag}: register writes added: {writes:?} (only the three DEV_RESET ones are allowed)"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the window is block 3 alone (Kconfig range 3 3, static_assert); {} paths refuse always, {} outside \
             the window; program and erase commands reach the chip only in block 3; timing mode 0; write-protect pin \
             released only during a window program or erase; raw pages as stored",
            WINDOW_REFUSE_GUARDS.len(),
            WINDOW_CHECK_GUARDS.len()
        ));
    }
    r
}

/// Check the restore kit's root filesystem: no NAND writing tool but the restore tool, which is
/// there and started by init with the whole chip read-only and the block-3 partition; not the
/// backup kit's reader (one program on the data port), no module.
pub fn check_restore_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    for (name, _) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        if ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi") {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if base == "pr1sme-nanddump" {
            r.fail(format!(
                "{tag}: /{name}: the backup kit's reader (the restore kit runs one program on the data port)"
            ));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    if !files.iter().any(|(n, d)| n == "usr/sbin/pr1sme-nandrestore" && d.starts_with(b"\x7fELF")) {
        r.fail(format!("{tag}: no /usr/sbin/pr1sme-nandrestore"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-nandinstall")) {
        r.fail(format!("{tag}: the install kit's writer pr1sme-nandinstall in the restore kit (block 3 only)"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-hprestore")) {
        r.fail(format!("{tag}: the HP restore kit's writer pr1sme-hprestore in the restore kit (block 3 only)"));
    }
    if files.iter().any(|(n, _)| n.rsplit('/').next() == Some("pr1sme-osinstall")) {
        r.fail(format!("{tag}: the Pr1sme install kit's writer pr1sme-osinstall in the restore kit (block 3 only)"));
    }
    let inittab = files.iter().find(|(n, _)| n == "etc/inittab").map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    let want = "::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1";
    match inittab {
        Some(t) if t.lines().any(|l| l == want) => {
            if t.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains("pr1sme-nand")).count() != 1 {
                r.fail(format!("{tag}: /etc/inittab starts pr1sme-nand* more than once"));
            }
        }
        _ => r.fail(format!(
            "{tag}: /etc/inittab does not start pr1sme-nandrestore on ttyGS1 with /dev/mtd0 (read-only) and /dev/mtd1"
        )),
    }
    check_no_idle_poweroff(&mut r, tag, &files);
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool or applet but pr1sme-nandrestore, on ttyGS1; no module",
            files.len()
        ));
    }
    r
}

/// The MTD ioctls the restore tool (`tools/recovery/g2-restore/src/mtd.rs`) may make: the
/// reader's three, plus the erase and the raw page write of the window.
pub const NANDRESTORE_IOCTLS: &[&str] = &["MEMGETINFO", "MEMGETBADBLOCK", "MEMREAD", "MEMERASE", "MEMWRITE"];

/// MTD ioctls the restore tool never names.
pub const NANDRESTORE_FORBIDDEN: &[&str] = &[
    "MEMERASE64",
    "MEMWRITEOOB",
    "MEMWRITEOOB64",
    "MEMSETBADBLOCK",
    "MEMLOCK",
    "MEMUNLOCK",
    "OTPLOCK",
    "OTPERASE",
    "OTPSELECT",
    "MTDFILEMODE",
    "BLKPG",
    "O_RDWR",
    "O_WRONLY",
];

/// Check the restore tool's MTD code: only [`NANDRESTORE_IOCTLS`]; the whole-chip device opened
/// read-only and refused when writeable; `MEMERASE` exactly once, on the window device, in
/// `erase_block` after `if block != WINDOW_BLOCK` refuses; `MEMWRITE` exactly once, on the window
/// device, in `program_raw` after the window test, raw (`MTD_OPS_RAW`); the window device
/// refused unless labelled [`WINDOW_LABEL`], at block 3, one block.
pub fn check_nandrestore_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-nandrestore (mtd.rs)";
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let mut calls: Vec<(usize, String, String)> = Vec::new();
    for (n, l) in code.iter().enumerate() {
        for (i, _) in l.match_indices("ioctl(") {
            if l[..i].ends_with("libc::") || l[..i].ends_with("fn ") {
                continue;
            }
            let args: Vec<&str> = l[i + 6..].split(',').map(str::trim).collect();
            let fd = args.first().copied().unwrap_or("").to_string();
            let req = args.get(1).copied().unwrap_or("").to_string();
            if !NANDRESTORE_IOCTLS.contains(&req.as_str()) {
                r.fail(format!("{tag}: `{l}` makes the ioctl {req:?}: only {NANDRESTORE_IOCTLS:?}"));
            }
            calls.push((n, fd, req));
        }
        for w in NANDRESTORE_FORBIDDEN {
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == *w) {
                r.fail(format!("{tag}: `{l}` names {w}"));
            }
        }
    }
    let of = |req: &str| calls.iter().filter(|(_, _, q)| q == req).collect::<Vec<_>>();
    let erase = of("MEMERASE");
    let write = of("MEMWRITE");
    if erase.len() != 1 || erase[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMERASE must be made exactly once, on the window device: {erase:?}"));
    }
    if write.len() != 1 || write[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMWRITE must be made exactly once, on the window device: {write:?}"));
    }
    for (_, fd, req) in &calls {
        if (req == "MEMREAD" || req == "MEMGETBADBLOCK") && fd != "self.ro.as_raw_fd()" {
            r.fail(format!("{tag}: {req} must go to the read-only device, not {fd}"));
        }
    }
    let fn_before =
        |n: usize| code[..n].iter().rev().find(|l| l.starts_with("fn ") || l.starts_with("pub fn ")).copied();
    if let Some((n, ..)) = erase.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn erase_block(&mut self, block: u32) -> Result<(), i32> {")
            || !body.contains(&"if block != WINDOW_BLOCK {")
        {
            r.fail(format!("{tag}: MEMERASE is not in erase_block() after `if block != WINDOW_BLOCK` refuses"));
        }
    }
    if let Some((n, ..)) = write.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {")
            || !body.contains(&"if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {")
            || !body.contains(&"mode: MTD_OPS_RAW,")
        {
            r.fail(format!("{tag}: MEMWRITE is not in program_raw() after the window test, raw"));
        }
    }
    let must = [
        ("the whole-chip device opened read-only", "let ro = OpenOptions::new().read(true).open(ro_path)?;"),
        ("a writeable whole-chip device refused", "if ri.flags & MTD_WRITEABLE != 0 {"),
        ("the window's label checked", "if label != WINDOW_LABEL {"),
        ("the window's offset checked", "if offset.parse::<u64>().ok() != Some(want_offset) {"),
        ("the window must be one block", "if wi.size != geo.erasesize"),
    ];
    for (what, line) in must {
        if !code.iter().any(|l| l.starts_with(line)) {
            r.fail(format!("{tag}: {what}: `{line}` not found"));
        }
    }
    if !code.iter().any(|l| l.contains("pub const WINDOW_BLOCK: u32 = 3;")) && !src.contains("window::{") {
        r.fail(format!("{tag}: WINDOW_BLOCK not taken from the window module"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: whole chip read-only, window block 3 checked (label, offset, size); {} ioctl calls, MEMERASE and \
             MEMWRITE once each, on the window, after the window test",
            calls.len()
        ));
    }
    r
}

// --- The NAND install kit (phase 4a: blocks 0..3) ------------------------------------------------

/// The blocks the install kit may write: 0..3, the four FCB blocks of the boot area.
pub const INSTALL_WINDOW: std::ops::RangeInclusive<u32> = 0..=3;
/// The install window partition's label in the install tree (`/dev/mtd1`).
pub const INSTALL_LABEL: &str = "fcb0-3";

/// The install kit's enabled NAND controller: as [`check_restore_nand`], but the second
/// partition holds blocks 0..3 (`reg = <0x0 0x80000>`, label [`INSTALL_LABEL`]).
pub fn check_install_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 2 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly two, the whole chip read-only, then blocks 0..3",
            parts.children.len()
        ));
        return;
    }
    let reg = |p: &fdt::Node| {
        let v = p.prop("reg")?;
        (v.len() == 8).then(|| (be32(v, 0), be32(v, 4)))
    };
    let whole = &parts.children[0];
    if reg(whole) != Some((Some(0), Some(NAND_SIZE))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the first partition must be reg = <0x0 {NAND_SIZE:#x}> (the whole chip)",
            whole.name
        ));
    }
    if whole.prop("read-only").is_none() {
        r.fail(format!("{tag}: {path}/partitions/{} (the whole chip) is not read-only", whole.name));
    }
    let win = &parts.children[1];
    let start = INSTALL_WINDOW.start() * NAND_BLOCK;
    let size = (INSTALL_WINDOW.end() - INSTALL_WINDOW.start() + 1) * NAND_BLOCK;
    if reg(win) != Some((Some(start), Some(size))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the install window must be reg = <{start:#x} {size:#x}> (blocks 0..3)",
            win.name
        ));
    }
    if win.strings("label") != [INSTALL_LABEL] {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the install window must be labelled \"{INSTALL_LABEL}\"",
            win.name
        ));
    }
    if win.prop("read-only").is_some() {
        r.fail(format!("{tag}: {path}/partitions/{}: the install window is read-only: nothing to install", win.name));
    }
    for p in [whole, win] {
        if !p.children.is_empty() {
            r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
        }
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with two partitions: {}, the whole chip, read-only; {}, blocks 0..3 \
             ({start:#x}..{:#x}), the only writeable one",
            whole.name,
            win.name,
            start + size - 1
        ));
    }
}

/// The install window's integer options and the only value each may have.
pub const INSTALL_WINDOW_VALUES: &[(&str, &str)] =
    &[("PR1SME_NAND_WINDOW_FIRST", "0"), ("PR1SME_NAND_WINDOW_LAST", "3")];

fn check_install_kernel_config(r: &mut Report, cfg: &BTreeMap<String, String>) {
    let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
        .chain(BACKUP_KERNEL_FORBIDDEN.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([("PR1SME_NAND_READONLY", "the backup kit's read-only patch: not in the install kernel")])
        .collect();
    let required: Vec<(&str, &str)> = KERNEL_REQUIRED
        .iter()
        .copied()
        .chain(RESTORE_KERNEL_REQUIRED.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([(
            "PR1SME_NAND_WRITE_WINDOW",
            "every erase and program outside blocks 0..3 refused (nand-write-window.patch, nand-install-window.patch)",
        )])
        .collect();
    check_config(r, "linux.config", cfg, &forbidden, &required);
    for (sym, want) in INSTALL_WINDOW_VALUES {
        match cfg.get(*sym).map(String::as_str) {
            Some(v) if v == *want => r.ok(format!("linux.config: CONFIG_{sym}={v} (the window is blocks 0..3)")),
            v => r.fail(format!(
                "linux.config: CONFIG_{sym}={} must be {want}: the install window is blocks 0..3",
                v.unwrap_or("(unset)")
            )),
        }
    }
    let extra: Vec<&String> = cfg
        .keys()
        .filter(|k| k.starts_with("MTD") && on(cfg, k) && !BACKUP_MTD_ALLOWED.contains(&k.as_str()))
        .collect();
    if extra.is_empty() {
        r.ok(format!("linux.config: the MTD options on are only {}", BACKUP_MTD_ALLOWED.join(", ")));
    }
    for k in extra {
        r.fail(format!("linux.config: CONFIG_{k}={} is not one of the install kit's MTD options", cfg[k]));
    }
}

/// The lines the install window patch removes and adds (trimmed), in order: nothing but the
/// window's bounds (and the comment above the `static_assert`).
pub const INSTALL_PATCH_REMOVED: &[&str] = &[
    "range 3 3",
    "default 3",
    "range 3 3",
    "* Pr1sme restore kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of the",
    "* chip that may be erased or programmed. Phase 3: block 3 alone, the fourth",
    "* FCB copy of the HP Prime G2 (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 3 &&",
    "\"Pr1sme phase 3: the write window is block 3 alone\");",
];
/// See [`INSTALL_PATCH_REMOVED`].
pub const INSTALL_PATCH_ADDED: &[&str] = &[
    "range 0 3",
    "default 0",
    "range 0 3",
    "* Pr1sme install kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of the",
    "* chip that may be erased or programmed. Phase 4a: blocks 0..3, the four FCB",
    "* blocks of the HP Prime G2's boot area (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 0 &&",
    "\"Pr1sme phase 4a: the write window is blocks 0..3\");",
];

/// Check the install kit's second kernel patch (`nand-install-window.patch`,
/// `platform/nand/g2-write-window/linux/install/0001-…`): it changes `drivers/mtd/Kconfig` and
/// `include/linux/mtd/mtd.h` only, and only the window's bounds: exactly
/// [`INSTALL_PATCH_REMOVED`] replaced by [`INSTALL_PATCH_ADDED`] (Kconfig `range 0 3` for both
/// integers, `FIRST` defaulting to 0, the `static_assert` pinned to 0 and 3). Every layer of the
/// window (the first patch, checked by [`check_nand_window_patch`]) takes its bounds from these.
pub fn check_nand_install_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-install-window.patch";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ b/")).collect();
    if files != ["drivers/mtd/Kconfig", "include/linux/mtd/mtd.h"] {
        r.fail(format!("{tag}: changes {files:?}: only drivers/mtd/Kconfig and include/linux/mtd/mtd.h are allowed"));
    }
    if patch.lines().any(|l| l.starts_with("--- ") && !l.starts_with("--- a/") && l != "--- ") {
        r.fail(format!("{tag}: a file without an a/ path"));
    }
    // The diff, up to the signature line ("-- ") git puts after it.
    let body: Vec<&str> =
        patch.lines().skip_while(|l| !l.starts_with("diff --git ")).take_while(|l| *l != "-- ").collect();
    let removed: Vec<&str> =
        body.iter().filter(|l| l.starts_with('-') && !l.starts_with("---")).map(|l| l[1..].trim()).collect();
    let added: Vec<&str> =
        body.iter().filter(|l| l.starts_with('+') && !l.starts_with("+++")).map(|l| l[1..].trim()).collect();
    if removed != INSTALL_PATCH_REMOVED {
        r.fail(format!("{tag}: removes {removed:?}, expected exactly {INSTALL_PATCH_REMOVED:?}"));
    }
    if added != INSTALL_PATCH_ADDED {
        r.fail(format!("{tag}: adds {added:?}, expected exactly {INSTALL_PATCH_ADDED:?}"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the window's bounds only: Kconfig range 0 3 (FIRST default 0, LAST default 3), static_assert FIRST == 0 \
             && LAST == 3; {} lines replaced, nothing else",
            added.len()
        ));
    }
    r
}

/// Check the install kit's root filesystem: no NAND writing tool but the install tool, which is
/// there and started by init with the whole chip read-only and the blocks 0..3 partition; not
/// the backup kit's reader nor the restore kit's tool, no module.
pub fn check_install_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    for (name, _) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        if ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi") {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if ["pr1sme-nanddump", "pr1sme-nandrestore", "pr1sme-hprestore", "pr1sme-osinstall"].contains(&base) {
            r.fail(format!("{tag}: /{name}: another kit's NAND program (the install kit runs one on the data port)"));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    if !files.iter().any(|(n, d)| n == "usr/sbin/pr1sme-nandinstall" && d.starts_with(b"\x7fELF")) {
        r.fail(format!("{tag}: no /usr/sbin/pr1sme-nandinstall"));
    }
    let inittab = files.iter().find(|(n, _)| n == "etc/inittab").map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    let want = "::respawn:/usr/sbin/pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1";
    match inittab {
        Some(t) if t.lines().any(|l| l == want) => {
            if t.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains("pr1sme-nand")).count() != 1 {
                r.fail(format!("{tag}: /etc/inittab starts pr1sme-nand* more than once"));
            }
        }
        _ => r.fail(format!(
            "{tag}: /etc/inittab does not start pr1sme-nandinstall on ttyGS1 with /dev/mtd0 (read-only) and /dev/mtd1"
        )),
    }
    check_no_idle_poweroff(&mut r, tag, &files);
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool or applet but pr1sme-nandinstall, on ttyGS1; no module",
            files.len()
        ));
    }
    r
}

/// Check the install tool's MTD code (`tools/recovery/g2-install/src/mtd.rs`): the restore
/// tool's rules ([`check_nandrestore_source`]: only [`NANDRESTORE_IOCTLS`], the whole chip
/// read-only, `MEMERASE` and `MEMWRITE` once each on the window device, raw), with the window
/// blocks 0..3: `MEMERASE` in `erase_block` after `if !block_in_window(block)` refuses, the window
/// device refused unless labelled [`INSTALL_LABEL`], at block 0, four blocks.
pub fn check_nandinstall_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-nandinstall (mtd.rs)";
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let mut calls: Vec<(usize, String, String)> = Vec::new();
    for (n, l) in code.iter().enumerate() {
        for (i, _) in l.match_indices("ioctl(") {
            if l[..i].ends_with("libc::") || l[..i].ends_with("fn ") {
                continue;
            }
            let args: Vec<&str> = l[i + 6..].split(',').map(str::trim).collect();
            let fd = args.first().copied().unwrap_or("").to_string();
            let req = args.get(1).copied().unwrap_or("").to_string();
            if !NANDRESTORE_IOCTLS.contains(&req.as_str()) {
                r.fail(format!("{tag}: `{l}` makes the ioctl {req:?}: only {NANDRESTORE_IOCTLS:?}"));
            }
            calls.push((n, fd, req));
        }
        for w in NANDRESTORE_FORBIDDEN {
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == *w) {
                r.fail(format!("{tag}: `{l}` names {w}"));
            }
        }
    }
    let of = |req: &str| calls.iter().filter(|(_, _, q)| q == req).collect::<Vec<_>>();
    let erase = of("MEMERASE");
    let write = of("MEMWRITE");
    if erase.len() != 1 || erase[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMERASE must be made exactly once, on the window device: {erase:?}"));
    }
    if write.len() != 1 || write[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMWRITE must be made exactly once, on the window device: {write:?}"));
    }
    for (_, fd, req) in &calls {
        if (req == "MEMREAD" || req == "MEMGETBADBLOCK") && fd != "self.ro.as_raw_fd()" {
            r.fail(format!("{tag}: {req} must go to the read-only device, not {fd}"));
        }
    }
    let fn_before =
        |n: usize| code[..n].iter().rev().find(|l| l.starts_with("fn ") || l.starts_with("pub fn ")).copied();
    if let Some((n, ..)) = erase.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn erase_block(&mut self, block: u32) -> Result<(), i32> {")
            || !body.contains(&"if !block_in_window(block) {")
        {
            r.fail(format!("{tag}: MEMERASE is not in erase_block() after `if !block_in_window(block)` refuses"));
        }
    }
    if let Some((n, ..)) = write.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {")
            || !body.contains(&"if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {")
            || !body.contains(&"mode: MTD_OPS_RAW,")
        {
            r.fail(format!("{tag}: MEMWRITE is not in program_raw() after the window test, raw"));
        }
    }
    let must = [
        ("the whole-chip device opened read-only", "let ro = OpenOptions::new().read(true).open(ro_path)?;"),
        ("a writeable whole-chip device refused", "if ri.flags & MTD_WRITEABLE != 0 {"),
        ("the window's label checked", "if label != WINDOW_LABEL {"),
        ("the window's offset checked", "if offset.parse::<u64>().ok() != Some(want_offset) {"),
        ("the window must be blocks 0..3", "if u64::from(wi.size) != want_size"),
        (
            "the window's size is blocks WINDOW_FIRST..=WINDOW_LAST",
            "let want_size = u64::from(WINDOW_LAST - WINDOW_FIRST + 1) * u64::from(geo.erasesize);",
        ),
    ];
    for (what, line) in must {
        if !code.iter().any(|l| l.starts_with(line)) {
            r.fail(format!("{tag}: {what}: `{line}` not found"));
        }
    }
    if !src.contains("use crate::window::{") {
        r.fail(format!("{tag}: the window not taken from the window module"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: whole chip read-only, window blocks 0..3 checked (label, offset, size); {} ioctl calls, MEMERASE \
             and MEMWRITE once each, on the window, after the window test",
            calls.len()
        ));
    }
    r
}

// --- The HP restore kit (HP OS back from the backup: blocks 4..4095) ------------------------------------------------

/// The blocks the HP restore kit may write: 4..4095, the whole chip but the FCB blocks.
pub const HPRESTORE_WINDOW: std::ops::RangeInclusive<u32> = 4..=4095;
/// The window partition's label in the HP restore tree (`/dev/mtd1`).
pub const HPRESTORE_LABEL: &str = "hp-restore";

/// The HP restore kit's enabled NAND controller: as [`check_install_nand`], but the second
/// partition holds blocks 4..4095 (`reg = <0x80000 0x1ff80000>`, label [`HPRESTORE_LABEL`]).
pub fn check_hprestore_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 2 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly two, the whole chip read-only, then blocks 4..4095",
            parts.children.len()
        ));
        return;
    }
    let reg = |p: &fdt::Node| {
        let v = p.prop("reg")?;
        (v.len() == 8).then(|| (be32(v, 0), be32(v, 4)))
    };
    let whole = &parts.children[0];
    if reg(whole) != Some((Some(0), Some(NAND_SIZE))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the first partition must be reg = <0x0 {NAND_SIZE:#x}> (the whole chip)",
            whole.name
        ));
    }
    if whole.prop("read-only").is_none() {
        r.fail(format!("{tag}: {path}/partitions/{} (the whole chip) is not read-only", whole.name));
    }
    let win = &parts.children[1];
    let start = HPRESTORE_WINDOW.start() * NAND_BLOCK;
    let size = (HPRESTORE_WINDOW.end() - HPRESTORE_WINDOW.start() + 1) * NAND_BLOCK;
    if reg(win) != Some((Some(start), Some(size))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the window must be reg = <{start:#x} {size:#x}> (blocks 4..4095)",
            win.name
        ));
    }
    if win.strings("label") != [HPRESTORE_LABEL] {
        r.fail(format!("{tag}: {path}/partitions/{}: the window must be labelled \"{HPRESTORE_LABEL}\"", win.name));
    }
    if win.prop("read-only").is_some() {
        r.fail(format!("{tag}: {path}/partitions/{}: the window is read-only: nothing to restore", win.name));
    }
    for p in [whole, win] {
        if !p.children.is_empty() {
            r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
        }
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with two partitions: {}, the whole chip, read-only; {}, blocks 4..4095 \
             ({start:#x}..{:#x}), the only writeable one",
            whole.name,
            win.name,
            start + size - 1
        ));
    }
}

/// The HP restore window's integer options and the only value each may have.
pub const HPRESTORE_WINDOW_VALUES: &[(&str, &str)] =
    &[("PR1SME_NAND_WINDOW_FIRST", "4"), ("PR1SME_NAND_WINDOW_LAST", "4095")];

fn check_hprestore_kernel_config(r: &mut Report, cfg: &BTreeMap<String, String>) {
    let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
        .chain(BACKUP_KERNEL_FORBIDDEN.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([("PR1SME_NAND_READONLY", "the backup kit's read-only patch: not in the HP restore kernel")])
        .collect();
    let required: Vec<(&str, &str)> = KERNEL_REQUIRED
        .iter()
        .copied()
        .chain(RESTORE_KERNEL_REQUIRED.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([(
            "PR1SME_NAND_WRITE_WINDOW",
            "every erase and program outside blocks 4..4095 refused (nand-write-window.patch, nand-hprestore-window.patch)",
        )])
        .collect();
    check_config(r, "linux.config", cfg, &forbidden, &required);
    for (sym, want) in HPRESTORE_WINDOW_VALUES {
        match cfg.get(*sym).map(String::as_str) {
            Some(v) if v == *want => r.ok(format!("linux.config: CONFIG_{sym}={v} (the window is blocks 4..4095)")),
            v => r.fail(format!(
                "linux.config: CONFIG_{sym}={} must be {want}: the HP restore window is blocks 4..4095",
                v.unwrap_or("(unset)")
            )),
        }
    }
    let extra: Vec<&String> = cfg
        .keys()
        .filter(|k| k.starts_with("MTD") && on(cfg, k) && !BACKUP_MTD_ALLOWED.contains(&k.as_str()))
        .collect();
    if extra.is_empty() {
        r.ok(format!("linux.config: the MTD options on are only {}", BACKUP_MTD_ALLOWED.join(", ")));
    }
    for k in extra {
        r.fail(format!("linux.config: CONFIG_{k}={} is not one of the HP restore kit's MTD options", cfg[k]));
    }
}

/// The lines the HP restore window patch removes and adds (trimmed), in order: the window's bounds
/// (and the comment above the `static_assert`), and the bad-block table honoured again on erase for
/// a window from block 4 on.
pub const HPRESTORE_PATCH_REMOVED: &[&str] = &[
    "range 3 3",
    "default 3",
    "range 3 3",
    "default 3",
    "if (!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "* Pr1sme restore kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of the",
    "* chip that may be erased or programmed. Phase 3: block 3 alone, the fourth",
    "* FCB copy of the HP Prime G2 (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 3 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 3,",
    "\"Pr1sme phase 3: the write window is block 3 alone\");",
];
/// See [`HPRESTORE_PATCH_REMOVED`].
pub const HPRESTORE_PATCH_ADDED: &[&str] = &[
    "range 4 4095",
    "default 4",
    "range 4 4095",
    "default 4095",
    "* A window from block 4 on (the HP restore kit) holds no FCB",
    "* block: the in-RAM table is honoured, a bad block never erased.",
    "if ((!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) ||",
    "PR1SME_NAND_WINDOW_FIRST >= 4) &&",
    "* Pr1sme HP restore kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks",
    "* of the chip that may be erased or programmed: blocks 4..4095, the whole chip",
    "* but the four FCB blocks (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 4 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 4095,",
    "\"Pr1sme HP restore kit: the write window is blocks 4..4095\");",
];

/// Check the HP restore kit's second kernel patch (`nand-hprestore-window.patch`,
/// `platform/nand/g2-write-window/linux/hprestore/0001-…`): it changes `drivers/mtd/Kconfig`,
/// `drivers/mtd/nand/raw/nand_base.c` and `include/linux/mtd/mtd.h` only, and only by exactly
/// [`HPRESTORE_PATCH_REMOVED`] replaced by [`HPRESTORE_PATCH_ADDED`]: Kconfig `range 4 4095` for both
/// integers (defaults 4 and 4095), the `static_assert` pinned to 4 and 4095, and `nand_erase_nand`
/// honouring the bad-block table again for a window from block 4 on (a stricter rule than the
/// first patch's, which must erase HP's FCB blocks whatever the table says).
pub fn check_nand_hprestore_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-hprestore-window.patch";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ b/")).collect();
    if files != ["drivers/mtd/Kconfig", "drivers/mtd/nand/raw/nand_base.c", "include/linux/mtd/mtd.h"] {
        r.fail(format!(
            "{tag}: changes {files:?}: only drivers/mtd/Kconfig, drivers/mtd/nand/raw/nand_base.c and \
             include/linux/mtd/mtd.h are allowed"
        ));
    }
    if patch.lines().any(|l| l.starts_with("--- ") && !l.starts_with("--- a/") && l != "--- ") {
        r.fail(format!("{tag}: a file without an a/ path"));
    }
    let body: Vec<&str> =
        patch.lines().skip_while(|l| !l.starts_with("diff --git ")).take_while(|l| *l != "-- ").collect();
    let removed: Vec<&str> =
        body.iter().filter(|l| l.starts_with('-') && !l.starts_with("---")).map(|l| l[1..].trim()).collect();
    let added: Vec<&str> =
        body.iter().filter(|l| l.starts_with('+') && !l.starts_with("+++")).map(|l| l[1..].trim()).collect();
    if removed != HPRESTORE_PATCH_REMOVED {
        r.fail(format!("{tag}: removes {removed:?}, expected exactly {HPRESTORE_PATCH_REMOVED:?}"));
    }
    if added != HPRESTORE_PATCH_ADDED {
        r.fail(format!("{tag}: adds {added:?}, expected exactly {HPRESTORE_PATCH_ADDED:?}"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the window's bounds (Kconfig range 4 4095, static_assert FIRST == 4 && LAST == 4095) and the \
             bad-block table honoured on erase; {} lines replaced, nothing else",
            added.len()
        ));
    }
    r
}

/// Check the HP restore kit's root filesystem: no NAND writing tool but the restore tool, which is
/// there and started by init with the whole chip read-only and the blocks 4..4095 partition; no
/// other kit's NAND program, no module.
pub fn check_hprestore_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    for (name, _) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        if ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi") {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if ["pr1sme-nanddump", "pr1sme-nandrestore", "pr1sme-nandinstall", "pr1sme-osinstall"].contains(&base) {
            r.fail(format!(
                "{tag}: /{name}: another kit's NAND program (the HP restore kit runs one on the data port)"
            ));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    if !files.iter().any(|(n, d)| n == "usr/sbin/pr1sme-hprestore" && d.starts_with(b"\x7fELF")) {
        r.fail(format!("{tag}: no /usr/sbin/pr1sme-hprestore"));
    }
    let inittab = files.iter().find(|(n, _)| n == "etc/inittab").map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    let want = "::respawn:/usr/sbin/pr1sme-hprestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1";
    match inittab {
        Some(t) if t.lines().any(|l| l == want) => {
            if t.lines()
                .filter(|l| {
                    !l.trim_start().starts_with('#')
                        && ["pr1sme-nand", "pr1sme-hp", "pr1sme-os"].iter().any(|t| l.contains(t))
                })
                .count()
                != 1
            {
                r.fail(format!("{tag}: /etc/inittab starts a NAND tool more than once"));
            }
        }
        _ => r.fail(format!(
            "{tag}: /etc/inittab does not start pr1sme-hprestore on ttyGS1 with /dev/mtd0 (read-only) and /dev/mtd1"
        )),
    }
    check_no_idle_poweroff(&mut r, tag, &files);
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool or applet but pr1sme-hprestore, on ttyGS1; no module",
            files.len()
        ));
    }
    r
}

/// Check the HP restore tool's MTD code (`tools/recovery/g2-hprestore/src/mtd.rs`): the install
/// tool's rules ([`check_nandinstall_source`]), with the window blocks 4..4095: the window device
/// refused unless labelled [`HPRESTORE_LABEL`], at block 4, through the chip's last block; reads
/// only inside the window.
pub fn check_hprestore_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-hprestore (mtd.rs)";
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let mut calls: Vec<(usize, String, String)> = Vec::new();
    for (n, l) in code.iter().enumerate() {
        for (i, _) in l.match_indices("ioctl(") {
            if l[..i].ends_with("libc::") || l[..i].ends_with("fn ") {
                continue;
            }
            let args: Vec<&str> = l[i + 6..].split(',').map(str::trim).collect();
            let fd = args.first().copied().unwrap_or("").to_string();
            let req = args.get(1).copied().unwrap_or("").to_string();
            if !NANDRESTORE_IOCTLS.contains(&req.as_str()) {
                r.fail(format!("{tag}: `{l}` makes the ioctl {req:?}: only {NANDRESTORE_IOCTLS:?}"));
            }
            calls.push((n, fd, req));
        }
        for w in NANDRESTORE_FORBIDDEN {
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == *w) {
                r.fail(format!("{tag}: `{l}` names {w}"));
            }
        }
    }
    let of = |req: &str| calls.iter().filter(|(_, _, q)| q == req).collect::<Vec<_>>();
    let erase = of("MEMERASE");
    let write = of("MEMWRITE");
    if erase.len() != 1 || erase[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMERASE must be made exactly once, on the window device: {erase:?}"));
    }
    if write.len() != 1 || write[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMWRITE must be made exactly once, on the window device: {write:?}"));
    }
    for (_, fd, req) in &calls {
        if (req == "MEMREAD" || req == "MEMGETBADBLOCK") && fd != "self.ro.as_raw_fd()" {
            r.fail(format!("{tag}: {req} must go to the read-only device, not {fd}"));
        }
    }
    let fn_before =
        |n: usize| code[..n].iter().rev().find(|l| l.starts_with("fn ") || l.starts_with("pub fn ")).copied();
    if let Some((n, ..)) = erase.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn erase_block(&mut self, block: u32) -> Result<(), i32> {")
            || !body.contains(&"if !block_in_window(block) {")
        {
            r.fail(format!("{tag}: MEMERASE is not in erase_block() after `if !block_in_window(block)` refuses"));
        }
    }
    if let Some((n, ..)) = write.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {")
            || !body.contains(&"if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {")
            || !body.contains(&"mode: MTD_OPS_RAW,")
        {
            r.fail(format!("{tag}: MEMWRITE is not in program_raw() after the window test, raw"));
        }
    }
    let must = [
        ("the whole-chip device opened read-only", "let ro = OpenOptions::new().read(true).open(ro_path)?;"),
        ("a writeable whole-chip device refused", "if ri.flags & MTD_WRITEABLE != 0 {"),
        ("the window's label checked", "if label != WINDOW_LABEL {"),
        ("the window's offset checked", "if offset.parse::<u64>().ok() != Some(want_offset) {"),
        ("the window must be blocks 4..4095", "if u64::from(wi.size) != want_size"),
        (
            "the window's size is blocks WINDOW_FIRST.. to the chip's end",
            "let want_size = u64::from(geo.blocks() - WINDOW_FIRST) * u64::from(geo.erasesize);",
        ),
        (
            "a chip larger than the window refused",
            "if !geo.is_sane() || geo.blocks() <= WINDOW_FIRST || geo.blocks() > WINDOW_LAST + 1 {",
        ),
        ("reads only inside the chip", "|| page >= self.geo.blocks() * self.geo.pages_per_block()"),
    ];
    for (what, line) in must {
        if !code.iter().any(|l| l.starts_with(line)) {
            r.fail(format!("{tag}: {what}: `{line}` not found"));
        }
    }
    let read_at =
        code.iter().position(|l| *l == "fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {");
    if read_at.and_then(|i| code.get(i + 1)) != Some(&"if !in_window(&self.geo, page)") {
        r.fail(format!(
            "{tag}: read_raw() does not start by refusing a page outside the window: reads only inside the window"
        ));
    }
    if !src.contains("use crate::window::{") {
        r.fail(format!("{tag}: the window not taken from the window module"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: whole chip read-only, window blocks 4..4095 checked (label, offset, size); {} ioctl calls, \
             MEMERASE and MEMWRITE once each, on the window, after the window test",
            calls.len()
        ));
    }
    r
}

// --- The Pr1sme install kit (Pr1sme alone in the NAND: blocks 12..4095) ------------------------------------------------

/// The blocks the Pr1sme install kit may write: 12..4095 (HP's firmware images, erased, and Pr1sme's region).
pub const OSINSTALL_WINDOW: std::ops::RangeInclusive<u32> = 12..=4095;
/// The window partition's label in the Pr1sme install tree (`/dev/mtd1`).
pub const OSINSTALL_LABEL: &str = "pr1sme-os";

/// The Pr1sme install kit's enabled NAND controller: as [`check_install_nand`], but the second
/// partition holds blocks 12..4095 (`reg = <0x80000 0x1ff80000>`, label [`OSINSTALL_LABEL`]).
pub fn check_osinstall_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 2 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly two, the whole chip read-only, then blocks 12..4095",
            parts.children.len()
        ));
        return;
    }
    let reg = |p: &fdt::Node| {
        let v = p.prop("reg")?;
        (v.len() == 8).then(|| (be32(v, 0), be32(v, 4)))
    };
    let whole = &parts.children[0];
    if reg(whole) != Some((Some(0), Some(NAND_SIZE))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the first partition must be reg = <0x0 {NAND_SIZE:#x}> (the whole chip)",
            whole.name
        ));
    }
    if whole.prop("read-only").is_none() {
        r.fail(format!("{tag}: {path}/partitions/{} (the whole chip) is not read-only", whole.name));
    }
    let win = &parts.children[1];
    let start = OSINSTALL_WINDOW.start() * NAND_BLOCK;
    let size = (OSINSTALL_WINDOW.end() - OSINSTALL_WINDOW.start() + 1) * NAND_BLOCK;
    if reg(win) != Some((Some(start), Some(size))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the window must be reg = <{start:#x} {size:#x}> (blocks 12..4095)",
            win.name
        ));
    }
    if win.strings("label") != [OSINSTALL_LABEL] {
        r.fail(format!("{tag}: {path}/partitions/{}: the window must be labelled \"{OSINSTALL_LABEL}\"", win.name));
    }
    if win.prop("read-only").is_some() {
        r.fail(format!("{tag}: {path}/partitions/{}: the window is read-only: nothing to restore", win.name));
    }
    for p in [whole, win] {
        if !p.children.is_empty() {
            r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
        }
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with two partitions: {}, the whole chip, read-only; {}, blocks 12..4095 \
             ({start:#x}..{:#x}), the only writeable one",
            whole.name,
            win.name,
            start + size - 1
        ));
    }
}

/// The Pr1sme install window's integer options and the only value each may have.
pub const OSINSTALL_WINDOW_VALUES: &[(&str, &str)] =
    &[("PR1SME_NAND_WINDOW_FIRST", "12"), ("PR1SME_NAND_WINDOW_LAST", "4095")];

fn check_osinstall_kernel_config(r: &mut Report, cfg: &BTreeMap<String, String>) {
    let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
        .chain(BACKUP_KERNEL_FORBIDDEN.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([("PR1SME_NAND_READONLY", "the backup kit's read-only patch: not in the Pr1sme install kernel")])
        .collect();
    let required: Vec<(&str, &str)> = KERNEL_REQUIRED
        .iter()
        .copied()
        .chain(RESTORE_KERNEL_REQUIRED.iter().copied().filter(|(s, _)| *s != "PR1SME_NAND_WRITE_WINDOW"))
        .chain([(
            "PR1SME_NAND_WRITE_WINDOW",
            "every erase and program outside blocks 12..4095 refused (nand-write-window.patch, nand-osinstall-window.patch)",
        )])
        .collect();
    check_config(r, "linux.config", cfg, &forbidden, &required);
    for (sym, want) in OSINSTALL_WINDOW_VALUES {
        match cfg.get(*sym).map(String::as_str) {
            Some(v) if v == *want => r.ok(format!("linux.config: CONFIG_{sym}={v} (the window is blocks 12..4095)")),
            v => r.fail(format!(
                "linux.config: CONFIG_{sym}={} must be {want}: the Pr1sme install window is blocks 12..4095",
                v.unwrap_or("(unset)")
            )),
        }
    }
    let extra: Vec<&String> = cfg
        .keys()
        .filter(|k| k.starts_with("MTD") && on(cfg, k) && !BACKUP_MTD_ALLOWED.contains(&k.as_str()))
        .collect();
    if extra.is_empty() {
        r.ok(format!("linux.config: the MTD options on are only {}", BACKUP_MTD_ALLOWED.join(", ")));
    }
    for k in extra {
        r.fail(format!("linux.config: CONFIG_{k}={} is not one of the Pr1sme install kit's MTD options", cfg[k]));
    }
}

/// The lines the Pr1sme install window patch removes and adds (trimmed), in order: the window's bounds
/// (and the comment above the `static_assert`), and the bad-block table honoured again on erase for
/// a window from block 4 on.
pub const OSINSTALL_PATCH_REMOVED: &[&str] = &[
    "range 3 3",
    "default 3",
    "range 3 3",
    "default 3",
    "if (!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "* Pr1sme restore kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of the",
    "* chip that may be erased or programmed. Phase 3: block 3 alone, the fourth",
    "* FCB copy of the HP Prime G2 (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 3 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 3,",
    "\"Pr1sme phase 3: the write window is block 3 alone\");",
];
/// See [`OSINSTALL_PATCH_REMOVED`].
pub const OSINSTALL_PATCH_ADDED: &[&str] = &[
    "range 12 4095",
    "default 12",
    "range 12 4095",
    "default 4095",
    "* A window from block 4 on (the Pr1sme install kit) holds no FCB",
    "* block: the in-RAM table is honoured, a bad block never erased.",
    "if ((!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) ||",
    "PR1SME_NAND_WINDOW_FIRST >= 4) &&",
    "* Pr1sme install kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of",
    "* the chip that may be erased or programmed: blocks 12..4095, HP's firmware",
    "* images and Pr1sme's region (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 12 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 4095,",
    "\"Pr1sme install kit: the write window is blocks 12..4095\");",
];

/// Check the Pr1sme install kit's second kernel patch (`nand-osinstall-window.patch`,
/// `platform/nand/g2-write-window/linux/osinstall/0001-…`): it changes `drivers/mtd/Kconfig`,
/// `drivers/mtd/nand/raw/nand_base.c` and `include/linux/mtd/mtd.h` only, and only by exactly
/// [`OSINSTALL_PATCH_REMOVED`] replaced by [`OSINSTALL_PATCH_ADDED`]: Kconfig `range 4 4095` for both
/// integers (defaults 4 and 4095), the `static_assert` pinned to 4 and 4095, and `nand_erase_nand`
/// honouring the bad-block table again for a window from block 4 on (a stricter rule than the
/// first patch's, which must erase HP's FCB blocks whatever the table says).
pub fn check_nand_osinstall_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-osinstall-window.patch";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ b/")).collect();
    if files != ["drivers/mtd/Kconfig", "drivers/mtd/nand/raw/nand_base.c", "include/linux/mtd/mtd.h"] {
        r.fail(format!(
            "{tag}: changes {files:?}: only drivers/mtd/Kconfig, drivers/mtd/nand/raw/nand_base.c and \
             include/linux/mtd/mtd.h are allowed"
        ));
    }
    if patch.lines().any(|l| l.starts_with("--- ") && !l.starts_with("--- a/") && l != "--- ") {
        r.fail(format!("{tag}: a file without an a/ path"));
    }
    let body: Vec<&str> =
        patch.lines().skip_while(|l| !l.starts_with("diff --git ")).take_while(|l| *l != "-- ").collect();
    let removed: Vec<&str> =
        body.iter().filter(|l| l.starts_with('-') && !l.starts_with("---")).map(|l| l[1..].trim()).collect();
    let added: Vec<&str> =
        body.iter().filter(|l| l.starts_with('+') && !l.starts_with("+++")).map(|l| l[1..].trim()).collect();
    if removed != OSINSTALL_PATCH_REMOVED {
        r.fail(format!("{tag}: removes {removed:?}, expected exactly {OSINSTALL_PATCH_REMOVED:?}"));
    }
    if added != OSINSTALL_PATCH_ADDED {
        r.fail(format!("{tag}: adds {added:?}, expected exactly {OSINSTALL_PATCH_ADDED:?}"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the window's bounds (Kconfig range 12 4095, static_assert FIRST == 12 && LAST == 4095) and the \
             bad-block table honoured on erase; {} lines replaced, nothing else",
            added.len()
        ));
    }
    r
}

/// Check the Pr1sme install kit's root filesystem: no NAND writing tool but the install tool, which is
/// there and started by init with the whole chip read-only and the blocks 12..4095 partition; no
/// other kit's NAND program, no module.
pub fn check_osinstall_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    for (name, _) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        if ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi") {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if ["pr1sme-nanddump", "pr1sme-nandrestore", "pr1sme-nandinstall", "pr1sme-hprestore"].contains(&base) {
            r.fail(format!(
                "{tag}: /{name}: another kit's NAND program (the Pr1sme install kit runs one on the data port)"
            ));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    if !files.iter().any(|(n, d)| n == "usr/sbin/pr1sme-osinstall" && d.starts_with(b"\x7fELF")) {
        r.fail(format!("{tag}: no /usr/sbin/pr1sme-osinstall"));
    }
    let inittab = files.iter().find(|(n, _)| n == "etc/inittab").map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    let want = "::respawn:/usr/sbin/pr1sme-osinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1";
    match inittab {
        Some(t) if t.lines().any(|l| l == want) => {
            if t.lines()
                .filter(|l| {
                    !l.trim_start().starts_with('#')
                        && ["pr1sme-nand", "pr1sme-hp", "pr1sme-os"].iter().any(|t| l.contains(t))
                })
                .count()
                != 1
            {
                r.fail(format!("{tag}: /etc/inittab starts a NAND tool more than once"));
            }
        }
        _ => r.fail(format!(
            "{tag}: /etc/inittab does not start pr1sme-osinstall on ttyGS1 with /dev/mtd0 (read-only) and /dev/mtd1"
        )),
    }
    check_no_idle_poweroff(&mut r, tag, &files);
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool or applet but pr1sme-osinstall, on ttyGS1; no module",
            files.len()
        ));
    }
    r
}

/// Check the Pr1sme install tool's MTD code (`tools/recovery/g2-osinstall/src/mtd.rs`): the install
/// tool's rules ([`check_nandinstall_source`]), with the window blocks 12..4095: the window device
/// refused unless labelled [`OSINSTALL_LABEL`], at block 12, through the chip's last block; reads
/// only inside the window.
pub fn check_osinstall_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-osinstall (mtd.rs)";
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let mut calls: Vec<(usize, String, String)> = Vec::new();
    for (n, l) in code.iter().enumerate() {
        for (i, _) in l.match_indices("ioctl(") {
            if l[..i].ends_with("libc::") || l[..i].ends_with("fn ") {
                continue;
            }
            let args: Vec<&str> = l[i + 6..].split(',').map(str::trim).collect();
            let fd = args.first().copied().unwrap_or("").to_string();
            let req = args.get(1).copied().unwrap_or("").to_string();
            if !NANDRESTORE_IOCTLS.contains(&req.as_str()) {
                r.fail(format!("{tag}: `{l}` makes the ioctl {req:?}: only {NANDRESTORE_IOCTLS:?}"));
            }
            calls.push((n, fd, req));
        }
        for w in NANDRESTORE_FORBIDDEN {
            if l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == *w) {
                r.fail(format!("{tag}: `{l}` names {w}"));
            }
        }
    }
    let of = |req: &str| calls.iter().filter(|(_, _, q)| q == req).collect::<Vec<_>>();
    let erase = of("MEMERASE");
    let write = of("MEMWRITE");
    if erase.len() != 1 || erase[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMERASE must be made exactly once, on the window device: {erase:?}"));
    }
    if write.len() != 1 || write[0].1 != "self.rw.as_raw_fd()" {
        r.fail(format!("{tag}: MEMWRITE must be made exactly once, on the window device: {write:?}"));
    }
    for (_, fd, req) in &calls {
        if (req == "MEMREAD" || req == "MEMGETBADBLOCK") && fd != "self.ro.as_raw_fd()" {
            r.fail(format!("{tag}: {req} must go to the read-only device, not {fd}"));
        }
    }
    let fn_before =
        |n: usize| code[..n].iter().rev().find(|l| l.starts_with("fn ") || l.starts_with("pub fn ")).copied();
    if let Some((n, ..)) = erase.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn erase_block(&mut self, block: u32) -> Result<(), i32> {")
            || !body.contains(&"if !block_in_window(block) {")
        {
            r.fail(format!("{tag}: MEMERASE is not in erase_block() after `if !block_in_window(block)` refuses"));
        }
    }
    if let Some((n, ..)) = write.first() {
        let body: Vec<&str> = code[..*n].iter().rev().take_while(|l| !l.starts_with("fn ")).copied().collect();
        if fn_before(*n) != Some("fn program_raw(&mut self, page: u32, raw: &[u8]) -> Result<(), i32> {")
            || !body.contains(&"if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {")
            || !body.contains(&"mode: MTD_OPS_RAW,")
        {
            r.fail(format!("{tag}: MEMWRITE is not in program_raw() after the window test, raw"));
        }
    }
    let must = [
        ("the whole-chip device opened read-only", "let ro = OpenOptions::new().read(true).open(ro_path)?;"),
        ("a writeable whole-chip device refused", "if ri.flags & MTD_WRITEABLE != 0 {"),
        ("the window's label checked", "if label != WINDOW_LABEL {"),
        ("the window's offset checked", "if offset.parse::<u64>().ok() != Some(want_offset) {"),
        ("the window must be blocks 12..4095", "if u64::from(wi.size) != want_size"),
        (
            "the window's size is blocks WINDOW_FIRST.. to the chip's end",
            "let want_size = u64::from(geo.blocks() - WINDOW_FIRST) * u64::from(geo.erasesize);",
        ),
        (
            "a chip larger than the window refused",
            "if !geo.is_sane() || geo.blocks() <= WINDOW_FIRST || geo.blocks() > WINDOW_LAST + 1 {",
        ),
        ("reads only inside the chip", "|| page >= self.geo.blocks() * self.geo.pages_per_block()"),
    ];
    for (what, line) in must {
        if !code.iter().any(|l| l.starts_with(line)) {
            r.fail(format!("{tag}: {what}: `{line}` not found"));
        }
    }
    let read_at =
        code.iter().position(|l| *l == "fn read_raw(&mut self, page: u32, out: &mut [u8]) -> Result<(), i32> {");
    if read_at.and_then(|i| code.get(i + 1)) != Some(&"if !in_window(&self.geo, page)") {
        r.fail(format!(
            "{tag}: read_raw() does not start by refusing a page outside the window: reads only inside the window"
        ));
    }
    if !src.contains("use crate::window::{") {
        r.fail(format!("{tag}: the window not taken from the window module"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: whole chip read-only, window blocks 12..4095 checked (label, offset, size); {} ioctl calls, \
             MEMERASE and MEMWRITE once each, on the window, after the window test",
            calls.len()
        ));
    }
    r
}

/// The functions of the loader's `hw.rs` that may contain `write_volatile`: the two register
/// writers (whose addresses are the documented list, `Reg`), the breadcrumb, HP's DCD (only at
/// `dcd::allowed` addresses), the copy of HP's image (only inside DRAM) and the trail (only inside
/// its on-chip RAM words, install-design §9.9: [`LOADER_TRAIL_W`]).
pub const LOADER_WRITERS: &[&str] = &["w32", "w16", "dcd_write", "dram_copy", "trail_w"];

/// `trail_w`'s first line: the trail's memory only (`trail::BASE..trail::END`, word aligned).
pub const LOADER_TRAIL_W: &str = "if !(trail::BASE..trail::END).contains(&addr) || !addr.is_multiple_of(4) {";

/// The trail's memory (`platform/g2-loader/src/trail.rs`): these lines, so that it lies above the
/// first stage's stack (0x0090F760) and below the ROM's data (0x00910000), clear of the image the
/// ROM loads.
pub const LOADER_TRAIL_LINES: &[&str] = &[
    "pub const BASE: u32 = 0x0090_F800;",
    "pub const PREV: u32 = 0x0090_F900;",
    "pub const END: u32 = PREV + 4 * WORDS as u32;",
    "pub const RING: usize = 32;",
    "pub const WORDS: usize = 4 + RING;",
    "const _: () = assert!(BASE >= 0x0090_F760 && BASE & 3 == 0);",
    "const _: () = assert!(END <= 0x0091_0000 && PREV >= BASE + 4 * WORDS as u32);",
];

/// The registers only the GPMI start-up (`gpmi_start`: the ROM did not leave the NAND controller
/// running, a RAM test; only in the RAM-test build) may write, and only so: the GPMI's clocks gated
/// while the ENFC clock (CS2CDR, its 12 bits: `RAMTEST_ENFC`, the ROM's recorded bits or 22 MHz) is
/// set, clocks OR-ed on, the NAND pads, the APBH-DMA's burst bits after its block reset, the
/// timing. Its block resets are `stmp_reset`'s ([`LOADER_BLOCK_RESET`]).
pub const LOADER_GPMI_START: &[&str] = &[
    "w32(Reg::CcmCcgr4, r32(regs::CCM_CCGR4) & !regs::CCGR4_GPMI);",
    "w32(Reg::CcmCs2cdr, (r32(regs::CCM_CS2CDR) & !regs::CS2CDR_ENFC_MASK) | regs::RAMTEST_ENFC);",
    "w32(Reg::CcmCcgr0, r32(regs::CCM_CCGR0) | regs::CCGR0_APBHDMA);",
    "w32(Reg::CcmCcgr4, r32(regs::CCM_CCGR4) | regs::CCGR4_GPMI);",
    "w32(Reg::NandPadCtl(i), v);",
    "w32(Reg::NandPadMux(i), 0);",
    "w32(Reg::ApbhCtrl0Set, regs::APBH_BURST);",
    "w32(Reg::GpmiTiming0, regs::RAMTEST_TIMING0);",
    "w32(Reg::GpmiTiming1, regs::RAMTEST_TIMING1);",
];

/// The NAND path's blocks on the i.MX6UL/ULL (`imx6ul.dtsi`: `dma_apbh` 0x01804000, `gpmi`
/// 0x01806000, `bch` 0x01808000) and their clock gates (`clk-imx6ul.c`: `apbh_dma` CCGR0 CG2;
/// `per_bch` CCGR4 CG6, `gpmi_bch_apb`, `gpmi_bch`, `gpmi_io`, `gpmi_apb` CG12..15): the lines
/// `regs.rs` must hold. (#96 put the APBH-DMA at 0x01800000, nothing on the 6ULL: RAM test 3's CPU
/// exception, install-design §9.7.)
pub const LOADER_NAND_BLOCKS: &[&str] = &[
    "pub const APBH_CTRL0: u32 = 0x0180_4000;",
    "pub const GPMI: u32 = 0x0180_6000;",
    "pub const BCH: u32 = 0x0180_8000;",
    "pub const CCM_CCGR0: u32 = 0x020C_4068;",
    "pub const CCM_CCGR4: u32 = 0x020C_4078;",
    "pub const CCGR0_APBHDMA: u32 = 3 << 4;",
    "pub const CCGR4_GPMI: u32 = (0xff << 24) | (3 << 12);",
    "pub const GPMI_BLOCK_SIZE: u32 = 0x2000;",
];

/// In `gpmi_start`, in this order before its first access to the APBH-DMA, the GPMI or the BCH:
/// their clock gates on, and read back.
pub const LOADER_GATES_ON: [&str; 3] = [
    "w32(Reg::CcmCcgr0, r32(regs::CCM_CCGR0) | regs::CCGR0_APBHDMA);",
    "w32(Reg::CcmCcgr4, r32(regs::CCM_CCGR4) | regs::CCGR4_GPMI);",
    "if (!r32(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA) | (!r32(regs::CCM_CCGR4) & regs::CCGR4_GPMI) != 0 {",
];

/// `stmp_reset`, the GPMI's, the BCH's and the APBH-DMA's block reset (only in the RAM-test
/// build): the only lines that name their control registers' SET/CLR aliases, and its only writes.
pub const LOADER_BLOCK_RESET: &[&str] = &[
    "Block::Bch => (regs::BCH_CTRL, Reg::BchCtrlSet, Reg::BchCtrlClr),",
    "Block::Apbh => (regs::APBH_CTRL0, Reg::ApbhCtrl0Set, Reg::ApbhCtrl0Clr),",
    "Block::Gpmi => (regs::GPMI_CTRL0, Reg::GpmiCtrl0Set, Reg::GpmiCtrl0Clr),",
    "w32(clr, SFTRST);",
    "w32(clr, CLKGATE);",
    "w32(set, SFTRST);",
];

/// The only writes of `GPMI_CTRL1_SET` (DEV_RESET, bit 3, releases the NAND's write-protect pin)
/// in `hw.rs`: the reader's register map (`Hw::wr`, whose `W::Ctrl1Set` the reader writes only as
/// [`LOADER_READER_CTRL1_SET`]), and the RAM-test start-up's CTRL1 with DEV_RESET masked out.
pub const LOADER_CTRL1_SET: &[&str] =
    &["W::Ctrl1Set => w32(Reg::GpmiCtrl1Set, v),", "w32(Reg::GpmiCtrl1Set, regs::RAMTEST_CTRL1 & !CTRL1_DEV_RESET);"];

/// The reader (`gpmi.rs`) writes CTRL1_SET only so, in `end`, under the second line: DEV_RESET
/// put back as the ROM left it.
pub const LOADER_READER_CTRL1_SET: [&str; 2] =
    ["if self.ctrl1 & CTRL1_DEV_RESET != 0 {", "self.regs.wr(W::Ctrl1Set, CTRL1_DEV_RESET);"];

/// `p1ld_swap_fix` (install-design §9.8), the first stage's only memory write outside `hw.rs`:
/// under the tag only, into the 9 pages of its own image at the swap's byte (word 10) and the next,
/// from configuration words 25..29; `main.rs` must hold these lines (their code, comments aside),
/// in this order.
pub const LOADER_SWAP_FIX: &[&str] = &[
    "\"    ldr   r0, =0x00907440\",",
    "\"    ldr   r1, [r0, #120]\",",
    "\"    ldr   r2, =0x58465753\",",
    "\"    cmp   r1, r2\",",
    "\"    bne   6f\",",
    "\"    ldrh  r1, [r0, #40]\",",
    "\"    add   r1, r1, r0\",",
    "\"    sub   r1, r1, #0x440\",",
    "\"    add   r0, r0, #100\",",
    "\"    mov   r2, #9\",",
    "\"5:  ldrb  r3, [r0], #1\",",
    "\"    strb  r3, [r1]\",",
    "\"    ldrb  r3, [r0], #1\",",
    "\"    strb  r3, [r1, #1]\",",
    "\"    add   r1, r1, #2048\",",
    "\"    subs  r2, r2, #1\",",
    "\"    bne   5b\",",
    "\"6:  bx    lr\",",
];

/// The only lines of the loader's firmware that may name the SNVS (phase 4b).
pub const LOADER_SNVS_LINES: &[&str] = &[
    "SnvsLpcr,",
    "Reg::SnvsLpcr => regs::SNVS_LPCR,",
    "w32(Reg::SnvsLpcr, r32(regs::SNVS_LPCR) | regs::LPCR_DP_EN | regs::LPCR_TOP);",
    "ResetSource::SnvsHpsr => regs::SNVS_HPSR,",
    "ResetSource::SnvsLpsr => regs::SNVS_LPSR,",
];

/// Check the NAND chain-loader's firmware sources (`platform/g2-loader/firmware/src`): `hw` is
/// its file of hardware access (both stages'), `main` its start-ups (the first stage's `main.rs`
/// and the boot menu's `menu_main.rs`, one after the other), `regs` the library's register list.
/// - `write_volatile` only in [`LOADER_WRITERS`]; none in `main`;
/// - the breadcrumb only in `SRC_GPR3..GPR8` (`regs::CRUMB_GPRS`, through `w32`), never in memory;
/// - the GPMI start-up's registers written only by `gpmi_start`, only as [`LOADER_GPMI_START`];
///   `GPMI_CTRL1_SET` only as [`LOADER_CTRL1_SET`] (the write-protect pin released only as the
///   ROM left it); the RAM-test values `RAMTEST_*` only the ROM's recorded fields or the defaults;
/// - the APBH-DMA, GPMI and BCH at the i.MX6ULL's addresses with their clock gates
///   ([`LOADER_NAND_BLOCKS`]), and `gpmi_start` turning those gates on and reading them back
///   before it touches any of the three ([`LOADER_GATES_ON`]);
/// - `dcd_write` and `dram_copy` start by refusing an address outside their range;
/// - the `Reg` enum's addresses are all `regs::` constants;
/// - `regs::NAND_READ0` = 0x00, `regs::NAND_READSTART` = 0x30; no NAND command defined in `hw.rs`
///   (the reader's, [`check_loader_reader`]); the data register written only by the reader's
///   register map (`Hw::wr`);
/// - the trail (install-design §9.9) written only by `trail_w`, which starts by refusing anything
///   outside its memory ([`LOADER_TRAIL_W`]);
/// - no watchdog timeout armed (`WCR` written only with `regs::WCR_RESET_NOW`), no I2C, no
///   OCOTP named;
/// - phase 4b: the SNVS named only in [`LOADER_SNVS_LINES`] (`SNVS_LPCR` written once, in
///   `power_off`, OR-ed with DP_EN | TOP; `SNVS_HPSR`/`SNVS_LPSR` read for `--menu-on-reset`);
///   the panel's SPI lines (`GPIO4_DR`) driven only by the bus's `sck`/`select`/`mosi` and their
///   idle levels; one `panel::write` call; the framebuffer proven in DRAM; Pr1sme's DRAM set-up
///   only as the menu image's DCD, run through `SocBus` (`dcd_write`), never played directly.
pub fn check_loader_source(hw: &str, main: &str, regs: &str) -> Report {
    let mut r = Report::default();
    let tag = "loader (firmware/src)";
    let code: Vec<&str> = hw.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let fn_name = |l: &str| {
        let l = l.strip_prefix("pub ").unwrap_or(l);
        l.strip_prefix("fn ").map(|rest| rest.split(['(', '<']).next().unwrap_or("").to_string())
    };
    let mut current = String::new();
    let mut writers = Vec::new();
    for l in &code {
        if let Some(n) = fn_name(l) {
            current = n;
        }
        if l.contains("write_volatile(") && !l.starts_with("use ") {
            if !LOADER_WRITERS.contains(&current.as_str()) {
                r.fail(format!("{tag}: hw.rs: `write_volatile` in {current}(): only in {LOADER_WRITERS:?}"));
            }
            writers.push(current.clone());
        }
    }
    for w in LOADER_WRITERS {
        if !writers.iter().any(|x| x == w) {
            r.fail(format!("{tag}: hw.rs: no write in {w}() (the checker's list is out of date)"));
        }
    }
    if main.contains("write_volatile") {
        r.fail(format!("{tag}: main.rs writes memory directly (`write_volatile`)"));
    }
    // p1ld_swap_fix: exactly LOADER_SWAP_FIX, once (the constants it names: config.rs's test
    // `the_start_up_hard_codes_the_configurations_constants`); no other store
    // instruction in main.rs's assembly but the stack's and .bss zeroing.
    // (Code only: rustfmt aligns the trailing comments.)
    let ml: Vec<&str> = main.lines().map(|l| l.split(" //").next().unwrap_or("").trim()).collect();
    let at = ml.iter().position(|l| *l == LOADER_SWAP_FIX[0]);
    if !at.is_some_and(|i| ml.get(i..i + LOADER_SWAP_FIX.len()) == Some(LOADER_SWAP_FIX))
        || ml.iter().filter(|l| **l == LOADER_SWAP_FIX[0]).count() != 1
    {
        r.fail(format!("{tag}: main.rs: p1ld_swap_fix is not exactly LOADER_SWAP_FIX (install-design §9.8)"));
    }
    let stores: Vec<&&str> =
        ml.iter().filter(|l| l.starts_with("\"") && (l.contains(" str") || l.contains(" stm"))).collect();
    let allowed_stores = ["\"    strb  r3, [r1]\",", "\"    strb  r3, [r1, #1]\",", "\"    strlo r2, [r0], #4\","];
    if stores.iter().any(|l| !allowed_stores.contains(l)) {
        r.fail(format!(
            "{tag}: main.rs: a store in its assembly other than p1ld_swap_fix's and .bss zeroing: {stores:?}"
        ));
    }
    let body_of = |name: &str| -> Vec<&str> {
        code.iter()
            .skip_while(|l| fn_name(l).as_deref() != Some(name))
            .skip(1)
            .take_while(|l| fn_name(l).is_none())
            .copied()
            .collect()
    };
    if body_of("dcd_write").first() != Some(&"if !dcd::allowed(addr, width) {") {
        r.fail(format!("{tag}: dcd_write() does not start by refusing an address outside the DCD's ranges"));
    }
    if body_of("dram_copy").first() != Some(&"if addr < DRAM_START || u64::from(addr) + data.len() as u64 > DRAM_END {")
    {
        r.fail(format!("{tag}: dram_copy() does not start by refusing anything outside DRAM"));
    }
    if body_of("trail_w").first() != Some(&LOADER_TRAIL_W) {
        r.fail(format!(
            "{tag}: trail_w() does not start by refusing anything outside the trail's memory (`{LOADER_TRAIL_W}`)"
        ));
    }
    let reg_addr: Vec<&str> = code
        .iter()
        .skip_while(|l| !l.starts_with("(match self {"))
        .skip(1)
        .take_while(|l| !l.starts_with("})"))
        .copied()
        .collect();
    if reg_addr.is_empty() || !reg_addr.iter().all(|l| l.contains("=> regs::")) {
        r.fail(format!("{tag}: the Reg enum's addresses are not all regs:: constants: {reg_addr:?}"));
    }
    if code.iter().any(|l| l.contains("enum NandCmd")) {
        r.fail(format!(
            "{tag}: hw.rs defines NAND commands: they are the reader's (gpmi.rs), READ0 and READSTART only"
        ));
    }
    if !regs.contains("pub const NAND_READ0: u8 = 0x00;") || !regs.contains("pub const NAND_READSTART: u8 = 0x30;") {
        r.fail(format!("{tag}: regs.rs: NAND_READ0 must be 0x00 and NAND_READSTART 0x30"));
    }
    let mut cur = String::new();
    for l in &code {
        if let Some(n) = fn_name(l) {
            cur = n;
        }
        if l.contains("GpmiData") || l.contains("GPMI_DATA") {
            r.fail(format!(
                "{tag}: the NAND data register named in {cur}(): the CPU never touches it (the reader is the DMA's)"
            ));
        }
        if l.contains("Reg::Wdog1Wcr") && !l.starts_with("Reg::Wdog1Wcr =>") && !l.contains("regs::WCR_RESET_NOW") {
            r.fail(format!("{tag}: WDOG1_WCR written otherwise than with WCR_RESET_NOW: `{l}`"));
        }
    }
    // The menu's USB detach (prisme_g2_loader::usb): its two registers written only by
    // `impl usb::Hw for UsbPort`, with the library's values (never another USB register).
    let mut in_port = false;
    for l in &code {
        if l.starts_with("impl ") {
            in_port = *l == "impl usb::Hw for UsbPort {";
        }
        for v in ["Reg::UsbOtg1Usbcmd", "Reg::Usbphy1CtrlSet"] {
            if l.contains(v) && !l.starts_with(&format!("{v} =>")) && !in_port {
                r.fail(format!("{tag}: {v} written outside the menu's USB detach (UsbPort): `{l}`"));
            }
        }
    }
    let main_code: Vec<&str> = main.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    for (what, needle) in [("I2C", "I2C"), ("the fuses (OCOTP)", "OCOTP")] {
        if code.iter().chain(&main_code).any(|l| l.contains(needle)) {
            r.fail(format!("{tag}: names {what} ({needle})"));
        }
    }
    // The SNVS (phase 4b): one register written, SNVS_LPCR, only OR-ed with DP_EN | TOP in
    // power_off(); SNVS_HPSR and SNVS_LPSR only read, for --menu-on-reset.
    for l in code.iter().chain(&main_code) {
        if (l.contains("SNVS_") || l.contains("Reg::Snvs")) && !LOADER_SNVS_LINES.contains(l) {
            r.fail(format!("{tag}: the SNVS named outside its allowed uses: `{l}`"));
        }
    }
    let mut cur = String::new();
    let mut lpcr_writes = 0;
    for l in &code {
        if let Some(n) = fn_name(l) {
            cur = n;
        }
        if l.contains("Reg::SnvsLpcr") && !l.starts_with("Reg::SnvsLpcr =>") {
            lpcr_writes += 1;
            if cur != "power_off" {
                r.fail(format!("{tag}: SNVS_LPCR written in {cur}(): only power_off()"));
            }
        }
    }
    if lpcr_writes > 1 {
        r.fail(format!("{tag}: SNVS_LPCR written {lpcr_writes} times: once, in power_off()"));
    }
    for want in [
        "pub const SNVS_LPCR: u32 = 0x020C_C038;",
        "pub const LPCR_DP_EN: u32 = 1 << 5;",
        "pub const LPCR_TOP: u32 = 1 << 6;",
    ] {
        if !regs.contains(want) {
            r.fail(format!("{tag}: regs.rs: `{want}` not found (SNVS_LPCR DP_EN | TOP, as syscon-poweroff)"));
        }
    }
    // The panel's bus (GPIO4 bits 21..23): driven only by the bus's own functions (reached only
    // through the library's allow-listed `display::panel::write`) and its idle levels.
    let mut cur = String::new();
    for l in &code {
        if let Some(n) = fn_name(l) {
            cur = n;
        }
        if l.contains("Reg::Gpio4Dr") && !l.starts_with("Reg::Gpio4Dr =>") {
            let idle = cur == "display_on"
                && [
                    "gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_SCK.1, true);",
                    "gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_CS.1, true);",
                    "gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, display::gpio::SPI_MOSI.1, false);",
                ]
                .contains(l);
            if !["sck", "select", "mosi"].contains(&cur.as_str()) && !idle {
                r.fail(format!(
                    "{tag}: the panel's bus (GPIO4_DR) driven in {cur}(): only the panel bus's sck/select/mosi"
                ));
            }
        }
    }
    let panel_writes: Vec<&&str> = code.iter().filter(|l| l.contains("panel::write(")).collect();
    if panel_writes.len() != 1 || !panel_writes[0].contains("panel::write(&mut PanelBus, reg, value)") {
        r.fail(format!(
            "{tag}: the panel is written other than through one `panel::write(&mut PanelBus, ...)`: {panel_writes:?}"
        ));
    }
    if !body_of("framebuffer").iter().any(|l| l.contains("display::FB >= DRAM_START")) {
        r.fail(format!("{tag}: framebuffer() does not prove the framebuffer lies in DRAM"));
    }
    // Pr1sme's DRAM set-up is the menu image's DCD: every DCD write goes through SocBus::write,
    // which is dcd_write (the DCD's ranges); nothing plays the table itself.
    if body_of("write").first() != Some(&"dcd_write(addr, width, value);") {
        r.fail(format!("{tag}: SocBus::write() is not dcd_write (the DCD's ranges)"));
    }
    if code.iter().chain(&main_code).any(|l| l.contains("PRISME_DCD")) {
        r.fail(format!("{tag}: Pr1sme's DCD played outside a DCD (PRISME_DCD named in the firmware)"));
    }
    // The breadcrumb: SRC_GPR3..8 through w32, nowhere in memory (the on-chip RAM at 0x00918000
    // is the ROM's MMU table area).
    let crumb_regs = "pub const CRUMB_GPRS: [u32; 6] = [0x020D_8028, 0x020D_802C, 0x020D_8030, 0x020D_8034, 0x020D_8038, 0x020D_803C];";
    if !regs.contains(crumb_regs) {
        r.fail(format!("{tag}: regs.rs: the breadcrumb is not SRC_GPR3..GPR8 (`{crumb_regs}`)"));
    }
    if body_of("crumb").first() != Some(&"w32(Reg::Crumb(word), v);")
        || !code.contains(&"Reg::Crumb(i) => regs::CRUMB_GPRS[i],")
    {
        r.fail(format!("{tag}: crumb() does not write SRC_GPR3..8 through w32(Reg::Crumb)"));
    }
    if code.iter().chain(&main_code).any(|l| l.contains("0x0091_8") || l.contains("0x00918")) {
        r.fail(format!("{tag}: names the on-chip RAM at 0x00918000 (the ROM's MMU table area)"));
    }
    // The GPMI start-up: its registers only in gpmi_start() and stmp_reset(), only as listed; both
    // only in the RAM-test build (after the ROM's NAND boot the controller is running).
    let mut cur = String::new();
    for l in &code {
        if let Some(n) = fn_name(l) {
            cur = n;
        }
        let names = [
            "Reg::CcmCcgr0",
            "Reg::CcmCcgr4",
            "Reg::CcmCs2cdr",
            "Reg::NandPad",
            "Reg::GpmiCtrl0Clr",
            "Reg::GpmiCtrl0Set",
            "Reg::BchCtrl",
            "Reg::ApbhCtrl0",
            "Reg::GpmiTiming",
        ];
        let allowed = (cur == "gpmi_start" && LOADER_GPMI_START.contains(l))
            || (cur == "stmp_reset" && LOADER_BLOCK_RESET.contains(l));
        if names.iter().any(|n| l.contains(n)) && !l.contains(" => regs::") && !allowed {
            r.fail(format!(
                "{tag}: a GPMI start-up register written in {cur}(): `{l}` (only gpmi_start and stmp_reset, as listed)"
            ));
        }
        if cur == "stmp_reset" && l.contains("w32(") && !LOADER_BLOCK_RESET.contains(l) {
            r.fail(format!("{tag}: stmp_reset() writes otherwise than as listed: `{l}`"));
        }
    }
    for l in &code {
        if l.contains("Reg::GpmiCtrl1Set") && !l.starts_with("Reg::GpmiCtrl1Set =>") && !LOADER_CTRL1_SET.contains(l) {
            r.fail(format!("{tag}: GPMI_CTRL1_SET written otherwise than {LOADER_CTRL1_SET:?}: `{l}`"));
        }
    }
    for want in [
        "Some(v) => v & 0x00ff_ffff,",
        "Some(v) => v & 0xffff_0000,",
        "Some(v) => v & CS2CDR_ENFC_MASK,",
        "None => CS2CDR_ENFC_22MHZ,",
        "None => GPMI_TIMING0_SAFE,",
        "None => GPMI_TIMING1_SAFE,",
        "None => GPMI_CTRL1_LINUX,",
    ] {
        if !regs.contains(want) {
            r.fail(format!(
                "{tag}: regs.rs: `{want}` not found (the RAM-test values: the ROM's fields, else the defaults)"
            ));
        }
    }
    for f in ["fn gpmi_start() -> Result<(), u32> {", "fn stmp_reset(block: Block) -> Result<(), u32> {"] {
        let i = code.iter().position(|l| *l == f);
        let before: Vec<&str> = i.map(|i| code[i.saturating_sub(2)..i].to_vec()).unwrap_or_default();
        if !before.contains(&"#[cfg(feature = \"ramtest\")]") {
            r.fail(format!("{tag}: `{f}` missing, or not only in the RAM-test build (#[cfg(feature = \"ramtest\")])"));
        }
    }
    // RAM test 3 (install-design §9.7): the three NAND blocks where the i.MX6ULL has them
    // (LOADER_NAND_BLOCKS), and in gpmi_start their clock gates turned on and read back before
    // any of them is touched.
    for want in LOADER_NAND_BLOCKS {
        if !regs.contains(want) {
            r.fail(format!(
                "{tag}: regs.rs: `{want}` not found (the i.MX6ULL's APBH-DMA, GPMI and BCH, their clock gates: \
                 imx6ul.dtsi, clk-imx6ul.c)"
            ));
        }
    }
    let start = body_of("gpmi_start");
    let at = |want: &str| start.iter().position(|l| *l == want);
    let touches = |l: &&str| {
        ["stmp_reset(", "Reg::Gpmi", "Reg::Apbh", "Reg::Bch", "regs::GPMI", "regs::APBH", "regs::BCH", "gpmi_"]
            .iter()
            .any(|n| l.contains(n))
    };
    let first_touch = start.iter().position(touches);
    match (at(LOADER_GATES_ON[0]), at(LOADER_GATES_ON[1]), at(LOADER_GATES_ON[2])) {
        (Some(g0), Some(g4), Some(check)) if g0 < check && g4 < check && first_touch.is_some_and(|t| check < t) => {}
        _ => r.fail(format!(
            "{tag}: gpmi_start() must turn on the APBH-DMA's, GPMI's and BCH's clock gates ({LOADER_GATES_ON:?}) and \
             read them back before it touches any of those blocks (first touch: {:?})",
            first_touch.map(|t| start[t])
        )),
    }
    for want in [
        "pub const CS2CDR_ENFC_MASK: u32 = 0xfff << 15;",
        "pub const CS2CDR_ENFC_22MHZ: u32 = (3 << 15) | (2 << 18) | (5 << 21);",
    ] {
        if !regs.contains(want) {
            r.fail(format!("{tag}: regs.rs: `{want}` not found (the ENFC clock: its 12 bits, PLL2 PFD2 /3 /6)"));
        }
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: memory written only by {LOADER_WRITERS:?} (the trail only inside its on-chip RAM words); registers \
             from the documented list; the data register only through the reader's map; no watchdog timeout, I2C or fuse access; of the SNVS only LPCR |= DP_EN | TOP (power off); the \
             panel's bus only through the allow-listed panel::write; the breadcrumb in SRC_GPR3..8; the GPMI start-up as \
             listed, its blocks at the 6ULL's addresses and clocked first; GPMI_CTRL1_SET as listed; Pr1sme's DRAM set-up only as a DCD"
        ));
    }
    r
}

/// Check the loader's NAND reader (`platform/g2-loader/src/gpmi.rs`, `reader`) and the trail's
/// memory (`src/trail.rs`, `trail`), install-design §9.9, §9.10 (the reader is the APBH-DMA's, as
/// U-Boot's `mxs_nand`; #97's programmed-I/O reader stalled the bus, #99's never got data):
/// - the NAND commands: an enum of exactly `READ0` and `READSTART`;
/// - the CPU never touches the GPMI's data register (no `GPMI_DATA` in the reader's code);
/// - the chain's first descriptor carries ECCCTRL 0 (the BCH engine off, raw) and its data
///   descriptor reads exactly one raw page ([`LOADER_READER_CHAIN`]);
/// - channel 0 only: its clock gate and its reset written only with `CH0` / `CH0_RESET`;
/// - every wait bounded (`wait`: `(0..TIMEOUT).any(`), no `loop` outside the tests;
/// - nothing of the GPMI or the APBH touched unless their clocks are on and they are out of
///   reset (`running`, their CTRL0 read first), the clocks checked again before every page
///   (`read_page`, and the boot menu's read-ahead `start`, which must build the same chain) and
///   before `end`;
/// - CTRL1_SET only as [`LOADER_READER_CTRL1_SET`];
/// - the trail's memory as [`LOADER_TRAIL_LINES`].
pub fn check_loader_reader(reader: &str, trail: &str) -> Report {
    let mut r = Report::default();
    let tag = "loader NAND reader (src/gpmi.rs)";
    // Code only, without the tests.
    let src = reader.split("#[cfg(test)]").next().unwrap_or("");
    let code: Vec<&str> = src.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let fn_name = |l: &str| {
        let l = l.strip_prefix("pub ").unwrap_or(l);
        l.strip_prefix("fn ").map(|rest| rest.split(['(', '<']).next().unwrap_or("").to_string())
    };
    let body_of = |name: &str| -> Vec<&str> {
        code.iter()
            .skip_while(|l| fn_name(l).as_deref() != Some(name))
            .skip(1)
            .take_while(|l| fn_name(l).is_none())
            .copied()
            .collect()
    };
    let cmds: Vec<&str> =
        code.iter().skip_while(|l| **l != "pub enum NandCmd {").skip(1).take_while(|l| **l != "}").copied().collect();
    if cmds != ["Read0 = regs::NAND_READ0 as isize,", "ReadStart = regs::NAND_READSTART as isize,"] {
        r.fail(format!("{tag}: the NAND commands are {cmds:?}: only READ0 and READSTART"));
    }
    let mut cur = String::new();
    for (i, l) in code.iter().enumerate() {
        if let Some(n) = fn_name(l) {
            cur = n;
        }
        if l.contains("GPMI_DATA") || l.contains("W::Data") {
            r.fail(format!("{tag}: the data register named in {cur}(): `{l}` (the CPU never touches it)"));
        }
        if l.starts_with("loop") || l.contains(" loop {") {
            r.fail(format!("{tag}: an unbounded `loop` in {cur}()"));
        }
        if l.contains("W::Ctrl1Set") && !l.starts_with("W::Ctrl1Set =>") && !l.starts_with("Ctrl1Set,") {
            let prev = if i > 0 { code[i - 1] } else { "" };
            if cur != "end" || [prev, *l] != LOADER_READER_CTRL1_SET {
                r.fail(format!("{tag}: CTRL1_SET written in {cur}() otherwise than {LOADER_READER_CTRL1_SET:?}"));
            }
        }
        for (w, arg) in [("W::DmaGateClr", "CH0"), ("W::DmaReset", "CH0_RESET")] {
            if l.contains(&format!("self.regs.wr({w}, ")) && *l != format!("self.regs.wr({w}, {arg});") {
                r.fail(format!("{tag}: {w} written otherwise than with {arg} (channel 0 only): `{l}`"));
            }
        }
    }
    // Both chain builders: the first stage's `read_page` and the menu's read-ahead `start`
    // (`Ahead`), each with the whole chain and the clocks checked before the page.
    for f in ["read_page", "start"] {
        let b = body_of(f);
        for want in LOADER_READER_CHAIN {
            if !b.contains(want) {
                r.fail(format!(
                    "{tag}: {f}(): the chain's `{want}` not found (ECCCTRL 0; one raw page into the buffer)"
                ));
            }
        }
        if f == "start" && !b.iter().any(|l| l.starts_with("if !clocked(&mut self.regs) ||")) {
            r.fail(format!("{tag}: start() does not check the clocks before the page"));
        }
    }
    if !body_of("wait").iter().any(|l| l.starts_with("if (0..TIMEOUT).any(")) {
        r.fail(format!("{tag}: wait() is not bounded by TIMEOUT"));
    }
    let running = body_of("running");
    let ctrl0_first =
        "r.rd(regs::GPMI_CTRL0) & (SFTRST | CLKGATE) == 0 && r.rd(regs::APBH_CTRL0) & (SFTRST | CLKGATE) == 0";
    if running.first() != Some(&"clocked(r) && {") || running.get(2) != Some(&ctrl0_first) {
        r.fail(format!(
            "{tag}: running() must check the clocks, then read the GPMI's and the APBH's CTRL0 first: {running:?}"
        ));
    }
    if body_of("open").first() != Some(&"if !running(&mut regs) {") {
        r.fail(format!("{tag}: Gpmi::open() does not start with `if !running(&mut regs) {{`"));
    }
    if !body_of("read_page").iter().any(|l| l.starts_with("if !clocked(&mut self.regs) ||")) {
        r.fail(format!("{tag}: read_page() does not check the clocks before the page"));
    }
    if !body_of("end").first().is_some_and(|l| l.starts_with("if !clocked(&mut self.regs) ||")) {
        r.fail(format!("{tag}: end() does not check the clocks first"));
    }
    let t: Vec<&str> = trail.lines().map(str::trim).collect();
    for want in LOADER_TRAIL_LINES {
        if !t.contains(want) {
            r.fail(format!("loader trail (src/trail.rs): `{want}` not found"));
        }
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: READ0 and READSTART only; the data register never touched by the CPU (APBH-DMA channel 0, \
             ECCCTRL 0, one raw page); every wait bounded; nothing touched before the clocks and CTRL0 say so; the \
             trail between the stack and the ROM's data"
        ));
    }
    r
}

/// The reader's chain (`gpmi.rs`): descriptor 0's PIO words (CTRL0, COMPARE 0, **ECCCTRL 0**: the
/// BCH engine off), the data descriptor's command (one raw page) and its PIO word.
pub const LOADER_READER_CHAIN: &[&str] = &[
    "pio: [CTRL0_WORD8 | CTRL0_WRITE | CTRL0_CLE | CTRL0_ADDRESS_INCREMENT | 6, 0, 0],",
    "cmd: desc::DMA_WRITE",
    "| (RAW as u32) << desc::BYTES,",
    "pio: [CTRL0_WORD8 | CTRL0_READ | RAW as u32, 0, 0],",
];

/// The lines of the first stage's linker script (`platform/g2-loader/firmware/link.x`) that hold
/// it to the 4b incident's limits (install-design §9).
pub const LOADER_LAYOUT_LINES: &[&str] = &[
    "MEMORY { OCRAM : ORIGIN = 0x00907000, LENGTH = 0x8760 }",
    "ASSERT(__image_end - 0x00907000 <= 9 * 2048, \"the first stage is over its budget of 9 NAND pages (one 18 KiB unit of the ROM's NAND load)\")",
    "ASSERT(__stack_top <= 0x0090f760, \"the first stage's memory must end where 4a's did (0x0090f760)\")",
    "ASSERT(p1ld_start_end <= 0x00907700, \"_start and p1ld_swap_fix must end before page 0's marker swap position (install-design 9.8)\")",
];

/// Check the loader's memory layout: the first stage (`link`, `link.x`) as the image the ROM
/// loads, at most 9 NAND pages (one 18 KiB unit of the ROM's NAND load) from 0x00907000, its
/// whole memory (image, .bss, stack) below 0x0090f760 (where 4a's ended; under the ROM's data at
/// 0x00910000 and its MMU table area at 0x00918000); the boot menu (`menu`, `menu.x`) in DRAM
/// below the framebuffer; the installer's budget (`loader_rs`, `tools/g2/install/src/loader.rs`)
/// the same 9 pages.
pub fn check_loader_layout(link: &str, menu: &str, loader_rs: &str) -> Report {
    let mut r = Report::default();
    let tag = "loader memory layout (link.x, menu.x)";
    let lines: Vec<&str> = link.lines().map(str::trim).collect();
    for want in LOADER_LAYOUT_LINES {
        if !lines.contains(want) {
            r.fail(format!("{tag}: link.x: `{want}` not found"));
        }
    }
    if lines.iter().any(|l| l.starts_with("MEMORY") && *l != LOADER_LAYOUT_LINES[0]) {
        r.fail(format!("{tag}: link.x: a second memory region"));
    }
    let m: Vec<&str> = menu.lines().map(str::trim).collect();
    for want in [
        "MEMORY { DRAM : ORIGIN = 0x8E000000, LENGTH = 0x40000 }",
        "ASSERT(__stack_top <= 0x8F000000, \"the menu's stack runs into the framebuffer\")",
    ] {
        if !m.contains(&want) {
            r.fail(format!("{tag}: menu.x: `{want}` not found"));
        }
    }
    for want in [
        "pub const MAX_PAGES: usize = 9;",
        // install-design §9.8: the swap position's bytes recorded, above the start-up code.
        "    config::swap_fix(&mut b);",
        "    if cfg.swap.is_some_and(|(byte, _)| byte < 0x700) {",
        "pub const MEM_END: u64 = 0x0090_F760;",
        // The RAM-test build is never installed: build() refuses its marker, for tests too.
        "pub const RAMTEST_MARKER: &[u8] = b\"P1LD-RAMTEST!!!!\";",
        "    if elf.segments.iter().any(|s| has(&s.data, RAMTEST_MARKER)) {\n        return Err(\"this is the RAM-TEST build of the loader (feature ramtest): never installed, refused\".into());",
    ] {
        if !loader_rs.contains(want) {
            r.fail(format!("{tag}: tools/g2/install/src/loader.rs: `{want}` not found"));
        }
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the first stage at most 9 NAND pages (one 18 KiB unit of the ROM's NAND load), its memory below \
             0x0090f760 (as 4a's); the boot menu in DRAM below the framebuffer; the RAM-test build refused by the installer"
        ));
    }
    r
}

/// The PF1550 definitions U-Boot's board code must carry: the chip (I2C1, 0x08, device ID 0x7c)
/// and the only three fields it may write: LDO1_VOLT (0x4c, bits 4..0 = 0x1f: 3.3 V) and
/// LDO1_CTRL (0x4d, bit 0: enable) (Linux `pf1550.h`, `pf1550-regulator.c`), the owner's exception
/// of 2026-12-31 (the panel's supply); CHG_OPER (0x89, bits 1..0 = 2: charger on, linear on) (Linux
/// `pf1550-charger.c` `PF1550_CHG_BAT_ON`, Zephyr `charger_pf1550.c` `CHG_OPER_CHG_OPER_MASK`), the
/// owner's exception of 2027-01-01 (charging), only while BATT_REG's charge voltage (0x8f, bits
/// 5..0) reads at most 0x2b (4.20 V); with it, the charge current: VBUS_INLIM_CNFG (0x94, bits 7..3
/// = 14: 500 mA from USB) and CHG_CURR_CNFG (0x8e, bits 4..0 = 8: 500 mA fast charge) (NXP PF1550
/// data sheet Rev. 3.0, tables 157 and 161).
pub const UBOOT_PMIC_DEFINES: [&str; 21] = [
    "#define PF1550_I2C_BUS\t\t0",
    "#define PF1550_ADDR\t\t0x08",
    "#define PF1550_DEVICE_ID\t0x00",
    "#define PF1550_ID\t\t0x7c",
    "#define PF1550_LDO1_VOLT\t0x4c",
    "#define PF1550_LDO1_CTRL\t0x4d",
    "#define PF1550_LDO1_VSEL_MASK\t0x1f",
    "#define PF1550_LDO1_VSEL_3V3\t0x1f",
    "#define PF1550_LDO1_EN\t\t0x01",
    "#define PF1550_CHG_OPER\t\t0x89",
    "#define PF1550_CHG_OPER_MASK\t0x03",
    "#define PF1550_CHG_OPER_BAT_ON\t0x02",
    "#define PF1550_BATT_REG\t\t0x8f",
    "#define PF1550_CHGCV_MASK\t0x3f",
    "#define PF1550_CHGCV_MAX\t0x2b",
    "#define PF1550_CHG_CURR_CNFG\t0x8e",
    "#define PF1550_CHG_CC_MASK\t0x1f",
    "#define PF1550_CHG_CC_500MA\t0x08",
    "#define PF1550_VBUS_INLIM_CNFG\t0x94",
    "#define PF1550_VBUS_ILIM_MASK\t0xf8",
    "#define PF1550_VBUS_ILIM_500MA\t0x70",
];

/// The calls of `pr1sme_pmic_set` U-Boot's board code may make, exactly these, each once: the
/// function it sits in, the call's first line (register and mask) and its second (the value).
pub const UBOOT_PMIC_WRITES: [(&str, &str, &str); 5] = [
    (
        "pr1sme_panel_power",
        "vset = pr1sme_pmic_set(dev, PF1550_LDO1_VOLT, PF1550_LDO1_VSEL_MASK,",
        "PF1550_LDO1_VSEL_3V3, &volt);",
    ),
    ("pr1sme_panel_power", "cset = pr1sme_pmic_set(dev, PF1550_LDO1_CTRL, PF1550_LDO1_EN,", "PF1550_LDO1_EN, &ctrl);"),
    (
        "pr1sme_charger_on",
        "iset = pr1sme_pmic_set(dev, PF1550_VBUS_INLIM_CNFG, PF1550_VBUS_ILIM_MASK,",
        "PF1550_VBUS_ILIM_500MA, &ilim);",
    ),
    (
        "pr1sme_charger_on",
        "cset = pr1sme_pmic_set(dev, PF1550_CHG_CURR_CNFG, PF1550_CHG_CC_MASK,",
        "PF1550_CHG_CC_500MA, &cc);",
    ),
    (
        "pr1sme_charger_on",
        "set = pr1sme_pmic_set(dev, PF1550_CHG_OPER, PF1550_CHG_OPER_MASK,",
        "PF1550_CHG_OPER_BAT_ON, &oper);",
    ),
];

/// The charge-voltage guard that must come before the charger's write, in `pr1sme_charger_on`,
/// followed by a `return;` before its block closes.
pub const UBOOT_CHGCV_GUARD: &str = "if (breg < 0 || (breg & PF1550_CHGCV_MASK) > PF1550_CHGCV_MAX) {";

/// Check the U-Boot board patch's I2C writes ([`UBOOT_PMIC_DEFINES`]): exactly one write call
/// (`dm_i2c_reg_write`), inside `pr1sme_pmic_set`, which is called exactly as
/// [`UBOOT_PMIC_WRITES`] lists (LDO1_VOLT to 3.3 V, LDO1_CTRL enable, CHG_OPER to charge), the
/// charger's write after [`UBOOT_CHGCV_GUARD`]; `pr1sme_panel_power` and `pr1sme_charger_on` called
/// once each, from `pr1sme_pmic`, after the device ID check; one chip opened, the PF1550; no other
/// I2C or PMIC write primitive.
pub fn check_uboot_pmic(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "U-Boot board code (PMIC)";
    let raw: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix('+')).filter(|l| !l.starts_with("++")).collect();
    for d in UBOOT_PMIC_DEFINES {
        if !raw.contains(&d) {
            r.fail(format!("{tag}: `{d}` not found (LDO1 and CHG_OPER of the PF1550 at 0x08 on I2C1 only)"));
        }
    }
    let code = added_code(patch);
    let mut current = String::new();
    let mut writes = 0;
    let mut seen = [0usize; 5];
    let mut at = [0usize; 5];
    let mut guard_at: Option<usize> = None;
    let mut charger_write_at: Option<usize> = None;
    let mut id_check: Option<usize> = None;
    let mut callers: Vec<(String, usize, &str)> = Vec::new();
    for (i, l) in code.iter().enumerate() {
        for p in ["static int ", "static void ", "int "] {
            if let Some(name) = l.strip_prefix(p).filter(|n| n.contains('(') && !n.contains('=')) {
                current = name.split('(').next().unwrap_or("").to_string();
            }
        }
        for prim in [
            "dm_i2c_write(",
            "i2c_write(",
            "dm_i2c_reg_clrset(",
            "dm_i2c_xfer(",
            "pmic_reg_write(",
            "pmic_clrsetbits(",
            "regulator_",
        ] {
            if l.contains(prim) {
                r.fail(format!("{tag}: `{prim}` in {current}(): only dm_i2c_reg_write in pr1sme_pmic_set"));
            }
        }
        if l.contains("dm_i2c_reg_write(") {
            writes += 1;
            if current != "pr1sme_pmic_set" {
                r.fail(format!("{tag}: dm_i2c_reg_write in {current}(): only in pr1sme_pmic_set"));
            }
        }
        if l.contains("pr1sme_pmic_set(") && !l.starts_with("static int pr1sme_pmic_set(") {
            let next = code.get(i + 1).copied().unwrap_or("");
            match UBOOT_PMIC_WRITES
                .iter()
                .position(|(f, first, second)| current == *f && *l == *first && next == *second)
            {
                Some(k) => {
                    seen[k] += 1;
                    at[k] = i;
                    if k >= 2 && charger_write_at.is_none() {
                        charger_write_at = Some(i);
                    }
                }
                None => r.fail(format!("{tag}: pr1sme_pmic_set on another register, field or value: `{l} {next}`")),
            }
        }
        if l.contains("pr1sme_ldo1_set") {
            r.fail(format!("{tag}: `{l}`: the write helper is pr1sme_pmic_set"));
        }
        if *l == UBOOT_CHGCV_GUARD && current == "pr1sme_charger_on" {
            let returns = code[i + 1..].iter().take_while(|m| **m != "}").any(|m| *m == "return;");
            if returns {
                guard_at = Some(i);
            }
        }
        if *l == "if (id != PF1550_ID) {" && current == "pr1sme_pmic" {
            id_check = Some(i);
        }
        for f in ["pr1sme_panel_power(dev);", "pr1sme_charger_on(dev);", "pr1sme_pmic();"] {
            if *l == f {
                callers.push((current.clone(), i, f));
            }
        }
        if l.contains("i2c_get_chip") && !l.contains("i2c_get_chip_for_busnum(PF1550_I2C_BUS, PF1550_ADDR, 1, &dev)") {
            r.fail(format!("{tag}: another I2C chip opened: `{l}`"));
        }
    }
    if writes != 1 {
        r.fail(format!("{tag}: {writes} dm_i2c_reg_write calls: exactly one, in pr1sme_pmic_set"));
    }
    for (k, (_, first, _)) in UBOOT_PMIC_WRITES.iter().enumerate() {
        if seen[k] != 1 {
            r.fail(format!("{tag}: `{first}` found {} times: exactly once", seen[k]));
        }
    }
    if !matches!((guard_at, charger_write_at), (Some(g), Some(w)) if g < w) {
        r.fail(format!(
            "{tag}: the charger written without the charge-voltage guard (`{UBOOT_CHGCV_GUARD}` then return) \
             before it"
        ));
    }
    if seen.iter().all(|n| *n == 1) && !(at[2] < at[4] && at[3] < at[4]) {
        r.fail(format!("{tag}: the charger's mode turned on before its input limit and charge current are set"));
    }
    for f in ["pr1sme_panel_power(dev);", "pr1sme_charger_on(dev);"] {
        let at: Vec<&(String, usize, &str)> = callers.iter().filter(|c| c.2 == f).collect();
        let ok = at.len() == 1 && at[0].0 == "pr1sme_pmic" && id_check.is_some_and(|id| id < at[0].1);
        if !ok {
            r.fail(format!("{tag}: `{f}` must be called once, from pr1sme_pmic, after the device ID (0x7c) check"));
        }
    }
    let pmic: Vec<&(String, usize, &str)> = callers.iter().filter(|c| c.2 == "pr1sme_pmic();").collect();
    if pmic.len() != 1 || pmic[0].0 != "board_late_init" {
        r.fail(format!("{tag}: pr1sme_pmic() must be called once, from board_late_init"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: one PMIC write path: the PF1550's LDO1 to 3.3 V and on; the charger's input limit and charge \
             current to 500 mA, then its mode to charge (charge voltage at most 4.20 V); nothing else"
        ));
    }
    r
}

/// The PF1550 registers the charger driver (kernel patch `0004`) may name: the device ID and the
/// charger's sense and configuration registers. None clears on read (the interrupt registers
/// 0x80, 0x82, 0x84 are not in the list).
pub const PF1550_CHARGER_REGS: &[(&str, &str)] = &[
    ("PF1550_DEVICE_ID", "0x00"),
    ("PF1550_VBUS_SNS", "0x86"),
    ("PF1550_CHG_SNS", "0x87"),
    ("PF1550_BATT_SNS", "0x88"),
    ("PF1550_CHG_OPER", "0x89"),
    ("PF1550_CHG_TMR", "0x8a"),
    ("PF1550_CHG_EOC_CNFG", "0x8d"),
    ("PF1550_CHG_CURR_CNFG", "0x8e"),
    ("PF1550_BATT_REG", "0x8f"),
    ("PF1550_THM_REG_CNFG", "0x92"),
    ("PF1550_VBUS_INLIM_CNFG", "0x94"),
    ("PF1550_VBUS_LIN_DPM", "0x95"),
    ("PF1550_THM_ADJ_SETTING", "0x9a"),
];

/// The fields and values the charger driver uses, each pinned (NXP PF1550 data sheet Rev. 3.0,
/// tables 154-162): the writes' masks and values, and the conditions' bits.
pub const PF1550_CHARGER_DEFINES: &[(&str, &str)] = &[
    ("VBUS_VALID", "BIT(5)"),
    ("THM_SNS", "BIT(6)"),
    ("CHG_OPER_MASK", "0x03"),
    ("CHG_OPER_BAT_ON", "0x02"),
    ("CHGCV_MASK", "0x3f"),
    ("CHGCV_MAX", "0x2b"),
    ("VBUS_ILIM_MASK", "0xf8"),
    ("VBUS_ILIM_500MA", "0x70"),
    ("VBUS_ILIM_1500MA", "0xa0"),
    ("VBUS_DPM_MASK", "0x07"),
    ("VBUS_DPM_4V4", "0x05"),
    ("CHG_CC_MASK", "0x1f"),
    ("CHG_CC_500MA", "0x08"),
    ("CHG_CC_1000MA", "0x12"),
    ("THM_CNFG_MASK", "0x03"),
    ("THM_CNFG_JEITA1", "0x02"),
    ("FCHGTIME_MASK", "0x07"),
    ("FCHGTIME_10H", "0x05"),
    ("CHGCV_4V10", "0x26"),
    ("CHGCV_4V20", "0x2b"),
];

/// The charger driver's write table, exactly: 500 or 1500 mA in, the 4.4 V input regulation, 500
/// or 1000 mA charge current, JEITA control, the 10 h fast-charge timer, and the charge voltage
/// 4.10 or 4.20 V (never higher: HP's is 4.20 V).
pub const PF1550_CHARGER_WRITES: &[&str] = &[
    "[W_ILIM_500] = { PF1550_VBUS_INLIM_CNFG, VBUS_ILIM_MASK, VBUS_ILIM_500MA },",
    "[W_ILIM_1500] = { PF1550_VBUS_INLIM_CNFG, VBUS_ILIM_MASK, VBUS_ILIM_1500MA },",
    "[W_DPM_4V4] = { PF1550_VBUS_LIN_DPM, VBUS_DPM_MASK, VBUS_DPM_4V4 },",
    "[W_CC_500] = { PF1550_CHG_CURR_CNFG, CHG_CC_MASK, CHG_CC_500MA },",
    "[W_CC_1000] = { PF1550_CHG_CURR_CNFG, CHG_CC_MASK, CHG_CC_1000MA },",
    "[W_JEITA] = { PF1550_THM_REG_CNFG, THM_CNFG_MASK, THM_CNFG_JEITA1 },",
    "[W_TIMER_10H] = { PF1550_CHG_TMR, FCHGTIME_MASK, FCHGTIME_10H },",
    "[W_CV_4V10] = { PF1550_BATT_REG, CHGCV_MASK, CHGCV_4V10 },",
    "[W_CV_4V20] = { PF1550_BATT_REG, CHGCV_MASK, CHGCV_4V20 },",
];

/// Lines of the charger driver that carry its safety rules, each required verbatim: nothing but
/// 500 mA in unless the charger is on with a charge voltage at most 4.20 V; 1000 mA only with
/// the thermistor seen (or JEITA already on), and then JEITA and the timer first; 1500 mA in only
/// on a dedicated or charging port (BC1.2 DCP, CDP, ACA); the charge voltage only between 4.10 and
/// 4.20 V, only when it read one of them at probe, through the one writable property that takes
/// 4100000 or 4200000 alone.
pub const PF1550_CHARGER_RULES: &[&str] = &[
    "(oper & CHG_OPER_MASK) != CHG_OPER_BAT_ON || (breg & CHGCV_MASK) > CHGCV_MAX) {",
    "err = pr1sme_pf1550_write(p, W_ILIM_500);",
    "fast = thm >= 0 && ((thm & THM_CNFG_MASK) == THM_CNFG_JEITA1 ||",
    "(chg >= 0 && !(chg & THM_SNS)));",
    "return p->phy->chg_type == DCP_TYPE || p->phy->chg_type == CDP_TYPE ||",
    "p->phy->chg_type == ACA_TYPE;",
    "err = err ?: pr1sme_pf1550_write(p, wall ? W_ILIM_1500 : W_ILIM_500);",
    "p->cv_ours = cv == CHGCV_4V20 || cv == CHGCV_4V10;",
    "if (p->cv_ours && oper >= 0 && breg >= 0 && (oper & CHG_OPER_MASK) == CHG_OPER_BAT_ON &&",
    "(breg & CHGCV_MASK) <= CHGCV_MAX) {",
    "err = pr1sme_pf1550_write(p, p->cv90 ? W_CV_4V10 : W_CV_4V20);",
    "if (psp != POWER_SUPPLY_PROP_CONSTANT_CHARGE_VOLTAGE)",
    "if (val->intval != 4100000 && val->intval != 4200000)",
    "if (!p->cv_ours)",
    "p->cv90 = val->intval == 4100000;",
    "return psp == POWER_SUPPLY_PROP_CONSTANT_CHARGE_VOLTAGE;",
];

/// Check the kernel patch adding `pr1sme-pf1550-charger` (its added lines): it changes only the
/// driver's file and the power-supply Kconfig and Makefile; one bus read (`i2c_smbus_read_byte_data`,
/// in `pr1sme_pf1550_read`) and one bus write (`i2c_smbus_write_byte_data`, in
/// `pr1sme_pf1550_write`, read-modify-write of one [`PF1550_CHARGER_WRITES`] entry); no other bus or
/// register primitive; the registers it names are exactly [`PF1550_CHARGER_REGS`], its fields
/// [`PF1550_CHARGER_DEFINES`]; every write call names one table entry; the rules
/// ([`PF1550_CHARGER_RULES`]) verbatim, and the 1000 mA charge current written only right after JEITA
/// and the timer, under `if (fast)`; no writable property or attribute, no interrupt.
pub fn check_charger_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "pr1sme-pf1550-charger";
    const FILE: &str = "drivers/power/supply/pr1sme-pf1550-charger.c";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ b/")).collect();
    for f in &files {
        if *f != FILE && *f != "drivers/power/supply/Kconfig" && *f != "drivers/power/supply/Makefile" {
            r.fail(format!("{tag}: changes {f}: only {FILE} and the power-supply Kconfig and Makefile"));
        }
    }
    if !files.contains(&FILE) {
        r.fail(format!("{tag}: {FILE} not added: is this the charger patch?"));
        return r;
    }
    let code = added_code(patch);
    let mut current = String::new();
    let (mut reads, mut writes) = (0, 0);
    let mut defined: Vec<(String, String)> = Vec::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    for l in &code {
        for p in ["static int ", "static void ", "static bool "] {
            if let Some(name) = l.strip_prefix(p).filter(|n| n.contains('(') && !n.contains('=')) {
                current = name.split('(').next().unwrap_or("").to_string();
            }
        }
        for bad in [
            "i2c_smbus_write_word",
            "i2c_smbus_write_block",
            "i2c_smbus_write_i2c_block",
            "i2c_smbus_write_quick",
            "i2c_master_send",
            "i2c_master_recv",
            "i2c_transfer",
            "i2c_smbus_xfer",
            "__i2c_",
            "regmap",
            "i2c_smbus_read_i2c_block",
            "i2c_smbus_read_word",
            "i2c_smbus_read_block",
            "_store(",
            "DEVICE_ATTR_RW",
            "DEVICE_ATTR_WO",
            "DEVICE_ATTR(",
            "request_irq",
            "request_threaded_irq",
            "writel",
            "writeb",
            "iowrite",
        ] {
            if l.contains(bad) {
                r.fail(format!("{tag}: `{bad}` in `{l}`: one byte read or read-modify-write at a time"));
            }
        }
        if l.contains("i2c_smbus_read_byte_data(") {
            reads += 1;
            if current != "pr1sme_pf1550_read" || *l != "return i2c_smbus_read_byte_data(p->client, reg);" {
                r.fail(format!("{tag}: `{l}` in {current}(): the bus is read only in pr1sme_pf1550_read"));
            }
        }
        if l.contains("i2c_smbus_write_byte_data(") {
            writes += 1;
            if current != "pr1sme_pf1550_write"
                || *l != "ret = i2c_smbus_write_byte_data(p->client, e->reg, (v & ~e->mask) | e->val);"
            {
                r.fail(format!("{tag}: `{l}` in {current}(): the bus is written only in pr1sme_pf1550_write"));
            }
        }
        if let Some(rest) = l.strip_prefix("#define ") {
            let mut it = rest.split_whitespace();
            if let (Some(name), Some(value)) = (it.next(), it.next()) {
                if name.starts_with("PF1550_") {
                    // Registers are hex; the state numbers (CHG_SNS, BATT_SNS) are decimal.
                    if name != "PF1550_ID" && value.starts_with("0x") {
                        defined.push((name.to_string(), value.to_string()));
                    }
                } else {
                    fields.push((name.to_string(), value.to_string()));
                }
            }
        }
        // Each read names a listed register, or an entry of the listed array, or a table entry.
        let mut rest = *l;
        while let Some(at) = rest.find("pr1sme_pf1550_read(p, ") {
            let arg = &rest[at + "pr1sme_pf1550_read(p, ".len()..];
            let arg = arg.split(')').next().unwrap_or("");
            if !PF1550_CHARGER_REGS.iter().any(|(n, _)| *n == arg) && arg != "pr1sme_pf1550_shown[i]" && arg != "e->reg"
            {
                r.fail(format!("{tag}: reads `{arg}`: only the listed registers"));
            }
            rest = &rest[at + 1..];
        }
        // Each write names table entries.
        let mut rest = *l;
        while let Some(at) = rest.find("pr1sme_pf1550_write(p, ") {
            let arg = &rest[at + "pr1sme_pf1550_write(p, ".len()..];
            let arg = arg.split(')').next().unwrap_or("");
            let ok = arg.split(['?', ':']).map(str::trim).enumerate().all(|(i, s)| {
                (i == 0 && (s == "wall" || s == "p->cv90"))
                    || s.starts_with("W_") && s[2..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
            if !ok {
                r.fail(format!("{tag}: writes `{arg}`: only entries of pr1sme_pf1550_writes"));
            }
            rest = &rest[at + 1..];
        }
    }
    if reads != 1 {
        r.fail(format!("{tag}: {reads} i2c_smbus_read_byte_data calls: exactly one, in pr1sme_pf1550_read"));
    }
    if writes != 1 {
        r.fail(format!("{tag}: {writes} i2c_smbus_write_byte_data calls: exactly one, in pr1sme_pf1550_write"));
    }
    let pinned = |list: &[(&str, &str)], got: &[(String, String)], what: &str, r: &mut Report| {
        let allowed: Vec<(String, String)> = list.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        for d in got {
            if !allowed.contains(d) {
                r.fail(format!("{tag}: {what} {} = {} is not one it may use", d.0, d.1));
            }
        }
        for a in &allowed {
            if !got.contains(a) {
                r.fail(format!("{tag}: `#define {} {}` not found", a.0, a.1));
            }
        }
    };
    pinned(PF1550_CHARGER_REGS, &defined, "register", &mut r);
    let fields: Vec<(String, String)> =
        fields.into_iter().filter(|(n, _)| PF1550_CHARGER_DEFINES.iter().any(|(m, _)| m == n)).collect();
    pinned(PF1550_CHARGER_DEFINES, &fields, "field", &mut r);
    match code.iter().position(|l| *l == "static const u8 pr1sme_pf1550_shown[] = {") {
        Some(start) => {
            for l in code[start + 1..].iter().take_while(|l| **l != "};") {
                for name in l.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if !PF1550_CHARGER_REGS.iter().any(|(n, _)| *n == name) {
                        r.fail(format!("{tag}: pr1sme_pf1550_shown lists `{name}`: only the listed registers"));
                    }
                }
            }
        }
        None => r.fail(format!("{tag}: no pr1sme_pf1550_shown list found")),
    }
    match code.iter().position(|l| *l == "static const struct pr1sme_pf1550_write pr1sme_pf1550_writes[] = {") {
        Some(start) => {
            let table: Vec<&str> = code[start + 1..].iter().take_while(|l| **l != "};").copied().collect();
            if table != PF1550_CHARGER_WRITES {
                r.fail(format!("{tag}: pr1sme_pf1550_writes is not exactly the allowed table: {table:?}"));
            }
        }
        None => r.fail(format!("{tag}: no pr1sme_pf1550_writes table found")),
    }
    for rule in PF1550_CHARGER_RULES {
        if !code.contains(rule) {
            r.fail(format!("{tag}: `{rule}` not found"));
        }
    }
    let cc = code.iter().enumerate().filter(|(_, l)| l.contains("W_CC_1000")).map(|(i, _)| i).collect::<Vec<_>>();
    // The enum's name, the table's entry and one write.
    let fast_ok = cc.len() == 3
        && code[cc[2]] == "err = err ?: pr1sme_pf1550_write(p, W_CC_1000);"
        && code[cc[2] - 1] == "err = err ?: pr1sme_pf1550_write(p, W_TIMER_10H);"
        && code[cc[2] - 2] == "err = err ?: pr1sme_pf1550_write(p, W_JEITA);"
        && code[cc[2] - 3] == "if (fast) {";
    if !fast_ok {
        r.fail(format!(
            "{tag}: the 1000 mA charge current must be written once, under `if (fast)`, right after JEITA and \
             the 10 h timer"
        ));
    }
    for cv in ["W_CV_4V10", "W_CV_4V20"] {
        let n = code.iter().filter(|l| l.contains(cv)).count();
        if n != 3 {
            r.fail(format!("{tag}: {cv} named {n} times: the enum, the table and the 90 % line only"));
        }
    }
    // One writable property: the charge voltage, through pr1sme_pf1550_set_property.
    let setters: Vec<&&str> =
        code.iter().filter(|l| l.contains("set_property") || l.contains("property_is_writeable")).collect();
    let allowed_setters = [
        "static int pr1sme_pf1550_set_property(struct power_supply *psy,",
        ".set_property = pr1sme_pf1550_set_property,",
        ".property_is_writeable = pr1sme_pf1550_writeable,",
    ];
    if setters.len() != 3 || setters.iter().any(|l| !allowed_setters.contains(l)) {
        r.fail(format!("{tag}: writable properties other than the charge voltage's: {setters:?}"));
    }
    let ilim = code.iter().filter(|l| l.contains("W_ILIM_1500")).count();
    if ilim != 3 {
        r.fail(format!("{tag}: W_ILIM_1500 named {ilim} times: the enum, the table and the wall-charger line only"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: reads the PF1550's charger registers; writes only its table (500/1500 mA in, 4.4 V input \
             regulation, 500/1000 mA charge current behind the thermistor, JEITA, 10 h timer, 4.10/4.20 V); no \
             interrupt"
        ));
    }
    r
}

/// Check the loader's boot menu display code (`platform/g2-loader/src/display.rs`, phase 4b)
/// against the panel driver's patch (`patch`, `0002-*`): the loader's `panel::ALLOWED` is
/// exactly the driver's `g2_panel_allowed_regs` (never an OTP register 0x42..0x44, nothing at or
/// above 0x40); `panel::write` starts by refusing a register outside it; every `Write(reg, ..)`
/// of its sequences is in it.
pub fn check_loader_display(display: &str, patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "loader boot menu (display.rs)";
    let hex = |t: &str| t.trim().strip_prefix("0x").and_then(|h| u8::from_str_radix(h, 16).ok());
    let kernel: Vec<u8> = added_code(patch)
        .iter()
        .skip_while(|l| !l.starts_with("static const u8 g2_panel_allowed_regs[] = {"))
        .skip(1)
        .take_while(|l| **l != "};")
        .flat_map(|l| l.split("/*").next().unwrap_or("").split(',').filter_map(hex).collect::<Vec<_>>())
        .collect();
    let Some(list) = display
        .split_once("pub const ALLOWED: [u8; ")
        .and_then(|(_, rest)| rest.split_once('='))
        .and_then(|(_, rest)| rest.split_once('['))
        .and_then(|(_, rest)| rest.split_once("];"))
        .map(|x| x.0)
    else {
        r.fail(format!("{tag}: no `pub const ALLOWED: [u8; N] = [...]` found"));
        return r;
    };
    let ours: Vec<u8> = list.split(',').filter(|t| !t.trim().is_empty()).filter_map(hex).collect();
    if kernel.is_empty() || ours != kernel {
        r.fail(format!("{tag}: panel::ALLOWED {ours:02x?} is not the kernel driver's list {kernel:02x?}"));
    }
    for v in &ours {
        if PANEL_OTP_REGS.contains(v) || *v >= 0x40 {
            r.fail(format!("{tag}: panel register 0x{v:02x} allowed: never an OTP register, nothing at or above 0x40"));
        }
    }
    let code: Vec<&str> = display.lines().map(str::trim).filter(|l| !l.starts_with("//")).collect();
    let body: Vec<&&str> = code
        .iter()
        .skip_while(|l| !l.starts_with("pub fn write<P: Pins>(p: &mut P, reg: u8, value: u8) -> bool {"))
        .skip(1)
        .take(1)
        .collect();
    if body.first().map(|l| **l) != Some("if !allowed(reg) {") {
        r.fail(format!("{tag}: panel::write does not start by refusing a register outside ALLOWED"));
    }
    let mut writes = 0;
    for l in &code {
        for part in l.split("Write(").skip(1) {
            let Some(reg) = part.split(',').next().and_then(hex) else { continue };
            writes += 1;
            if !ours.contains(&reg) {
                r.fail(format!("{tag}: a sequence writes panel register 0x{reg:02x}, outside the allow-list"));
            }
        }
    }
    if writes == 0 {
        r.fail(format!("{tag}: no panel sequence found"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: panel writes ({writes} in the sequences) only to the kernel driver's allow-list, never 0x42-0x44"
        ));
    }
    r
}

// --- The G2 kit with Pr1sme's storage (install-design section 10.5) ------------------------------

/// The G2 kit's NAND boot tree (Pr1sme's storage, blocks 512..4095). It goes into the NAND image
/// (`tools/g2/osinstall`); the RAM boot never loads it (its `ramboot.uu` loads [`LINUX_DTB`], whose
/// NAND controller stays disabled).
pub const STORAGE_DTB: &str = "imx6ull-hp-prime-g2-nand.dtb";
/// Pr1sme's storage: blocks 512..4095, after its image (77.., which the installer keeps below 512).
pub const STORAGE_WINDOW: std::ops::RangeInclusive<u32> = 512..=4095;
/// The storage partition's label in the NAND boot tree (`/dev/mtd0` there).
pub const STORAGE_LABEL: &str = "pr1sme-data";
/// The storage window's integer options and the only value each may have.
pub const STORAGE_WINDOW_VALUES: &[(&str, &str)] =
    &[("PR1SME_NAND_WINDOW_FIRST", "512"), ("PR1SME_NAND_WINDOW_LAST", "4095")];
/// The storage's start script in the G2 kit's root filesystem.
pub const STORAGE_SCRIPT: &str = "etc/init.d/S10pr1sme-storage";

/// The files of the G2 kit with Pr1sme's storage: the RAM-boot kit's, the NAND boot tree, BusyBox's
/// configuration and both NAND patches.
pub const STORAGE_KIT_FILES: &[&str] = &[
    "u-boot-dtb.imx",
    "u-boot.dtb",
    "u-boot.config",
    "zImage",
    LINUX_DTB,
    STORAGE_DTB,
    "linux.config",
    "rootfs.cpio.uboot",
    "ramboot.uu",
    "busybox.config",
    "nand-write-window.patch",
    "nand-storage-window.patch",
];

/// The NAND boot tree's enabled NAND controller: the i.MX GPMI at `0x01806000`, whose only child
/// is one `fixed-partitions` node holding exactly one partition, blocks 512..4095, labelled
/// [`STORAGE_LABEL`], writeable, without sub-partitions. Nothing else of the chip gets a device.
pub fn check_storage_nand(r: &mut Report, tag: &str, path: &str, node: &fdt::Node) {
    let before = r.failures.len();
    let compat = node.strings("compatible");
    if compat != ["fsl,imx6q-gpmi-nand"] {
        r.fail(format!("{tag}: NAND controller {path} is {compat:?}, not the i.MX6 GPMI (fsl,imx6q-gpmi-nand)"));
    }
    if node.prop("reg").and_then(|v| be32(v, 0)) != Some(0x0180_6000) {
        r.fail(format!("{tag}: NAND controller {path} is not at 0x01806000"));
    }
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    if names != ["partitions"] {
        r.fail(format!(
            "{tag}: NAND controller {path} has children {names:?}: exactly one, `partitions`, is allowed \
             (without it Linux registers the whole chip writeable)"
        ));
        return;
    }
    let parts = &node.children[0];
    if parts.strings("compatible") != ["fixed-partitions"] {
        r.fail(format!("{tag}: {path}/partitions is not compatible = \"fixed-partitions\""));
    }
    let cells = |n: &str| parts.prop(n).and_then(|v| be32(v, 0));
    if cells("#address-cells") != Some(1) || cells("#size-cells") != Some(1) {
        r.fail(format!("{tag}: {path}/partitions needs #address-cells = <1> and #size-cells = <1>"));
    }
    if parts.children.len() != 1 {
        r.fail(format!(
            "{tag}: {path}/partitions has {} partitions: exactly one, Pr1sme's storage (blocks 512..4095)",
            parts.children.len()
        ));
        return;
    }
    let p = &parts.children[0];
    let start = STORAGE_WINDOW.start() * NAND_BLOCK;
    let size = (STORAGE_WINDOW.end() - STORAGE_WINDOW.start() + 1) * NAND_BLOCK;
    let reg = p.prop("reg").filter(|v| v.len() == 8).map(|v| (be32(v, 0), be32(v, 4)));
    if reg != Some((Some(start), Some(size))) {
        r.fail(format!(
            "{tag}: {path}/partitions/{}: the storage must be reg = <{start:#x} {size:#x}> (blocks 512..4095)",
            p.name
        ));
    }
    if p.strings("label") != [STORAGE_LABEL] {
        r.fail(format!("{tag}: {path}/partitions/{}: the storage must be labelled \"{STORAGE_LABEL}\"", p.name));
    }
    if p.prop("read-only").is_some() {
        r.fail(format!("{tag}: {path}/partitions/{}: the storage is read-only: nothing could be kept", p.name));
    }
    if !p.children.is_empty() {
        r.fail(format!("{tag}: {path}/partitions/{} has sub-partitions", p.name));
    }
    if r.failures.len() == before {
        r.ok(format!(
            "{tag}: NAND controller {path} enabled with one partition, {}, blocks 512..4095 ({start:#x}..{:#x}), \
             \"{STORAGE_LABEL}\"; nothing else of the chip has a device",
            p.name,
            start + size - 1
        ));
    }
}

/// The MTD options the G2 kit may have on: the backup kit's ([`BACKUP_MTD_ALLOWED`]) and UBI.
pub const STORAGE_MTD_ALLOWED: &[&str] = &[
    "MTD",
    "MTD_OF_PARTS",
    "MTD_RAW_NAND",
    "MTD_NAND_CORE",
    "MTD_NAND_ECC",
    "MTD_NAND_ECC_SW_HAMMING",
    "MTD_NAND_GPMI_NAND",
    "MTD_MAP_BANK_WIDTH_1",
    "MTD_MAP_BANK_WIDTH_2",
    "MTD_MAP_BANK_WIDTH_4",
    "MTD_CFI_I1",
    "MTD_CFI_I2",
    "MTD_UBI",
];

/// Kernel options the G2 kit must not have (beyond the RAM-boot kit's list but its MTD rules).
pub const STORAGE_KERNEL_FORBIDDEN: &[(&str, &str)] = &[
    ("PR1SME_NAND_READONLY", "the backup kit's read-only patch: not in the G2 kit (it would refuse the window)"),
    ("MTD_PARTITIONED_MASTER", "the whole chip registered beside the storage partition, writeable"),
    ("MTD_CMDLINE_PARTS", "partitions from the command line would replace the device tree's one"),
    ("MTD_TESTS", "the MTD tests erase and write"),
    ("MTD_NAND_NANDSIM", "a simulated NAND (QEMU test image only)"),
    ("MTD_BLOCK", "no MTD block device"),
    ("MTD_BLOCK_RO", "no MTD block device"),
    ("MTD_OOPS", "mtdoops writes panic logs to flash"),
    ("MTD_PSTORE", "mtdpstore writes to flash"),
    ("MTD_SWAP", "swap on flash"),
    ("MTD_UBI_FASTMAP", "no fastmap: UBI scans every attach (the simplest on-flash state)"),
    ("MTD_UBI_GLUEBI", "no MTD device over a UBI volume"),
    ("MTD_UBI_BLOCK", "no block device over a UBI volume"),
    ("MTD_UBI_FAULT_INJECTION", "no injected flash errors"),
    ("UBIFS_FS_AUTHENTICATION", "no UBIFS authentication (keys)"),
    ("JFFS2_FS", "no JFFS2: one flash file system, UBIFS"),
    ("PSTORE*", "no persistent store"),
    ("FTL", "no flash translation layer"),
    ("NFTL", "no flash translation layer"),
    ("INFTL", "no flash translation layer"),
    ("RFD_FTL", "no flash translation layer"),
    ("SSFDC", "no flash translation layer"),
    ("SM_FTL", "no flash translation layer"),
    ("OF_OVERLAY", "nothing may change the device tree at run time (a RAM boot's NAND controller stays disabled)"),
    ("OF_CONFIGFS", "nothing may change the device tree at run time"),
];

/// Kernel options the G2 kit's storage needs.
pub const STORAGE_KERNEL_REQUIRED: &[(&str, &str)] = &[
    ("MTD", "the NAND boot's storage partition (mtdchar is part of the MTD core)"),
    ("MTD_OF_PARTS", "the NAND boot tree's one partition"),
    ("MTD_RAW_NAND", "the raw NAND core"),
    ("MTD_NAND_GPMI_NAND", "the i.MX NAND controller"),
    ("MXS_DMA", "the GPMI's DMA"),
    (
        "PR1SME_NAND_WRITE_WINDOW",
        "every erase, program and bad-block mark outside blocks 512..4095 refused (nand-write-window.patch, \
         nand-storage-window.patch)",
    ),
    ("MTD_UBI", "UBI: wear levelling, bad blocks, power cuts"),
    ("UBIFS_FS", "the file system of /var/lib/pr1sme after a NAND boot"),
];

fn check_storage_kernel_config(r: &mut Report, cfg: &BTreeMap<String, String>) {
    let forbidden: Vec<(&str, &str)> = KERNEL_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "MTD" && *s != "MTD_*")
        .chain(STORAGE_KERNEL_FORBIDDEN.iter().copied())
        .collect();
    let required: Vec<(&str, &str)> =
        KERNEL_REQUIRED.iter().copied().chain(STORAGE_KERNEL_REQUIRED.iter().copied()).collect();
    check_config(r, "linux.config", cfg, &forbidden, &required);
    for (sym, want) in STORAGE_WINDOW_VALUES {
        match cfg.get(*sym).map(String::as_str) {
            Some(v) if v == *want => r.ok(format!("linux.config: CONFIG_{sym}={v} (the window is blocks 512..4095)")),
            v => r.fail(format!(
                "linux.config: CONFIG_{sym}={} must be {want}: the storage window is blocks 512..4095",
                v.unwrap_or("(unset)")
            )),
        }
    }
    let extra: Vec<&String> = cfg
        .keys()
        .filter(|k| k.starts_with("MTD") && on(cfg, k) && !STORAGE_MTD_ALLOWED.contains(&k.as_str()))
        .collect();
    if extra.is_empty() {
        r.ok(format!("linux.config: the MTD options on are only {}", STORAGE_MTD_ALLOWED.join(", ")));
    }
    for k in extra {
        r.fail(format!("linux.config: CONFIG_{k}={} is not one of the G2 kit's MTD options", cfg[k]));
    }
}

/// The lines the storage window patch removes (trimmed), in order: the window's bounds, 0001's
/// raw-write tests, its always-refusing bad-block marks, the probe's message, the erase's
/// bad-block bypass and the `static_assert` with its comment.
pub const STORAGE_PATCH_REMOVED: &[&str] = &[
    "range 3 3",
    "default 3",
    "range 3 3",
    "default 3",
    "(ops->mode != MTD_OPS_RAW || !ops->datbuf ||",
    "return -EROFS;\t/* Pr1sme restore kit: raw, data, the window */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "\"pr1sme: write window blocks %d..%d only (raw; every other write, erase and bad-block mark refused); status %d 0x%02x, write-protect pin %s\\n\",",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "(ops->mode != MTD_OPS_RAW || !pr1sme_nand_window_ok(mtd, to, ops->len)))",
    "return -EROFS;\t/* Pr1sme restore kit: raw, the window */",
    "if (!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))",
    "return -EROFS;\t/* Pr1sme restore kit: never */",
    "* Pr1sme restore kit (CONFIG_PR1SME_NAND_WRITE_WINDOW): the only blocks of the",
    "* chip that may be erased or programmed. Phase 3: block 3 alone, the fourth",
    "* FCB copy of the HP Prime G2 (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 3 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 3,",
    "\"Pr1sme phase 3: the write window is block 3 alone\");",
];

/// The lines the storage window patch adds instead (trimmed), in order: Kconfig `range 512 4095`
/// (defaults 512 and 4095); ECC page writes of data only, in the window (`mtd_write_oob`,
/// `nand_do_write_ops`, `gpmi_ecc_write_page`); bad-block marks of a window block only
/// (`mtd_block_markbad`, `gpmi_block_markbad`, `nand_do_write_oob`, `nand_markbad_bbm`,
/// `nand_block_markbad_lowlevel`, `nand_block_markbad`); the probe's message; the bad-block table
/// honoured on erase; the `static_assert` pinned to 512 and 4095.
pub const STORAGE_PATCH_ADDED: &[&str] = &[
    "range 512 4095",
    "default 512",
    "range 512 4095",
    "default 4095",
    "(ops->mode != MTD_OPS_PLACE_OOB || !ops->datbuf || ops->oobbuf ||",
    "ops->ooblen ||",
    "return -EROFS;\t/* Pr1sme storage: ECC, data only, the window */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "(ofs < 0 || ofs >= mtd->size ||",
    "!pr1sme_nand_window_ok(master, mtd_get_master_ofs(mtd, ofs), 1)))",
    "return -EROFS;\t/* Pr1sme storage: a block of the window only */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(mtd, (u64)page * mtd->writesize, mtd->writesize))",
    "return -EROFS;\t/* Pr1sme storage: a page of the window only */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(mtd, ofs, 1))",
    "return -EROFS;\t/* Pr1sme storage: a block of the window only */",
    "\"pr1sme: storage window blocks %d..%d only (ECC pages, erases, bad-block marks; everything else refused); status %d 0x%02x, write-protect pin %s\\n\",",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(mtd, to, 1))",
    "return -EROFS;\t/* Pr1sme storage: the window only (bad-block marks) */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(nand_to_mtd(chip), ofs, 1))",
    "return -EROFS;\t/* Pr1sme storage: a block of the window only */",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(mtd, ofs, 1))",
    "return -EROFS;\t/* Pr1sme storage: a block of the window only */",
    "(ops->mode != MTD_OPS_PLACE_OOB || ops->oobbuf ||",
    "!pr1sme_nand_window_ok(mtd, to, ops->len)))",
    "return -EROFS;\t/* Pr1sme storage: ECC, data only, the window */",
    "* A window from block 4 on (Pr1sme's storage) holds no FCB",
    "* block: the in-RAM table is honoured, a bad block never erased.",
    "if ((!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) ||",
    "PR1SME_NAND_WINDOW_FIRST >= 4) &&",
    "if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&",
    "!pr1sme_nand_window_ok(mtd, ofs, 1))",
    "return -EROFS;\t/* Pr1sme storage: a block of the window only */",
    "* Pr1sme storage (CONFIG_PR1SME_NAND_WRITE_WINDOW in the G2 kit): the only",
    "* blocks of the chip that may be erased or programmed: blocks 512..4095,",
    "* Pr1sme's UBI storage, after its image (tools/g2/check holds the kit to it).",
    "static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 512 &&",
    "CONFIG_PR1SME_NAND_WINDOW_LAST == 4095,",
    "\"Pr1sme storage: the write window is blocks 512..4095\");",
];

/// The functions the storage patch changes, in its order (the `@@` hunks' context names
/// aside, each change is matched by its lines in [`STORAGE_PATCH_REMOVED`] and
/// [`STORAGE_PATCH_ADDED`]): every one stays inside the window.
pub const STORAGE_PATCH_FILES: &[&str] = &[
    "drivers/mtd/Kconfig",
    "drivers/mtd/mtdcore.c",
    "drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c",
    "drivers/mtd/nand/raw/nand_base.c",
    "include/linux/mtd/mtd.h",
];

/// Check the G2 kit's second kernel patch (`nand-storage-window.patch`,
/// `platform/nand/g2-write-window/linux/storage/0001-…`): it changes [`STORAGE_PATCH_FILES`]
/// only, and only by exactly [`STORAGE_PATCH_REMOVED`] replaced by [`STORAGE_PATCH_ADDED`]: the
/// window's bounds (512..4095), ECC data writes instead of raw ones, bad-block marks of a window
/// block, the bad-block table honoured on erase. Every refusal of the first patch the storage does
/// not need (OTP, lock, panic writes, OOB-only writes through MTD, raw writes, the command filter,
/// the write-protect pin) is untouched: the first patch's own check
/// ([`check_nand_window_patch`]) holds it.
pub fn check_nand_storage_patch(patch: &str) -> Report {
    let mut r = Report::default();
    let tag = "nand-storage-window.patch";
    let files: Vec<&str> = patch.lines().filter_map(|l| l.strip_prefix("+++ b/")).collect();
    if files != STORAGE_PATCH_FILES {
        r.fail(format!("{tag}: changes {files:?}: only {STORAGE_PATCH_FILES:?} are allowed"));
    }
    if patch.lines().any(|l| l.starts_with("--- ") && !l.starts_with("--- a/") && l != "--- ") {
        r.fail(format!("{tag}: a file without an a/ path"));
    }
    let body: Vec<&str> =
        patch.lines().skip_while(|l| !l.starts_with("diff --git ")).take_while(|l| *l != "-- ").collect();
    let removed: Vec<&str> =
        body.iter().filter(|l| l.starts_with('-') && !l.starts_with("---")).map(|l| l[1..].trim()).collect();
    let added: Vec<&str> =
        body.iter().filter(|l| l.starts_with('+') && !l.starts_with("+++")).map(|l| l[1..].trim()).collect();
    if removed != STORAGE_PATCH_REMOVED {
        r.fail(format!("{tag}: removes {removed:?}, expected exactly {STORAGE_PATCH_REMOVED:?}"));
    }
    if added != STORAGE_PATCH_ADDED {
        r.fail(format!("{tag}: adds {added:?}, expected exactly {STORAGE_PATCH_ADDED:?}"));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: the window's bounds (Kconfig range 512 4095, static_assert FIRST == 512 && LAST == 4095), ECC data \
             writes and bad-block marks of the window only, the bad-block table honoured on erase; {} lines replaced, \
             nothing else",
            added.len()
        ));
    }
    r
}

/// BusyBox applets the G2 kit's storage needs: attaching the storage partition and creating its
/// volume the first time (`S10pr1sme-storage`).
pub const STORAGE_BUSYBOX_APPLETS: &[&str] = &["ubiattach", "ubimkvol"];

/// Check BusyBox's `.config` of the G2 kit: [`BUSYBOX_FORBIDDEN`] but [`STORAGE_BUSYBOX_APPLETS`],
/// which must be on.
pub fn check_storage_busybox_config(text: &str) -> Report {
    let mut r = Report::default();
    let cfg = parse_config(text);
    if !on(&cfg, "BUSYBOX") && !cfg.contains_key("HAVE_DOT_CONFIG") {
        r.fail("busybox.config: not a BusyBox configuration".to_string());
    }
    let forbidden: Vec<(&str, &str)> = BUSYBOX_FORBIDDEN
        .iter()
        .copied()
        .filter(|(s, _)| *s != "UBI*")
        .chain([
            ("UBIDETACH", "not needed"),
            ("UBIRMVOL", "removes a UBI volume (your files)"),
            ("UBIRSVOL", "resizes a UBI volume"),
            ("UBIUPDATEVOL", "overwrites a UBI volume"),
            ("UBIRENAME", "renames UBI volumes"),
            ("NANDDUMP", "not needed"),
        ])
        .collect();
    let required = [
        ("UBIATTACH", "attaches the storage partition (S10pr1sme-storage, NAND boot only)"),
        ("UBIMKVOL", "creates the storage's one volume the first time"),
    ];
    check_config(&mut r, "busybox.config", &cfg, &forbidden, &required);
    r
}

/// Lines the storage script must have, trimmed, in this order: it does nothing unless Pr1sme was
/// started from the NAND, finds the partition by its label, refuses a region that is neither UBI
/// nor erased, attaches it, creates the volume only on an empty device and mounts it on the apps'
/// files.
pub const STORAGE_SCRIPT_LINES: &[&str] = &[
    "LABEL=pr1sme-data",
    "VOLUME=pr1sme",
    "ROOT=/var/lib/pr1sme",
    "[ \"$(boot_source)\" = nand ] || { state ram \"not a NAND boot: the files stay in RAM\"; return 0; }",
    "mtd=$(sed -n 's/^mtd\\([0-9][0-9]*\\): [0-9a-f]* [0-9a-f]* \"pr1sme-data\"$/\\1/p' /proc/mtd)",
    "region_is_ubi_or_erased \"$mtd\" || { state refused \"blocks 512.. hold something else than Pr1sme's storage: not attached (install-pr1sme.sh --storage wipe)\"; return 0; }",
    "ubiattach -m \"$mtd\" -d 0 /dev/ubi_ctrl > /dev/null 2>&1 || { state error \"ubiattach failed\"; return 0; }",
    "ubimkvol /dev/ubi0 -N \"$VOLUME\" -m > /dev/null 2>&1 || { state error \"ubimkvol failed\"; return 0; }",
    "mount -t ubifs -o noatime,nosuid,nodev \"ubi0:$VOLUME\" \"$ROOT\" || { state error \"mount failed\"; return 0; }",
];

/// Check the G2 kit's root filesystem: no NAND, MTD or UBI writing tool but BusyBox's
/// [`STORAGE_BUSYBOX_APPLETS`]; no NAND kit's program, no module; the storage script
/// ([`STORAGE_SCRIPT`], [`STORAGE_SCRIPT_LINES`]) and the session's `PRISME_FILES` line.
pub fn check_storage_rootfs(cpio: &[u8]) -> Report {
    let mut r = Report::default();
    let tag = "rootfs";
    let files = match parse_cpio(cpio) {
        Ok(f) => f,
        Err(e) => {
            r.fail(format!("{tag}: {e}"));
            return r;
        }
    };
    let allowed = |b: &str| STORAGE_BUSYBOX_APPLETS.contains(&b);
    for (name, data) in &files {
        let base = name.rsplit('/').next().unwrap_or(name);
        // BusyBox's applets are symbolic links to it (the cpio holds the link's target).
        let is_busybox_link = data.len() < 64 && data.ends_with(b"bin/busybox");
        if (ROOTFS_FORBIDDEN.contains(&base) || base.starts_with("flash_") || base.starts_with("ubi"))
            && !(allowed(base) && is_busybox_link)
        {
            r.fail(format!("{tag}: /{name}: a NAND, MTD or UBI writing tool"));
        }
        if ["pr1sme-nanddump", "pr1sme-nandrestore", "pr1sme-nandinstall", "pr1sme-hprestore", "pr1sme-osinstall"]
            .contains(&base)
        {
            r.fail(format!("{tag}: /{name}: a NAND kit's program in the G2 kit"));
        }
        if base.ends_with(".ko") {
            r.fail(format!("{tag}: /{name}: a kernel module"));
        }
    }
    match files.iter().find(|(n, _)| n == "bin/busybox") {
        None => r.fail(format!("{tag}: no /bin/busybox")),
        Some((_, bb)) => {
            if !find(bb, b"\0getty\0") {
                r.fail(format!("{tag}: BusyBox's applet table not found"));
            }
            for a in ROOTFS_FORBIDDEN.iter().filter(|a| !allowed(a)) {
                if find(bb, format!("\0{a}\0").as_bytes()) {
                    r.fail(format!("{tag}: BusyBox has the applet {a}"));
                }
            }
        }
    }
    let text = |n: &str| files.iter().find(|(f, _)| f == n).map(|(_, d)| String::from_utf8_lossy(d).into_owned());
    match text(STORAGE_SCRIPT) {
        None => r.fail(format!("{tag}: no /{STORAGE_SCRIPT}: Pr1sme's files would never be kept")),
        Some(s) => {
            let code: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
            let mut at = 0;
            for want in STORAGE_SCRIPT_LINES {
                match code[at..].iter().position(|l| l == want) {
                    Some(i) => at += i + 1,
                    None => r.fail(format!("{tag}: /{STORAGE_SCRIPT} lacks, in its order, the line `{want}`")),
                }
            }
            for bad in ["ubiformat", "flash_erase", "nandwrite", "ubirmvol", "ubiupdatevol", "of=/dev", "mtd_debug"] {
                if code.iter().any(|l| l.contains(bad)) {
                    r.fail(format!("{tag}: /{STORAGE_SCRIPT} uses {bad}: it never erases or writes the NAND itself"));
                }
            }
            if code.iter().filter(|l| l.contains("ubimkvol")).count() != 1
                || code.iter().filter(|l| l.contains("ubiattach")).count() != 1
            {
                r.fail(format!("{tag}: /{STORAGE_SCRIPT} must attach once and create the volume in one place"));
            }
        }
    }
    let session = text("usr/sbin/pr1sme-session").unwrap_or_default();
    if !session
        .lines()
        .any(|l| l.trim() == "grep -q ' /var/lib/pr1sme ubifs ' /proc/mounts && export PRISME_FILES=nand")
    {
        r.fail(format!(
            "{tag}: /usr/sbin/pr1sme-session does not tell pr1sme where its files are (PRISME_FILES from /proc/mounts)"
        ));
    }
    if r.is_ok() {
        r.ok(format!(
            "{tag}: {} files, no NAND/MTD/UBI writing tool but BusyBox's ubiattach and ubimkvol; /{STORAGE_SCRIPT} \
             attaches blocks 512..4095 after a NAND boot only, never erases",
            files.len()
        ));
    }
    r
}

/// The SDP register probe's writable registers (`tools/g2/probe/probe.py`, its `WRITABLE`
/// block): (address, name, rule, bits). Only the CCM's GPMI/BCH/APBH and IOMUXC clock gates and
/// the ENFC divider, the NAND pads, and the GPMI, BCH (reset only) and APBH-DMA (reset and burst only)
/// controls. No SRC, OCOTP, SNVS, I2C, USB, MMDC or on-chip RAM; CTRL1 never with DEV_RESET (the
/// NAND's write-protect pin released); GPMI_DATA only as one NAND command/address byte.
pub const PROBE_WRITABLE: &[(u32, &str, &str, u32)] = &[
    (0x020C_4068, "CCM_CCGR0", "rmw", 0x0000_0030),
    (0x020C_4078, "CCM_CCGR4", "rmw", 0xFF00_3000),
    (0x020C_4070, "CCM_CCGR2", "rmw", 0x0000_C000),
    (0x020C_402C, "CCM_CS2CDR", "rmw", 0x07FF_8000),
    (0x020E_0178, "IOMUXC_MUX_NAND_RE_B", "zero", 0x0000_0000),
    (0x020E_017C, "IOMUXC_MUX_NAND_WE_B", "zero", 0x0000_0000),
    (0x020E_0180, "IOMUXC_MUX_NAND_DATA00", "zero", 0x0000_0000),
    (0x020E_0184, "IOMUXC_MUX_NAND_DATA01", "zero", 0x0000_0000),
    (0x020E_0188, "IOMUXC_MUX_NAND_DATA02", "zero", 0x0000_0000),
    (0x020E_018C, "IOMUXC_MUX_NAND_DATA03", "zero", 0x0000_0000),
    (0x020E_0190, "IOMUXC_MUX_NAND_DATA04", "zero", 0x0000_0000),
    (0x020E_0194, "IOMUXC_MUX_NAND_DATA05", "zero", 0x0000_0000),
    (0x020E_0198, "IOMUXC_MUX_NAND_DATA06", "zero", 0x0000_0000),
    (0x020E_019C, "IOMUXC_MUX_NAND_DATA07", "zero", 0x0000_0000),
    (0x020E_01A0, "IOMUXC_MUX_NAND_ALE", "zero", 0x0000_0000),
    (0x020E_01A4, "IOMUXC_MUX_NAND_WP_B", "zero", 0x0000_0000),
    (0x020E_01A8, "IOMUXC_MUX_NAND_READY_B", "zero", 0x0000_0000),
    (0x020E_01AC, "IOMUXC_MUX_NAND_CE0_B", "zero", 0x0000_0000),
    (0x020E_01B0, "IOMUXC_MUX_NAND_CE1_B", "zero", 0x0000_0000),
    (0x020E_01B4, "IOMUXC_MUX_NAND_CLE", "zero", 0x0000_0000),
    (0x020E_0404, "IOMUXC_PAD_NAND_RE_B", "field", 0x0001_FFFF),
    (0x020E_0408, "IOMUXC_PAD_NAND_WE_B", "field", 0x0001_FFFF),
    (0x020E_040C, "IOMUXC_PAD_NAND_DATA00", "field", 0x0001_FFFF),
    (0x020E_0410, "IOMUXC_PAD_NAND_DATA01", "field", 0x0001_FFFF),
    (0x020E_0414, "IOMUXC_PAD_NAND_DATA02", "field", 0x0001_FFFF),
    (0x020E_0418, "IOMUXC_PAD_NAND_DATA03", "field", 0x0001_FFFF),
    (0x020E_041C, "IOMUXC_PAD_NAND_DATA04", "field", 0x0001_FFFF),
    (0x020E_0420, "IOMUXC_PAD_NAND_DATA05", "field", 0x0001_FFFF),
    (0x020E_0424, "IOMUXC_PAD_NAND_DATA06", "field", 0x0001_FFFF),
    (0x020E_0428, "IOMUXC_PAD_NAND_DATA07", "field", 0x0001_FFFF),
    (0x020E_042C, "IOMUXC_PAD_NAND_ALE", "field", 0x0001_FFFF),
    (0x020E_0430, "IOMUXC_PAD_NAND_WP_B", "field", 0x0001_FFFF),
    (0x020E_0434, "IOMUXC_PAD_NAND_READY_B", "field", 0x0001_FFFF),
    (0x020E_0438, "IOMUXC_PAD_NAND_CE0_B", "field", 0x0001_FFFF),
    (0x020E_043C, "IOMUXC_PAD_NAND_CE1_B", "field", 0x0001_FFFF),
    (0x020E_0440, "IOMUXC_PAD_NAND_CLE", "field", 0x0001_FFFF),
    (0x0180_4004, "APBH_CTRL0_SET", "alias", 0xF000_0000),
    (0x0180_4008, "APBH_CTRL0_CLR", "alias", 0xF000_0000),
    (0x0180_6000, "GPMI_CTRL0", "ctrl0", 0x0000_0000),
    (0x0180_6004, "GPMI_CTRL0_SET", "alias", 0xC000_0000),
    (0x0180_6008, "GPMI_CTRL0_CLR", "alias", 0xE000_0000),
    (0x0180_6028, "GPMI_ECCCTRL_CLR", "alias", 0xFFFF_FFFF),
    (0x0180_6060, "GPMI_CTRL1", "ctrl1", 0xFFFF_FFF7),
    (0x0180_6064, "GPMI_CTRL1_SET", "alias", 0xFFFF_FFF7),
    (0x0180_6068, "GPMI_CTRL1_CLR", "alias", 0xFFFF_FFFF),
    (0x0180_6070, "GPMI_TIMING0", "field", 0x00FF_FFFF),
    (0x0180_6080, "GPMI_TIMING1", "field", 0xFFFF_0000),
    (0x0180_60A0, "GPMI_DATA", "nand", 0x0000_00FF),
    (0x0180_8004, "BCH_CTRL_SET", "alias", 0xC000_0000),
    (0x0180_8008, "BCH_CTRL_CLR", "alias", 0xC000_0000),
];

/// The NAND commands the probe may put on the bus, with their address cycles: all read-only.
pub const PROBE_NAND_COMMANDS: &[(u8, &str, u32)] =
    &[(0x00, "READ0", 5), (0x30, "READSTART", 0), (0x90, "READID", 1), (0x70, "READ STATUS", 0), (0xFF, "RESET", 0)];

/// NAND commands that program, erase or change the chip: never in the probe's list, always in its
/// own refusal list.
pub const PROBE_NAND_NEVER: &[u8] = &[0x80, 0x10, 0x15, 0x60, 0xD0, 0x85, 0x11, 0xEF, 0xEE, 0xD5, 0xD6, 0x81];

/// The text between two marker lines (exclusive), or None.
fn block_between<'a>(src: &'a str, begin: &str, end: &str) -> Option<Vec<&'a str>> {
    let mut lines = src.lines();
    lines.by_ref().find(|l| l.starts_with(begin))?;
    let mut out = Vec::new();
    for l in lines {
        if l.starts_with(end) {
            return Some(out);
        }
        out.push(l);
    }
    None
}

fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().strip_prefix("0x")?, 16).ok()
}

/// The SDP register probe (`tools/g2/probe/probe.py`): its writable registers exactly
/// [`PROBE_WRITABLE`], its NAND commands exactly [`PROBE_NAND_COMMANDS`], every command of
/// [`PROBE_NAND_NEVER`] in its refusal list; one path to the device for writes (`self.dev.write(`,
/// once, in `Guard.write`, after the WRITABLE lookup and the CTRL1 DEV_RESET refusal) and one for
/// reads of GPMI_DATA (in `Guard.data_read`, after the STAT check).
pub fn check_probe_source(src: &str) -> Report {
    let mut r = Report::default();
    let tag = "SDP probe (tools/g2/probe/probe.py)";
    // The writable list, one entry per line.
    match block_between(src, "# BEGIN PROBE WRITABLE", "# END PROBE WRITABLE") {
        None => r.fail(format!("{tag}: no WRITABLE block")),
        Some(lines) => {
            let mut got = Vec::new();
            let mut stray = Vec::new();
            for l in lines {
                let t = l.trim();
                if t.is_empty() || t.starts_with('#') || t == "WRITABLE = {" || t == "}" {
                    continue;
                }
                let entry = (|| {
                    let (a, rest) = t.split_once(": (")?;
                    let rest = rest.split_once("),")?.0;
                    let f: Vec<&str> = rest.split(", ").collect();
                    if f.len() != 3 {
                        return None;
                    }
                    Some((hex(a)?, f[0].trim_matches('"').to_string(), f[1].trim_matches('"').to_string(), hex(f[2])?))
                })();
                match entry {
                    Some(e) => got.push(e),
                    None => stray.push(t.to_string()),
                }
            }
            let want: Vec<(u32, String, String, u32)> =
                PROBE_WRITABLE.iter().map(|(a, n, k, b)| (*a, n.to_string(), k.to_string(), *b)).collect();
            if !stray.is_empty() {
                r.fail(format!("{tag}: lines in the WRITABLE block that are not one entry each: {stray:?}"));
            } else if got != want {
                let extra: Vec<String> = got.iter().filter(|e| !want.contains(e)).map(|e| format!("{e:x?}")).collect();
                let missing: Vec<String> =
                    want.iter().filter(|e| !got.contains(e)).map(|e| format!("{e:x?}")).collect();
                r.fail(format!(
                    "{tag}: WRITABLE differs from tools/g2/check's PROBE_WRITABLE (a new register needs a reviewed                      change of both): not allowed {extra:?}, missing {missing:?}"
                ));
            } else {
                r.ok(format!("{tag}: {} writable registers, exactly the reviewed list", got.len()));
            }
        }
    }
    // The NAND commands.
    match block_between(src, "# BEGIN PROBE NAND COMMANDS", "# END PROBE NAND COMMANDS") {
        None => r.fail(format!("{tag}: no NAND COMMANDS block")),
        Some(lines) => {
            let mut got = Vec::new();
            let mut stray = Vec::new();
            for l in lines {
                let t = l.trim();
                if t.is_empty() || t.starts_with('#') || t == "NAND_COMMANDS = {" || t == "}" {
                    continue;
                }
                let entry = (|| {
                    let (c, rest) = t.split_once(": (")?;
                    let (n, k) = rest.split_once("),")?.0.split_once(", ")?;
                    Some((u8::try_from(hex(c)?).ok()?, n.trim_matches('"').to_string(), k.trim().parse::<u32>().ok()?))
                })();
                match entry {
                    Some(e) => got.push(e),
                    None => stray.push(t.to_string()),
                }
            }
            let want: Vec<(u8, String, u32)> =
                PROBE_NAND_COMMANDS.iter().map(|(c, n, k)| (*c, n.to_string(), *k)).collect();
            if stray.is_empty() && got == want {
                r.ok(format!("{tag}: NAND commands only READ0, READSTART, READID, READ STATUS, RESET"));
            } else {
                r.fail(format!(
                    "{tag}: NAND_COMMANDS must be exactly READ0, READSTART, READID, READ STATUS, RESET: got {got:x?},                      stray {stray:?}"
                ));
            }
            if got.iter().any(|(c, _, _)| PROBE_NAND_NEVER.contains(c)) {
                r.fail(format!("{tag}: a program/erase/feature command in NAND_COMMANDS"));
            }
        }
    }
    let never = src.lines().find(|l| l.starts_with("NAND_FORBIDDEN = ("));
    let listed: Vec<u32> = never.map(|l| l.split(['(', ')', ',']).filter_map(hex).collect()).unwrap_or_default();
    if PROBE_NAND_NEVER.iter().all(|c| listed.contains(&u32::from(*c))) {
        r.ok(format!("{tag}: the refusal list holds every program/erase/feature command"));
    } else {
        r.fail(format!("{tag}: NAND_FORBIDDEN must list {PROBE_NAND_NEVER:x?}"));
    }
    // One path to the device.
    let defs: Vec<(usize, &str)> = src
        .lines()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("def "))
        .map(|(i, l)| (i, l.trim()))
        .collect();
    let def_of = |line: usize| defs.iter().rev().find(|(i, _)| *i < line).map(|(_, d)| *d).unwrap_or("");
    let body = |name: &str| -> String {
        let lines: Vec<&str> = src.lines().collect();
        let Some(start) = lines.iter().position(|l| l.trim_start().starts_with(name)) else { return String::new() };
        let indent = lines[start].len() - lines[start].trim_start().len();
        lines[start + 1..]
            .iter()
            .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() > indent)
            .copied()
            .collect::<Vec<_>>()
            .join("\n")
    };
    let writes: Vec<usize> =
        src.lines().enumerate().filter(|(_, l)| l.contains("self.dev.write(")).map(|(i, _)| i).collect();
    let w = body("def write(self, addr, value, width=32, _cycle=False):");
    let before = w.split("self.dev.write(").next().unwrap_or("");
    if writes.len() == 1
        && def_of(writes[0]).starts_with("def write(self, addr, value, width=32, _cycle=False):")
        && before.contains("if addr not in WRITABLE:")
        && before.contains("raise Refused")
        && before.contains("if rule == \"ctrl1\" and value & CTRL1_DEV_RESET:")
        && before.contains("self.check_ctrl0(value, _cycle)")
        && before.contains("if rule == \"nand\" and not _cycle:")
    {
        r.ok(format!("{tag}: every write goes through Guard.write's allow-list (one self.dev.write)"));
    } else {
        r.fail(format!(
            "{tag}: self.dev.write( must appear once, in Guard.write, after the WRITABLE, DEV_RESET, CTRL0 and              GPMI_DATA checks ({} found)",
            writes.len()
        ));
    }
    let data: Vec<usize> =
        src.lines().enumerate().filter(|(_, l)| l.contains("self.dev.read_many([GPMI_DATA]")).map(|(i, _)| i).collect();
    let d = body("def data_read(self, width=32):");
    if data.len() == 1
        && def_of(data[0]).starts_with("def data_read(")
        && d.split("self.dev.read_many([GPMI_DATA]").next().unwrap_or("").contains("self.stat_ok[0] != \"read\"")
        && src.contains("            if a == GPMI_DATA:\n                raise Refused(")
    {
        r.ok(format!("{tag}: GPMI_DATA read only after a STAT read saying data"));
    } else {
        r.fail(format!("{tag}: GPMI_DATA must be read once, in Guard.data_read, after the STAT check"));
    }
    let c = body("def cycle(self, ale, byte, width=32, polls=POLLS):");
    if c.contains("self.check_cycle(ale, byte)") && c.contains("self.write_protected()") {
        r.ok(format!("{tag}: every NAND cycle checked (command list, sequence) and the write-protect pin read first"));
    } else {
        r.fail(format!("{tag}: Guard.cycle must call check_cycle and write_protected"));
    }
    r
}
