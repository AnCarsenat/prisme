# Roadmap

Phased so that risk is front-loaded into cheap, reversible, emulator-based work, and the expensive
or brick-risky steps come only after the pipeline that de-risks them exists.

## Phase 0 — Foundations (no hardware)
- ~~Repo, docs, workflow, CI~~ — done: the gauntlet runs in CI; `main` is protected.
- ~~Desktop simulator, hardware-abstraction layer~~ — done (ADR-0010).
- Cross-compile toolchains: Rust `armv7-unknown-linux-gnueabihf`, C/C++ for the SoC.
- ~~Emulator harness booting a trivial image~~ — done: `tools/emu/boot-smoke.sh` boots a bare-metal
  probe on QEMU `mcimx6ul-evk`. CI runs it once the gauntlet's `emu` stage lands. (ADR-0007)
- Decide and **freeze the boot contract v0** in `boot/CONTRACT.md`. (ADR-0006)

## Phase 1 — Platform bring-up in emulation
- U-Boot build for the G2 target; SPL + falcon path.
- FIT image builder + boot menu; list stub payloads.
- Minimal "hello" payloads (Rust `no_std` and a tiny kernel) booting under the emulator.
- CI: build FIT, boot in emulator, assert the menu + a payload run.

## Phase 2 — Linux default payload (emulation)
- Minimal kernel config; tickless; framebuffer; input. Started: `tools/image/` builds Linux
  6.18 (imx_v6_v7 + a Pr1sme fragment: no modules, tickless, no fbcon) with Buildroot and boots
  it on QEMU `mcimx6ul-evk`, where QEMU's LCDIF gives `/dev/fb0` and a USB keyboard and tablet
  give input (`tools/image/run-qemu.sh --gui`). The G2's keypad, touch and PMIC: not modelled.
- Minimal rootfs + single-launcher init — done in emulation: an initramfs with BusyBox init
  starting `/usr/bin/pr1sme` (restarted if it exits), MicroPython, Giac linked in;
  `tools/image/run-qemu.sh --smoke` checks it boots, draws, takes keys and restarts. The G2
  board files and a trimmed kernel (3.6 MiB) exist for the RAM-boot test (phase 4); they are
  confirmed only once a unit has run them.
- Rust launcher: touch grid, app lifecycle, backlight/battery stubs.
- Suspend-to-RAM in emulation where modelable; real STR deferred to hardware.

## Phase 3 — CAS
- CAS app, engine interface and Giac shim — done (`prisme-cas`, `giac` feature).
- Build Giac 2.1.0 for the host (simulator), then cross-build for the target. (ADR-0005)
- Rust FFI crate around libgiac; CAS app in the launcher; Python `cas` binding.
- Measure RAM/perf; trim Giac feature set to fit. Compare capability vs HP's Giac 1.5.0.

