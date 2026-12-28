//! The G2 kit check must refuse every way of writing to the calculator. Fixtures:
//! `tests/fixtures` (device trees as `.dts` with their `dtc`-compiled `.dtb`, `.config`
//! excerpts, uuu scripts), and the repository's own kit sources.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use prisme_g2_check::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}
fn read(name: &str) -> Vec<u8> {
    fs::read(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}
fn text(name: &str) -> String {
    String::from_utf8(read(name)).unwrap()
}
fn repo(path: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}
fn refused(r: &Report, needle: &str) {
    assert!(!r.is_ok(), "expected a refusal mentioning {needle:?}, got {r:#?}");
    assert!(r.failures.iter().any(|f| f.contains(needle)), "no failure mentions {needle:?}: {:#?}", r.failures);
}

#[test]
fn a_device_tree_with_the_nand_disabled_passes() {
    for which in [Dtb::Linux, Dtb::UBoot] {
        let r = check_dtb(&read("dtb-good.dtb"), which);
        assert!(r.is_ok(), "{r:#?}");
    }
}

#[test]
fn an_enabled_nand_controller_is_refused() {
    refused(
        &check_dtb(&read("dtb-gpmi-okay.dtb"), Dtb::Linux),
        "NAND controller /soc/nand-controller@1806000 is enabled",
    );
    // No status property means enabled (devicetree specification §2.3.4).
    refused(&check_dtb(&read("dtb-gpmi-no-status.dtb"), Dtb::UBoot), "is enabled");
}

#[test]
fn nand_on_flash_bbt_is_refused() {
    refused(&check_dtb(&read("dtb-bbt.dtb"), Dtb::Linux), "nand-on-flash-bbt");
}

#[test]
fn an_enabled_pmic_or_fuse_node_is_refused() {
    refused(&check_dtb(&read("dtb-pmic-okay.dtb"), Dtb::Linux), "PMIC node");
    refused(&check_dtb(&read("dtb-ocotp-okay.dtb"), Dtb::Linux), "fuse controller (OCOTP)");
}

#[test]
fn a_disabled_parent_disables_its_children() {
    assert!(check_dtb(&read("dtb-parent-disabled.dtb"), Dtb::Linux).is_ok());
}

#[test]
fn a_tree_without_a_nand_node_or_garbage_is_refused() {
    refused(&check_dtb(b"not a device tree", Dtb::Linux), "not a valid device tree blob");
    let mut blob = read("dtb-good.dtb");
    blob.truncate(blob.len() / 2);
    assert!(!check_dtb(&blob, Dtb::Linux).is_ok());
}

#[test]
fn only_the_g2_panel_may_sit_on_an_spi_bus() {
    let good = check_dtb(&read("dtb-good.dtb"), Dtb::Linux);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("the G2 panel")), "{good:#?}");
    refused(&check_dtb(&read("dtb-spi-other.dtb"), Dtb::Linux), "only hp,prime-g2-panel may sit on an SPI bus");
    // Mainline's ILI9322 driver could write the panel's OTP registers.
    let cfg = format!("{}CONFIG_DRM_PANEL_ILITEK_IL9322=y\n", text("kernel-good.config"));
    refused(&check_kernel_config(&cfg), "CONFIG_DRM_PANEL_ILITEK_IL9322=y is forbidden");
}

#[test]
fn the_watchdog_must_reset_the_chip_itself() {
    refused(&check_dtb(&read("dtb-wdog-off.dtb"), Dtb::Linux), "no enabled i.MX watchdog");
    refused(&check_dtb(&read("dtb-wdog-ext-reset.dtb"), Dtb::Linux), "fsl,ext-reset-output");
    // U-Boot has no watchdog driver: its tree is not asked for one.
    assert!(check_dtb(&read("dtb-wdog-off.dtb"), Dtb::UBoot).is_ok());
}

