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
  `tools/image/run-qemu.sh --smoke` checks it boots, draws, takes keys and restarts. Next: the
  G2 board files once hardware facts are confirmed (`tools/image/external/board/g2`), a
  trimmed kernel.
- Rust launcher: touch grid, app lifecycle, backlight/battery stubs.
- Suspend-to-RAM in emulation where modelable; real STR deferred to hardware.

## Phase 3 — CAS
- CAS app, engine interface and Giac shim — done (`prisme-cas`, `giac` feature).
- Build Giac 2.1.0 for the host (simulator), then cross-build for the target. (ADR-0005)
- Rust FFI crate around libgiac; CAS app in the launcher; Python `cas` binding.
- Measure RAM/perf; trim Giac feature set to fit. Compare capability vs HP's Giac 1.5.0.

## Phase 4 — Hardware bring-up (gated, human-run)
- Hardware facts gathered so far, with sources and confidence: [HARDWARE.md](HARDWARE.md).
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

**Rule:** no phase starts flashing hardware before Phase 4's recovery path is proven. Everything up
to Phase 3 is emulator-only and safe for autonomous work.