## Phase 4 — Hardware bring-up (gated, human-run)
- Hardware facts gathered so far, with sources and confidence: [HARDWARE.md](HARDWARE.md).
- **Milestone 1, the RAM-boot kit — works on one G2 (2026-12-27)**: `tools/image/build.sh g2`
  builds U-Boot (mainline 2026.10 + an `mx6ull_prime` board: zephray's DCD, read-only commands,
  environment in RAM), Linux 6.18 with a G2 device tree (keypad, Goodix touch, ADC battery, USB
  serial console; NAND, fuses, PMIC and display off) and the usual initramfs;
  `tools/g2/check.sh` refuses any NAND, fuse or PMIC write path in the built files;
  `tools/g2/ramboot/ramboot.sh` loads it all into RAM over the ROM's USB download mode. Human
  procedure: [GUIDE.md](GUIDE.md#first-test-on-a-g2-ram-boot-nothing-written). First run on a
  real G2 on 2026-12-27: U-Boot, Linux, USB console, keypad, Goodix touch, ADC battery and
  MicroPython work (HARDWARE.md, "Confirmed on hardware").
- **Milestone 2, the display — prepared, untested on hardware**: DRM mxsfb gains the 8-bit
  serial RGB bus and a write-only ILI9322 panel driver (kernel patches in
  `tools/image/external/board/g2/linux/patches`, adapted from zephray's GPL work), PWM7
  backlight; `/dev/fb0` at 320×240, so the launcher appears on the G2's screen. Waiting for the
  next RAM boot.
- Milestone 2, next: On key and Off through the SNVS (no PMIC driver; waiting for a hardware
  test), charger (PF1550 driver, reviewed); then the
  dual-boot route (ADR-0001 tension, HARDWARE.md §1.2).
- **Writing Pr1sme to the calculator** (route chosen 2026-12-28: chain-load, HP untouched), four
  phases, each gated by the owner:
  1. **read-only full NAND backup — prepared, untested on hardware**: `tools/image/build.sh
     g2-backup` (the NAND backup kit: NAND controller in its tree only, one read-only partition,
     `CONFIG_PR1SME_NAND_READONLY` kernel patch, no UBI/UBIFS/JFFS2, no writing tool; refused by
     `tools/g2/check.sh` otherwise), `tools/g2/backup/backup.sh` (raw with spare areas, twice
     compared, the boot area through ECC, two places);
     [GUIDE.md](GUIDE.md#backing-up-the-calculators-storage-phase-1-read-only);
  2. **offline layout analysis on the computer — done on one unit's backup (2026-12-28)**:
     `tools/g2/layout` (FCB, DBBT, boot image IVT headers, ECC with the FCB's layout, true bad
     blocks, used/erased map), results in HARDWARE.md "NAND layout of the stock G2" (HAB open,
     HP's boot images unsigned), the install design in
     [pr1sme/install-design.md](pr1sme/install-design.md);
  3. **prove a restore — implemented, on block 3 alone (the fourth FCB copy), awaiting the owner's
     run**: the restore kit (`tools/image/build.sh g2-restore`: the backup kit plus a write window of
     block 3, `platform/nand/g2-write-window`, `CONFIG_PR1SME_NAND_WRITE_WINDOW`), the tool
     (`tools/recovery/g2-restore`), `tools/g2/restore/restore.sh`; tested on synthetic images and on
     QEMU with `nandsim`; [GUIDE.md](GUIDE.md#phase-3-proving-a-restore-block-3-only);
  4. install (chain-load, `tools/flash`, reviewed): design in
     [pr1sme/install-design.md](pr1sme/install-design.md), with the owner's decisions of 2026-12-28
     (Pr1sme fully on the calculator after evidence, `prisme-g2-layout --diff`; RESET opens the boot
     menu, keys held while pressing RESET switch directly).
- Confirm RAM size / NAND OOB layout on real units. (open questions)
- Find and validate an install route (USB if one exists, else SoC recovery mode); verify **HP OS still
  boots** first.
- Validate real display, keyboard, touch, and **real suspend/resume + battery**.
- Establish recovery + known-good restore end to end before anything else.

## Phase 4b — Desktop integration and installer (ADR-0012, ADR-0013)
- USB gadget on the device: MTP for files, the Pr1sme link for screen, keys, logs, apps, updates.
- PrimeLink: Pr1sme backend (mounted folder, screen mirror, app install) next to its HP OS one.
- Installer in PrimeLink: check, backup + raw dump, verified write, read-back, uninstall, recover.
- `docs/GUIDE.md` filled in with validated steps only.

## Phase 5 — Usability + release
- App set: graphing, editor, Python polish.
- Power tuning against the ~10%-of-bare-metal battery target.
- Signed FIT releases, SBOM, changelog, recovery instructions.
- Document the payload SDK so third parties can ship firmwares.

## Later / optional
- Bare-metal payload (B) for instant-on. (ADR-0003)
- Community firmware registry / menu provisioning.
- **Libraries for Rust and Python** (requested): a `prisme` library so programs reach the
  calculator's maths (CAS, Home variables, Graph functions), the screen and keys (draw, read keys,
  menus and input forms like the built-in apps), files, and settings.
  - Rust: the `prisme-sdk` crate, done ([SDK.md](SDK.md)): one prelude over `prisme-ui` /
    `prisme-hal` / `prisme-math` / `prisme-cas` / `prisme-fs`, drawing in the theme, a list view,
    a test harness with golden frames and a fake steady clock, timers (`sys.millis`, `Every`,
    `App::next_tick`) for games and animations, and a template app (`templates/app`). Next:
    apps found and listed by the launcher without editing it, and a way to build an app
    outside this repository.
  - Python: a `prisme` module. Done: the CAS, the calculator's own maths and the Home variables
    ([PYTHON.md](PYTHON.md)); the screen, keys, touch, `input()` and the clock, with scripts
    running in the background (On stops them). Next: menus and input forms, and a check on
    MicroPython itself.
- **Making programs easily** (requested): the Program app, done ([PYTHON.md](PYTHON.md)):
  a catalog, templates, snippets, the Toolbox, run/stop, errors that open the editor on their line.
  Programs' functions are callable from Calc and the CAS by name (numbers in, a number out),
  and offered by their autocompletion with argument hints.
  Next: more examples and a short guide.

## Gated features (need an owner decision first)

Each of these is blocked today by a project rule, on purpose. None is started until the owner
decides; each entry says what is blocked, what it would take and what must stay forbidden.
Listed 2027-01-01, after Pr1sme went alone into the NAND.

1. **Battery charging** — *decided 2027-01-01, in progress.* The PF1550 charger comes back in
   "system from USB, battery not charged" after a power cycle; HP OS switched charging on, and
   with HP OS erased nothing did. The owner approved the charger writes needed for good
   charging (HP's factory charge limits kept). Still forbidden: other PMIC rails (but LDO1), OTP.
2. **CPU speed and voltage (DVFS).** The CPU runs at a fixed 396 MHz; the i.MX6ULL also runs
   528/792 MHz (faster CAS, Python, Sheet), and slowing down when idle saves battery. Faster
   clocks need a higher core voltage: first check, read-only, whether that is the chip's own
   internal LDO (`VDD_ARM` in the PMU, not the PMIC) or the PF1550's SW1. Only then decide.
3. **Pr1sme updating itself (no PC).** Today every update goes through the USB loading mode and
   a computer; the running system cannot write its image region (blocks 77..511) by design.
   Would take: a write window to that region from the normal kit, a second image slot or a
   verified fallback, SHA-256 checks before switching. The loader (blocks 0..11) stays
   PC-only.
4. **File transfer with a computer.** The only USB function is the serial console; USB mass
   storage is refused by the kit checks (U-Boot and Linux). Copying programs, sheets and
   scripts needs a USB function (mass storage or MTP of the files folder only, never the raw
   NAND) or a small protocol over the serial port; ties in with PrimeLink.
5. **Importing HP OS files.** The backup holds HP OS's storage (programs, apps, notes), but
   reverse-engineering HP firmware or its formats is forbidden (ADR-0003). Possible only from
   publicly documented formats, or from files the user exports with HP's own tools.
6. **Debug access on the calculator.** The normal kits have no `/dev/mem` and no `/dev/i2c`
   (kit rules), which made the 2026-12-31 white-screen diagnosis go through U-Boot. A separate,
   clearly labelled debug kit could allow read-only access; the normal kit never.

Not reachable whatever the rules: a battery fuel gauge (the G2 has none), Wi-Fi (no
hardware), anything with fuses or secure boot.

**Rule:** no phase starts flashing hardware before Phase 4's recovery path is proven. Everything up
to Phase 3 is emulator-only and safe for autonomous work.