#[test]
fn nothing_may_let_a_running_watchdog_reset_the_calculator() {
    let good = text("kernel-good.config");
    let swap = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        check_kernel_config(&good.replace(from, to))
    };
    refused(
        &swap("CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED=y", "# CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED is not set"),
        "CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED=y is required",
    );
    refused(&swap("CONFIG_WATCHDOG_OPEN_TIMEOUT=0", "CONFIG_WATCHDOG_OPEN_TIMEOUT=120"), "OPEN_TIMEOUT=120");
    refused(
        &swap("# CONFIG_WATCHDOG_NOWAYOUT is not set", "CONFIG_WATCHDOG_NOWAYOUT=y"),
        "CONFIG_WATCHDOG_NOWAYOUT=y is forbidden",
    );
    refused(&swap("CONFIG_IMX2_WDT=y", "# CONFIG_IMX2_WDT is not set"), "CONFIG_IMX2_WDT=y is required");
    // U-Boot must not start it before Linux.
    let uboot = text("uboot-good.config");
    for sym in ["WDT", "IMX_WATCHDOG", "WATCHDOG_AUTOSTART", "HW_WATCHDOG"] {
        refused(&check_uboot_config(&format!("{uboot}CONFIG_{sym}=y\n")), &format!("CONFIG_{sym}=y is forbidden"));
    }
}

/// `reboot -s` writes only the SRC's boot-mode override: the SRC where the driver expects it,
/// no generic register map over it, no restart writes named by the device tree.
#[test]
fn reboot_usb_writes_only_the_src_boot_mode_override() {
    refused(&check_dtb(&read("dtb-src-syscon.dtb"), Dtb::Linux), "is a syscon");
    refused(&check_dtb(&read("dtb-src-moved.dtb"), Dtb::Linux), "is not at 0x020d8000");
    refused(&check_dtb(&read("dtb-src-missing.dtb"), Dtb::Linux), "0 SRC nodes");
    refused(&check_dtb(&read("dtb-src-twice.dtb"), Dtb::Linux), "2 SRC nodes");
    let r = check_dtb(&read("dtb-reboot-mode.dtb"), Dtb::Linux);
    refused(&r, "/reboot-mode (syscon-reboot-mode) writes a register");
    refused(&r, "/reboot (syscon-reboot) writes a register");
    // U-Boot's tree is not asked for an SRC (U-Boot has no bmode: CMD_BMODE is refused).
    assert!(check_dtb(&read("dtb-src-missing.dtb"), Dtb::UBoot).is_ok());
    refused(&check_uboot_config(&(text("uboot-good.config") + "CONFIG_CMD_BMODE=y\n")), "CONFIG_CMD_BMODE=y");

    let good = text("kernel-good.config");
    let swap = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        check_kernel_config(&good.replace(from, to))
    };
    refused(
        &swap("CONFIG_PR1SME_REBOOT_USB=y", "# CONFIG_PR1SME_REBOOT_USB is not set"),
        "CONFIG_PR1SME_REBOOT_USB=y is required",
    );
    refused(
        &swap("# CONFIG_POWER_RESET_SYSCON is not set", "CONFIG_POWER_RESET_SYSCON=y"),
        "CONFIG_POWER_RESET_SYSCON=y is forbidden",
    );
    refused(&swap("# CONFIG_REBOOT_MODE is not set", "CONFIG_REBOOT_MODE=y"), "CONFIG_REBOOT_MODE=y is forbidden");
    for sym in ["SYSCON_REBOOT_MODE", "NVMEM_REBOOT_MODE"] {
        refused(&check_kernel_config(&format!("{good}CONFIG_{sym}=y\n")), &format!("CONFIG_{sym}=y is forbidden"));
    }
}

