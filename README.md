<p align="center">
  <img src="site/assets/screens/home.png" width="320" alt="Pr1sme's home screen: a grid of apps (CAS, Calc, Graph, Python, Shell, Editor, Files, Settings, About, Program, Matrices, Solve, Stats, Sheet)">
</p>

<h1 align="center">Pr1sme</h1>

<p align="center">
  <b>An open calculator OS and boot menu for the HP Prime G2, written in Rust.</b><br>
  Calc · CAS (Giac) · Graph · Stats · Matrices · Solve · Sheet · Python · Shell · your own apps
</p>

<p align="center">
  <a href="https://ancarsenat.github.io/prisme/">Website</a> ·
  <a href="docs/GUIDE.md">Guide</a> ·
  <a href="docs/APPS.md">Apps</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="docs/DECISIONS.md">Decisions</a>
</p>

> Public name **Pr1sme**; technical name **`prisme`** (repo, crates, directories, binaries).
> Pr1sme is an independent project. It is **not affiliated with, endorsed by or supported by
> HP Inc.** "HP" and "HP Prime" are trademarks of their owner, used here only to say which
> calculator Pr1sme runs on.

Pr1sme replaces the calculator software of an HP Prime **G2** (NXP i.MX6ULL, ARM Cortex-A7)
with an open one: its own NAND loader and boot menu, U-Boot, a small Linux, and `pr1sme`, a
calculator environment written in Rust on top of the Giac computer algebra system. It is built
to feel like a calculator (quick wake, the G2's keys and layout), not like a slow Linux box.
Everything also runs in a desktop simulator, so you can try it, and develop for it, without a
calculator.

<table>
  <tr>
    <td><img src="site/assets/screens/calc.png" width="320" alt="Calc app in Textbook entry: fractions, roots and powers with their results"></td>
    <td><img src="site/assets/screens/graph.png" width="320" alt="Graph app plotting several functions on a grid"></td>
  </tr>
  <tr>
    <td align="center">Calc (Textbook, Algebraic, RPN)</td>
    <td align="center">Graph</td>
  </tr>
  <tr>
    <td><img src="site/assets/screens/cas.png" width="320" alt="CAS app with two plots drawn in its history"></td>
    <td><img src="site/assets/screens/sheet-chart.png" width="320" alt="Sheet app showing a bar chart, dark theme"></td>
  </tr>
  <tr>
    <td align="center">CAS (the real Giac engine)</td>
    <td align="center">Sheet, with charts (dark theme)</td>
  </tr>
  <tr>
    <td><img src="site/assets/screens/python.png" width="320" alt="Program editor with a Python script using the prisme module"></td>
    <td><img src="site/assets/screens/boot-menu.png" width="320" alt="Pr1sme's boot menu: HP OS, Pr1sme, USB loading mode, Power off"></td>
  </tr>
  <tr>
    <td align="center">Python programs</td>
    <td align="center">The boot menu (in the NAND loader)</td>
  </tr>
</table>

The screenshots are the project's golden test images, drawn by the real code at the G2's
320×240 and shown here at 2×.

## Features

- **Apps**: Calc (Textbook, Algebraic, RPN, RPN+), **CAS** with the real Giac 2.1.0 engine,
  Graph (functions, polar, parametric, implicit, inequalities, analysis), Stats (one and two
  variables, fits), Matrices and lists, Solve (equations, systems), **Sheet** (a spreadsheet with
  charts, sharing lists and matrices with the other apps), Program, Editor, Files, Settings and a
  real **Shell**. What each does: [`docs/APPS.md`](docs/APPS.md).
- **Typing the G2 way**: Shift and Alpha as on the calculator's keyboard, a Toolbox, completion
  with argument hints, tap to place the cursor.
- **One clipboard** for every app: Shift+arrows select, Shift+Help cut, Shift+View copy,
  Shift+Menu paste ([APPS.md](docs/APPS.md#cut-copy-and-paste-shifthelp-shiftview-shiftmenu)).
- **Python**: MicroPython on the calculator, in its own confined process; a `prisme` module for
  the CAS, the calculator's variables, the screen, keys, menus and forms; program functions
  callable from Calc and the CAS ([`docs/PYTHON.md`](docs/PYTHON.md)).
- **Custom apps**: Rust apps with the SDK ([`docs/SDK.md`](docs/SDK.md)), and native programs
  installed as confined custom apps, **Doom** (doomgeneric + Freedoom) being the first
  ([APPS.md](docs/APPS.md#custom-apps-and-doom)).
- **Off and quick wake**: Shift+On suspends to RAM and keeps everything; On wakes it in about a
  second. The real power-off is in Settings > System.
- **Exam mode** (Settings > Exam): blocks CAS, Python, Shell, Editor and Files, hides custom
  apps, shows a red EXAM badge on every screen, and a build check says whether the firmware is a
  clean official release (ADR-0014, ADR-0016). It never imitates HP's exam mode.
- **Its own boot menu**: a small loader in the NAND's boot blocks starts Pr1sme, shows a menu
  (3 + RESET) or enters the chip's USB loading mode (2 + RESET).
- **Pr1sme alone in the NAND, files kept**: installed from a computer over USB; your files live in
  a UBIFS volume on the NAND and survive Off, RESET and power cuts.
- **The way back**: a fast restore puts HP's firmware back from your own backup of the
  calculator.

## Status

Pr1sme is **pre-alpha**. It runs on the project's own G2 (one unit so far); other production lots
may differ.

| | |
|---|---|
| **Works in the simulator and on emulated ARM** | every app above; the tests run on the host and under `qemu-arm` in CI |
| **Confirmed on one G2** | RAM boot over USB (U-Boot, Linux, USB console, keypad, touch, battery voltage, MicroPython); the display; the NAND loader's default start and USB loading mode; the read-only NAND backup and the HP restore proof; Pr1sme alone in the NAND, started from RESET with no key (about 20 s); Off and quick wake |
| **Implemented, being tested on hardware** | files kept on the NAND (UBI/UBIFS, a fix just landed); the boot menu (fixes in progress); battery charging (U-Boot turns the PF1550's charger on, Linux shows charging and full) |
| **Not there yet** | PrimeLink's one-command installer; signed releases |

**Installing Pr1sme in the NAND erases HP's firmware and HP OS's storage** (your HP files, apps
and settings). HP OS comes back only through the restore from the backup you took first. Running
Pr1sme next to HP OS, the original plan (ADR-0001), turned out unsafe: HP's flash layer uses
nearly the whole NAND ([install design §10](docs/pr1sme/install-design.md)). Details and every
open question: [`docs/GUIDE.md`](docs/GUIDE.md), [`docs/ROADMAP.md`](docs/ROADMAP.md),
[`docs/HARDWARE.md`](docs/HARDWARE.md).

## Quick start

### 1. In the simulator (no calculator)

You need Rust (the toolchain is pinned by `rust-toolchain.toml`) and, on Linux, the X11/Wayland
headers (`libxkbcommon-dev libwayland-dev libx11-dev` on Debian/Ubuntu).

```
git clone https://github.com/AnCarsenat/prisme
cd prisme
cargo run -p prisme-sim            # light theme
cargo run -p prisme-sim -- --dark  # dark theme
```

The PC keyboard stands in for the G2's (Tab is Shift, Alt is Alpha, F1–F12 the top keys), the
mouse for your finger: [`tools/sim/README.md`](tools/sim/README.md). Without Giac the CAS says so;
to build the real CAS (Giac 2.1.0, checked against a pinned SHA-256, about 15 minutes):

```
tools/giac/build-host.sh
PRISME_GIAC_DIR=~/.cache/prisme/giac/install cargo run -p prisme-sim --features giac
```

The real system image (Linux, BusyBox, MicroPython, Pr1sme with Giac) also boots in QEMU's
i.MX6UL machine: `tools/image/build.sh`, then `tools/image/run-qemu.sh --gui`
([`tools/image/README.md`](tools/image/README.md)).

### 2. On a G2, from RAM (nothing written)

The first test writes nothing to the calculator: U-Boot, Linux and Pr1sme are sent into its RAM
over USB through the chip's boot ROM, and RESET gives back HP OS untouched. The very first time,
entering the USB loading mode needs the case opened and a pad shorted. Read the risks first:
[First test on a G2](docs/GUIDE.md#first-test-on-a-g2-ram-boot-nothing-written).

```
tools/image/build.sh g2              # the RAM-boot kit (checked by tools/g2/check.sh)
tools/g2/ramboot/ramboot.sh --dry-run
tools/g2/ramboot/ramboot.sh          # with the calculator in USB loading mode
```

### 3. Back up, then install in the NAND

Before anything is written, take the **read-only backup** of the whole NAND and keep two copies:
it is the only way back to HP OS
([Backing up](docs/GUIDE.md#backing-up-the-calculators-storage-phase-1-read-only)). Then prove
the restore, install the loader, and install Pr1sme, each step with a `--dry-run` that touches no
USB device and a typed confirmation:
[Pr1sme alone in the NAND](docs/GUIDE.md#pr1sme-alone-in-the-nand-install-and-boot) and
[Back to HP OS](docs/GUIDE.md#back-to-hp-os-fast-restore-from-the-backup).

## Safety

Pr1sme runs below any OS and can make a calculator unbootable. The rules it follows
([`docs/SECURITY.md`](docs/SECURITY.md), ADR-0007, ADR-0013):

- **Backup first.** Nothing is written to the NAND before a full, twice-read backup exists; every
  write follows a plan you read first, is read back and compared, and is refused when something is
  not as expected.
- **Never written**: the chip's fuses (no secure-boot lock-in, ever). The power chip (PMIC) is
  read-only with **two exceptions**, approved by the owner, both in U-Boot (read-modify-write,
  read back, only after checking the chip's ID): the PF1550's LDO1, the panel's supply, to
  3.3 V; and the charger: U-Boot turns it on (500 mA in and charge current), Linux sets the
  charge current for the source (up to 1000 mA on a wall charger, with the battery's thermistor
  watched) and, with "Charge to 90%", the charge voltage 4.10 V instead of HP's 4.20 V (never
  higher), from a fixed table pinned by the check.
  Every kit is scanned by `tools/g2/check.sh`, which refuses any other fuse or PMIC write path,
  and any NAND write path a kit is not meant to have.
- **The way out stays reachable**: the loader's USB loading mode (2 + RESET) and the restore tools
  work whatever else is in the NAND.
- **Exam mode is never weakened**: no stealth mode, nothing that imitates HP OS; which firmware is
  allowed remains the exam's decision (ADR-0009, ADR-0014).
- **Flashing is a human step.** No automation or agent runs on-hardware steps; CI only builds,
  tests and emulates.

## Project layout

```
crates/            shared Rust crates: ui, hal, hal-linux, math, cas (Giac FFI), fs, python, sdk
payloads/
  linux-calc/      the pr1sme launcher, its apps, the device backend, custom apps (Doom)
  baremetal/       bare-metal probe, booted on QEMU by CI
platform/          G2 support: the NAND loader and boot menu (g2-loader), the NAND write window
boot/              the boot contract
tools/
  sim/             desktop simulator
  image/           Buildroot image and G2 kits (U-Boot, Linux, root filesystem)
  g2/              RAM boot, backup, install, restore scripts and the kit checker
  recovery/        NAND restore and install writers
  giac/ micropython/ font/ emu/
templates/app/     a template Rust app
docs/              guide, apps, architecture, decisions, hardware, roadmap, security
site/              the website: landing page and documentation build
```

## Contributing

Development is emulator-first: you need no G2 for most of the tree. Read
[`AGENTS.md`](AGENTS.md) (the binding workflow) and [`docs/DECISIONS.md`](docs/DECISIONS.md)
(why things are the way they are).

- Short branches, Conventional Commits, one concern per PR, squash-merge.
- **`tools/gauntlet.sh`** is the gate: `fmt`, `clippy -D warnings`, host and golden-image tests,
  the same tests on emulated ARM (`qemu-arm`), `cargo deny`, a secret scan; `--emu` adds a boot of
  the bare-metal probe on QEMU's i.MX6UL board. CI runs exactly this script.
- Golden images change only with `UPDATE_GOLDEN=1 cargo test`, reviewed in the PR.
- Critical paths (`boot/`, NAND and power code, flashing and recovery tools, CI, licence files)
  need the maintainer's review (`CODEOWNERS`).
- The website: `site/build.sh` ([`site/README.md`](site/README.md)).

## Licence and credits

Pr1sme is **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). It links Giac (GPL-3.0), so the combined
work is GPL-3.0. Third-party work it imports or builds is listed, with sources, revisions and
licences, in [`NOTICE`](NOTICE):

- **zephray**'s HP Prime G2 ports: the G2 board support (U-Boot DCD, Linux device tree data, the
  serial-RGB display and panel patches) is adapted from them (GPL-2.0-or-later; the device tree
  GPL-2.0-only).
- **doomgeneric** (Id Software, Chocolate Doom, doomgeneric contributors; GPL-2.0-or-later) for
  the optional Doom custom app, with **Freedoom** Phase 1 (BSD-3-Clause) as its game data.
- **Giac/Xcas**, MicroPython, U-Boot and Linux are built from pinned sources, checked by hash or commit
  (`tools/giac`, `tools/micropython`, `tools/image`).

Pr1sme is free software built in spare time. If it is useful to you, you can support the work on
Ko-fi: <https://ko-fi.com/ancar>.

Related: [PrimeLink](https://github.com/AnCarsenat/PrimeLink), a USB connectivity tool for the HP
Prime (separate project).
