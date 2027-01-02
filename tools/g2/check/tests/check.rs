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

const KEYPAD_PATCH: &str =
    "tools/image/external/board/g2/linux/patches/0003-Input-imx_keypad-high-resolution-scan-timer-scan-tim.patch";
const G2_DTS: &str = "tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts";

#[test]
fn the_keypad_scan_timing_is_present_and_sane() {
    let r = check_dtb(&read("dtb-good.dtb"), Dtb::Linux);
    assert!(r.is_ok(), "{r:#?}");
    assert!(
        r.passed.iter().any(|p| p.contains("a scan every 4000 us, 2 stable scans, held-key rescan every 10000 us")),
        "{r:#?}"
    );
    // Without the properties the driver keeps its old timing, which loses fast taps.
    refused(&check_dtb(&read("dtb-kpp-default.dtb"), Dtb::Linux), "no pr1sme,scan-period-us");
    refused(&check_dtb(&read("dtb-kpp-default.dtb"), Dtb::LinuxBackup), "no pr1sme,stable-scans");
    // A debounce too short for contact bounce, one scan (no debounce), a held rescan too slow.
    refused(&check_dtb(&read("dtb-kpp-fast.dtb"), Dtb::Linux), "debounce 2000 us");
    refused(&check_dtb(&read("dtb-kpp-one-scan.dtb"), Dtb::Linux), "pr1sme,stable-scans = 1, outside 2..=5");
    refused(
        &check_dtb(&read("dtb-kpp-slow-held.dtb"), Dtb::Linux),
        "pr1sme,held-scan-period-us = 100000, outside 1000..=60000",
    );
    // U-Boot has no keypad driver: its tree is not held to the timing.
    assert!(check_dtb(&read("dtb-kpp-default.dtb"), Dtb::UBoot).is_ok());
    // The driver's historical timing is inside the bounds (30 ms debounce, the upper one).
    assert!(keypad_timing_problems(Some(10000), Some(3), Some(60000)).is_empty());
    assert!(!keypad_timing_problems(Some(10000), Some(4), Some(60000)).is_empty());
}

#[test]
fn the_shipped_g2_tree_sets_a_sane_keypad_timing() {
    let dts = repo(G2_DTS);
    let val = |name: &str| -> Option<u32> {
        dts.lines().find_map(|l| l.trim().strip_prefix(&format!("{name} = <"))?.strip_suffix(">;")?.parse().ok())
    };
    let (scan, stable, held) =
        (val("pr1sme,scan-period-us"), val("pr1sme,stable-scans"), val("pr1sme,held-scan-period-us"));
    assert_eq!((scan, stable, held), (Some(4000), Some(2), Some(10000)));
    assert!(keypad_timing_problems(scan, stable, held).is_empty());
}

#[test]
fn the_keypad_patch_changes_only_the_scan_timing() {
    let patch = repo(KEYPAD_PATCH);
    let r = check_keypad_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_keypad_patch(&patch.replacen(from, to, 1))
    };
    refused(
        &swap("#define IMX_KEYPAD_SCAN_PERIOD_MIN_US\t1000", "#define IMX_KEYPAD_SCAN_PERIOD_MIN_US\t100"),
        "the driver clamps pr1sme,scan-period-us to Some(100)",
    );
    refused(&swap("#define IMX_KEYPAD_STABLE_SCANS_MIN\t2", "#define IMX_KEYPAD_STABLE_SCANS_MIN\t1"), "clamps");
    refused(&swap("\t\tval = clamp(val, min, max);", "\t\tval = val;"), "not clamped");
    refused(&check_keypad_patch(&patch.replace("HRTIMER_MODE_REL_SOFT", "HRTIMER_MODE_REL")), "soft");
    refused(&swap("\"pr1sme,stable-scans\"", "\"stable\""), "pr1sme,stable-scans is not read");
    refused(
        &swap(
            "+\treturn HRTIMER_NORESTART;\n }",
            "+\twritew(0, keypad->mmio_base + KDDR);\n+\treturn HRTIMER_NORESTART;\n }",
        ),
        "adds writew",
    );
    refused(
        &check_keypad_patch(&format!("{patch}--- a/drivers/mtd/mtdcore.c\n+++ b/drivers/mtd/mtdcore.c\n")),
        "only drivers/input/keyboard/imx_keypad.c",
    );
    refused(&check_keypad_patch("+int x;\n"), "no file changed");
}

// --- The read-only NAND backup kit (tools/g2/backup) ---------------------------------------

#[test]
fn the_backup_tree_reads_the_nand_and_the_ram_boot_kit_still_refuses_it() {
    let good = check_dtb(&read("dtb-backup-good.dtb"), Dtb::LinuxBackup);
    assert!(good.is_ok(), "{good:#?}");
    assert!(
        good.passed.iter().any(|p| p.contains("one partition, partition@0, the whole chip, read-only")),
        "{good:#?}"
    );
    // The same tree is refused as a RAM-boot kit's (or as U-Boot's): no NAND there, ever.
    refused(
        &check_dtb(&read("dtb-backup-good.dtb"), Dtb::Linux),
        "NAND controller /soc/nand-controller@1806000 is enabled",
    );
    refused(&check_dtb(&read("dtb-backup-good.dtb"), Dtb::UBoot), "is enabled");
    // A backup tree with the NAND off reads nothing.
    refused(&check_dtb(&read("dtb-good.dtb"), Dtb::LinuxBackup), "is disabled: the backup kit has nothing to read");
}

#[test]
fn a_backup_tree_that_could_write_the_nand_is_refused() {
    for (f, needle) in [
        ("dtb-backup-writeable.dtb", "partitions/partition@0 is not read-only"),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt (Linux would write a bad-block table)"),
        ("dtb-backup-two-parts.dtb", "has 2 partitions"),
        ("dtb-backup-no-parts.dtb", "has children []"),
        ("dtb-backup-small-part.dtb", "must be reg = <0x0 0x20000000> (the whole chip)"),
        ("dtb-backup-chip-node.dtb", "exactly one, `partitions`, is allowed"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxBackup), needle);
    }
    // The other rules hold in the backup tree too.
    refused(&check_dtb(&read("dtb-pmic-okay.dtb"), Dtb::LinuxBackup), "PMIC node");
    refused(&check_dtb(&read("dtb-ocotp-okay.dtb"), Dtb::LinuxBackup), "fuse controller (OCOTP)");
    refused(
        &check_dtb(&read("dtb-gpio-poweroff.dtb"), Dtb::LinuxBackup),
        "power-off node /soc/gpio-poweroff is enabled",
    );
    refused(&check_dtb(&read("dtb-snvs-poweroff-mask.dtb"), Dtb::LinuxBackup), "must set exactly SNVS_LPCR DP_EN|TOP");
}

#[test]
fn the_backup_kernel_has_read_only_mtd_and_nothing_that_writes() {
    let good = text("kernel-backup-good.config");
    let r = check_kernel_config_of(&good, Kind::Backup);
    assert!(r.is_ok(), "{r:#?}");
    // The RAM-boot kit's rules refuse that kernel: it has MTD.
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    refused(&check_kernel_config(&good), "CONFIG_MTD_NAND_GPMI_NAND=y is forbidden");
    // Every way to write, or to register a writeable device, is refused.
    for (sym, needle) in [
        ("MTD_PARTITIONED_MASTER", "CONFIG_MTD_PARTITIONED_MASTER=y is forbidden"),
        ("MTD_CMDLINE_PARTS", "CONFIG_MTD_CMDLINE_PARTS=y is forbidden"),
        ("MTD_TESTS", "CONFIG_MTD_TESTS=y is forbidden"),
        ("MTD_NAND_NANDSIM", "CONFIG_MTD_NAND_NANDSIM=y is forbidden"),
        ("MTD_BLOCK", "CONFIG_MTD_BLOCK=y is forbidden"),
        ("MTD_OOPS", "CONFIG_MTD_OOPS=y is forbidden"),
        ("MTD_UBI", "CONFIG_MTD_UBI=y is forbidden"),
        ("UBIFS_FS", "CONFIG_UBIFS_FS=y is forbidden"),
        ("JFFS2_FS", "CONFIG_JFFS2_FS=y is forbidden"),
        ("PSTORE", "CONFIG_PSTORE=y is forbidden"),
        ("MTD_SPI_NOR", "CONFIG_MTD_SPI_NOR=y is not one of the backup kit's read-only MTD options"),
        ("MTD_NAND_VF610_NFC", "is not one of the backup kit's read-only MTD options"),
        ("MODULES", "CONFIG_MODULES=y is forbidden"),
        ("NVMEM_IMX_OCOTP", "CONFIG_NVMEM_IMX_OCOTP=y is forbidden"),
        ("REGULATOR_PF1550", "CONFIG_REGULATOR_PF1550=y is forbidden"),
        ("DEVMEM", "CONFIG_DEVMEM=y is forbidden"),
    ] {
        refused(&check_kernel_config_of(&format!("{good}CONFIG_{sym}=y\n"), Kind::Backup), needle);
    }
    let without = good.replace("CONFIG_PR1SME_NAND_READONLY=y\n", "");
    refused(&check_kernel_config_of(&without, Kind::Backup), "CONFIG_PR1SME_NAND_READONLY=y is required");
    let without = good.replace("CONFIG_MTD_OF_PARTS=y\n", "");
    refused(&check_kernel_config_of(&without, Kind::Backup), "CONFIG_MTD_OF_PARTS=y is required");
}

const READONLY_PATCH: &str =
    "tools/image/external/board/g2-backup/linux/patches/0001-mtd-add-PR1SME_NAND_READONLY-a-read-only-MTD-and-raw.patch";

#[test]
fn the_readonly_patch_refuses_every_write_erase_and_mark() {
    let patch = repo(READONLY_PATCH);
    let r = check_nand_readonly_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    // Each required guard is found where it should be.
    let guards = patch_guards(&patch);
    for (file, func) in READONLY_GUARDS {
        assert!(guards.iter().any(|g| g.file == *file && g.function == *func), "{file} {func}: {guards:#?}");
    }
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_nand_readonly_patch(&patch.replacen(from, to, 1))
    };
    let guard =
        "+\tif (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))\n+\t\treturn -EROFS;\t/* Pr1sme backup kit: read-only */\n";
    // A guard removed (the first: mtd_erase), or returning something else.
    refused(&swap(guard, ""), "mtd_erase() does not start by returning -EROFS");
    let ret0 = "+\tif (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))\n+\t\treturn 0;\n";
    refused(&swap(guard, ret0), "mtd_erase() does not start by returning -EROFS");
    // A program command let through, data out allowed, unknown commands allowed.
    refused(
        &swap("+\t\tcase NAND_CMD_RESET:\n", "+\t\tcase NAND_CMD_RESET:\n+\t\tcase NAND_CMD_SEQIN:\n"),
        "the commands allowed",
    );
    refused(
        &swap("+\t\tif (instr->type == NAND_OP_DATA_OUT_INSTR)\n+\t\t\treturn false;\n", ""),
        "data sent to the chip",
    );
    refused(&swap("+\t\tdefault:\n+\t\t\treturn false;\n", "+\t\tdefault:\n+\t\t\tbreak;\n"), "unknown commands");
    refused(&swap("!pr1sme_nand_op_reads_only(op))", "0)"), "nand_exec_op() does not refuse");
    refused(
        &swap(
            "+\tif (IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))\n+\t\treturn 0;\t/* Pr1sme backup kit: timing mode 0",
            "+\tif (0)\n+\t\treturn 0;\t/* x",
        ),
        "SET_FEATURES",
    );
    // The write-protect pin released after all.
    refused(
        &swap(
            "+\tif (!IS_ENABLED(CONFIG_PR1SME_NAND_READONLY))\n+\t\twritel(BM_GPMI",
            "+\tif (1)\n+\t\twritel(BM_GPMI",
        ),
        "write-protect pin",
    );
    // The option on by default; a write added.
    refused(&swap("+\tbool \"Refuse every write", "+\tdefault y\n+\tbool \"Refuse every write"), "no default");
    refused(
        &swap("+\t\tdev_info(this->dev,", "+\t\tnand_prog_page_op(chip, 0, 0, NULL, 0);\n+\t\tdev_info(this->dev,"),
        "nand_prog_page",
    );
    refused(&check_nand_readonly_patch("+int x;\n"), "does not start by returning -EROFS");
}

#[test]
fn busybox_without_its_nand_writing_applets() {
    assert!(check_busybox_config(&text("busybox-good.config")).is_ok());
    for sym in ["NANDWRITE", "FLASHCP", "FLASH_ERASEALL", "FLASH_LOCK", "FLASH_UNLOCK", "UBIRENAME", "UBIATTACH"] {
        let cfg = format!("{}CONFIG_{sym}=y\n", text("busybox-good.config"));
        refused(&check_busybox_config(&cfg), &format!("CONFIG_{sym}=y is forbidden"));
    }
    // The kit's fragment turns every one of them off.
    let frag = repo("tools/image/external/board/g2-backup/busybox.fragment");
    for sym in [
        "NANDWRITE",
        "FLASHCP",
        "FLASH_ERASEALL",
        "FLASH_LOCK",
        "FLASH_UNLOCK",
        "UBIATTACH",
        "UBIDETACH",
        "UBIMKVOL",
        "UBIRMVOL",
        "UBIRSVOL",
        "UBIUPDATEVOL",
        "UBIRENAME",
    ] {
        assert!(frag.contains(&format!("# CONFIG_{sym} is not set")), "{sym}");
    }
}

