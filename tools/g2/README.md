# tools/g2 — the HP Prime G2 RAM-boot kit (milestones 1 and 2)

**Booted on one G2 (2026-12-27); the display (milestone 2) is untested on hardware.** Everything
for testing on a real G2, prepared and checked on a computer: boot Pr1sme from the calculator's RAM over USB, write nothing to it. The human
procedure, risks and what to report: [`docs/GUIDE.md`](../../docs/GUIDE.md#first-test-on-a-g2-ram-boot-nothing-written).

| | |
|---|---|
| `check.sh KIT` | the safety check: SHA256SUMS, then `prisme-g2-check` (below), then a `dtc` second opinion on the NAND node |
| `check/` | `prisme-g2-check`, the rules on the built files: device trees (FDT parsed directly), kernel and U-Boot `.config`, the ROM's DCD, the uuu script and the RAM layout. Its tests (`cargo test -p prisme-g2-check`, run by the gauntlet) prove it refuses an enabled NAND controller, `nand-on-flash-bbt`, an enabled PMIC or fuse node, `CONFIG_MTD`/`CONFIG_NVMEM_IMX_OCOTP`, U-Boot `CMD_NAND`/`CMD_FUSE`/fastboot/env in NAND, `nand`/`fuse`/`FB: flash`/unknown uuu lines, a DCD writing the fuse controller, help text of a compiled-out command (`mw`, `i2c write`…) left in U-Boot's image, overlapping or misplaced loads; and for the restart (Settings > Restart to HP OS): `wdog1` enabled without `fsl,ext-reset-output`, `CONFIG_IMX2_WDT`, `CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED` with `WATCHDOG_OPEN_TIMEOUT=0` and no `WATCHDOG_NOWAYOUT` (a watchdog left running is fed, never bites), no watchdog in U-Boot; and for `reboot -s` (Settings > USB loading mode): exactly one SRC node, at `0x020d8000`, not a `syscon`, no `syscon-reboot`/`*reboot-mode` node, `CONFIG_PR1SME_REBOOT_USB`, no `POWER_RESET_SYSCON`/`REBOOT_MODE`/`SYSCON_REBOOT_MODE`/`NVMEM_REBOOT_MODE`, U-Boot `CMD_BMODE` off, and the driver's patch writing exactly `SRC_GPR9 = 0x20`, `SRC_GPR10` bit 28 and `SRC_SCR` bit 0; and for the display: on an SPI bus only the G2 panel (`hp,prime-g2-panel`, write-only, never its OTP registers), not mainline's ILI9322 driver (`CONFIG_DRM_PANEL_ILITEK_IL9322`) |
| `ramboot/ramboot.uu` | the uuu script: `SDP: boot`, three `SDP: write` to RAM, `SDP: jump`. Nothing else is accepted by the check |
| `ramboot/ramboot.sh` | for the human: check, plan, exactly one `15a2:0080` device, typed `RAM BOOT`, uuu, then the console. `--dry-run` stops before touching USB. Never run by automation (AGENTS.md) |
| `ramboot/console.py` | the USB serial console with a log file (stdlib Python); shows a bare line feed as CR LF (no staircase), logs the bytes as received |
| `ramboot/build-uuu.sh` | NXP uuu `uuu_1.5.243` (commit pinned, BSD-3-Clause) and its tinyxml2 (zlib), built into `~/.cache/prisme/uuu` |

This kit lives outside `tools/flash` and `tools/recovery` on purpose: it flashes nothing.
A future dual-boot installer, which would write the NAND boot area, belongs there and needs the
decision that follows this test (ADR-0001, ADR-0013).