/// The driver's patch: exactly the four writes, with U-Boot's `bmode usb` values.
#[test]
fn the_reboot_usb_driver_writes_exactly_the_boot_mode_override() {
    let patch = repo("tools/image/external/board/common/linux/patches/0001-power-reset-add-pr1sme-reboot-usb.patch");
    let r = check_reboot_usb_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_reboot_usb_patch(&patch.replacen(from, to, 1))
    };
    // Another boot config (0x10 is the 6Q's `usb`, QSPI on the 6UL).
    refused(&swap("0x00000020\t/* U-Boot", "0x00000010\t/* U-Boot"), "BOOT_CFG_SERIAL_DOWNLOADER must be 0x00000020");
    refused(&swap("#define SRC_GPR9\t\t\t0x40", "#define SRC_GPR9\t\t\t0x48"), "SRC_GPR9 must be 0x40");
    refused(&swap("#define SRC_BASE\t\t\t0x020d8000", "#define SRC_BASE\t\t\t0x021bc000"), "SRC_BASE");
    // A write to another register, or through another primitive.
    refused(
        &swap(
            "+\t\twritel(BOOT_CFG_SERIAL_DOWNLOADER, src + SRC_GPR9);",
            "+\t\twritel(BOOT_CFG_SERIAL_DOWNLOADER, src + 0x10);",
        ),
        "unexpected register write",
    );
    refused(
        &swap(
            "+\t\twritel(BOOT_CFG_SERIAL_DOWNLOADER, src + SRC_GPR9);",
            "+\t\twritel_relaxed(BOOT_CFG_SERIAL_DOWNLOADER, src + SRC_GPR9);",
        ),
        "writel_relaxed",
    );
    let extra =
        patch.replacen("+\treturn NOTIFY_DONE;\n+}", "+\twritel(0, src + SRC_GPR9);\n+\treturn NOTIFY_DONE;\n+}", 1);
    assert_ne!(extra, patch);
    refused(&check_reboot_usb_patch(&extra), "unexpected register write `writel(0, src + SRC_GPR9);`");
    refused(&swap("res.start != SRC_BASE", "res.start == 0"), "another address");
    refused(&swap(r#"!strcmp(cmd, "usb")"#, "cmd"), "restart command");
    refused(&check_reboot_usb_patch("+int x;\n"), "no register write");
}

#[test]
fn kernel_configs() {
    assert!(check_kernel_config(&text("kernel-good.config")).is_ok());
    let r = check_kernel_config(&text("kernel-gpmi-nand.config"));
    refused(&r, "CONFIG_MTD=y");
    refused(&r, "CONFIG_MTD_NAND_GPMI_NAND=y");
    refused(&check_kernel_config(&text("kernel-ocotp.config")), "CONFIG_NVMEM_IMX_OCOTP=y");
    refused(&check_kernel_config(&text("kernel-no-initrd.config")), "CONFIG_BLK_DEV_INITRD=y is required");
    refused(&check_kernel_config("CONFIG_X86=y\n"), "not an i.MX6UL/ULL ARM kernel");
    // The first real G2 boot: Gadget Zero built in beside the serial console took the port.
    let zero = text("kernel-good.config") + "CONFIG_USB_ZERO=y\n";
    refused(&check_kernel_config(&zero), "CONFIG_USB_ZERO=y");
}

#[test]
fn uboot_configs() {
    assert!(check_uboot_config(&text("uboot-good.config")).is_ok());
    refused(&check_uboot_config(&text("uboot-cmd-nand.config")), "CONFIG_CMD_NAND=y is forbidden");
    refused(&check_uboot_config(&text("uboot-cmd-fuse.config")), "CONFIG_CMD_FUSE=y is forbidden");
    let r = check_uboot_config(&text("uboot-env-in-nand.config"));
    refused(&r, "CONFIG_ENV_IS_IN_NAND=y is forbidden");
    refused(&r, "CONFIG_ENV_IS_NOWHERE=y is required");
    refused(&check_uboot_config(&text("uboot-not-readonly.config")), "CONFIG_PRISME_READONLY=y is required");
    refused(&check_uboot_config(&text("uboot-fastboot.config")), "CONFIG_USB_FUNCTION_FASTBOOT=y");
}

#[test]
fn uuu_scripts_that_write_the_calculator_are_refused() {
    for (f, word) in [
        ("ramboot-nand.uu", "forbidden word"),
        ("ramboot-fuse.uu", "forbidden word"),
        ("ramboot-fb-flash.uu", "forbidden word"),
        ("ramboot-unknown.uu", "not one of the allowed RAM-only commands"),
    ] {
        let (r, _) = parse_uuu(&text(f));
        refused(&r, word);
    }
    let (r, _) = parse_uuu("SDP: write -f zImage -addr 0x80800000\n");
    refused(&r, "exactly one SDP: boot");
}

/// A fake but well-formed kit: an i.MX image whose DCD writes `dcd_addr`, U-Boot's
/// environment, a zImage, a ramdisk image, the fixture DTB and configs, the given script.
fn kit(name: &str, dcd_addr: u32, uuu: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("prisme-g2-check-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let self_addr = 0x877f_f400u32;
    let mut imx = Vec::new();
    imx.extend([0xD1, 0x00, 0x20, 0x40]);
    for w in [0x8780_0000, 0, self_addr + 0x2C, self_addr + 0x20, self_addr, 0, 0] {
        imx.extend(u32::to_le_bytes(w));
    }
    for w in [0x877f_f000u32, 0x1000, 0] {
        imx.extend(u32::to_le_bytes(w));
    }
    imx.extend([0xD2, 0x00, 0x10, 0x40, 0xCC, 0x00, 0x0C, 0x04]); // DCD header, one write
    imx.extend(u32::to_be_bytes(0x021B_0000));
    imx.extend(u32::to_be_bytes(0x1));
    // the address of the write, patched below (0x2C + 4 + 4 = offset of the address)
    imx[0x2C + 8..0x2C + 12].copy_from_slice(&dcd_addr.to_be_bytes());
    imx.extend(b"\0kernel_addr_r=0x80800000\0fdt_addr_r=0x83000000\0ramdisk_addr_r=0x88000000\0");
    imx.extend(read("uboot-help-readonly.bin"));
    let mut zimage = vec![0u8; 0x40];
    zimage[0x24..0x28].copy_from_slice(&0x016F_2818u32.to_le_bytes());
    let data = b"070701 cpio initramfs, fake".to_vec();
    let mut rd = vec![0u8; 64];
    rd[0..4].copy_from_slice(&0x2705_1956u32.to_be_bytes());
    rd[12..16].copy_from_slice(&(data.len() as u32).to_be_bytes());
    rd[24..28].copy_from_slice(&crc32(&data).to_be_bytes());
    rd[29] = 2;
    rd[30] = 3;
    rd.extend(&data);
    let files: BTreeMap<&str, Vec<u8>> = BTreeMap::from([
        ("u-boot-dtb.imx", imx),
        ("u-boot.dtb", read("dtb-good.dtb")),
        ("u-boot.config", read("uboot-good.config")),
        ("zImage", zimage),
        ("imx6ull-hp-prime-g2.dtb", read("dtb-good.dtb")),
        ("linux.config", read("kernel-good.config")),
        ("rootfs.cpio.uboot", rd),
        ("ramboot.uu", uuu.as_bytes().to_vec()),
    ]);
    for (f, b) in files {
        fs::write(dir.join(f), b).unwrap();
    }
    dir
}

fn real_script() -> String {
    repo("tools/g2/ramboot/ramboot.uu")
}

#[test]
fn a_good_kit_passes() {
    let dir = kit("good", 0x021B_0000, &real_script());
    let r = check_kit(&dir);
    assert!(r.is_ok(), "{r:#?}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_dcd_writing_the_fuse_controller_is_refused() {
    let dir = kit("dcd", 0x021B_C000, &real_script());
    refused(&check_kit(&dir), "DCD writes 0x021bc000");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bad_layouts_are_refused() {
    for (f, needle) in [
        ("ramboot-overlap.uu", "overlaps"),
        ("ramboot-wrong-addr.uu", "but U-Boot's fdt_addr_r is 0x83000000"),
        ("ramboot-reloc.uu", "outside DRAM below"),
    ] {
        let dir = kit(f, 0x021B_0000, &text(f));
        refused(&check_kit(&dir), needle);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_corrupt_ramdisk_or_a_missing_file_is_refused() {
    let dir = kit("crc", 0x021B_0000, &real_script());
    let p = dir.join("rootfs.cpio.uboot");
    let mut rd = fs::read(&p).unwrap();
    *rd.last_mut().unwrap() ^= 1;
    fs::write(&p, rd).unwrap();
    refused(&check_kit(&dir), "CRC32 does not match");
    fs::remove_file(dir.join("linux.config")).unwrap();
    refused(&check_kit(&dir), "linux.config: cannot read");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn uboot_help_of_compiled_out_commands_is_refused() {
    let r = check_uboot_help(&read("uboot-help-readonly.bin"));
    assert!(r.is_ok(), "{r:#?}");
    // Upstream help: every removed command is named.
    let r = check_uboot_help(&read("uboot-help-upstream.bin"));
    for (text, _) in UBOOT_REMOVED_HELP {
        refused(&r, &format!("help text \"{text}\""));
    }
    // The commands left out but `i2c write`'s help kept (the bug this rule was added for).
    let r = check_uboot_help(&read("uboot-help-i2c-write.bin"));
    refused(&r, "compiled-out i2c write");
    assert_eq!(r.failures.len(), 2, "{r:#?}");
    // No help text at all proves nothing: refused.
    refused(&check_uboot_help(b"\0\0\0"), "U-Boot's help text not found");
    // Through the whole kit, as check.sh runs it.
    let dir = kit("help", 0x021B_0000, &real_script());
    let p = dir.join("u-boot-dtb.imx");
    let mut imx = fs::read(&p).unwrap();
    imx.extend(read("uboot-help-upstream.bin"));
    fs::write(&p, imx).unwrap();
    refused(&check_kit(&dir), "help text \"memory write (fill)\" of the compiled-out mw");
    fs::remove_dir_all(dir).unwrap();
}

/// In the read-only patch, every help line of a removed command sits between
/// `#if !IS_ENABLED(CONFIG_PRISME_READONLY)` and `#endif` (within one hunk).
#[test]
fn the_readonly_patch_guards_the_help_it_removes() {
    let patch =
        repo("tools/image/external/board/g2/uboot/0002-cmd-add-PRISME_READONLY-leaving-out-the-commands-tha.patch");
    let mut guarded = false;
    let mut seen = vec![false; UBOOT_REMOVED_HELP.len()];
    for line in patch.lines() {
        if line.starts_with("@@") || line.starts_with("diff ") {
            guarded = false;
        } else if line == "+#if !IS_ENABLED(CONFIG_PRISME_READONLY)" {
            guarded = true;
        } else if line == "+#endif" {
            guarded = false;
        }
        if !(line.starts_with(' ') || line.starts_with('+')) {
            continue;
        }
        for (i, (text, _)) in UBOOT_REMOVED_HELP.iter().enumerate() {
            if line.contains(text) {
                assert!(guarded, "{text:?} is not inside a PRISME_READONLY guard: {line}");
                seen[i] = true;
            }
        }
    }
    for (i, (text, _)) in UBOOT_REMOVED_HELP.iter().enumerate() {
        assert!(seen[i], "{text:?} is not in the patch");
    }
}

#[test]
fn an_oversized_kernel_is_refused() {
    let mut z = vec![0u8; ZIMAGE_MAX + 1];
    z[0x24..0x28].copy_from_slice(&0x016F_2818u32.to_le_bytes());
    refused(&check_zimage(&z), "budget");
}

/// The repository's own sources agree with the rules: the shipped script, U-Boot's
/// environment and defconfig (in the board patch), the kernel fragments.
#[test]
fn the_repository_kit_sources_follow_the_rules() {
    let (r, cmds) = parse_uuu(&real_script());
    assert!(r.is_ok(), "{r:#?}");
    let patch =
        repo("tools/image/external/board/g2/uboot/0001-board-hp-add-mx6ull_prime-the-HP-Prime-G2-RAM-boot-o.patch");
    let added: String = patch.lines().filter_map(|l| l.strip_prefix('+')).map(|l| format!("{l}\n")).collect();
    let mut env = Vec::new();
    env.extend(added.replace('\n', "\0").bytes());
    for c in &cmds {
        if let Sdp::Write(f, a) = c {
            let var = if f == "zImage" {
                "kernel_addr_r"
            } else if f.ends_with(".dtb") {
                "fdt_addr_r"
            } else {
                "ramdisk_addr_r"
            };
            assert_eq!(uboot_env_addr(&env, var), Some(*a), "{f} vs {var}");
        }
    }
    // The defconfig in the patch: every rule that a defconfig can show.
    let r = check_uboot_config(&added);
    assert!(r.is_ok(), "{r:#?}");
    // The kernel fragments switch every forbidden option off and the needed ones on.
    let frags = repo("tools/image/external/board/common/linux.fragment")
        + &repo("tools/image/external/board/g2/linux/linux.fragment");
    let cfg = parse_config(&frags);
    for (pat, _) in KERNEL_FORBIDDEN {
        // `X*` is a prefix, anything else one symbol (POWER_RESET_SYSCON, not _POWEROFF).
        let hit = |k: &str| match pat.strip_suffix('*') {
            Some(prefix) => k.starts_with(prefix),
            None => k == *pat,
        };
        assert!(!cfg.iter().any(|(k, v)| hit(k) && (v == "y" || v == "m")), "a fragment turns {pat} on");
    }
    for sym in ["MTD", "NVMEM_IMX_OCOTP", "CPU_FREQ", "DEVMEM", "I2C_CHARDEV", "MMC", "MODULES"] {
        assert!(frags.contains(&format!("# CONFIG_{sym} is not set")), "the fragments do not turn {sym} off");
    }
    for (sym, _) in KERNEL_REQUIRED {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some("y"), "{sym}");
    }
    assert!(frags.contains("CONFIG_WATCHDOG_OPEN_TIMEOUT=0\n"), "the fragments pin the open timeout to 0");
    assert!(frags.contains("# CONFIG_WATCHDOG_NOWAYOUT is not set"), "the fragments turn NOWAYOUT off");
    // The G2 tree enables wdog1 and never routes its reset to the WDOG_B pad.
    let dts = repo("tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts");
    assert!(dts.contains("&wdog1 {\n\tstatus = \"okay\";"), "wdog1 enabled in the G2 tree");
    assert!(!dts.lines().any(|l| l.trim_start().starts_with("fsl,ext-reset-output")), "no ext-reset-output");
    // `reboot -s`: the fragments build the driver and switch the device-tree-driven restart
    // writers off; the G2 tree adds none and leaves the SRC as the SoC file has it.
    for sym in ["POWER_RESET_SYSCON", "SYSCON_REBOOT_MODE", "NVMEM_REBOOT_MODE", "REBOOT_MODE"] {
        assert!(frags.contains(&format!("# CONFIG_{sym} is not set")), "the fragments do not turn {sym} off");
    }
    for bad in ["syscon-reboot", "reboot-mode", "&src"] {
        assert!(!dts.contains(bad), "the G2 tree has {bad}");
    }
}

const PANEL_PATCH: &str =
    "tools/image/external/board/g2/linux/patches/0002-drm-panel-add-the-HP-Prime-G2-LCD-ILI9322-8-bit-seri.patch";
const MXSFB_PATCH: &str =
    "tools/image/external/board/g2/linux/patches/0001-drm-mxsfb-add-the-8-bit-serial-RGB-bus-MEDIA_BUS_FMT.patch";

#[test]
fn the_panel_driver_can_never_write_the_otp_registers() {
    let patch = repo(PANEL_PATCH);
    let r = check_panel_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    // The shipped list, exactly: the tuning registers and zephray's, no OTP one.
    assert!(
        r.passed[0].contains("0x01 0x02 0x03 0x05 0x0e 0x0f 0x10 0x11 0x12 0x13 0x14 0x15 0x16 0x17 0x30"),
        "{r:#?}"
    );
    let list = r.passed[0].split(" (never").next().unwrap();
    for otp in PANEL_OTP_REGS {
        assert!(!list.contains(&format!("0x{otp:02x}")), "{list}");
    }
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_panel_patch(&patch.replacen(from, to, 1))
    };
    // An OTP register (or one next to them) added to the list.
    for (reg, why) in
        [("0x42", "OTP register"), ("0x43", "OTP register"), ("0x44", "OTP register"), ("0x40", "above 0x40")]
    {
        refused(&swap("+\t0x30,\t/* display on/off", &format!("+\t0x30, {reg},\t/* display on/off")), why);
    }
    refused(&swap("+\t0x30,\t/* display on/off", "+\tG2_OTP,\t/* display on/off"), "not a hex literal");
    // The list check bypassed, or another way to the bus.
    refused(&swap("if (WARN_ON(!g2_panel_allowed(reg)))", "if (0)"), "does not refuse");
    refused(&swap("if (g2_panel_allowed_regs[i] == reg)", "if (1)"), "does not compare");
    refused(
        &swap(
            "+\treturn spi_write(g2->spi, buf, sizeof(buf));",
            "+\treturn spi_write_then_read(g2->spi, buf, 2, NULL, 0);",
        ),
        "exactly one bus write",
    );
    refused(
        &swap("+\tret = g2_panel_setup(g2);", "+\tret = g2_panel_setup(g2);\n+\tspi_write(g2->spi, otp, 2);"),
        "exactly one bus write",
    );
    refused(&check_panel_patch("+int x;\n"), "no g2_panel_allowed_regs");
}

#[test]
fn the_mxsfb_tuning_writes_only_lcdif_registers() {
    let patch = repo(MXSFB_PATCH);
    let r = check_mxsfb_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    assert!(r.passed[0].contains("serial_hshift, serial_vshift, serial_swizzle, serial_clk"), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_mxsfb_patch(&patch.replacen(from, to, 1))
    };
    refused(
        &swap("module_param(serial_vshift, int, 0644);", "module_param(base, ulong, 0644);"),
        "not a serial_* timing parameter",
    );
    refused(
        &swap("+\twritel(vperiod, mxsfb->base + LCDC_VDCTRL1);", "+\twritel(vperiod, addr);"),
        "does not write an LCDIF register",
    );
    refused(
        &swap(
            "+\twritel(vperiod, mxsfb->base + LCDC_VDCTRL1);",
            "+\twritel_relaxed(vperiod, mxsfb->base + LCDC_VDCTRL1);",
        ),
        "writel_relaxed",
    );
    refused(&check_mxsfb_patch("+int x;\n"), "no tuning parameter");
}

/// On and Off: only the SNVS's own power key and power-off, exactly as mainline describes them
/// (LPCR DP_EN|TOP, KEY_POWER, no long-press rewrite); no other power-off; the PMIC stays off.
#[test]
fn only_the_snvs_power_key_and_power_off_are_allowed() {
    let good = check_dtb(&read("dtb-snvs-good.dtb"), Dtb::Linux);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("SNVS power key /soc/snvs@20cc000/snvs-powerkey")), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("sets only SNVS_LPCR DP_EN|TOP")), "{good:#?}");
    // The vendor tree's 0x61 also sets LPCR bit 0 (the RTC enable): refused.
    refused(&check_dtb(&read("dtb-snvs-poweroff-mask.dtb"), Dtb::Linux), "must set exactly SNVS_LPCR DP_EN|TOP");
    refused(&check_dtb(&read("dtb-snvs-bpt.dtb"), Dtb::Linux), "property power-off-time-sec is not allowed");
    refused(&check_dtb(&read("dtb-snvs-moved.dtb"), Dtb::Linux), "the SNVS is not at 0x020cc000");
    refused(&check_dtb(&read("dtb-gpio-poweroff.dtb"), Dtb::Linux), "power-off node /soc/gpio-poweroff is enabled");
    // The PMIC's own on-key never: its node stays disabled.
    refused(&check_dtb(&read("dtb-pmic-okay.dtb"), Dtb::Linux), "PMIC node");

    let cfg = text("kernel-good.config");
    for sym in ["KEYBOARD_SNVS_PWRKEY", "POWER_RESET_SYSCON_POWEROFF"] {
        let off = cfg.replace(&format!("CONFIG_{sym}=y"), &format!("# CONFIG_{sym} is not set"));
        refused(&check_kernel_config(&off), &format!("CONFIG_{sym}=y is required"));
    }
}

/// The shipped G2 device tree enables exactly the two SNVS nodes the check allows.
#[test]
fn the_g2_device_tree_enables_the_snvs_power_key_and_power_off() {
    let dts = repo("tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts");
    for node in ["&snvs_pwrkey {\n\tstatus = \"okay\";\n};", "&snvs_poweroff {\n\tstatus = \"okay\";\n};"] {
        assert!(dts.contains(node), "{node}");
    }
    let code = dts.lines().filter(|l| !l.trim_start().starts_with('*') && !l.trim_start().starts_with("/*"));
    assert!(!code.into_iter().any(|l| l.contains("power-off-time-sec")), "no long-press time rewrite");
    let frag = repo("tools/image/external/board/g2/linux/linux.fragment");
    for sym in ["KEYBOARD_SNVS_PWRKEY", "POWER_RESET_SYSCON_POWEROFF"] {
        assert!(frag.contains(&format!("\nCONFIG_{sym}=y\n")), "{sym}");
    }
}