/// A newc cpio archive of these files.
fn cpio(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut add = |name: &str, data: &[u8]| {
        let hdr = format!(
            "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
            1,
            0o100755,
            0,
            0,
            1,
            0,
            data.len(),
            0,
            0,
            0,
            0,
            name.len() + 1,
            0
        );
        out.extend(hdr.as_bytes());
        out.extend(name.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out.extend(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    };
    for (n, d) in files {
        add(n, d);
    }
    add("TRAILER!!!", b"");
    out
}

const BUSYBOX: &[u8] = b"\x7fELF...\0[\0[[\0cat\0dd\0getty\0ls\0sh\0";
/// A NAND kit's settings and session: no idle power-off (`check_no_idle_poweroff`).
const IDLE_FILES: &[(&str, &[u8])] = &[("etc/default/pr1sme-kit", KIT_IDLE), ("usr/sbin/pr1sme-session", SESSION)];
const KIT_IDLE: &[u8] = b"export PRISME_IDLE_OFF=0\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n";
const SESSION: &[u8] =
    b"if [ -r /etc/default/pr1sme ]; then\n    . /etc/default/pr1sme\nfi\nif [ -r /etc/default/pr1sme-kit ]; then\n    . /etc/default/pr1sme-kit\nfi\n/usr/bin/pr1sme\n";
const INITTAB: &[u8] =
    b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n::respawn:/usr/sbin/pr1sme-nanddump serve /dev/ttyGS1 /dev/mtd0\n";

fn rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> =
        vec![("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nanddump", b"\x7fELF reader"), ("etc/inittab", INITTAB)];
    files.extend_from_slice(IDLE_FILES);
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_backup_root_filesystem_has_no_nand_writing_tool() {
    let r = check_backup_rootfs(&rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in [
        "usr/sbin/nandwrite",
        "usr/sbin/flash_erase",
        "usr/sbin/flashcp",
        "usr/sbin/kobs-ng",
        "usr/sbin/ubiformat",
        "usr/sbin/mtd_debug",
        "usr/sbin/mtd-rotest",
        "usr/sbin/flash_otp_write",
    ] {
        refused(&check_backup_rootfs(&rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    refused(&check_backup_rootfs(&rootfs(&[("lib/modules/nandsim.ko", b"x")])), "a kernel module");
    // A BusyBox with a writing applet built in (its link left out of the archive).
    let bb = b"\x7fELF...\0[\0cat\0flashcp\0getty\0".as_slice();
    let c = cpio(&[("bin/busybox", bb), ("usr/sbin/pr1sme-nanddump", b"\x7fELF"), ("etc/inittab", INITTAB)]);
    refused(&check_backup_rootfs(&c), "BusyBox has the applet flashcp");
    let c = cpio(&[("bin/busybox", BUSYBOX), ("etc/inittab", INITTAB)]);
    refused(&check_backup_rootfs(&c), "no /usr/sbin/pr1sme-nanddump");
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nanddump", b"\x7fELF"), ("etc/inittab", b"")]);
    refused(&check_backup_rootfs(&c), "/etc/inittab does not start pr1sme-nanddump");
    refused(&check_backup_rootfs(b"not a cpio"), "cpio");
}

/// A fake backup kit: the RAM-boot fake kit with the backup tree, kernel, BusyBox
/// configuration, the shipped read-only patch and the backup script.
fn backup_kit(name: &str) -> PathBuf {
    let dir = kit(name, 0x021B_0000, &repo("tools/g2/backup/ramboot.uu"));
    fs::remove_file(dir.join(LINUX_DTB)).unwrap();
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-backup-good.config")).unwrap();
    fs::write(dir.join("busybox.config"), read("busybox-good.config")).unwrap();
    fs::write(dir.join("nand-readonly.patch"), repo(READONLY_PATCH)).unwrap();
    dir
}

#[test]
fn a_good_backup_kit_passes_and_its_parts_are_each_required() {
    let dir = backup_kit("backup-good");
    assert_eq!(kit_kind(&dir), Kind::Backup);
    let r = check_kit_with(&dir, Some(&rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    // Its root filesystem must be checked.
    refused(&check_kit_with(&dir, None), "must be checked");
    refused(&check_kit_with(&dir, Some(&rootfs(&[("usr/sbin/nandwrite", b"x")]))), "writing tool");
    // A writeable partition in the kit's tree.
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-writeable.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "is not read-only");
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-good.dtb")).unwrap();
    // The patch or the option missing.
    fs::write(dir.join("nand-readonly.patch"), "").unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "nand-readonly.patch");
    fs::write(dir.join("nand-readonly.patch"), repo(READONLY_PATCH)).unwrap();
    let cfg = text("kernel-backup-good.config").replace("CONFIG_PR1SME_NAND_READONLY=y\n", "");
    fs::write(dir.join("linux.config"), cfg).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "CONFIG_PR1SME_NAND_READONLY=y is required");
    fs::write(dir.join("linux.config"), read("kernel-backup-good.config")).unwrap();
    // The RAM-boot kit's tree beside it, or loaded by its script.
    fs::write(dir.join(LINUX_DTB), read("dtb-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "one tree per kit");
    fs::remove_file(dir.join(LINUX_DTB)).unwrap();
    let uu = repo("tools/g2/backup/ramboot.uu").replace(BACKUP_DTB, LINUX_DTB);
    fs::write(dir.join("ramboot.uu"), uu).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "loads imx6ull-hp-prime-g2.dtb, which is not a kit image");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_ram_boot_kit_with_a_nand_kernel_is_still_refused() {
    // The backup kit's kernel or tree in a RAM-boot kit (no backup tree there): refused.
    let dir = kit("ramboot-with-mtd", 0x021B_0000, &real_script());
    assert_eq!(kit_kind(&dir), Kind::RamBoot);
    fs::write(dir.join("linux.config"), read("kernel-backup-good.config")).unwrap();
    refused(&check_kit(&dir), "CONFIG_MTD=y is forbidden");
    fs::write(dir.join("linux.config"), read("kernel-good.config")).unwrap();
    fs::write(dir.join(LINUX_DTB), read("dtb-backup-good.dtb")).unwrap();
    refused(&check_kit(&dir), "NAND controller /soc/nand-controller@1806000 is enabled");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's backup sources follow the rules: the tree, the kernel fragment, the
/// script, init, the reader's MTD code.
#[test]
fn the_repository_backup_sources_follow_the_rules() {
    let dts = repo("tools/image/external/board/g2-backup/linux/imx6ull-hp-prime-g2-backup.dts");
    assert!(!dts.lines().any(|l| l.trim_start().starts_with("nand-on-flash-bbt")), "no nand-on-flash-bbt");
    assert!(dts.contains("\t\t\treg = <0x0 0x20000000>;\n\t\t\tread-only;\n"), "the whole chip, read-only");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2.dts\""), "the RAM-boot kit's tree, unchanged");
    let frag = repo("tools/image/external/board/g2-backup/linux/linux.fragment");
    let cfg = parse_config(&frag);
    for (sym, _) in BACKUP_KERNEL_REQUIRED {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some("y"), "{sym}");
    }
    for (pat, _) in BACKUP_KERNEL_FORBIDDEN {
        let p = pat.trim_end_matches('*');
        assert!(!cfg.iter().any(|(k, v)| k.starts_with(p) && v == "y"), "{pat}");
    }
    for k in cfg.keys().filter(|k| k.starts_with("MTD") && cfg[*k] == "y") {
        assert!(BACKUP_MTD_ALLOWED.contains(&k.as_str()), "{k}");
    }
    for sym in ["MTD_CMDLINE_PARTS", "MTD_PARTITIONED_MASTER", "MTD_TESTS", "MTD_UBI", "UBIFS_FS", "JFFS2_FS"] {
        assert!(frag.contains(&format!("# CONFIG_{sym} is not set")), "{sym}");
    }
    let (r, cmds) = parse_uuu(&repo("tools/g2/backup/ramboot.uu"));
    assert!(r.is_ok(), "{r:#?}");
    assert!(cmds.contains(&Sdp::Write(BACKUP_DTB.into(), 0x8300_0000)));
    // Same RAM loads as the RAM-boot kit's, but the tree.
    let (_, normal) = parse_uuu(&real_script());
    let swapped: Vec<Sdp> = normal
        .into_iter()
        .map(|c| match c {
            Sdp::Write(f, a) if f == LINUX_DTB => Sdp::Write(BACKUP_DTB.into(), a),
            c => c,
        })
        .collect();
    assert_eq!(cmds, swapped);
    let inittab = repo("tools/image/external/board/g2-backup/rootfs-overlay/etc/inittab");
    assert!(inittab.lines().any(|l| l == "::respawn:/usr/sbin/pr1sme-nanddump serve /dev/ttyGS1 /dev/mtd0"));
    let r = check_nanddump_source(&repo("tools/g2/backup/src/mtd.rs"));
    assert!(r.is_ok(), "{r:#?}");
    let src = repo("tools/g2/backup/src/mtd.rs");
    refused(
        &check_nanddump_source(&src.replace(".read(true).open(path)", ".read(true).write(true).open(path)")),
        "opens for writing",
    );
    refused(
        &check_nanddump_source(&src.replacen("MEMGETBADBLOCK, &mut ofs", "MEMSETBADBLOCK, &mut ofs", 1)),
        "MEMSETBADBLOCK",
    );
    refused(
        &check_nanddump_source(&src.replace("if info.flags & MTD_WRITEABLE != 0 {", "if false {")),
        "writeable MTD device is not refused",
    );
    // The QEMU test image is never a kit: its kernel has nandsim and command-line partitions.
    let test = repo("tools/g2/backup/tests/qemu/nandtest.fragment") + &frag;
    refused(
        &check_kernel_config_of(&format!("CONFIG_ARM=y\nCONFIG_SOC_IMX6UL=y\n{test}"), Kind::Backup),
        "MTD_NAND_NANDSIM",
    );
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

// --- The NAND restore kit (phase 3: block 3 alone) ---------------------------------------------

#[test]
fn the_restore_tree_writes_block_3_alone_and_the_other_kits_refuse_it() {
    let good = check_dtb(&read("dtb-restore-good.dtb"), Dtb::LinuxRestore);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("partition@60000, block 3 alone (0x60000..0x7ffff)")), "{good:#?}");
    // The restore tree in the backup kit (a writeable partition) or the RAM-boot kit: refused.
    refused(&check_dtb(&read("dtb-restore-good.dtb"), Dtb::LinuxBackup), "has 2 partitions");
    refused(&check_dtb(&read("dtb-restore-good.dtb"), Dtb::Linux), "is enabled");
    // The backup tree is not a restore tree (no window), nor a tree with the NAND off.
    refused(&check_dtb(&read("dtb-backup-good.dtb"), Dtb::LinuxRestore), "has 1 partitions");
    refused(&check_dtb(&read("dtb-good.dtb"), Dtb::LinuxRestore), "is disabled");
    for (f, needle) in [
        ("dtb-restore-wide.dtb", "must be reg = <0x60000 0x20000> (block 3 alone)"),
        ("dtb-restore-block2.dtb", "must be reg = <0x60000 0x20000> (block 3 alone)"),
        ("dtb-restore-whole-writeable.dtb", "(the whole chip) is not read-only"),
        ("dtb-restore-window-ro.dtb", "the write window is read-only"),
        ("dtb-restore-three.dtb", "has 3 partitions"),
        ("dtb-restore-swapped.dtb", "the first partition must be reg = <0x0 0x20000000>"),
        ("dtb-restore-label.dtb", "must be labelled \"fcb3\""),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt"),
        ("dtb-pmic-okay.dtb", "PMIC node"),
        ("dtb-ocotp-okay.dtb", "fuse controller (OCOTP)"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxRestore), needle);
    }
}

#[test]
fn the_restore_kernel_has_the_window_of_block_3_and_nothing_else_that_writes() {
    let good = text("kernel-restore-good.config");
    let r = check_kernel_config_of(&good, Kind::Restore);
    assert!(r.is_ok(), "{r:#?}");
    // The backup kit's rules refuse that kernel (the window), and the RAM-boot kit's (MTD).
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_PR1SME_NAND_READONLY=y is required");
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    // A backup kernel is not a restore kernel either.
    refused(
        &check_kernel_config_of(&text("kernel-backup-good.config"), Kind::Restore),
        "CONFIG_PR1SME_NAND_READONLY=y",
    );
    // The window widened, moved or missing.
    let widened = good.replace("CONFIG_PR1SME_NAND_WINDOW_LAST=3", "CONFIG_PR1SME_NAND_WINDOW_LAST=4");
    refused(&check_kernel_config_of(&widened, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_LAST=4 must be 3");
    let moved = good.replace("CONFIG_PR1SME_NAND_WINDOW_FIRST=3", "CONFIG_PR1SME_NAND_WINDOW_FIRST=0");
    refused(&check_kernel_config_of(&moved, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=0 must be 3");
    let unset = good.replace("CONFIG_PR1SME_NAND_WINDOW_FIRST=3\n", "");
    refused(&check_kernel_config_of(&unset, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=(unset) must be 3");
    let without = good.replace("CONFIG_PR1SME_NAND_WRITE_WINDOW=y\n", "");
    refused(&check_kernel_config_of(&without, Kind::Restore), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is required");
    for (sym, needle) in [
        ("MTD_PARTITIONED_MASTER", "CONFIG_MTD_PARTITIONED_MASTER=y is forbidden"),
        ("MTD_CMDLINE_PARTS", "CONFIG_MTD_CMDLINE_PARTS=y is forbidden"),
        ("MTD_NAND_NANDSIM", "CONFIG_MTD_NAND_NANDSIM=y is forbidden"),
        ("MTD_UBI", "CONFIG_MTD_UBI=y is forbidden"),
        ("MTD_TESTS", "CONFIG_MTD_TESTS=y is forbidden"),
        ("PR1SME_NAND_READONLY", "CONFIG_PR1SME_NAND_READONLY=y is forbidden"),
        ("MTD_SPI_NOR", "is not one of the restore kit's MTD options"),
        ("NVMEM_IMX_OCOTP", "CONFIG_NVMEM_IMX_OCOTP=y is forbidden"),
        ("REGULATOR_PF1550", "CONFIG_REGULATOR_PF1550=y is forbidden"),
    ] {
        refused(&check_kernel_config_of(&format!("{good}CONFIG_{sym}=y\n"), Kind::Restore), needle);
    }
}

const WINDOW_PATCH: &str =
    "platform/nand/g2-write-window/linux/patches/0001-mtd-add-PR1SME_NAND_WRITE_WINDOW-writes-to-one-windo.patch";

#[test]
fn the_window_patch_refuses_every_write_outside_block_3() {
    let patch = repo(WINDOW_PATCH);
    let r = check_nand_window_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    let guards = patch_guards_of(&patch, "CONFIG_PR1SME_NAND_WRITE_WINDOW");
    for (file, func) in WINDOW_REFUSE_GUARDS {
        assert!(guards.iter().any(|g| g.file == *file && g.function == *func), "{file} {func}");
    }
    // The read-only checker refuses it (it is not the backup kit's patch), and vice versa.
    assert!(!check_nand_readonly_patch(&patch).is_ok());
    assert!(!check_nand_window_patch(&repo(READONLY_PATCH)).is_ok());
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_nand_window_patch(&patch.replacen(from, to, 1))
    };
    // The window widened: in Kconfig, in the static_assert, in the byte or the row test.
    refused(
        &swap(
            "+\tdepends on PR1SME_NAND_WRITE_WINDOW\n+\trange 3 3\n+\tdefault 3\n+\n+config PR1SME_NAND_WINDOW_LAST",
            "+\tdepends on PR1SME_NAND_WRITE_WINDOW\n+\trange 0 3\n+\tdefault 3\n+\n+config PR1SME_NAND_WINDOW_LAST",
        ),
        "config PR1SME_NAND_WINDOW_FIRST must be",
    );
    refused(&swap("CONFIG_PR1SME_NAND_WINDOW_LAST == 3,", "CONFIG_PR1SME_NAND_WINDOW_LAST <= 4,"), "static_assert");
    refused(
        &swap(
            "(u64)(CONFIG_PR1SME_NAND_WINDOW_LAST + 1) * master->erasesize;",
            "(u64)(CONFIG_PR1SME_NAND_WINDOW_LAST + 2) * master->erasesize;",
        ),
        "not exactly the block-range test",
    );
    refused(
        &swap("row < (CONFIG_PR1SME_NAND_WINDOW_LAST + 1) * ppb;", "row < (CONFIG_PR1SME_NAND_WINDOW_LAST + 2) * ppb;"),
        "not exactly the window's pages",
    );
    // The stub (option off) letting everything through.
    refused(
        &swap(
            "\t\t\t\t\t u64 ofs, u64 len)\n+{\n+\treturn false;",
            "\t\t\t\t\t u64 ofs, u64 len)\n+{\n+\treturn true;",
        ),
        "stubs",
    );
    // Bad-block marks allowed (the guard of mtd_block_markbad removed), or returning 0.
    let markbad = "\tint ret;\n \n+\tif (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))\n+\t\treturn -EROFS;\t/* Pr1sme restore kit: never */\n \tif (!master->_block_markbad)";
    refused(&swap(markbad, "\tint ret;\n \n \tif (!master->_block_markbad)"), "mtd_block_markbad() does not refuse");
    refused(
        &swap(
            "+\t\treturn -EROFS;\t/* Pr1sme restore kit: never */\n \tret = nand_block_isbad(mtd, ofs);",
            "+\t\treturn 0;\n \tret = nand_block_isbad(mtd, ofs);",
        ),
        "nand_block_markbad() does not refuse",
    );
    // A window check removed or loosened.
    refused(
        &swap("!pr1sme_nand_window_ok(master, mst_ofs + instr->addr, instr->len))", "0)"),
        "mtd_erase() does not refuse outside the window",
    );
    refused(
        &swap("(ops->mode != MTD_OPS_RAW || !ops->datbuf ||", "(!ops->datbuf ||"),
        "mtd_write_oob() does not refuse",
    );
    refused(
        &swap("!pr1sme_nand_window_ok(nand_to_mtd(chip), instr->addr, instr->len))", "0)"),
        "nand_erase_nand() does not refuse",
    );
    // The exec_op filter missing, or loosened.
    refused(&swap("!pr1sme_nand_op_allowed(chip, op))", "0)"), "nand_exec_op() does not refuse outside the window");
    refused(
        &swap("+\t\tcase NAND_CMD_RESET:\n", "+\t\tcase NAND_CMD_RESET:\n+\t\tcase NAND_CMD_SET_FEATURES:\n"),
        "the commands allowed",
    );
    refused(&swap("+\t\t\t    !pr1sme_nand_row_in_window(chip, row))\n+\t\t\t\tgoto refuse;\n+\t\t\tarmed = PR1SME_ARMED_PROG;", "+\t\t\t    0)\n+\t\t\t\tgoto refuse;\n+\t\t\tarmed = PR1SME_ARMED_PROG;"), "SEQIN only with a row address in the window");
    refused(&swap("+\t\t\tif (armed != PR1SME_ARMED_PROG)\n", "+\t\t\tif (0)\n"), "PAGEPROG only after");
    refused(&swap("+\t\t\tif (armed != PR1SME_ARMED_ERASE)\n", "+\t\t\tif (0)\n"), "ERASE2 only after");
    refused(
        &swap(
            "instr->type == NAND_OP_DATA_OUT_INSTR && armed != PR1SME_ARMED_PROG)",
            "instr->type == NAND_OP_DATA_OUT_INSTR && 0)",
        ),
        "data sent to the chip",
    );
    refused(&swap("+\t\tdefault:\n+\t\t\tgoto refuse;", "+\t\tdefault:\n+\t\t\tbreak;"), "unknown commands");
    refused(
        &swap("if (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) && !nand_has_exec_op(chip))", "if (0)"),
        "nand_scan_with_ids()",
    );
    refused(
        &swap(
            "+\tif (IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))\n+\t\treturn 0;\t/* Pr1sme restore kit: timing mode 0",
            "+\tif (0)\n+\t\treturn 0;\t/* x",
        ),
        "SET_FEATURES",
    );
    // The write-protect pin released at init, or not asserted again.
    refused(
        &swap(
            "+\tif (!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW))\n+\t\twritel(BM_GPMI",
            "+\tif (1)\n+\t\twritel(BM_GPMI",
        ),
        "write-protect pin",
    );
    refused(
        &swap(
            "+\tif (pr1sme_wp)\n+\t\twritel(BM_GPMI_CTRL1_DEV_RESET, this->resources.gpmi_regs + HW_GPMI_CTRL1_CLR);\n",
            "",
        ),
        "write-protect pin",
    );
    refused(
        &swap(
            "+\t\tcase NAND_CMD_ERASE2:\n+\t\t\treturn true;",
            "+\t\tcase NAND_CMD_ERASE2:\n+\t\tcase NAND_CMD_SET_FEATURES:\n+\t\t\treturn true;",
        ),
        "write-protect pin",
    );
    // GPMI raw writes outside the window, or ECC writes allowed.
    refused(
        &swap("!pr1sme_nand_window_ok(mtd, (u64)page * mtd->writesize, mtd->writesize))", "0)"),
        "gpmi_ecc_write_page_raw()",
    );
    refused(
        &swap(
            "+\t\treturn -EROFS;\t/* Pr1sme restore kit: never */\n \tdev_dbg(this->dev, \"ecc write page.\\n\");",
            "+\t\tbreak;\n \tdev_dbg(this->dev, \"ecc write page.\\n\");",
        ),
        "gpmi_ecc_write_page() does not refuse",
    );
    // The bad-block check removed for good (not only under the option).
    refused(
        &swap(
            "if (!IS_ENABLED(CONFIG_PR1SME_NAND_WRITE_WINDOW) &&\n+\t\t    nand_block_checkbad",
            "if (\n+\t\t    nand_block_checkbad",
        ),
        "bad-block check",
    );
    // The option on by default; a write added.
    refused(
        &swap("+\tbool \"Refuse every NAND write", "+\tdefault y\n+\tbool \"Refuse every NAND write"),
        "no default",
    );
    refused(
        &swap("+\t\tnand_select_target(chip, 0);", "+\t\tnand_erase_op(chip, 0);\n+\t\tnand_select_target(chip, 0);"),
        "nand_erase_op",
    );
    refused(&check_nand_window_patch("+int x;\n"), "does not refuse");
}

const RESTORE_INITTAB: &[u8] =
    b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n";

fn restore_rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = vec![
        ("bin/busybox", BUSYBOX),
        ("usr/sbin/pr1sme-nandrestore", b"\x7fELF restore"),
        ("etc/inittab", RESTORE_INITTAB),
    ];
    files.extend_from_slice(IDLE_FILES);
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_restore_root_filesystem_has_one_nand_writer_the_restore_tool() {
    let r = check_restore_rootfs(&restore_rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in ["usr/sbin/nandwrite", "usr/sbin/flash_erase", "usr/sbin/mtd-windowtest", "usr/sbin/mtd-rotest"] {
        refused(&check_restore_rootfs(&restore_rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    refused(
        &check_restore_rootfs(&restore_rootfs(&[("usr/sbin/pr1sme-nanddump", b"\x7fELF")])),
        "the backup kit's reader",
    );
    refused(&check_restore_rootfs(&restore_rootfs(&[("lib/modules/x.ko", b"x")])), "a kernel module");
    let c = cpio(&[("bin/busybox", BUSYBOX), ("etc/inittab", RESTORE_INITTAB)]);
    refused(&check_restore_rootfs(&c), "no /usr/sbin/pr1sme-nandrestore");
    let wrong = b"::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd2 /dev/mtd1\n".as_slice();
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nandrestore", b"\x7fELF"), ("etc/inittab", wrong)]);
    refused(&check_restore_rootfs(&c), "/etc/inittab does not start pr1sme-nandrestore");
    let twice = b"# pr1sme-nandrestore: the restore tool\n::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS0 /dev/mtd0 /dev/mtd1\n".as_slice();
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nandrestore", b"\x7fELF"), ("etc/inittab", twice)]);
    refused(&check_restore_rootfs(&c), "more than once");
    let commented = b"# pr1sme-nandrestore: the restore tool\n::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n".as_slice();
    let c = cpio(
        &[
            &[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nandrestore", b"\x7fELF"), ("etc/inittab", commented)],
            IDLE_FILES,
        ]
        .concat(),
    );
    refused(&check_restore_rootfs(&c), "does not create /run/pr1sme-idle-inhibit");
    let commented = [b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n".as_slice(), commented].concat();
    let c = cpio(
        &[
            &[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nandrestore", b"\x7fELF"), ("etc/inittab", &commented)],
            IDLE_FILES,
        ]
        .concat(),
    );
    assert!(check_restore_rootfs(&c).is_ok());
    // The backup kit's root filesystem must never carry the restore tool or the window test.
    refused(&check_backup_rootfs(&rootfs(&[("usr/sbin/pr1sme-nandrestore", b"\x7fELF")])), "pr1sme-nandrestore");
    refused(&check_backup_rootfs(&rootfs(&[("usr/sbin/mtd-windowtest", b"x")])), "writing tool");
}

/// A fake restore kit: the backup fake kit with the restore tree, kernel and patch.
fn restore_kit(name: &str) -> PathBuf {
    let dir = backup_kit(name);
    fs::remove_file(dir.join(BACKUP_DTB)).unwrap();
    fs::remove_file(dir.join("nand-readonly.patch")).unwrap();
    fs::write(dir.join(RESTORE_DTB), read("dtb-restore-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    fs::write(dir.join("nand-write-window.patch"), repo(WINDOW_PATCH)).unwrap();
    fs::write(dir.join("ramboot.uu"), repo("tools/g2/restore/ramboot.uu")).unwrap();
    dir
}

#[test]
fn a_good_restore_kit_passes_and_its_parts_are_each_required() {
    let dir = restore_kit("restore-good");
    assert_eq!(kit_kind(&dir), Kind::Restore);
    let r = check_kit_with(&dir, Some(&restore_rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kit_with(&dir, None), "must be checked");
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "no /usr/sbin/pr1sme-nandrestore");
    // A wider window in the tree, the kernel or the patch.
    fs::write(dir.join(RESTORE_DTB), read("dtb-restore-wide.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "block 3 alone");
    fs::write(dir.join(RESTORE_DTB), read("dtb-restore-good.dtb")).unwrap();
    let cfg = text("kernel-restore-good.config").replace("WINDOW_LAST=3", "WINDOW_LAST=5");
    fs::write(dir.join("linux.config"), cfg).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "CONFIG_PR1SME_NAND_WINDOW_LAST=5 must be 3");
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    fs::write(dir.join("nand-write-window.patch"), repo(WINDOW_PATCH).replace("+\trange 3 3\n", "+\trange 3 7\n"))
        .unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "range 3 3");
    fs::write(dir.join("nand-write-window.patch"), repo(READONLY_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "nand-write-window.patch");
    fs::write(dir.join("nand-write-window.patch"), repo(WINDOW_PATCH)).unwrap();
    // Another kit's tree or patch beside it.
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "one tree and one NAND patch per kit");
    fs::remove_file(dir.join(BACKUP_DTB)).unwrap();
    // Its script loading another tree.
    let uu = repo("tools/g2/restore/ramboot.uu").replace(RESTORE_DTB, BACKUP_DTB);
    fs::write(dir.join("ramboot.uu"), uu).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "which is not a kit image");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_backup_and_ram_boot_kits_still_refuse_every_restore_part() {
    // The backup kit with the restore kernel, tree, patch or tool: refused.
    let dir = backup_kit("backup-with-restore-parts");
    assert_eq!(kit_kind(&dir), Kind::Backup);
    assert!(check_kit_with(&dir, Some(&rootfs(&[]))).is_ok());
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    fs::write(dir.join("linux.config"), read("kernel-backup-good.config")).unwrap();
    fs::write(dir.join(BACKUP_DTB), read("dtb-restore-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "has 2 partitions");
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-good.dtb")).unwrap();
    fs::write(dir.join("nand-readonly.patch"), repo(WINDOW_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "does not start by returning -EROFS");
    fs::remove_dir_all(dir).unwrap();
    let dir = kit("ramboot-with-window", 0x021B_0000, &real_script());
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    refused(&check_kit(&dir), "CONFIG_MTD=y is forbidden");
    fs::write(dir.join("linux.config"), read("kernel-good.config")).unwrap();
    fs::write(dir.join(LINUX_DTB), read("dtb-restore-good.dtb")).unwrap();
    refused(&check_kit(&dir), "is enabled");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's restore sources follow the rules: the tree, the kernel fragment, the
/// script, init, the restore tool's MTD code and its window constant.
#[test]
fn the_repository_restore_sources_follow_the_rules() {
    let dts = repo("platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-restore.dts");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2-backup.dts\""), "the backup kit's tree, unchanged");
    assert!(dts.contains("\t\tpartition@60000 {\n\t\t\tlabel = \"fcb3\";\n\t\t\treg = <0x60000 0x20000>;\n\t\t};\n"));
    assert!(!dts.lines().any(|l| l.trim_start().starts_with("nand-on-flash-bbt")));
    assert_eq!(dts.matches("partition@").count(), 1, "one partition added, no other");
    let frag = repo("tools/image/external/board/g2-restore/linux/linux.fragment");
    let cfg = parse_config(&frag);
    for (sym, _) in RESTORE_KERNEL_REQUIRED {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some("y"), "{sym}");
    }
    for (sym, v) in RESTORE_WINDOW_VALUES {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some(*v), "{sym}");
    }
    assert!(!cfg.contains_key("PR1SME_NAND_READONLY"));
    for k in cfg.keys().filter(|k| k.starts_with("MTD") && cfg[*k] == "y") {
        assert!(BACKUP_MTD_ALLOWED.contains(&k.as_str()), "{k}");
    }
    for sym in ["MTD_CMDLINE_PARTS", "MTD_PARTITIONED_MASTER", "MTD_TESTS", "MTD_UBI", "UBIFS_FS", "JFFS2_FS"] {
        assert!(frag.contains(&format!("# CONFIG_{sym} is not set")), "{sym}");
    }
    let (r, cmds) = parse_uuu(&repo("tools/g2/restore/ramboot.uu"));
    assert!(r.is_ok(), "{r:#?}");
    let (_, normal) = parse_uuu(&real_script());
    let swapped: Vec<Sdp> = normal
        .into_iter()
        .map(|c| match c {
            Sdp::Write(f, a) if f == LINUX_DTB => Sdp::Write(RESTORE_DTB.into(), a),
            c => c,
        })
        .collect();
    assert_eq!(cmds, swapped, "the same RAM loads as the RAM-boot kit's, but the tree");
    let inittab = repo("tools/image/external/board/g2-restore/rootfs-overlay/etc/inittab");
    assert!(inittab
        .lines()
        .any(|l| l == "::respawn:/usr/sbin/pr1sme-nandrestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1"));
    assert!(!inittab.contains("pr1sme-nanddump"));
    // The restore tool's window is block 3, as the kernel's and the tree's.
    let window = repo("tools/recovery/g2-restore/src/window.rs");
    assert!(window.contains("pub const WINDOW_BLOCK: u32 = 3;"));
    assert!(window.contains(&format!("pub const WINDOW_LABEL: &str = \"{WINDOW_LABEL}\";")));
    let src = repo("tools/recovery/g2-restore/src/mtd.rs");
    let r = check_nandrestore_source(&src);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(src.contains(from), "{from}");
        check_nandrestore_source(&src.replacen(from, to, 1))
    };
    refused(
        &swap("ioctl(self.ro.as_raw_fd(), MEMREAD, &mut req)", "ioctl(self.rw.as_raw_fd(), MEMREAD, &mut req)"),
        "read-only device",
    );
    refused(
        &swap("ioctl(self.rw.as_raw_fd(), MEMWRITE, &mut req)", "ioctl(self.ro.as_raw_fd(), MEMWRITE, &mut req)"),
        "MEMWRITE must be made exactly once, on the window device",
    );
    refused(
        &swap("if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {", "if raw.is_empty() {"),
        "after the window test",
    );
    refused(
        &swap(
            "if block != WINDOW_BLOCK {\n            return Err(libc::EROFS);",
            "if false {\n            return Err(libc::EROFS);",
        ),
        "MEMERASE is not in erase_block()",
    );
    refused(
        &swap(
            "mode: MTD_OPS_RAW,\n            ..Default::default()\n        };\n        ioctl(self.rw",
            "mode: 0,\n            ..Default::default()\n        };\n        ioctl(self.rw",
        ),
        "raw",
    );
    refused(
        &swap(
            "let ro = OpenOptions::new().read(true).open(ro_path)?;",
            "let ro = OpenOptions::new().read(true).write(true).open(ro_path)?;",
        ),
        "opened read-only",
    );
    refused(&swap("if ri.flags & MTD_WRITEABLE != 0 {", "if false {"), "a writeable whole-chip device refused");
    refused(&swap("if label != WINDOW_LABEL {", "if false {"), "label");
    refused(
        &swap(
            "ioctl(self.ro.as_raw_fd(), MEMGETBADBLOCK, &mut ofs)",
            "ioctl(self.rw.as_raw_fd(), MEMSETBADBLOCK, &mut ofs)",
        ),
        "MEMSETBADBLOCK",
    );
    // The QEMU test image is never a kit: its kernel has nandsim and command-line partitions.
    let test = repo("tools/g2/restore/tests/qemu/nandrestore.fragment") + &frag;
    refused(
        &check_kernel_config_of(&format!("CONFIG_ARM=y\nCONFIG_SOC_IMX6UL=y\n{test}"), Kind::Restore),
        "MTD_NAND_NANDSIM",
    );
}

// --- The NAND install kit (phase 4a: blocks 0..3) -------------------------------------------------

const INSTALL_PATCH: &str =
    "platform/nand/g2-write-window/linux/install/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-0-3-install-kit.patch";

#[test]
fn the_install_tree_writes_blocks_0_to_3_and_the_other_kits_refuse_it() {
    let good = check_dtb(&read("dtb-install-good.dtb"), Dtb::LinuxInstall);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("partition-fcb@0, blocks 0..3 (0x0..0x7ffff)")), "{good:#?}");
    // The install tree in the restore, backup or RAM-boot kit: refused.
    refused(&check_dtb(&read("dtb-install-good.dtb"), Dtb::LinuxRestore), "must be reg = <0x60000 0x20000>");
    refused(&check_dtb(&read("dtb-install-good.dtb"), Dtb::LinuxBackup), "has 2 partitions");
    refused(&check_dtb(&read("dtb-install-good.dtb"), Dtb::Linux), "is enabled");
    // The restore tree is not an install tree; nor the backup tree.
    refused(&check_dtb(&read("dtb-restore-good.dtb"), Dtb::LinuxInstall), "must be reg = <0x0 0x80000> (blocks 0..3)");
    refused(&check_dtb(&read("dtb-backup-good.dtb"), Dtb::LinuxInstall), "has 1 partitions");
    for (f, needle) in [
        ("dtb-install-wide.dtb", "must be reg = <0x0 0x80000> (blocks 0..3)"),
        ("dtb-install-moved.dtb", "must be reg = <0x0 0x80000> (blocks 0..3)"),
        ("dtb-install-label.dtb", "must be labelled \"fcb0-3\""),
        ("dtb-install-ro.dtb", "the install window is read-only"),
        ("dtb-install-three.dtb", "has 3 partitions"),
        ("dtb-install-whole.dtb", "(the whole chip) is not read-only"),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt"),
        ("dtb-pmic-okay.dtb", "PMIC node"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxInstall), needle);
    }
}

#[test]
fn the_install_kernel_has_the_window_of_blocks_0_to_3() {
    let good = text("kernel-install-good.config");
    let r = check_kernel_config_of(&good, Kind::Install);
    assert!(r.is_ok(), "{r:#?}");
    // The restore kit's rules refuse it (block 3 alone), the backup's and the RAM-boot kit's too.
    refused(&check_kernel_config_of(&good, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=0 must be 3");
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    // And the install rules refuse a restore kernel, a wider window, the read-only option.
    refused(
        &check_kernel_config_of(&text("kernel-restore-good.config"), Kind::Install),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=3 must be 0",
    );
    refused(
        &check_kernel_config_of(&good.replace("WINDOW_LAST=3", "WINDOW_LAST=4"), Kind::Install),
        "CONFIG_PR1SME_NAND_WINDOW_LAST=4 must be 3",
    );
    refused(
        &check_kernel_config_of(&good.replace("CONFIG_PR1SME_NAND_WRITE_WINDOW=y", "# none"), Kind::Install),
        "PR1SME_NAND_WRITE_WINDOW",
    );
    refused(
        &check_kernel_config_of(&format!("{good}CONFIG_PR1SME_NAND_READONLY=y\n"), Kind::Install),
        "PR1SME_NAND_READONLY",
    );
    refused(&check_kernel_config_of(&format!("{good}CONFIG_MTD_UBI=y\n"), Kind::Install), "MTD_UBI");
}

#[test]
fn the_install_patch_changes_the_window_bounds_and_nothing_else() {
    let p = repo(INSTALL_PATCH);
    let r = check_nand_install_patch(&p);
    assert!(r.is_ok(), "{r:#?}");
    // The first patch is still block 3 alone (both kits carry it unchanged).
    assert!(check_nand_window_patch(&repo(WINDOW_PATCH)).is_ok());
    let swap = |from: &str, to: &str| {
        assert!(p.contains(from), "{from}");
        check_nand_install_patch(&p.replacen(from, to, 1))
    };
    refused(&swap("+\trange 0 3\n+\tdefault 0\n", "+\trange 0 7\n+\tdefault 0\n"), "adds");
    refused(&swap("+static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 0 &&", "+static_assert(1 ||"), "adds");
    refused(
        &swap(
            " \t      CONFIG_PR1SME_NAND_WINDOW_LAST == 3,",
            "-\t      CONFIG_PR1SME_NAND_WINDOW_LAST == 3,\n+\t      CONFIG_PR1SME_NAND_WINDOW_LAST <= 9,",
        ),
        "removes",
    );
    refused(
        &check_nand_install_patch(&format!(
            "{p}diff --git a/drivers/mtd/mtdcore.c b/drivers/mtd/mtdcore.c\n--- a/drivers/mtd/mtdcore.c\n+++ b/drivers/mtd/mtdcore.c\n@@ -1 +1 @@\n-x\n+y\n"
        )),
        "only drivers/mtd/Kconfig and include/linux/mtd/mtd.h",
    );
    refused(&check_nand_install_patch(&repo(WINDOW_PATCH)), "nand-install-window.patch");
}

const INSTALL_INITTAB: &[u8] =
    b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n::respawn:/usr/sbin/pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n";

fn install_rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = vec![
        ("bin/busybox", BUSYBOX),
        ("usr/sbin/pr1sme-nandinstall", b"\x7fELF install"),
        ("etc/inittab", INSTALL_INITTAB),
    ];
    files.extend_from_slice(IDLE_FILES);
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_install_root_filesystem_has_one_nand_writer_the_install_tool() {
    let r = check_install_rootfs(&install_rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in ["usr/sbin/nandwrite", "usr/sbin/flash_erase", "usr/sbin/mtd-installtest", "usr/sbin/kobs-ng"] {
        refused(&check_install_rootfs(&install_rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    for name in ["usr/sbin/pr1sme-nanddump", "usr/sbin/pr1sme-nandrestore"] {
        refused(&check_install_rootfs(&install_rootfs(&[(name, b"\x7fELF")])), "another kit's NAND program");
    }
    let c = cpio(&[("bin/busybox", BUSYBOX), ("etc/inittab", INSTALL_INITTAB)]);
    refused(&check_install_rootfs(&c), "no /usr/sbin/pr1sme-nandinstall");
    let wrong = b"::respawn:/usr/sbin/pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd2 /dev/mtd1\n".as_slice();
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-nandinstall", b"\x7fELF"), ("etc/inittab", wrong)]);
    refused(&check_install_rootfs(&c), "/etc/inittab does not start pr1sme-nandinstall");
    // The restore and backup kits never carry the install tool or its window test.
    refused(
        &check_restore_rootfs(&restore_rootfs(&[("usr/sbin/pr1sme-nandinstall", b"\x7fELF")])),
        "pr1sme-nandinstall",
    );
    refused(&check_restore_rootfs(&restore_rootfs(&[("usr/sbin/mtd-installtest", b"x")])), "writing tool");
    refused(&check_backup_rootfs(&rootfs(&[("usr/sbin/pr1sme-nandinstall", b"\x7fELF")])), "pr1sme-nandinstall");
}

/// A fake install kit: the restore fake kit with the install tree, kernel and both patches.
fn install_kit(name: &str) -> PathBuf {
    let dir = restore_kit(name);
    fs::remove_file(dir.join(RESTORE_DTB)).unwrap();
    fs::write(dir.join(INSTALL_DTB), read("dtb-install-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    fs::write(dir.join("nand-install-window.patch"), repo(INSTALL_PATCH)).unwrap();
    fs::write(dir.join("ramboot.uu"), repo("tools/g2/install/ramboot.uu")).unwrap();
    dir
}

#[test]
fn a_good_install_kit_passes_and_its_parts_are_each_required() {
    let dir = install_kit("install-good");
    assert_eq!(kit_kind(&dir), Kind::Install);
    let r = check_kit_with(&dir, Some(&install_rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kit_with(&dir, None), "must be checked");
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "no /usr/sbin/pr1sme-nandinstall");
    fs::write(dir.join(INSTALL_DTB), read("dtb-install-wide.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "blocks 0..3");
    fs::write(dir.join(INSTALL_DTB), read("dtb-install-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "must be 0");
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    fs::remove_file(dir.join("nand-install-window.patch")).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "nand-install-window.patch: cannot read");
    fs::write(dir.join("nand-install-window.patch"), repo(INSTALL_PATCH).replace("+\trange 0 3\n", "+\trange 0 9\n"))
        .unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "nand-install-window.patch");
    fs::write(dir.join("nand-install-window.patch"), repo(INSTALL_PATCH)).unwrap();
    fs::write(dir.join(RESTORE_DTB), read("dtb-restore-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_file(dir.join(RESTORE_DTB)).unwrap();
    let uu = repo("tools/g2/install/ramboot.uu").replace(INSTALL_DTB, RESTORE_DTB);
    fs::write(dir.join("ramboot.uu"), uu).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "which is not a kit image");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_restore_backup_and_ram_boot_kits_refuse_every_install_part() {
    let dir = restore_kit("restore-with-install-parts");
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "must be 3");
    fs::write(dir.join("linux.config"), read("kernel-restore-good.config")).unwrap();
    fs::write(dir.join(RESTORE_DTB), read("dtb-install-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "block 3 alone");
    fs::write(dir.join(RESTORE_DTB), read("dtb-restore-good.dtb")).unwrap();
    fs::write(dir.join("nand-install-window.patch"), repo(INSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&restore_rootfs(&[]))), "one tree and one NAND patch per kit");
    fs::remove_file(dir.join("nand-install-window.patch")).unwrap();
    assert!(check_kit_with(&dir, Some(&restore_rootfs(&[]))).is_ok());
    fs::remove_dir_all(dir).unwrap();
    let dir = backup_kit("backup-with-install-parts");
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    fs::write(dir.join("linux.config"), read("kernel-backup-good.config")).unwrap();
    fs::write(dir.join(BACKUP_DTB), read("dtb-install-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "has 2 partitions");
    fs::remove_dir_all(dir).unwrap();
    let dir = kit("ramboot-with-install", 0x021B_0000, &real_script());
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    refused(&check_kit(&dir), "CONFIG_MTD=y is forbidden");
    fs::write(dir.join("linux.config"), read("kernel-good.config")).unwrap();
    fs::write(dir.join(LINUX_DTB), read("dtb-install-good.dtb")).unwrap();
    refused(&check_kit(&dir), "is enabled");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's install sources follow the rules: the tree, the kernel fragment, the
/// script, init, the install tool's MTD code and window, and the loader's firmware.
#[test]
fn the_repository_install_sources_follow_the_rules() {
    let dts = repo("platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-install.dts");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2-backup.dts\""), "the backup kit's tree, unchanged");
    assert!(dts.contains("\t\tpartition-fcb@0 {\n\t\t\tlabel = \"fcb0-3\";\n\t\t\treg = <0x0 0x80000>;\n\t\t};\n"));
    assert!(!dts.contains("\t\tpartition@0 {"), "never the whole chip's node name: dtc would merge them");
    assert!(!dts.lines().any(|l| l.trim_start().starts_with("nand-on-flash-bbt")));
    let frag = repo("tools/image/external/board/g2-install/linux/linux.fragment");
    let cfg = parse_config(&frag);
    for (sym, v) in INSTALL_WINDOW_VALUES {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some(*v), "{sym}");
    }
    assert_eq!(cfg.get("PR1SME_NAND_WRITE_WINDOW").map(String::as_str), Some("y"));
    assert!(!cfg.contains_key("PR1SME_NAND_READONLY"));
    for k in cfg.keys().filter(|k| k.starts_with("MTD") && cfg[*k] == "y") {
        assert!(BACKUP_MTD_ALLOWED.contains(&k.as_str()), "{k}");
    }
    // The restore kit's fragment and defconfig keep block 3 alone and never take the install patch.
    let rfrag = parse_config(&repo("tools/image/external/board/g2-restore/linux/linux.fragment"));
    assert_eq!(rfrag.get("PR1SME_NAND_WINDOW_FIRST").map(String::as_str), Some("3"));
    let rdef = repo("tools/image/external/configs/pr1sme_g2_restore_defconfig");
    assert!(!rdef.contains("g2-write-window/linux/install"), "the restore kit takes no install patch");
    let idef = repo("tools/image/external/configs/pr1sme_g2_install_defconfig");
    assert!(idef.contains("g2-write-window/linux/patches $(BR2_EXTERNAL_PRISME_PATH)/../../../platform/nand/g2-write-window/linux/install\""));
    let (r, cmds) = parse_uuu(&repo("tools/g2/install/ramboot.uu"));
    assert!(r.is_ok(), "{r:#?}");
    let (_, normal) = parse_uuu(&real_script());
    let swapped: Vec<Sdp> = normal
        .into_iter()
        .map(|c| match c {
            Sdp::Write(f, a) if f == LINUX_DTB => Sdp::Write(INSTALL_DTB.into(), a),
            c => c,
        })
        .collect();
    assert_eq!(cmds, swapped, "the same RAM loads as the RAM-boot kit's, but the tree");
    let inittab = repo("tools/image/external/board/g2-install/rootfs-overlay/etc/inittab");
    assert!(inittab
        .lines()
        .any(|l| l == "::respawn:/usr/sbin/pr1sme-nandinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1"));
    assert!(!inittab.contains("pr1sme-nanddump") && !inittab.contains("pr1sme-nandrestore"));
    let window = repo("tools/recovery/g2-install/src/window.rs");
    assert!(window.contains("pub const WINDOW_FIRST: u32 = 0;") && window.contains("pub const WINDOW_LAST: u32 = 3;"));
    assert!(window.contains(&format!("pub const WINDOW_LABEL: &str = \"{INSTALL_LABEL}\";")));
    let src = repo("tools/recovery/g2-install/src/mtd.rs");
    let r = check_nandinstall_source(&src);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(src.contains(from), "{from}");
        check_nandinstall_source(&src.replacen(from, to, 1))
    };
    refused(
        &swap("ioctl(self.ro.as_raw_fd(), MEMREAD, &mut req)", "ioctl(self.rw.as_raw_fd(), MEMREAD, &mut req)"),
        "read-only device",
    );
    refused(
        &swap(
            "if !block_in_window(block) {\n            return Err(libc::EROFS);",
            "if false {\n            return Err(libc::EROFS);",
        ),
        "MEMERASE is not in erase_block()",
    );
    refused(
        &swap("if !in_window(&self.geo, page) || raw.len() != self.geo.raw_page() {", "if raw.is_empty() {"),
        "after the window test",
    );
    refused(&swap("if u64::from(wi.size) != want_size", "if false"), "blocks 0..3");
    refused(&swap("if label != WINDOW_LABEL {", "if false {"), "label");
    refused(
        &swap(
            "ioctl(self.ro.as_raw_fd(), MEMGETBADBLOCK, &mut ofs)",
            "ioctl(self.rw.as_raw_fd(), MEMSETBADBLOCK, &mut ofs)",
        ),
        "MEMSETBADBLOCK",
    );
    // The QEMU test image is never a kit.
    let test = repo("tools/g2/install/tests/qemu/nandinstall.fragment") + &frag;
    refused(
        &check_kernel_config_of(&format!("CONFIG_ARM=y\nCONFIG_SOC_IMX6UL=y\n{test}"), Kind::Install),
        "MTD_NAND_NANDSIM",
    );
}

#[test]
fn the_loader_writes_only_documented_registers_and_never_programs_the_nand() {
    let hw = repo("platform/g2-loader/firmware/src/hw.rs");
    let main = repo("platform/g2-loader/firmware/src/main.rs") + &repo("platform/g2-loader/firmware/src/menu_main.rs");
    let regs = repo("platform/g2-loader/src/regs.rs");
    let r = check_loader_source(&hw, &main, &regs);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(hw.contains(from), "{from}");
        check_loader_source(&hw.replacen(from, to, 1), &main, &regs)
    };
    refused(
        &swap("pub struct Hw;", "pub struct Hw;\nenum NandCmd {\n    Program = 0x80,\n}"),
        "hw.rs defines NAND commands",
    );
    // The USB port's registers only in the menu's detach (UsbPort).
    refused(
        &swap("pub fn usb_mode() -> ! {\n", "pub fn usb_mode() -> ! {\n    w32(Reg::Usbphy1CtrlSet, 0);\n"),
        "written outside the menu's USB detach",
    );
    refused(
        &swap(
            "if !dcd::allowed(addr, width) {\n        return;\n    }\n    mark(addr);\n    // SAFETY: an allowed DCD address, aligned",
            "{\n    }\n    // SAFETY: an allowed DCD address, aligned",
        ),
        "dcd_write()",
    );
    refused(
        &swap(
            "pub fn spin(n: u32) {",
            "pub fn spin(n: u32) {\n    unsafe { core::ptr::write_volatile(0x0180_6000 as *mut u32, 0) };",
        ),
        "`write_volatile` in spin()",
    );
    refused(&swap("Reg::Wdog1Wcr => regs::WDOG1_WCR,", "Reg::Wdog1Wcr => 0x020B_C000,"), "regs:: constants");
    refused(
        &swap("        w16(Reg::Wdog1Wcr, regs::WCR_RESET_NOW);", "        w16(Reg::Wdog1Wcr, 0x0004);"),
        "WCR_RESET_NOW",
    );
    refused(
        &swap("pub fn display_release() {", "pub fn display_release() {\n    w32(Reg::GpmiData, 0x80);"),
        "the CPU never touches it",
    );
    // The trail: only inside its memory.
    refused(
        &swap(
            "    if !(trail::BASE..trail::END).contains(&addr) || !addr.is_multiple_of(4) {\n        return;\n    }\n",
            "",
        ),
        "trail_w() does not start",
    );
    refused(
        &swap(
            "pub fn mark(v: u32) {",
            "pub fn mark(v: u32) {\n    unsafe { write_volatile(0x0091_0000 as *mut u32, v) };",
        ),
        "`write_volatile` in mark()",
    );
    refused(
        &check_loader_source(
            &hw,
            &format!("{main}\nfn x() {{ unsafe {{ core::ptr::write_volatile(0 as *mut u8, 0) }} }}\n"),
            &regs,
        ),
        "main.rs",
    );
    refused(
        &check_loader_source(&hw, &main, &regs.replace("NAND_READSTART: u8 = 0x30", "NAND_READSTART: u8 = 0x10")),
        "0x30",
    );
    // Phase 4b: the SNVS and the panel's bus.
    refused(
        &swap(
            "w32(Reg::SnvsLpcr, r32(regs::SNVS_LPCR) | regs::LPCR_DP_EN | regs::LPCR_TOP);",
            "w32(Reg::SnvsLpcr, 0);",
        ),
        "the SNVS named outside",
    );
    refused(
        &swap(
            "pub fn display_release() {",
            "pub fn display_release() {\n    w32(Reg::SnvsLpcr, r32(regs::SNVS_LPCR) | regs::LPCR_DP_EN | regs::LPCR_TOP);",
        ),
        "only power_off()",
    );
    refused(&swap("Reg::SnvsLpcr => regs::SNVS_LPCR,", "Reg::SnvsLpcr => regs::SNVS_LPGPR,"), "the SNVS named outside");
    refused(
        &check_loader_source(
            &hw,
            &main,
            &regs.replace("pub const LPCR_TOP: u32 = 1 << 6;", "pub const LPCR_TOP: u32 = 1 << 7;"),
        ),
        "LPCR_TOP",
    );
    refused(
        &swap(
            "pub fn display_release() {",
            "pub fn display_release() {\n    gpio_out(Reg::Gpio4Dr, regs::GPIO4_DR, 21, false);",
        ),
        "GPIO4_DR",
    );
    refused(
        &swap(
            "pub fn display_release() {",
            "pub fn display_release() {\n    let _ = panel::write(&mut PanelBus, 0x42, 1);",
        ),
        "panel::write",
    );
    // Pr1sme's DRAM set-up: only as a DCD through SocBus (dcd_write).
    refused(
        &swap(
            "    fn write(&mut self, addr: u32, width: u8, value: u32) {\n        dcd_write(addr, width, value);",
            "    fn write(&mut self, addr: u32, width: u8, value: u32) {\n        dram_copy(addr, &value.to_le_bytes());",
        ),
        "SocBus::write()",
    );
    refused(
        &swap(
            "pub fn framebuffer() -> &'static mut [u32] {",
            "pub fn dram_init() {\n    for (a, v) in display::PRISME_DCD {\n        dcd_write(a, 4, v);\n    }\n}\npub fn framebuffer() -> &'static mut [u32] {",
        ),
        "PRISME_DCD",
    );
    // The breadcrumb: SRC_GPR3..8 through w32, never the on-chip RAM.
    refused(
        &swap(
            "    w32(Reg::Crumb(word), v);",
            "    unsafe { write_volatile((0x0091_8000 + 4 * word) as *mut u32, v) }",
        ),
        "`write_volatile` in crumb()",
    );
    refused(
        &check_loader_source(&hw, &main, &regs.replace("0x020D_8028, 0x020D_802C", "0x020D_8020, 0x020D_802C")),
        "SRC_GPR3..GPR8",
    );
    // The GPMI start-up's registers: only in gpmi_start, only as listed.
    refused(
        &swap("pub fn display_release() {", "pub fn display_release() {\n    w32(Reg::GpmiTiming0, 0);"),
        "GPMI start-up register written in display_release()",
    );
    refused(&swap("w32(Reg::NandPadMux(i), 0);", "w32(Reg::NandPadMux(i), 5);"), "only gpmi_start and stmp_reset");
    refused(&swap("w32(set, SFTRST);", "w32(set, SFTRST | 1);"), "stmp_reset() writes otherwise");
    refused(
        &swap("pub fn display_release() {", "pub fn display_release() {\n    w32(Reg::BchCtrlSet, 0);"),
        "GPMI start-up register written in display_release()",
    );
    refused(
        &swap(
            "#[cfg(feature = \"ramtest\")]\n#[inline(never)] // (its own symbol: crumbs.py --elf names an exception in it)\nfn gpmi_start()",
            "fn gpmi_start()",
        ),
        "not only in the RAM-test build",
    );
    refused(
        &check_loader_source(&hw, &main, &regs.replace("(2 << 18) | (5 << 21)", "(0 << 18) | (0 << 21)")),
        "PLL2 PFD2 /3 /6",
    );
    refused(&swap("display::FB >= DRAM_START", "display::FB >= 0"), "framebuffer()");
    // The write-protect pin: GPMI_CTRL1_SET only as listed.
    refused(
        &swap(
            "w32(Reg::GpmiCtrl1Set, regs::RAMTEST_CTRL1 & !CTRL1_DEV_RESET);",
            "w32(Reg::GpmiCtrl1Set, regs::RAMTEST_CTRL1);",
        ),
        "GPMI_CTRL1_SET written otherwise",
    );
    refused(
        &swap("pub fn display_release() {", "pub fn display_release() {\n    w32(Reg::ApbhCtrl0Set, 0);"),
        "GPMI start-up register",
    );
    // p1ld_swap_fix (install-design §9.8): exactly as listed; no other store in main's assembly.
    let m = |from: &str, to: &str| {
        assert!(main.contains(from), "{from}");
        check_loader_source(&hw, &main.replacen(from, to, 1), &regs)
    };
    refused(&m("\"    mov   r2, #9\",", "\"    mov   r2, #10\","), "p1ld_swap_fix");
    refused(&m("\"    bne   6f\",", "\"    nop\","), "p1ld_swap_fix");
    refused(&m("\"    bl    loader_main\",", "\"    str   r0, [r1]\",\n    \"    bl    loader_main\","), "a store");
    // RAM test 3 (install-design §9.7): the blocks at the 6ULL's addresses, clocked and read back
    // before the first access.
    refused(
        &check_loader_source(
            &hw,
            &main,
            &regs.replace("APBH_CTRL0: u32 = 0x0180_4000;", "APBH_CTRL0: u32 = 0x0180_0000;"),
        ),
        "0x0180_4000",
    );
    refused(&check_loader_source(&hw, &main, &regs.replace("= 3 << 4;", "= 3 << 6;")), "CCGR0_APBHDMA");
    let gates =
        "    if (!r32(regs::CCM_CCGR0) & regs::CCGR0_APBHDMA) | (!r32(regs::CCM_CCGR4) & regs::CCGR4_GPMI) != 0 {";
    refused(&swap(gates, "    if false {"), "read them back");
    refused(
        &swap(
            "    w32(Reg::CcmCcgr0, r32(regs::CCM_CCGR0) | regs::CCGR0_APBHDMA);\n",
            "    stmp_reset(Block::Apbh).map_err(|_| 0x29u32)?;\n    w32(Reg::CcmCcgr0, r32(regs::CCM_CCGR0) | regs::CCGR0_APBHDMA);\n",
        ),
        "read them back",
    );
    // The RAM-test values: the ROM's fields only.
    refused(
        &check_loader_source(&hw, &main, &regs.replace("Some(v) => v & CS2CDR_ENFC_MASK,", "Some(v) => v,")),
        "RAM-test values",
    );
}

/// install-design §9.9, §9.10: the reader (the APBH-DMA's) never makes an access that can stall
/// the bus and never touches the data register; the trail stays between the stack and the ROM's
/// data.
#[test]
fn the_loaders_nand_reader_never_stalls_the_bus_and_the_trail_stays_in_its_memory() {
    let reader = repo("platform/g2-loader/src/gpmi.rs");
    let trail = repo("platform/g2-loader/src/trail.rs");
    let r = check_loader_reader(&reader, &trail);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(reader.contains(from), "{from}");
        check_loader_reader(&reader.replacen(from, to, 1), &trail)
    };
    // The read-ahead's copy of the chain is held to the same lines (its own ECCCTRL 0).
    let at = reader.find("pub fn start(").unwrap();
    let (a, b) = reader.split_at(at);
    let bad = format!(
        "{a}{}",
        b.replacen("CTRL0_ADDRESS_INCREMENT | 6, 0, 0],", "CTRL0_ADDRESS_INCREMENT | 6, 0, ECCCTRL_ENABLE],", 1)
    );
    refused(&check_loader_reader(&bad, &trail), "start(): the chain's");
    refused(
        &swap(
            "    Read0 = regs::NAND_READ0 as isize,\n",
            "    Read0 = regs::NAND_READ0 as isize,\n    Program = 0x80,\n",
        ),
        "only READ0 and READSTART",
    );
    refused(
        &swap(
            "        let err = self.regs.rd(regs::APBH_CTRL2) & CH0 != 0;",
            "        let err = self.regs.rd(regs::GPMI_DATA) != 0;",
        ),
        "the data register named",
    );
    refused(
        &swap("CTRL0_ADDRESS_INCREMENT | 6, 0, 0],", "CTRL0_ADDRESS_INCREMENT | 6, 0, ECCCTRL_ENABLE],"),
        "ECCCTRL 0",
    );
    refused(&swap("| (RAW as u32) << desc::BYTES,", "| 4096 << desc::BYTES,"), "one raw page");
    refused(
        &swap("        self.regs.wr(W::DmaGateClr, CH0);", "        self.regs.wr(W::DmaGateClr, 0xffff);"),
        "channel 0 only",
    );
    refused(
        &swap("        self.regs.wr(W::DmaReset, CH0_RESET);", "        self.regs.wr(W::DmaReset, 0xffff_0000);"),
        "channel 0 only",
    );
    refused(&swap("    if (0..TIMEOUT).any(|_| {", "    if (0..).any(|_| {"), "not bounded");
    refused(
        &swap("        r.rd(regs::GPMI_CTRL0) & (SFTRST | CLKGATE) == 0 && r.rd(regs::APBH_CTRL0) & (SFTRST | CLKGATE) == 0", "        true"),
        "running()",
    );
    refused(&swap("        if !running(&mut regs) {\n            return Err(0x20);\n        }\n", ""), "Gpmi::open()");
    refused(
        &swap(
            "        if !clocked(&mut self.regs) || !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {\n            return outcome::BUSY;",
            "        if !wait(&mut self.regs, regs::GPMI_CTRL0, CTRL0_RUN, 0) {\n            return outcome::BUSY;",
        ),
        "read_page() does not check the clocks",
    );
    refused(
        &swap(
            "            self.regs.wr(W::Ctrl1Set, CTRL1_DEV_RESET);",
            "            self.regs.wr(W::Ctrl1Set, CTRL1_DEV_RESET | 1);",
        ),
        "CTRL1_SET",
    );
    refused(
        &check_loader_reader(&reader, &trail.replace("BASE: u32 = 0x0090_F800;", "BASE: u32 = 0x0091_8000;")),
        "BASE",
    );
    refused(&check_loader_reader(&reader, &trail.replace("END <= 0x0091_0000", "END <= 0x0092_0000")), "assert!");
}

#[test]
fn the_loaders_first_stage_stays_within_4as_image_and_memory() {
    let link = repo("platform/g2-loader/firmware/link.x");
    let menu = repo("platform/g2-loader/firmware/menu.x");
    let loader = repo("tools/g2/install/src/loader.rs");
    let r = check_loader_layout(&link, &menu, &loader);
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_loader_layout(&link.replace("<= 9 * 2048", "<= 13 * 2048"), &menu, &loader), "9 * 2048");
    refused(&check_loader_layout(&link.replace("<= 0x0090f760,", "<= 0x00918000,"), &menu, &loader), "0x0090f760");
    refused(&check_loader_layout(&link.replace("<= 0x00907700,", "<= 0x00908000,"), &menu, &loader), "p1ld_start_end");
    refused(&check_loader_layout(&link, &menu, &loader.replace("    config::swap_fix(&mut b);", "")), "swap_fix");
    refused(&check_loader_layout(&link.replace("LENGTH = 0x8760", "LENGTH = 0x11000"), &menu, &loader), "MEMORY");
    refused(
        &check_loader_layout(&link, &menu, &loader.replace("MAX_PAGES: usize = 9;", "MAX_PAGES: usize = 32;")),
        "MAX_PAGES",
    );
    refused(&check_loader_layout(&link, &menu.replace("<= 0x8F000000", "<= 0x90000000"), &loader), "framebuffer");
    refused(
        &check_loader_layout(
            &link,
            &menu,
            &loader.replace("if elf.segments.iter().any(|s| has(&s.data, RAMTEST_MARKER))", "if false"),
        ),
        "RAM-TEST",
    );
}

#[test]
fn the_loaders_menu_writes_only_the_panels_allowed_registers() {
    let display = repo("platform/g2-loader/src/display.rs");
    let patch = repo(
        "tools/image/external/board/g2/linux/patches/0002-drm-panel-add-the-HP-Prime-G2-LCD-ILI9322-8-bit-seri.patch",
    );
    let r = check_loader_display(&display, &patch);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(display.contains(from), "{from}");
        check_loader_display(&display.replacen(from, to, 1), &patch)
    };
    refused(&swap("Write(0x0e, 128),", "Write(0x42, 1),"), "0x42");
    refused(&swap("Write(0x30, 0x0d)", "Write(0x07, 0x0d)"), "0x07");
    refused(&swap("0x16, 0x17, 0x30];", "0x16, 0x17, 0x30, 0x43];"), "kernel driver's list");
    refused(&swap("        if !allowed(reg) {\n            return false;\n        }\n", ""), "refusing");
    refused(
        &check_loader_display(&display, &patch.replace("\t0x30,\t/* display on/off", "\t0x31,\t/* display on/off")),
        "kernel driver's list",
    );
}

#[test]
fn the_sdp_probe_writes_only_its_reviewed_registers_and_sends_only_read_commands() {
    let src = repo("tools/g2/probe/probe.py");
    let r = check_probe_source(&src);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(src.contains(from), "{from}");
        check_probe_source(&src.replacen(from, to, 1))
    };
    // A program command, an erase, a second listing of READ0's cycles.
    refused(
        &swap("    0x00: (\"READ0\", 5),", "    0x00: (\"READ0\", 5),\n    0x80: (\"PROGRAM\", 5),"),
        "NAND_COMMANDS must be exactly",
    );
    refused(&swap("    0xFF: (\"RESET\", 0),", "    0x60: (\"ERASE\", 3),"), "NAND_COMMANDS must be exactly");
    refused(&swap("    0x00: (\"READ0\", 5),", "    0x00: (\"READ0\", 6),"), "NAND_COMMANDS must be exactly");
    refused(&swap("NAND_FORBIDDEN = (0x80, ", "NAND_FORBIDDEN = ("), "NAND_FORBIDDEN must list");
    // A new register (SRC_SCR, OCOTP, USB), wider bits, a changed rule, an entry hidden on one line.
    for line in [
        "    0x020D8000: (\"SRC_SCR\", \"rmw\", 0xFFFFFFFF),",
        "    0x021BC000: (\"OCOTP_CTRL\", \"field\", 0xFFFFFFFF),",
        "    0x02184140: (\"USB_USBCMD\", \"field\", 0xFFFFFFFF),",
    ] {
        refused(&swap("    0x020C4068:", &format!("{line}\n    0x020C4068:")), "WRITABLE differs");
    }
    refused(&swap("(\"CCM_CCGR0\", \"rmw\", 0x00000030)", "(\"CCM_CCGR0\", \"rmw\", 0xFFFFFFFF)"), "WRITABLE differs");
    refused(
        &swap("(\"GPMI_CTRL1_SET\", \"alias\", 0xFFFFFFF7)", "(\"GPMI_CTRL1_SET\", \"alias\", 0xFFFFFFFF)"),
        "WRITABLE differs",
    );
    refused(
        &swap("(\"GPMI_DATA\", \"nand\", 0x000000FF)", "(\"GPMI_DATA\", \"field\", 0x000000FF)"),
        "WRITABLE differs",
    );
    refused(
        &swap("    0x020C4068: (\"CCM_CCGR0\", \"rmw\", 0x00000030),", "    WRITABLE[0x020D8000] = 1"),
        "not one entry each",
    );
    // A second way to the device; the guard's checks removed.
    refused(
        &swap("    def flush(self):\n        pass", "    def flush(self):\n        self.dev.write(0, 32, 0)"),
        "must appear once",
    );
    refused(&swap("        if addr not in WRITABLE:", "        if False:"), "must appear once");
    refused(
        &swap("        if rule == \"ctrl1\" and value & CTRL1_DEV_RESET:", "        if False:"),
        "must appear once",
    );
    refused(
        &swap("        if self.stat_ok is None or self.stat_ok[0] != \"read\":", "        if False:"),
        "GPMI_DATA must",
    );
    refused(&swap("        self.check_cycle(ale, byte)\n", "\n"), "check_cycle");
}

/// The probe's own host tests (a simulated SoC and a fake uuu; no USB). Host only: there is no
/// ARM python3 under qemu-arm.
#[cfg(not(target_arch = "arm"))]
#[test]
fn the_sdp_probes_python_tests_pass() {
    let t = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/g2/probe/test_probe.py");
    let out = std::process::Command::new("python3").arg("-I").arg(&t).output().expect("python3");
    assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

#[test]
fn uboots_only_pmic_writes_are_ldo1_and_the_charger_mode() {
    let patch =
        repo("tools/image/external/board/g2/uboot/0001-board-hp-add-mx6ull_prime-the-HP-Prime-G2-RAM-boot-o.patch");
    let r = check_uboot_pmic(&patch);
    assert!(r.is_ok(), "{r:#?}");
    assert!(r.passed[0].contains("charge current to 500 mA, then its mode to charge"), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_uboot_pmic(&patch.replacen(from, to, 1))
    };
    refused(&swap("#define PF1550_LDO1_VOLT\t0x4c", "#define PF1550_LDO1_VOLT\t0x4f"), "PF1550_LDO1_VOLT");
    refused(&swap("#define PF1550_LDO1_VSEL_3V3\t0x1f", "#define PF1550_LDO1_VSEL_3V3\t0x1c"), "VSEL_3V3");
    refused(
        &swap("cset = pr1sme_pmic_set(dev, PF1550_LDO1_CTRL,", "cset = pr1sme_pmic_set(dev, 0x80,"),
        "another register",
    );
    refused(&swap("\tpr1sme_pmic();\n", "\tpr1sme_pmic();\n+\tdm_i2c_reg_write(dev, 0x82, 1);\n"), "dm_i2c_reg_write");
    refused(&swap("\tif (id != PF1550_ID) {", "\tif (0) {"), "device ID");
    refused(&swap("PF1550_I2C_BUS, PF1550_ADDR, 1, &dev", "1, 0x14, 1, &dev"), "another I2C chip");
    // The charger: only CHG_OPER's two mode bits, only to 2, only behind the voltage guard.
    refused(&swap("#define PF1550_CHG_OPER\t\t0x89", "#define PF1550_CHG_OPER\t\t0x8f"), "PF1550_CHG_OPER");
    refused(&swap("#define PF1550_CHG_OPER_MASK\t0x03", "#define PF1550_CHG_OPER_MASK\t0xff"), "CHG_OPER_MASK");
    refused(&swap("#define PF1550_CHG_OPER_BAT_ON\t0x02", "#define PF1550_CHG_OPER_BAT_ON\t0x03"), "BAT_ON");
    refused(&swap("#define PF1550_CHGCV_MAX\t0x2b", "#define PF1550_CHGCV_MAX\t0x37"), "CHGCV_MAX");
    refused(
        &swap(
            "set = pr1sme_pmic_set(dev, PF1550_CHG_OPER, PF1550_CHG_OPER_MASK,",
            "set = pr1sme_pmic_set(dev, PF1550_BATT_REG, PF1550_CHGCV_MASK,",
        ),
        "another register",
    );
    refused(&swap("PF1550_CHG_OPER_BAT_ON, &oper);", "0x03, &oper);"), "another register, field or value");
    refused(
        &swap("if (breg < 0 || (breg & PF1550_CHGCV_MASK) > PF1550_CHGCV_MAX) {", "if (breg < 0) {"),
        "charge-voltage guard",
    );
    refused(
        &swap(
            "above 4.20 V\\n\",\n+\t\t       breg & 0xff);\n+\t\treturn;",
            "above 4.20 V\\n\",\n+\t\t       breg & 0xff);\n+\t\t;",
        ),
        "charge-voltage guard",
    );
    refused(
        &swap("\tpr1sme_charger_on(dev);\n", "\tpr1sme_charger_on(dev);\n+\tpr1sme_charger_on(dev);\n"),
        "called once",
    );
    // The charge current: 500 mA in, 500 mA fast charge, never more, set before the mode.
    refused(&swap("#define PF1550_CHG_CC_500MA\t0x08", "#define PF1550_CHG_CC_500MA\t0x12"), "CHG_CC_500MA");
    refused(&swap("#define PF1550_VBUS_ILIM_500MA\t0x70", "#define PF1550_VBUS_ILIM_500MA\t0xa0"), "ILIM_500MA");
    refused(&swap("#define PF1550_CHG_CC_MASK\t0x1f", "#define PF1550_CHG_CC_MASK\t0xff"), "CHG_CC_MASK");
    refused(&swap("#define PF1550_CHG_CURR_CNFG\t0x8e", "#define PF1550_CHG_CURR_CNFG\t0x8f"), "CHG_CURR_CNFG");
    refused(&swap("PF1550_CHG_CC_500MA, &cc);", "0x12, &cc);"), "another register, field or value");
    refused(&swap("PF1550_VBUS_ILIM_500MA, &ilim);", "0xa0, &ilim);"), "another register, field or value");
    let mode = "\tset = pr1sme_pmic_set(dev, PF1550_CHG_OPER, PF1550_CHG_OPER_MASK,\n+\t\t\t      PF1550_CHG_OPER_BAT_ON, &oper);\n";
    assert!(patch.contains(mode), "the mode's write found");
    let moved = patch.replacen(mode, "", 1).replacen(
        "\tiset = pr1sme_pmic_set(",
        &format!("{mode}+\tiset = pr1sme_pmic_set("),
        1,
    );
    refused(&check_uboot_pmic(&moved), "turned on before its input limit and charge current");
    refused(
        &swap("\tpr1sme_pmic();\n", "\tpr1sme_pmic();\n+\tpr1sme_pmic_set(dev, 0x8f, 0x3f, 0x37, &x);\n"),
        "another register, field or value",
    );
}

// --- The HP restore kit (HP OS back from the backup: blocks 4..4095) ------------------------------

const HPRESTORE_PATCH: &str =
    "platform/nand/g2-write-window/linux/hprestore/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-4-4095-HP-restore-kit.patch";

#[test]
fn the_hprestore_tree_writes_blocks_4_to_4095_and_the_other_kits_refuse_it() {
    let good = check_dtb(&read("dtb-hprestore-good.dtb"), Dtb::LinuxHpRestore);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("blocks 4..4095 (0x80000..0x1fffffff)")), "{good:#?}");
    refused(&check_dtb(&read("dtb-hprestore-good.dtb"), Dtb::LinuxInstall), "must be reg = <0x0 0x80000>");
    refused(&check_dtb(&read("dtb-hprestore-good.dtb"), Dtb::LinuxRestore), "must be reg = <0x60000 0x20000>");
    refused(&check_dtb(&read("dtb-hprestore-good.dtb"), Dtb::LinuxBackup), "has 2 partitions");
    refused(&check_dtb(&read("dtb-hprestore-good.dtb"), Dtb::Linux), "is enabled");
    refused(&check_dtb(&read("dtb-install-good.dtb"), Dtb::LinuxHpRestore), "(blocks 4..4095)");
    refused(&check_dtb(&read("dtb-backup-good.dtb"), Dtb::LinuxHpRestore), "has 1 partitions");
    for (f, needle) in [
        ("dtb-hprestore-fcb.dtb", "(blocks 4..4095)"),
        ("dtb-hprestore-short.dtb", "(blocks 4..4095)"),
        ("dtb-hprestore-label.dtb", "must be labelled \"hp-restore\""),
        ("dtb-hprestore-ro.dtb", "the window is read-only"),
        ("dtb-install-three.dtb", "has 3 partitions"),
        ("dtb-install-whole.dtb", "(the whole chip) is not read-only"),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt"),
        ("dtb-pmic-okay.dtb", "PMIC node"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxHpRestore), needle);
    }
}

#[test]
fn the_hprestore_kernel_has_the_window_of_blocks_4_to_4095() {
    let good = text("kernel-hprestore-good.config");
    let r = check_kernel_config_of(&good, Kind::HpRestore);
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kernel_config_of(&good, Kind::Install), "CONFIG_PR1SME_NAND_WINDOW_FIRST=4 must be 0");
    refused(&check_kernel_config_of(&good, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=4 must be 3");
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    refused(
        &check_kernel_config_of(&text("kernel-install-good.config"), Kind::HpRestore),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=0 must be 4",
    );
    refused(
        &check_kernel_config_of(&good.replace("WINDOW_FIRST=4", "WINDOW_FIRST=3"), Kind::HpRestore),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=3 must be 4",
    );
    refused(
        &check_kernel_config_of(&good.replace("CONFIG_PR1SME_NAND_WRITE_WINDOW=y", "# none"), Kind::HpRestore),
        "PR1SME_NAND_WRITE_WINDOW",
    );
    refused(&check_kernel_config_of(&format!("{good}CONFIG_PR1SME_NAND_READONLY=y\n"), Kind::HpRestore), "READONLY");
    refused(&check_kernel_config_of(&format!("{good}CONFIG_MTD_UBI=y\n"), Kind::HpRestore), "MTD_UBI");
}

#[test]
fn the_hprestore_patch_changes_the_bounds_and_honours_bad_blocks_and_nothing_else() {
    let p = repo(HPRESTORE_PATCH);
    let r = check_nand_hprestore_patch(&p);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(p.contains(from), "{from}");
        check_nand_hprestore_patch(&p.replacen(from, to, 1))
    };
    refused(&swap("+\trange 4 4095\n+\tdefault 4\n", "+\trange 0 4095\n+\tdefault 0\n"), "adds");
    refused(
        &swap("+\t\t     PR1SME_NAND_WINDOW_FIRST >= 4) &&", "+\t\t     PR1SME_NAND_WINDOW_FIRST >= 0) &&"),
        "adds",
    );
    refused(&swap("+static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 4 &&", "+static_assert(1 ||"), "adds");
    refused(
        &check_nand_hprestore_patch(&format!(
            "{p}diff --git a/drivers/mtd/mtdcore.c b/drivers/mtd/mtdcore.c\n--- a/drivers/mtd/mtdcore.c\n+++ b/drivers/mtd/mtdcore.c\n@@ -1 +1 @@\n-x\n+y\n"
        )),
        "only drivers/mtd/Kconfig",
    );
    refused(&check_nand_hprestore_patch(&repo(INSTALL_PATCH)), "nand-hprestore-window.patch");
    refused(&check_nand_install_patch(&p), "nand-install-window.patch");
}

const HPRESTORE_INITTAB: &[u8] =
    b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n::respawn:/usr/sbin/pr1sme-hprestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n";

fn hprestore_rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = vec![
        ("bin/busybox", BUSYBOX),
        ("usr/sbin/pr1sme-hprestore", b"\x7fELF hprestore"),
        ("etc/inittab", HPRESTORE_INITTAB),
    ];
    files.extend_from_slice(IDLE_FILES);
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_hprestore_root_filesystem_has_one_nand_writer_the_restore_tool() {
    let r = check_hprestore_rootfs(&hprestore_rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in ["usr/sbin/nandwrite", "usr/sbin/flash_erase", "usr/sbin/mtd-hprestoretest", "usr/sbin/ubiformat"] {
        refused(&check_hprestore_rootfs(&hprestore_rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    for name in ["usr/sbin/pr1sme-nanddump", "usr/sbin/pr1sme-nandrestore", "usr/sbin/pr1sme-nandinstall"] {
        refused(&check_hprestore_rootfs(&hprestore_rootfs(&[(name, b"\x7fELF")])), "another kit's NAND program");
    }
    let c = cpio(&[("bin/busybox", BUSYBOX), ("etc/inittab", HPRESTORE_INITTAB)]);
    refused(&check_hprestore_rootfs(&c), "no /usr/sbin/pr1sme-hprestore");
    let twice = [HPRESTORE_INITTAB, INSTALL_INITTAB].concat();
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-hprestore", b"\x7fELF"), ("etc/inittab", &twice)]);
    refused(&check_hprestore_rootfs(&c), "more than once");
    // No other kit carries the restore tool.
    refused(&check_install_rootfs(&install_rootfs(&[("usr/sbin/pr1sme-hprestore", b"\x7fELF")])), "another kit's");
    refused(&check_restore_rootfs(&restore_rootfs(&[("usr/sbin/pr1sme-hprestore", b"\x7fELF")])), "pr1sme-hprestore");
    refused(&check_backup_rootfs(&rootfs(&[("usr/sbin/pr1sme-hprestore", b"\x7fELF")])), "pr1sme-hprestore");
}

/// A fake HP restore kit: the install fake kit with the HP restore tree, kernel and patches.
fn hprestore_kit(name: &str) -> PathBuf {
    let dir = install_kit(name);
    fs::remove_file(dir.join(INSTALL_DTB)).unwrap();
    fs::remove_file(dir.join("nand-install-window.patch")).unwrap();
    fs::write(dir.join(HPRESTORE_DTB), read("dtb-hprestore-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-hprestore-good.config")).unwrap();
    fs::write(dir.join("nand-hprestore-window.patch"), repo(HPRESTORE_PATCH)).unwrap();
    fs::write(dir.join("ramboot.uu"), repo("tools/g2/restore/ramboot-hp.uu")).unwrap();
    dir
}

#[test]
fn a_good_hprestore_kit_passes_and_its_parts_are_each_required() {
    let dir = hprestore_kit("hprestore-good");
    assert_eq!(kit_kind(&dir), Kind::HpRestore);
    let r = check_kit_with(&dir, Some(&hprestore_rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kit_with(&dir, None), "must be checked");
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "no /usr/sbin/pr1sme-hprestore");
    fs::write(dir.join(HPRESTORE_DTB), read("dtb-hprestore-fcb.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "blocks 4..4095");
    fs::write(dir.join(HPRESTORE_DTB), read("dtb-hprestore-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "must be 4");
    fs::write(dir.join("linux.config"), read("kernel-hprestore-good.config")).unwrap();
    fs::remove_file(dir.join("nand-hprestore-window.patch")).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "nand-hprestore-window.patch: cannot read");
    fs::write(dir.join("nand-hprestore-window.patch"), repo(INSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "nand-hprestore-window.patch");
    fs::write(dir.join("nand-hprestore-window.patch"), repo(HPRESTORE_PATCH)).unwrap();
    fs::write(dir.join(INSTALL_DTB), read("dtb-install-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_file(dir.join(INSTALL_DTB)).unwrap();
    let uu = repo("tools/g2/restore/ramboot-hp.uu").replace(HPRESTORE_DTB, INSTALL_DTB);
    fs::write(dir.join("ramboot.uu"), uu).unwrap();
    refused(&check_kit_with(&dir, Some(&hprestore_rootfs(&[]))), "which is not a kit image");
    fs::remove_dir_all(dir).unwrap();
    // The other kits refuse its parts.
    let dir = install_kit("install-with-hprestore-parts");
    fs::write(dir.join("nand-hprestore-window.patch"), repo(HPRESTORE_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_dir_all(dir).unwrap();
    let dir = backup_kit("backup-with-hprestore-parts");
    fs::write(dir.join("nand-hprestore-window.patch"), repo(HPRESTORE_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "does not write the NAND");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's HP restore sources follow the rules: the tree, the kernel fragment, the
/// defconfig, the script, init, the restore tool's MTD code and window.
#[test]
fn the_repository_hprestore_sources_follow_the_rules() {
    let dts = repo("platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-hprestore.dts");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2-backup.dts\""), "the backup kit's tree, unchanged");
    assert!(dts.contains(
        "\t\tpartition-hp@80000 {\n\t\t\tlabel = \"hp-restore\";\n\t\t\treg = <0x80000 0x1ff80000>;\n\t\t};\n"
    ));
    assert!(!dts.contains("\t\tpartition@"), "never the whole chip's node name");
    let frag = repo("tools/image/external/board/g2-hprestore/linux/linux.fragment");
    let cfg = parse_config(&frag);
    for (sym, v) in HPRESTORE_WINDOW_VALUES {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some(*v), "{sym}");
    }
    assert_eq!(cfg.get("PR1SME_NAND_WRITE_WINDOW").map(String::as_str), Some("y"));
    for k in cfg.keys().filter(|k| k.starts_with("MTD") && cfg[*k] == "y") {
        assert!(BACKUP_MTD_ALLOWED.contains(&k.as_str()), "{k}");
    }
    let def = repo("tools/image/external/configs/pr1sme_g2_hprestore_defconfig");
    assert!(def.contains("g2-write-window/linux/patches $(BR2_EXTERNAL_PRISME_PATH)/../../../platform/nand/g2-write-window/linux/hprestore\""));
    assert!(!def.contains("g2-write-window/linux/install"));
    for other in ["pr1sme_g2_install_defconfig", "pr1sme_g2_restore_defconfig", "pr1sme_g2_defconfig"] {
        assert!(!repo(&format!("tools/image/external/configs/{other}")).contains("linux/hprestore"), "{other}");
    }
    let (r, cmds) = parse_uuu(&repo("tools/g2/restore/ramboot-hp.uu"));
    assert!(r.is_ok(), "{r:#?}");
    let (_, normal) = parse_uuu(&real_script());
    let swapped: Vec<Sdp> = normal
        .into_iter()
        .map(|c| match c {
            Sdp::Write(f, a) if f == LINUX_DTB => Sdp::Write(HPRESTORE_DTB.into(), a),
            c => c,
        })
        .collect();
    assert_eq!(cmds, swapped, "the same RAM loads as the RAM-boot kit's, but the tree");
    let inittab = repo("tools/image/external/board/g2-hprestore/rootfs-overlay/etc/inittab");
    assert!(inittab.lines().any(|l| l == "::respawn:/usr/sbin/pr1sme-hprestore serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1"));
    assert!(!inittab.contains("pr1sme-nand"));
    let window = repo("tools/recovery/g2-hprestore/src/window.rs");
    assert!(
        window.contains("pub const WINDOW_FIRST: u32 = 4;") && window.contains("pub const WINDOW_LAST: u32 = 4095;")
    );
    assert!(window.contains(&format!("pub const WINDOW_LABEL: &str = \"{HPRESTORE_LABEL}\";")));
    let src = repo("tools/recovery/g2-hprestore/src/mtd.rs");
    let r = check_hprestore_source(&src);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(src.contains(from), "{from}");
        check_hprestore_source(&src.replacen(from, to, 1))
    };
    refused(
        &swap("ioctl(self.ro.as_raw_fd(), MEMREAD, &mut req)", "ioctl(self.rw.as_raw_fd(), MEMREAD, &mut req)"),
        "read-only device",
    );
    refused(
        &swap(
            "if !block_in_window(block) {\n            return Err(libc::EROFS);",
            "if false {\n            return Err(libc::EROFS);",
        ),
        "MEMERASE is not in erase_block()",
    );
    refused(&swap("if u64::from(wi.size) != want_size", "if false"), "blocks 4..4095");
    refused(&swap("if label != WINDOW_LABEL {", "if false {"), "label");
    refused(&swap("if !in_window(&self.geo, page)\n", "if false\n"), "reads only inside the window");
    refused(
        &swap(
            "ioctl(self.ro.as_raw_fd(), MEMGETBADBLOCK, &mut ofs)",
            "ioctl(self.rw.as_raw_fd(), MEMSETBADBLOCK, &mut ofs)",
        ),
        "MEMSETBADBLOCK",
    );
    // The QEMU test image is never a kit.
    let test = repo("tools/g2/restore/tests/qemu-hp/nandhprestore.fragment") + &frag;
    refused(
        &check_kernel_config_of(&format!("CONFIG_ARM=y\nCONFIG_SOC_IMX6UL=y\n{test}"), Kind::HpRestore),
        "MTD_NAND_NANDSIM",
    );
}

// --- The Pr1sme install kit (Pr1sme alone in the NAND: blocks 12..4095) ------------------------------

const OSINSTALL_PATCH: &str =
    "platform/nand/g2-write-window/linux/osinstall/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-12-4095-Pr1sme-install-kit.patch";

#[test]
fn the_osinstall_tree_writes_blocks_12_to_4095_and_the_other_kits_refuse_it() {
    let good = check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::LinuxOsInstall);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("blocks 12..4095 (0x180000..0x1fffffff)")), "{good:#?}");
    refused(&check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::LinuxInstall), "must be reg = <0x0 0x80000>");
    refused(&check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::LinuxRestore), "must be reg = <0x60000 0x20000>");
    refused(&check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::LinuxBackup), "has 2 partitions");
    refused(&check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::Linux), "is enabled");
    refused(&check_dtb(&read("dtb-osinstall-good.dtb"), Dtb::LinuxHpRestore), "(blocks 4..4095)");
    refused(&check_dtb(&read("dtb-install-good.dtb"), Dtb::LinuxOsInstall), "(blocks 12..4095)");
    refused(&check_dtb(&read("dtb-backup-good.dtb"), Dtb::LinuxOsInstall), "has 1 partitions");
    for (f, needle) in [
        ("dtb-osinstall-hp.dtb", "(blocks 12..4095)"),
        ("dtb-hprestore-good.dtb", "(blocks 12..4095)"),
        ("dtb-osinstall-label.dtb", "must be labelled \"pr1sme-os\""),
        ("dtb-osinstall-ro.dtb", "the window is read-only"),
        ("dtb-install-three.dtb", "has 3 partitions"),
        ("dtb-install-whole.dtb", "(the whole chip) is not read-only"),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt"),
        ("dtb-pmic-okay.dtb", "PMIC node"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxOsInstall), needle);
    }
}

#[test]
fn the_osinstall_kernel_has_the_window_of_blocks_12_to_4095() {
    let good = text("kernel-osinstall-good.config");
    let r = check_kernel_config_of(&good, Kind::OsInstall);
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kernel_config_of(&good, Kind::Install), "CONFIG_PR1SME_NAND_WINDOW_FIRST=12 must be 0");
    refused(&check_kernel_config_of(&good, Kind::HpRestore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=12 must be 4");
    refused(&check_kernel_config_of(&good, Kind::Restore), "CONFIG_PR1SME_NAND_WINDOW_FIRST=12 must be 3");
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is forbidden");
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    refused(
        &check_kernel_config_of(&text("kernel-install-good.config"), Kind::OsInstall),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=0 must be 12",
    );
    refused(
        &check_kernel_config_of(&good.replace("WINDOW_FIRST=12", "WINDOW_FIRST=11"), Kind::OsInstall),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=11 must be 12",
    );
    refused(
        &check_kernel_config_of(&good.replace("CONFIG_PR1SME_NAND_WRITE_WINDOW=y", "# none"), Kind::OsInstall),
        "PR1SME_NAND_WRITE_WINDOW",
    );
    refused(&check_kernel_config_of(&format!("{good}CONFIG_PR1SME_NAND_READONLY=y\n"), Kind::OsInstall), "READONLY");
    refused(&check_kernel_config_of(&format!("{good}CONFIG_MTD_UBI=y\n"), Kind::OsInstall), "MTD_UBI");
}

#[test]
fn the_osinstall_patch_changes_the_bounds_and_honours_bad_blocks_and_nothing_else() {
    let p = repo(OSINSTALL_PATCH);
    let r = check_nand_osinstall_patch(&p);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(p.contains(from), "{from}");
        check_nand_osinstall_patch(&p.replacen(from, to, 1))
    };
    refused(&swap("+\trange 12 4095\n+\tdefault 12\n", "+\trange 4 4095\n+\tdefault 4\n"), "adds");
    refused(
        &swap("+\t\t     PR1SME_NAND_WINDOW_FIRST >= 4) &&", "+\t\t     PR1SME_NAND_WINDOW_FIRST >= 0) &&"),
        "adds",
    );
    refused(&swap("+static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 12 &&", "+static_assert(1 ||"), "adds");
    refused(
        &check_nand_osinstall_patch(&format!(
            "{p}diff --git a/drivers/mtd/mtdcore.c b/drivers/mtd/mtdcore.c\n--- a/drivers/mtd/mtdcore.c\n+++ b/drivers/mtd/mtdcore.c\n@@ -1 +1 @@\n-x\n+y\n"
        )),
        "only drivers/mtd/Kconfig",
    );
    refused(&check_nand_osinstall_patch(&repo(HPRESTORE_PATCH)), "nand-osinstall-window.patch");
    refused(&check_nand_hprestore_patch(&p), "nand-hprestore-window.patch");
}

const OSINSTALL_INITTAB: &[u8] =
    b"::sysinit:/bin/touch /run/pr1sme-idle-inhibit\n::respawn:/usr/sbin/pr1sme-osinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1\n";

fn osinstall_rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = vec![
        ("bin/busybox", BUSYBOX),
        ("usr/sbin/pr1sme-osinstall", b"\x7fELF osinstall"),
        ("etc/inittab", OSINSTALL_INITTAB),
    ];
    files.extend_from_slice(IDLE_FILES);
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_osinstall_root_filesystem_has_one_nand_writer_the_install_tool() {
    let r = check_osinstall_rootfs(&osinstall_rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in ["usr/sbin/nandwrite", "usr/sbin/flash_erase", "usr/sbin/mtd-osinstalltest", "usr/sbin/ubiformat"] {
        refused(&check_osinstall_rootfs(&osinstall_rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    for name in ["usr/sbin/pr1sme-nanddump", "usr/sbin/pr1sme-nandrestore", "usr/sbin/pr1sme-hprestore"] {
        refused(&check_osinstall_rootfs(&osinstall_rootfs(&[(name, b"\x7fELF")])), "another kit's NAND program");
    }
    let c = cpio(&[("bin/busybox", BUSYBOX), ("etc/inittab", OSINSTALL_INITTAB)]);
    refused(&check_osinstall_rootfs(&c), "no /usr/sbin/pr1sme-osinstall");
    let twice = [OSINSTALL_INITTAB, INSTALL_INITTAB].concat();
    let c = cpio(&[("bin/busybox", BUSYBOX), ("usr/sbin/pr1sme-osinstall", b"\x7fELF"), ("etc/inittab", &twice)]);
    refused(&check_osinstall_rootfs(&c), "more than once");
    // No other kit carries the restore tool.
    refused(&check_install_rootfs(&install_rootfs(&[("usr/sbin/pr1sme-osinstall", b"\x7fELF")])), "another kit's");
    refused(&check_hprestore_rootfs(&hprestore_rootfs(&[("usr/sbin/pr1sme-osinstall", b"\x7fELF")])), "another kit's");
    refused(&check_restore_rootfs(&restore_rootfs(&[("usr/sbin/pr1sme-osinstall", b"\x7fELF")])), "pr1sme-osinstall");
    refused(&check_backup_rootfs(&rootfs(&[("usr/sbin/pr1sme-osinstall", b"\x7fELF")])), "pr1sme-osinstall");
}

/// A fake Pr1sme install kit: the HP restore fake kit with the Pr1sme install tree, kernel, patch.
fn osinstall_kit(name: &str) -> PathBuf {
    let dir = hprestore_kit(name);
    fs::remove_file(dir.join(HPRESTORE_DTB)).unwrap();
    fs::remove_file(dir.join("nand-hprestore-window.patch")).unwrap();
    fs::write(dir.join(OSINSTALL_DTB), read("dtb-osinstall-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-osinstall-good.config")).unwrap();
    fs::write(dir.join("nand-osinstall-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    fs::write(dir.join("ramboot.uu"), repo("tools/g2/osinstall/ramboot-os.uu")).unwrap();
    dir
}

#[test]
fn a_good_osinstall_kit_passes_and_its_parts_are_each_required() {
    let dir = osinstall_kit("osinstall-good");
    assert_eq!(kit_kind(&dir), Kind::OsInstall);
    let r = check_kit_with(&dir, Some(&osinstall_rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    refused(&check_kit_with(&dir, None), "must be checked");
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "no /usr/sbin/pr1sme-osinstall");
    fs::write(dir.join(OSINSTALL_DTB), read("dtb-osinstall-hp.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "blocks 12..4095");
    fs::write(dir.join(OSINSTALL_DTB), read("dtb-osinstall-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-install-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "must be 12");
    fs::write(dir.join("linux.config"), read("kernel-osinstall-good.config")).unwrap();
    fs::remove_file(dir.join("nand-osinstall-window.patch")).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "nand-osinstall-window.patch: cannot read");
    fs::write(dir.join("nand-osinstall-window.patch"), repo(INSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "nand-osinstall-window.patch");
    fs::write(dir.join("nand-osinstall-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    fs::write(dir.join(INSTALL_DTB), read("dtb-install-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_file(dir.join(INSTALL_DTB)).unwrap();
    let uu = repo("tools/g2/osinstall/ramboot-os.uu").replace(OSINSTALL_DTB, INSTALL_DTB);
    fs::write(dir.join("ramboot.uu"), uu).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "which is not a kit image");
    fs::remove_dir_all(dir).unwrap();
    // The other kits refuse its parts.
    let dir = install_kit("install-with-osinstall-parts");
    fs::write(dir.join("nand-osinstall-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&install_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_dir_all(dir).unwrap();
    let dir = backup_kit("backup-with-osinstall-parts");
    fs::write(dir.join("nand-osinstall-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "does not write the NAND");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's HP restore sources follow the rules: the tree, the kernel fragment, the
/// defconfig, the script, init, the restore tool's MTD code and window.
#[test]
fn the_repository_osinstall_sources_follow_the_rules() {
    let dts = repo("platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-osinstall.dts");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2-backup.dts\""), "the backup kit's tree, unchanged");
    assert!(dts.contains(
        "\t\tpartition-os@180000 {\n\t\t\tlabel = \"pr1sme-os\";\n\t\t\treg = <0x180000 0x1fe80000>;\n\t\t};\n"
    ));
    assert!(!dts.contains("\t\tpartition@"), "never the whole chip's node name");
    let frag = repo("tools/image/external/board/g2-osinstall/linux/linux.fragment");
    let cfg = parse_config(&frag);
    for (sym, v) in OSINSTALL_WINDOW_VALUES {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some(*v), "{sym}");
    }
    assert_eq!(cfg.get("PR1SME_NAND_WRITE_WINDOW").map(String::as_str), Some("y"));
    for k in cfg.keys().filter(|k| k.starts_with("MTD") && cfg[*k] == "y") {
        assert!(BACKUP_MTD_ALLOWED.contains(&k.as_str()), "{k}");
    }
    let def = repo("tools/image/external/configs/pr1sme_g2_osinstall_defconfig");
    assert!(def.contains("g2-write-window/linux/patches $(BR2_EXTERNAL_PRISME_PATH)/../../../platform/nand/g2-write-window/linux/osinstall\""));
    assert!(!def.contains("g2-write-window/linux/hprestore"));
    for other in ["pr1sme_g2_install_defconfig", "pr1sme_g2_hprestore_defconfig", "pr1sme_g2_defconfig"] {
        assert!(!repo(&format!("tools/image/external/configs/{other}")).contains("linux/osinstall"), "{other}");
    }
    let (r, cmds) = parse_uuu(&repo("tools/g2/osinstall/ramboot-os.uu"));
    assert!(r.is_ok(), "{r:#?}");
    let (_, normal) = parse_uuu(&real_script());
    let swapped: Vec<Sdp> = normal
        .into_iter()
        .map(|c| match c {
            Sdp::Write(f, a) if f == LINUX_DTB => Sdp::Write(OSINSTALL_DTB.into(), a),
            c => c,
        })
        .collect();
    assert_eq!(cmds, swapped, "the same RAM loads as the RAM-boot kit's, but the tree");
    let inittab = repo("tools/image/external/board/g2-osinstall/rootfs-overlay/etc/inittab");
    assert!(inittab.lines().any(|l| l == "::respawn:/usr/sbin/pr1sme-osinstall serve /dev/ttyGS1 /dev/mtd0 /dev/mtd1"));
    assert!(!inittab.contains("pr1sme-nand"));
    let window = repo("tools/recovery/g2-osinstall/src/window.rs");
    assert!(
        window.contains("pub const WINDOW_FIRST: u32 = 12;") && window.contains("pub const WINDOW_LAST: u32 = 4095;")
    );
    assert!(window.contains(&format!("pub const WINDOW_LABEL: &str = \"{OSINSTALL_LABEL}\";")));
    let src = repo("tools/recovery/g2-osinstall/src/mtd.rs");
    let r = check_osinstall_source(&src);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(src.contains(from), "{from}");
        check_osinstall_source(&src.replacen(from, to, 1))
    };
    refused(
        &swap("ioctl(self.ro.as_raw_fd(), MEMREAD, &mut req)", "ioctl(self.rw.as_raw_fd(), MEMREAD, &mut req)"),
        "read-only device",
    );
    refused(
        &swap(
            "if !block_in_window(block) {\n            return Err(libc::EROFS);",
            "if false {\n            return Err(libc::EROFS);",
        ),
        "MEMERASE is not in erase_block()",
    );
    refused(&swap("if u64::from(wi.size) != want_size", "if false"), "blocks 12..4095");
    refused(&swap("if label != WINDOW_LABEL {", "if false {"), "label");
    refused(&swap("if !in_window(&self.geo, page)\n", "if false\n"), "reads only inside the window");
    refused(
        &swap(
            "ioctl(self.ro.as_raw_fd(), MEMGETBADBLOCK, &mut ofs)",
            "ioctl(self.rw.as_raw_fd(), MEMSETBADBLOCK, &mut ofs)",
        ),
        "MEMSETBADBLOCK",
    );
    // The QEMU test image is never a kit.
    let test = repo("tools/g2/osinstall/tests/qemu/nandosinstall.fragment") + &frag;
    refused(
        &check_kernel_config_of(&format!("CONFIG_ARM=y\nCONFIG_SOC_IMX6UL=y\n{test}"), Kind::OsInstall),
        "MTD_NAND_NANDSIM",
    );
}

/// Every NAND kit (backup, restore, install, HP restore, Pr1sme install) is refused with the
/// idle power-off on: a G2 powered off after 15 idle minutes in the middle of a Pr1sme install.
#[test]
fn a_nand_kit_with_the_idle_power_off_on_is_refused() {
    type Check = fn(&[u8]) -> Report;
    type Build = fn(&[(&str, &[u8])]) -> Vec<u8>;
    let kits: [(&str, Check, Build); 5] = [
        ("backup", check_backup_rootfs, rootfs),
        ("restore", check_restore_rootfs, restore_rootfs),
        ("install", check_install_rootfs, install_rootfs),
        ("hprestore", check_hprestore_rootfs, hprestore_rootfs),
        ("osinstall", check_osinstall_rootfs, osinstall_rootfs),
    ];
    // Each builder puts IDLE_FILES first; a file is found by its first entry, so a test
    // replaces one by rebuilding the cpio without it.
    let without = |build: Build, drop: &str, add: &[(&str, &[u8])]| -> Vec<u8> {
        let all = parse_cpio(&build(&[])).unwrap();
        let mut files: Vec<(&str, &[u8])> =
            all.iter().filter(|(n, _)| n != drop).map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        files.extend_from_slice(add);
        cpio(&files)
    };
    for (kit, check, build) in kits {
        let r = check(&build(&[]));
        assert!(r.is_ok(), "{kit}: {r:#?}");
        assert!(r.passed.iter().any(|p| p.contains("no idle power-off")), "{kit}: {r:#?}");
        let defaults = "etc/default/pr1sme-kit";
        refused(&check(&without(build, defaults, &[])), "no /etc/default/pr1sme-kit");
        for (bad, why) in [
            (b"export PRISME_IDLE_OFF=15\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n".as_slice(), "must be 0"),
            (b"export PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n", "does not set PRISME_IDLE_OFF=0"),
            (b"# PRISME_IDLE_OFF=0\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n", "does not set"),
            // The last word wins, as in the shell.
            (b"PRISME_IDLE_OFF=0\nexport PRISME_IDLE_OFF=1\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n", "=1"),
            // A default the kernel command line could override: not a constant.
            (
                b"export PRISME_IDLE_OFF=${PRISME_IDLE_OFF:-0}\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n",
                "not a constant",
            ),
            (
                b"export PRISME_IDLE_OFF=0\nunset PRISME_IDLE_OFF\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n",
                "other than by a plain assignment",
            ),
            (b"export PRISME_IDLE_OFF=0\n", "PRISME_IDLE_INHIBIT is None"),
            (b"export PRISME_IDLE_OFF=0\nexport PRISME_IDLE_INHIBIT=none\n", "must be /run/pr1sme-idle-inhibit"),
        ] {
            refused(&check(&without(build, defaults, &[(defaults, bad)])), why);
        }
        // Another variable that starts with the same name is not the setting.
        let cmd = b"export PRISME_IDLE_OFF_CMD=true\nexport PRISME_IDLE_OFF=0\nexport PRISME_IDLE_INHIBIT=/run/pr1sme-idle-inhibit\n";
        assert!(check(&without(build, defaults, &[(defaults, cmd.as_slice())])).is_ok(), "{kit}: _CMD");
        // Quotes are fine.
        let quoted = b"export PRISME_IDLE_OFF=\"0\"\nPRISME_IDLE_INHIBIT='/run/pr1sme-idle-inhibit'\n".as_slice();
        assert!(check(&without(build, defaults, &[(defaults, quoted)])).is_ok(), "{kit}: quoted");
        let session = "usr/sbin/pr1sme-session";
        refused(&check(&without(build, session, &[])), "does not read /etc/default/pr1sme-kit");
        let before = b". /etc/default/pr1sme-kit\n. /etc/default/pr1sme\n".as_slice();
        refused(&check(&without(build, session, &[(session, before)])), "before the board's defaults");
        let after = b". /etc/default/pr1sme\n. /etc/default/pr1sme-kit\nexport PRISME_IDLE_OFF=15\n".as_slice();
        refused(&check(&without(build, session, &[(session, after)])), "changes PRISME_IDLE_* after");
        let commented = b". /etc/default/pr1sme\n# . /etc/default/pr1sme-kit\n".as_slice();
        refused(&check(&without(build, session, &[(session, commented)])), "does not read");
        // The inhibit file: created by inittab, not in a comment.
        let all = parse_cpio(&build(&[])).unwrap();
        let tab = String::from_utf8(all.iter().find(|(n, _)| n == "etc/inittab").unwrap().1.clone()).unwrap();
        let off = tab.replace("::sysinit:/bin/touch", "#::sysinit:/bin/touch");
        refused(&check(&without(build, "etc/inittab", &[("etc/inittab", off.as_bytes())])), "does not create");
    }
}

/// The shipped image: each NAND kit's overlay has the settings and the inittab line, the common
/// session reads them last, and the RAM-boot kit (board/g2) keeps its idle power-off.
#[test]
fn the_shipped_nand_kits_have_no_idle_power_off() {
    let board = "tools/image/external/board";
    let session = repo(&format!("{board}/common/rootfs-overlay/usr/sbin/pr1sme-session"));
    for kit in ["g2-backup", "g2-restore", "g2-install", "g2-hprestore", "g2-osinstall"] {
        let defaults = repo(&format!("{board}/{kit}/rootfs-overlay/etc/default/pr1sme-kit"));
        let inittab = repo(&format!("{board}/{kit}/rootfs-overlay/etc/inittab"));
        let files: Vec<(String, Vec<u8>)> = vec![
            ("etc/default/pr1sme-kit".into(), defaults.into_bytes()),
            ("usr/sbin/pr1sme-session".into(), session.clone().into_bytes()),
            ("etc/inittab".into(), inittab.into_bytes()),
        ];
        let mut r = Report::default();
        check_no_idle_poweroff(&mut r, kit, &files);
        assert!(r.is_ok(), "{kit}: {r:#?}");
    }
    let ramboot = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(board).join("g2/rootfs-overlay/etc");
    assert!(!ramboot.join("default/pr1sme-kit").exists(), "the RAM-boot kit keeps its idle power-off");
    assert!(!repo(&format!("{board}/g2/rootfs-overlay/etc/inittab")).contains("pr1sme-idle-inhibit"));
    assert!(!repo(&format!("{board}/g2/rootfs-overlay/etc/default/pr1sme")).contains("PRISME_IDLE"));
}

// --- The G2 kit with Pr1sme's storage (blocks 512..4095, install-design section 10.5) --------------

const STORAGE_PATCH: &str =
    "platform/nand/g2-write-window/linux/storage/0001-mtd-PR1SME_NAND_WRITE_WINDOW-blocks-512-4095-Pr1sme-storage.patch";

#[test]
fn the_storage_tree_has_one_partition_blocks_512_to_4095_and_the_ram_boot_none() {
    let good = check_dtb(&read("dtb-storage-good.dtb"), Dtb::LinuxStorage);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("blocks 512..4095 (0x4000000..0x1fffffff)")), "{good:#?}");
    // The RAM boot's rules refuse it: no NAND on a RAM boot, ever.
    refused(&check_dtb(&read("dtb-storage-good.dtb"), Dtb::Linux), "is enabled");
    refused(&check_dtb(&read("dtb-storage-good.dtb"), Dtb::UBoot), "is enabled");
    // The NAND kits' rules refuse it, and it refuses theirs.
    refused(&check_dtb(&read("dtb-storage-good.dtb"), Dtb::LinuxOsInstall), "has 1 partitions");
    refused(&check_dtb(&read("dtb-storage-good.dtb"), Dtb::LinuxBackup), "is not read-only");
    for (f, needle) in [
        ("dtb-good.dtb", "is disabled"),
        ("dtb-storage-ro.dtb", "the storage is read-only"),
        ("dtb-storage-wide.dtb", "(blocks 512..4095)"),
        ("dtb-storage-label.dtb", "must be labelled \"pr1sme-data\""),
        ("dtb-storage-whole.dtb", "has 2 partitions"),
        ("dtb-osinstall-good.dtb", "has 2 partitions"),
        ("dtb-hprestore-good.dtb", "has 2 partitions"),
        ("dtb-backup-good.dtb", "(blocks 512..4095)"),
        ("dtb-backup-bbt.dtb", "nand-on-flash-bbt"),
        ("dtb-pmic-okay.dtb", "PMIC node"),
        ("dtb-ocotp-okay.dtb", "fuse controller (OCOTP)"),
    ] {
        refused(&check_dtb(&read(f), Dtb::LinuxStorage), needle);
    }
}

#[test]
fn the_storage_kernel_has_the_window_of_blocks_512_to_4095_ubi_and_nothing_else() {
    let good = text("kernel-storage-good.config");
    let r = check_kernel_config_of(&good, Kind::Storage);
    assert!(r.is_ok(), "{r:#?}");
    // The RAM-boot kit's rules (no storage tree) still refuse any MTD; the NAND kits refuse UBI.
    refused(&check_kernel_config(&good), "CONFIG_MTD=y is forbidden");
    refused(&check_kernel_config_of(&good, Kind::OsInstall), "CONFIG_PR1SME_NAND_WINDOW_FIRST=512 must be 12");
    refused(&check_kernel_config_of(&good, Kind::OsInstall), "CONFIG_MTD_UBI=y is forbidden");
    refused(&check_kernel_config_of(&good, Kind::HpRestore), "CONFIG_UBIFS_FS=y is forbidden");
    refused(&check_kernel_config_of(&good, Kind::Backup), "CONFIG_MTD_UBI=y is forbidden");
    // The NAND kits' kernels are not the G2 kit's.
    refused(
        &check_kernel_config_of(&text("kernel-osinstall-good.config"), Kind::Storage),
        "CONFIG_PR1SME_NAND_WINDOW_FIRST=12 must be 512",
    );
    refused(&check_kernel_config_of(&text("kernel-good.config"), Kind::Storage), "CONFIG_MTD=y is required");
    let with = |extra: &str| check_kernel_config_of(&format!("{good}{extra}\n"), Kind::Storage);
    let swap = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        check_kernel_config_of(&good.replace(from, to), Kind::Storage)
    };
    refused(&swap("WINDOW_FIRST=512", "WINDOW_FIRST=77"), "CONFIG_PR1SME_NAND_WINDOW_FIRST=77 must be 512");
    refused(&swap("WINDOW_FIRST=512", "WINDOW_FIRST=0"), "must be 512");
    refused(&swap("CONFIG_PR1SME_NAND_WRITE_WINDOW=y", "# none"), "CONFIG_PR1SME_NAND_WRITE_WINDOW=y is required");
    refused(&swap("CONFIG_UBIFS_FS=y", "# none"), "CONFIG_UBIFS_FS=y is required");
    for (extra, needle) in [
        ("CONFIG_PR1SME_NAND_READONLY=y", "READONLY"),
        ("CONFIG_MTD_UBI_FASTMAP=y", "MTD_UBI_FASTMAP"),
        ("CONFIG_MTD_UBI_BLOCK=y", "MTD_UBI_BLOCK"),
        ("CONFIG_MTD_UBI_GLUEBI=y", "MTD_UBI_GLUEBI"),
        ("CONFIG_MTD_BLOCK=y", "CONFIG_MTD_BLOCK=y"),
        ("CONFIG_MTD_CMDLINE_PARTS=y", "MTD_CMDLINE_PARTS"),
        ("CONFIG_MTD_PARTITIONED_MASTER=y", "MTD_PARTITIONED_MASTER"),
        ("CONFIG_MTD_NAND_NANDSIM=y", "MTD_NAND_NANDSIM"),
        ("CONFIG_MTD_TESTS=y", "MTD_TESTS"),
        ("CONFIG_JFFS2_FS=y", "JFFS2_FS"),
        ("CONFIG_OF_OVERLAY=y", "OF_OVERLAY"),
        ("CONFIG_MTD_SPI_NOR=y", "MTD_SPI_NOR"),
        ("CONFIG_NVMEM_IMX_OCOTP=y", "NVMEM_IMX_OCOTP"),
        ("CONFIG_MODULES=y", "CONFIG_MODULES=y"),
    ] {
        refused(&with(extra), needle);
    }
}

#[test]
fn the_storage_patch_changes_the_bounds_and_allows_ubis_writes_in_the_window_only() {
    let p = repo(STORAGE_PATCH);
    let r = check_nand_storage_patch(&p);
    assert!(r.is_ok(), "{r:#?}");
    // On top of the window patch, whose own rules still hold.
    assert!(check_nand_window_patch(&repo(WINDOW_PATCH)).is_ok());
    let swap = |from: &str, to: &str| {
        assert!(p.contains(from), "{from}");
        check_nand_storage_patch(&p.replacen(from, to, 1))
    };
    refused(&swap("+\trange 512 4095\n+\tdefault 512\n", "+\trange 77 4095\n+\tdefault 77\n"), "adds");
    refused(&swap("+static_assert(CONFIG_PR1SME_NAND_WINDOW_FIRST == 512 &&", "+static_assert(1 ||"), "adds");
    // A raw write allowed again, a window test dropped, a bad block erased: refused.
    refused(&swap("(ops->mode != MTD_OPS_PLACE_OOB || !ops->datbuf || ops->oobbuf ||", "(!ops->datbuf ||"), "adds");
    refused(&swap("+\t    !pr1sme_nand_window_ok(mtd, ofs, 1))\n", "+\t    0)\n"), "adds");
    refused(
        &swap("+\t\t     PR1SME_NAND_WINDOW_FIRST >= 4) &&", "+\t\t     PR1SME_NAND_WINDOW_FIRST >= 0) &&"),
        "adds",
    );
    refused(
        &check_nand_storage_patch(&format!(
            "{p}diff --git a/drivers/mtd/nand/raw/internals.h b/drivers/mtd/nand/raw/internals.h\n--- a/drivers/mtd/nand/raw/internals.h\n+++ b/drivers/mtd/nand/raw/internals.h\n@@ -1 +1 @@\n-x\n+y\n"
        )),
        "only [",
    );
    refused(&check_nand_storage_patch(&repo(OSINSTALL_PATCH)), "nand-storage-window.patch");
    refused(&check_nand_osinstall_patch(&p), "nand-osinstall-window.patch");
    refused(&check_nand_hprestore_patch(&p), "nand-hprestore-window.patch");
}

#[test]
fn the_storage_busybox_has_ubiattach_and_ubimkvol_and_no_writer() {
    let good = text("busybox-storage-good.config");
    let r = check_storage_busybox_config(&good);
    assert!(r.is_ok(), "{r:#?}");
    // The NAND kits' rule refuses the two applets.
    refused(&check_busybox_config(&good), "CONFIG_UBIATTACH=y is forbidden");
    for extra in [
        "CONFIG_NANDWRITE=y",
        "CONFIG_FLASH_ERASEALL=y",
        "CONFIG_UBIRMVOL=y",
        "CONFIG_UBIUPDATEVOL=y",
        "CONFIG_UBIDETACH=y",
    ] {
        refused(&check_storage_busybox_config(&format!("{good}{extra}\n")), extra);
    }
    refused(&check_storage_busybox_config(&good.replace("CONFIG_UBIMKVOL=y", "")), "CONFIG_UBIMKVOL=y is required");
}

const STORAGE_BUSYBOX: &[u8] = b"\x7fELF...\0[\0[[\0cat\0dd\0getty\0ls\0sh\0ubiattach\0ubimkvol\0";
const STORAGE_SESSION: &[u8] =
    b"#!/bin/sh\ngrep -q ' /var/lib/pr1sme ubifs ' /proc/mounts && export PRISME_FILES=nand\n/usr/bin/pr1sme\n";

fn storage_rootfs(extra: &[(&str, &[u8])]) -> Vec<u8> {
    let script = repo("tools/image/external/board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage");
    let mut files: Vec<(&str, &[u8])> = vec![
        ("bin/busybox", STORAGE_BUSYBOX),
        ("usr/sbin/ubiattach", b"../../bin/busybox"),
        ("usr/sbin/ubimkvol", b"../../bin/busybox"),
        ("usr/sbin/pr1sme-session", STORAGE_SESSION),
    ];
    let script: &'static [u8] = Box::leak(script.into_bytes().into_boxed_slice());
    files.push((STORAGE_SCRIPT, script));
    files.extend_from_slice(extra);
    cpio(&files)
}

#[test]
fn the_storage_root_filesystem_attaches_after_a_nand_boot_only_and_never_erases() {
    let r = check_storage_rootfs(&storage_rootfs(&[]));
    assert!(r.is_ok(), "{r:#?}");
    for name in ["usr/sbin/nandwrite", "usr/sbin/flash_erase", "usr/sbin/ubiformat", "usr/sbin/mtd-storagetest"] {
        refused(&check_storage_rootfs(&storage_rootfs(&[(name, b"x")])), "a NAND, MTD or UBI writing tool");
    }
    // ubiattach as a program of its own (not BusyBox's link), another UBI applet linked: refused.
    refused(
        &check_storage_rootfs(&storage_rootfs(&[("usr/bin/ubiattach", b"\x7fELF mtd-utils")])),
        "a NAND, MTD or UBI writing tool",
    );
    refused(
        &check_storage_rootfs(&storage_rootfs(&[("usr/sbin/ubirmvol", b"../../bin/busybox")])),
        "a NAND, MTD or UBI writing tool",
    );
    for name in ["usr/sbin/pr1sme-osinstall", "usr/sbin/pr1sme-hprestore"] {
        refused(&check_storage_rootfs(&storage_rootfs(&[(name, b"\x7fELF")])), "a NAND kit's program");
    }
    let bb = b"\x7fELF...\0[\0cat\0getty\0ubiattach\0ubimkvol\0ubiformat\0".as_slice();
    let script_text = repo("tools/image/external/board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage");
    let c = cpio(&[
        ("bin/busybox", bb),
        ("usr/sbin/pr1sme-session", STORAGE_SESSION),
        (STORAGE_SCRIPT, script_text.as_bytes()),
    ]);
    refused(&check_storage_rootfs(&c), "BusyBox has the applet ubiformat");
    // The script: each rule's line, in its order; never an erase or a write of its own.
    let script = repo("tools/image/external/board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage");
    let with_script = |s: String| {
        let s: &'static [u8] = Box::leak(s.into_bytes().into_boxed_slice());
        let files: Vec<(&str, &[u8])> =
            vec![("bin/busybox", STORAGE_BUSYBOX), ("usr/sbin/pr1sme-session", STORAGE_SESSION), (STORAGE_SCRIPT, s)];
        check_storage_rootfs(&cpio(&files))
    };
    assert!(with_script(script.clone()).is_ok());
    let gate = "[ \"$(boot_source)\" = nand ] || { state ram \"not a NAND boot: the files stay in RAM\"; return 0; }";
    assert!(script.contains(gate));
    refused(&with_script(script.replace(gate, "true")), "lacks, in its order, the line `[ \"$(boot_source)\" = nand ]");
    refused(&with_script(script.replace("region_is_ubi_or_erased \"$mtd\" ||", "true ||")), "region_is_ubi_or_erased");
    refused(&with_script(script.replace("ROOT=/var/lib/pr1sme", "ROOT=/")), "ROOT=/var/lib/pr1sme");
    refused(&with_script(format!("{script}\nubiformat /dev/mtd0\n")), "uses ubiformat");
    refused(&with_script(format!("{script}\ndd if=/dev/zero of=/dev/mtd0\n")), "uses of=/dev");
    refused(&with_script(format!("{script}\nubiattach -m 1 /dev/ubi_ctrl\n")), "attach once");
    let c = cpio(&[("bin/busybox", STORAGE_BUSYBOX), ("usr/sbin/pr1sme-session", STORAGE_SESSION)]);
    refused(&check_storage_rootfs(&c), "Pr1sme's files would never be kept");
    let c = cpio(&[("bin/busybox", STORAGE_BUSYBOX), (STORAGE_SCRIPT, b"x")]);
    refused(&check_storage_rootfs(&c), "PRISME_FILES");
}

/// A fake G2 kit with Pr1sme's storage: the RAM-boot fake kit plus the NAND boot tree, the kernel,
/// BusyBox's configuration and both NAND patches.
fn storage_kit(name: &str) -> PathBuf {
    let dir = kit(name, 0x021B_0000, &real_script());
    fs::write(dir.join(STORAGE_DTB), read("dtb-storage-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-storage-good.config")).unwrap();
    fs::write(dir.join("busybox.config"), read("busybox-storage-good.config")).unwrap();
    fs::write(dir.join("nand-write-window.patch"), repo(WINDOW_PATCH)).unwrap();
    fs::write(dir.join("nand-storage-window.patch"), repo(STORAGE_PATCH)).unwrap();
    dir
}

#[test]
fn a_good_storage_kit_passes_and_its_parts_are_each_required() {
    let dir = storage_kit("storage-good");
    assert_eq!(kit_kind(&dir), Kind::Storage);
    let r = check_kit_with(&dir, Some(&storage_rootfs(&[])));
    assert!(r.is_ok(), "{r:#?}");
    assert!(r.passed.iter().any(|p| p.contains("the RAM boot loads imx6ull-hp-prime-g2.dtb (NAND disabled)")));
    refused(&check_kit_with(&dir, None), "must be checked");
    // The RAM boot's tree with the NAND on: refused, whatever the storage tree.
    fs::write(dir.join(LINUX_DTB), read("dtb-storage-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "is enabled (must be status = \"disabled\")");
    fs::write(dir.join(LINUX_DTB), read("dtb-good.dtb")).unwrap();
    // The RAM boot loading the NAND boot's tree: refused.
    fs::write(dir.join("ramboot.uu"), real_script().replace(LINUX_DTB, STORAGE_DTB)).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "never imx6ull-hp-prime-g2-nand.dtb");
    fs::write(dir.join("ramboot.uu"), real_script()).unwrap();
    fs::write(dir.join(STORAGE_DTB), read("dtb-storage-wide.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "(blocks 512..4095)");
    fs::write(dir.join(STORAGE_DTB), read("dtb-storage-good.dtb")).unwrap();
    fs::write(dir.join("linux.config"), read("kernel-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "CONFIG_MTD_UBI=y is required");
    fs::write(dir.join("linux.config"), read("kernel-osinstall-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "must be 512");
    fs::write(dir.join("linux.config"), read("kernel-storage-good.config")).unwrap();
    fs::write(dir.join("nand-storage-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "nand-storage-window.patch");
    fs::write(dir.join("nand-storage-window.patch"), repo(STORAGE_PATCH)).unwrap();
    fs::write(dir.join("busybox.config"), read("busybox-good.config")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "CONFIG_UBIATTACH=y is required");
    fs::write(dir.join("busybox.config"), read("busybox-storage-good.config")).unwrap();
    fs::remove_file(dir.join("nand-write-window.patch")).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "nand-write-window.patch: cannot read");
    fs::write(dir.join("nand-write-window.patch"), repo(WINDOW_PATCH)).unwrap();
    fs::write(dir.join("nand-osinstall-window.patch"), repo(OSINSTALL_PATCH)).unwrap();
    refused(&check_kit_with(&dir, Some(&storage_rootfs(&[]))), "one set of NAND patches");
    fs::remove_file(dir.join("nand-osinstall-window.patch")).unwrap();
    fs::write(dir.join(BACKUP_DTB), read("dtb-backup-good.dtb")).unwrap();
    assert_eq!(kit_kind(&dir), Kind::Backup, "a backup tree makes it a backup kit");
    refused(&check_kit_with(&dir, Some(&rootfs(&[]))), "in the read-only backup kit");
    fs::remove_dir_all(dir).unwrap();
    // A RAM-boot kit (no storage tree) with the storage's patches: refused.
    let dir = kit("ramboot-with-storage-parts", 0x021B_0000, &real_script());
    fs::write(dir.join("nand-storage-window.patch"), repo(STORAGE_PATCH)).unwrap();
    assert_eq!(kit_kind(&dir), Kind::RamBoot);
    refused(&check_kit(&dir), "without the storage's tree");
    fs::remove_dir_all(dir).unwrap();
    // The NAND kits refuse the storage tree.
    let dir = osinstall_kit("osinstall-with-storage-tree");
    fs::write(dir.join(STORAGE_DTB), read("dtb-storage-good.dtb")).unwrap();
    refused(&check_kit_with(&dir, Some(&osinstall_rootfs(&[]))), "one tree and one set of NAND patches per kit");
    fs::remove_dir_all(dir).unwrap();
}

/// The repository's storage sources follow the rules: the NAND boot tree, the kernel fragment, the
/// G2 defconfig, BusyBox's fragment, the storage script and the session.
#[test]
fn the_repository_storage_sources_follow_the_rules() {
    let dts = repo("platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-nand.dts");
    assert!(dts.contains("#include \"imx6ull-hp-prime-g2-backup.dts\""), "the backup kit's tree, its pins");
    assert!(dts.contains("\t\t/delete-node/ partition@0;\n"), "the whole chip's partition removed");
    assert!(dts.contains(
        "\t\tpartition-data@4000000 {\n\t\t\tlabel = \"pr1sme-data\";\n\t\t\treg = <0x4000000 0x1c000000>;\n\t\t};\n"
    ));
    assert!(!dts.lines().any(|l| l.trim() == "read-only;"), "the storage is writeable");
    let frag = repo("tools/image/external/board/g2/linux/storage.fragment");
    let cfg = parse_config(&frag);
    for (sym, want) in STORAGE_WINDOW_VALUES {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some(*want), "{sym}");
    }
    for (sym, _) in STORAGE_KERNEL_REQUIRED {
        assert_eq!(cfg.get(*sym).map(String::as_str), Some("y"), "{sym}");
    }
    for sym in [
        "MTD_UBI_FASTMAP",
        "MTD_UBI_BLOCK",
        "MTD_UBI_GLUEBI",
        "MTD_CMDLINE_PARTS",
        "MTD_PARTITIONED_MASTER",
        "MTD_BLOCK",
        "OF_OVERLAY",
    ] {
        assert!(frag.contains(&format!("# CONFIG_{sym} is not set")), "{sym}");
    }
    // Only the G2 kit takes it: the NAND kits' defconfigs never.
    let g2 = repo("tools/image/external/configs/pr1sme_g2_defconfig");
    assert!(g2.contains("board/g2/linux/storage.fragment") && g2.contains("g2-write-window/linux/storage\""));
    assert!(g2.contains("board/g2/busybox.fragment"));
    for k in ["backup", "restore", "install", "hprestore", "osinstall"] {
        let d = repo(&format!("tools/image/external/configs/pr1sme_g2_{k}_defconfig"));
        assert!(!d.contains("storage.fragment") && !d.contains("linux/storage"), "{k} takes the storage");
    }
    let bb = parse_config(&repo("tools/image/external/board/g2/busybox.fragment"));
    assert_eq!(bb.get("UBIATTACH").map(String::as_str), Some("y"));
    assert_eq!(bb.get("UBIMKVOL").map(String::as_str), Some("y"));
    assert_eq!(bb.iter().filter(|(_, v)| *v == "y").count(), 2, "nothing else on");
    let session = repo("tools/image/external/board/common/rootfs-overlay/usr/sbin/pr1sme-session");
    let r = check_storage_rootfs(&cpio(&[
        ("bin/busybox", STORAGE_BUSYBOX),
        ("usr/sbin/pr1sme-session", Box::leak(session.into_bytes().into_boxed_slice())),
        (
            STORAGE_SCRIPT,
            Box::leak(
                repo("tools/image/external/board/g2/rootfs-overlay/etc/init.d/S10pr1sme-storage")
                    .into_bytes()
                    .into_boxed_slice(),
            ),
        ),
    ]));
    assert!(r.is_ok(), "{r:#?}");
}

/// Every start script in the kits' root filesystem overlays is executable: BusyBox's `rcS` runs
/// only executable `/etc/init.d/S??*` files, so a script committed without its executable bit is
/// silently skipped (the G2 storage script was, on the first NAND boot of 2027-01-01: Pr1sme's files
/// stayed in RAM). Host only: the mode bits are read from the checkout.
#[cfg(all(unix, not(target_arch = "arm")))]
#[test]
fn every_init_script_in_the_overlays_is_executable() {
    use std::os::unix::fs::PermissionsExt;
    let boards = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/image/external/board");
    let mut seen = 0;
    let mut not_exec = Vec::new();
    for board in fs::read_dir(&boards).unwrap() {
        let dir = board.unwrap().path().join("rootfs-overlay/etc/init.d");
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !(name.starts_with('S') || name.starts_with('K') || name == "rcS" || name == "rcK") {
                continue;
            }
            seen += 1;
            if fs::metadata(&p).unwrap().permissions().mode() & 0o100 == 0 {
                not_exec.push(p.display().to_string());
            }
        }
    }
    assert!(seen > 0, "no init scripts found under {}", boards.display());
    assert!(not_exec.is_empty(), "init scripts without the executable bit (rcS skips them): {not_exec:#?}");
}

// --- Charging: the PF1550 charger status, read only (owner's decision of 2027-01-01) ----------

const CHARGER_PATCH: &str =
    "tools/image/external/board/g2/linux/patches/0004-power-supply-add-pr1sme-pf1550-charger-the-PF1550-ch.patch";

#[test]
fn the_charger_node_is_the_only_pmic_node_allowed() {
    let good = check_dtb(&read("dtb-charger-status-good.dtb"), Dtb::Linux);
    assert!(good.is_ok(), "{good:#?}");
    assert!(good.passed.iter().any(|p| p.contains("the PF1550 charger (pr1sme,pf1550-charger")), "{good:#?}");
    for which in [Dtb::LinuxBackup, Dtb::LinuxStorage] {
        let r = check_dtb(&read("dtb-charger-status-good.dtb"), which);
        assert!(!r.failures.iter().any(|f| f.contains("charger")), "{r:#?}");
    }
    refused(&check_dtb(&read("dtb-charger-status-good.dtb"), Dtb::UBoot), "PMIC node");
    refused(&check_dtb(&read("dtb-charger-status-irq.dtb"), Dtb::Linux), "has interrupts");
    refused(&check_dtb(&read("dtb-charger-status-addr.dtb"), Dtb::Linux), "reg is not <0x08>");
    refused(&check_dtb(&read("dtb-charger-status-child.dtb"), Dtb::Linux), "has child nodes");
    refused(&check_dtb(&read("dtb-charger-status-nophy.dtb"), Dtb::Linux), "no usb-phy");
    refused(&check_dtb(&read("dtb-charger-status-mfd.dtb"), Dtb::Linux), "PMIC node");
    refused(&check_dtb(&read("dtb-pmic-okay.dtb"), Dtb::Linux), "PMIC node");
}

#[test]
fn the_g2_tree_and_kernel_carry_the_charger_driver() {
    let dts = repo("tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts");
    assert!(dts.contains("compatible = \"pr1sme,pf1550-charger\";"), "the G2 tree has the charger node");
    assert!(dts.contains("usb-phy = <&usbphy1>;"), "with the USB PHY for the charger type");
    assert!(!dts.contains("\"nxp,pf1550"), "no mainline PF1550 node left in the G2 tree");
    let frag = repo("tools/image/external/board/g2/linux/linux.fragment");
    assert!(frag.contains("\nCONFIG_CHARGER_PR1SME_PF1550=y\n"), "the fragment builds the driver");
    for sym in ["MFD_PF1550", "CHARGER_PF1550", "REGULATOR_PF1550", "I2C_CHARDEV"] {
        assert!(frag.contains(&format!("# CONFIG_{sym} is not set")), "the fragment keeps {sym} off");
    }
    let mut cfg = text("kernel-good.config");
    assert!(check_kernel_config(&cfg).is_ok());
    cfg = cfg.replace("CONFIG_CHARGER_PR1SME_PF1550=y\n", "");
    refused(&check_kernel_config(&cfg), "CONFIG_CHARGER_PR1SME_PF1550=y is required");
    refused(&check_kernel_config(&format!("{cfg}CONFIG_CHARGER_PF1550=y\n")), "CONFIG_CHARGER_PF1550=y is forbidden");
}

#[test]
fn the_charger_driver_writes_only_its_table_and_only_behind_its_rules() {
    let patch = repo(CHARGER_PATCH);
    let r = check_charger_patch(&patch);
    assert!(r.is_ok(), "{r:#?}");
    let swap = |from: &str, to: &str| {
        assert!(patch.contains(from), "{from}");
        check_charger_patch(&patch.replacen(from, to, 1))
    };
    // Another way to the bus.
    refused(
        &swap("+\tcfg.drv_data = p;", "+\ti2c_smbus_write_byte_data(client, 0x8f, 0x37);\n+\tcfg.drv_data = p;"),
        "written only in pr1sme_pf1550_write",
    );
    refused(&swap("+\tcfg.drv_data = p;", "+\tregmap_write(map, 0x89, 2);\n+\tcfg.drv_data = p;"), "regmap");
    refused(
        &swap("+\tcfg.drv_data = p;", "+\ti2c_smbus_read_byte_data(client, 0x80);\n+\tcfg.drv_data = p;"),
        "read only in pr1sme_pf1550_read",
    );
    // The table: no other register, field or value.
    refused(
        &swap(
            "[W_TIMER_10H] = { PF1550_CHG_TMR, FCHGTIME_MASK, FCHGTIME_10H },",
            "[W_TIMER_10H] = { PF1550_BATT_REG, CHGCV_MASK, 0x37 },",
        ),
        "not exactly the allowed table",
    );
    refused(&swap("#define CHG_CC_1000MA\t\t0x12", "#define CHG_CC_1000MA\t\t0x1f"), "CHG_CC_1000MA");
    refused(&swap("#define VBUS_ILIM_1500MA\t0xa0", "#define VBUS_ILIM_1500MA\t0xf8"), "VBUS_ILIM_1500MA");
    refused(&swap("#define CHGCV_MAX\t\t0x2b", "#define CHGCV_MAX\t\t0x37"), "CHGCV_MAX");
    refused(&swap("#define PF1550_CHG_TMR\t\t0x8a", "#define PF1550_CHG_TMR\t\t0x80"), "is not one it may use");
    refused(
        &swap("v = pr1sme_pf1550_read(p, PF1550_VBUS_SNS);", "v = pr1sme_pf1550_read(p, 0x80);"),
        "only the listed registers",
    );
    refused(&swap("pr1sme_pf1550_write(p, W_DPM_4V6);", "pr1sme_pf1550_write(p, 3);"), "only entries of");
    // The input regulation stays above the USB PHY's VBUS-valid comparator (4.4 V dropped the
    // gadget on a sagging computer port).
    refused(&swap("#define VBUS_DPM_4V6\t\t0x07", "#define VBUS_DPM_4V6\t\t0x05"), "VBUS_DPM_4V6");
    // The one bus write stays in the helper, even with the retries.
    refused(
        &swap(
            "\t\tif (ret)\n+\t\t\tcontinue;\n",
            "\t\tif (ret)\n+\t\t\tret = i2c_smbus_write_byte_data(p->client, 0x8f, 0x37);\n",
        ),
        "i2c_smbus_write_byte_data calls",
    );
    // The rules.
    refused(
        &swap("(chg >= 0 && !(chg & THM_SNS)));", "(chg >= 0 || !(chg & THM_SNS)));"),
        "(chg >= 0 && !(chg & THM_SNS)));",
    );
    refused(
        &swap("\tif (fast) {\n+\t\terr = err ?: pr1sme_pf1550_write(p, W_JEITA);\n", "\tif (fast) {\n"),
        "right after JEITA",
    );
    refused(
        &swap("err = err ?: pr1sme_pf1550_write(p, W_CC_500);", "err = err ?: pr1sme_pf1550_write(p, W_CC_1000);"),
        "right after JEITA",
    );
    refused(
        &swap("return p->phy->chg_type == DCP_TYPE || p->phy->chg_type == CDP_TYPE ||", "return true ||"),
        "DCP_TYPE",
    );
    refused(
        &swap(
            "err = err ?: pr1sme_pf1550_write(p, wall ? W_ILIM_1500 : W_ILIM_500);",
            "err = err ?: pr1sme_pf1550_write(p, W_ILIM_1500);",
        ),
        "wall ? W_ILIM_1500",
    );
    refused(
        &swap("(oper & CHG_OPER_MASK) != CHG_OPER_BAT_ON || (breg & CHGCV_MASK) > CHGCV_MAX) {", "0) {"),
        "CHGCV_MAX) {",
    );
    // The charge voltage: 4.10 or 4.20 V, never higher, one writable property.
    refused(&swap("#define CHGCV_4V20\t\t0x2b", "#define CHGCV_4V20\t\t0x2c"), "CHGCV_4V20");
    refused(&swap("#define CHGCV_4V10\t\t0x26", "#define CHGCV_4V10\t\t0x32"), "CHGCV_4V10");
    refused(
        &swap(
            "[W_CV_4V20] = { PF1550_BATT_REG, CHGCV_MASK, CHGCV_4V20 },",
            "[W_CV_4V20] = { PF1550_BATT_REG, CHGCV_MASK, 0x32 },",
        ),
        "not exactly the allowed table",
    );
    refused(
        &swap("if (val->intval != 4100000 && val->intval != 4200000)", "if (val->intval > 4400000)"),
        "4100000 && val->intval != 4200000",
    );
    refused(&swap("p->cv_ours = cv == CHGCV_4V20 || cv == CHGCV_4V10;", "p->cv_ours = true;"), "p->cv_ours = cv");
    refused(
        &swap(
            "return psp == POWER_SUPPLY_PROP_CONSTANT_CHARGE_VOLTAGE;",
            "return psp == POWER_SUPPLY_PROP_CONSTANT_CHARGE_CURRENT;",
        ),
        "return psp == POWER_SUPPLY_PROP_CONSTANT_CHARGE_VOLTAGE;",
    );
    refused(
        &swap(
            "+\t.set_property = pr1sme_pf1550_set_property,\n",
            "+\t.set_property = pr1sme_pf1550_set_property,\n+\t.set_property = other_set_property,\n",
        ),
        "writable properties other than",
    );
    refused(
        &swap(
            "err = pr1sme_pf1550_write(p, p->cv90 ? W_CV_4V10 : W_CV_4V20);",
            "err = pr1sme_pf1550_write(p, W_CV_4V20);",
        ),
        "p->cv90 ? W_CV_4V10 : W_CV_4V20",
    );
    refused(&swap("static DEVICE_ATTR_RO(registers);", "static DEVICE_ATTR_RW(registers);"), "DEVICE_ATTR_RW");
    refused(
        &check_charger_patch(&format!("{patch}--- a/drivers/mfd/Kconfig\n+++ b/drivers/mfd/Kconfig\n")),
        "changes drivers/mfd/Kconfig",
    );
    refused(&check_charger_patch("+int x;\n"), "not added");
}

/// U-Boot's hush shell read an apostrophe in the banner's double-quoted echo as a quote and
/// printed "syntax error" at every RAM boot (the first G2 test of the charging kit): no single
/// quote anywhere in the board's environment.
#[test]
fn the_uboot_environment_has_no_single_quote() {
    let patch =
        repo("tools/image/external/board/g2/uboot/0001-board-hp-add-mx6ull_prime-the-HP-Prime-G2-RAM-boot-o.patch");
    let env = patch.split("+++ b/board/hp/mx6ull_prime/mx6ull_prime.env").nth(1).expect("the env file");
    let env = env.split("\ndiff --git").next().unwrap();
    for l in env.lines().filter(|l| l.starts_with('+')) {
        let code = l.split("/*").next().unwrap();
        assert!(!code.contains('\''), "a single quote in the environment: {l}");
    }
}
