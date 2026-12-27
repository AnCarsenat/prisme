# Pr1sme

> Public name **Pr1sme**; technical name **`prisme`** (repo, crates, directories, binaries).

An open, non-destructive boot platform for the **HP Prime G2** calculator.

Prisme turns the G2 into a device that can boot more than one operating system from a menu,
run native code, and host firmwares written by anyone — **without erasing or replacing HP's own
firmware**. Its default payload is a Linux-based calculator environment with a real computer
algebra system (Giac/Xcas), a touch GUI, and native apps, tuned to behave like a calculator
(instant-on, long battery), not like a slow Linux box.

> Status: **design / pre-alpha.** No hardware flashing yet. Everything here is architecture and
> tooling. See [`docs/ROADMAP.md`](docs/ROADMAP.md).

---

## Why this exists

The HP Prime G2 has capable hardware — an ARM Cortex-A7 SoC (NXP i.MX6ULL), hundreds of MiB of
RAM, a color touchscreen, a full keyboard, and a large NAND — but the only officially supported
way to write software for it is PPL, an interpreted on-calculator language. Native code is not
offered.

The G2's SoC is, however, **open at the hardware level**: it burns no root-of-trust, and its
serial-download (SDP) boot mode will run unsigned code. The lock is only in HP's *firmware*,
which refuses to flash unsigned images over USB. So native, multi-OS use is a legitimate
bare-metal exercise — the same category as the existing U-Boot ports, Linux ports, and community
firmwares — not a defeat of a security fuse.

Existing alternatives don't fit:

- **Lefony / Upsilon** port the NumWorks environment. NumWorks is far weaker hardware (small
  screen, keypad-only, little RAM), so these underuse the G2 and ship only a light symbolic
  engine (Poincaré), weaker than the Giac CAS the G2 already runs under HP's firmware.
- **KhiCAS** (the full Giac engine as an app) exists only for the G1 and for NumWorks, not the G2.
- **Linux / U-Boot ports** are foundations, not a usable calculator.

Prisme's goal: use the hardware properly, keep HP OS intact, and give the community a stable base
to build on.

## What Prisme is (and isn't)

**Is:**
- A **multiboot host**: U-Boot + a FIT-based boot menu that lists HP OS and any number of
  community firmwares, picks one, and launches it.
- A **boot contract**: a documented image format so other people can ship their own firmware as a
  menu entry.
- A **default payload**: a minimal Linux calculator with Giac/Xcas, a Rust touch-GUI launcher, and
  native apps.
- **Non-destructive**: HP OS always remains bootable; a known-good recovery slot is always present.
- **Emulator-first**: nearly all development and CI run without hardware, so work is safe and fast.

**Isn't:**
- Not a reverse-engineering or defeat of HP's signed firmware. We never modify HP OS; we boot
  alongside it.
- Not a tool to defeat exam lockdown. Prisme is an educational/engineering platform; see
  [`docs/SECURITY.md`](docs/SECURITY.md).
- Not for the G1 (different, looser hardware — already well served by Upsilon/KhiCAS).
- Not a general-purpose Linux distro, nor Windows, nor a NumWorks clone.

## Architecture at a glance

```
SoC boot ROM
  └─ U-Boot SPL  (falcon mode: can jump straight to a kernel for fast boot)
       └─ U-Boot + FIT boot menu          ← the stable public base ("the platform")
            ├─ HP OS           (untouched, chainloaded)     ← always present
            ├─ Prisme Linux    (default payload)            ← the "good calc"
            │     └─ Rust launcher → Giac/Xcas · calc · plots · Python · editor
            ├─ <community firmware A>       (any conforming FIT image)
            ├─ <community firmware B>
            └─ recovery        (known-good, never overwritten by updates)
```

Two layers, decoupled on purpose:

1. **The platform** — U-Boot, the FIT boot contract, the NAND layout, the G2 hardware drivers.
   Stable, versioned, security-sensitive. This is what makes Prisme a *host* for other firmwares.
2. **Payloads** — the default Linux calculator, a possible bare-metal build, and third-party
   firmwares. Replaceable, listed in the menu. Choosing or changing a payload is not a lifetime
   commitment.

Details: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). The reasoning behind each major choice —
Linux vs bare-metal, Rust, Giac, FIT multiboot, install/recovery, licensing — is in
[`docs/DECISIONS.md`](docs/DECISIONS.md), which is the most important document to read.

## The "good calc" question

A Linux calculator is only acceptable if it *feels* like a calculator. Prisme's answer:

- **Suspend-to-RAM is the "off" button.** The G2 rarely cold-boots; it sleeps. i.MX6ULL deep-sleep
  keeps DRAM in self-refresh, resume is under a second — instant-on.
- **Falcon-mode cold boot** (SPL → kernel directly), built-in drivers, no init system beyond a
  minimal launcher: a few seconds, and rare.
- **Battery:** tickless kernel, cpuidle/DVFS, aggressive backlight management. In active use the
  backlight dominates and is identical to any firmware; standby is self-refresh. Target: within
  ~10% of bare-metal.

See the discussion in [`docs/DECISIONS.md`](docs/DECISIONS.md) (ADR-0003).

## Hardware (to verify against real units)

| | |
|---|---|
| SoC | NXP i.MX6ULL, ARM Cortex-A7 (single core) |
| RAM | DDR3L, 256–512 MiB *(verify per unit; NAND OOB layout varies)* |
| Storage | NAND flash |
| Display | 320×240, 16-bit color, touch |
| Input | matrix keyboard + touchscreen |
| Boot | SoC ROM → SDP (USB) recovery; NAND |
| Install path | **open question**: Lefony's USB installer requires exact HP build 15751; whether a USB path exists for Pr1sme, or SDP (case open) is required, is not yet known |

Unverified values are marked; confirming them on real hardware is an early roadmap item.

## Repository layout (planned)

```
docs/            design, decisions, roadmap, security
boot/            U-Boot config, SPL/falcon, FIT image definitions, boot menu
platform/        G2 hardware support: NAND, display, keyboard, touch, power/suspend
payloads/
  linux-calc/    kernel config, minimal rootfs, Rust launcher + apps, Giac integration
  baremetal/     (optional, later) bare-metal payload
tools/           emulator harness, image builders, flashing/recovery helpers (host-side)
```

## Installing

Not installable yet. [`docs/GUIDE.md`](docs/GUIDE.md) explains how installing will work —
next to HP OS, fully reversible, verified at every step — and what it is waiting for.

## Try it

The home screen, **Calc** (Textbook, Algebraic, RPN or RPN+), **Graph** (functions, polar,
parametric, implicit, inequalities; Fcn analysis), **CAS** (the real Giac engine, see below),
**Python** (a shell and `.py` scripts, with `micropython` or `python3` from your computer) and
**Shell** (a Linux-style system shell) run in a desktop simulator —
no calculator needed:

```
cargo run -p prisme-sim            # light theme
cargo run -p prisme-sim -- --dark  # dark theme
```

Without Giac the CAS app says so. To run the real CAS, build Giac 2.1.0 once (checked against a
pinned SHA-256, about 15 minutes, into `~/.cache/prisme/giac`), then turn the feature on:

```
tools/giac/build-host.sh
PRISME_GIAC_DIR=~/.cache/prisme/giac/install cargo run -p prisme-sim --features giac
PRISME_GIAC_DIR=~/.cache/prisme/giac/install cargo test -p prisme-cas --features giac
```

For the calculator itself (ARMv7, static musl), `tools/giac/build-arm.sh` cross-builds GMP, MPFR
and Giac with Bootlin's toolchain, every download checked against a pinned SHA-256; the CAS tests
then run on emulated ARM:

```
tools/giac/build-arm.sh
tools/giac/arm-env.sh cargo test -p prisme-cas --features giac --target armv7-unknown-linux-musleabihf \
    --target-dir target/arm-giac
```

Keys and limits: [`tools/sim/README.md`](tools/sim/README.md). Tests run on your machine and on
emulated ARM (`qemu-arm`):

```
cargo test --workspace
cargo test --workspace --exclude prisme-sim --target armv7-unknown-linux-musleabihf
```

## Getting involved

Development is emulator-first; you do not need a G2 to contribute to most of the tree. Real
flashing is a deliberately gated, human-run step (it carries brick risk and may require the SDP
recovery path). Read [`AGENTS.md`](AGENTS.md) for the workflow and
[`docs/SECURITY.md`](docs/SECURITY.md) before touching anything in `boot/` or `tools/`.

## Support

Pr1sme is built in the open, in free time. If it is useful to you, or you would like to see it on
more calculators sooner, you can support the work on Ko-fi: <https://ko-fi.com/ancar>. Sponsoring
pays for test hardware (G2 units to validate installs on more board revisions) and time.

## License

GPL-3.0-or-later. Prisme links Giac (GPL-3.0), so the combined work is GPL-3.0. Reused components
keep their own licenses (U-Boot GPL-2.0-or-later, Linux GPL-2.0-only as a separate kernel). See
[`LICENSE`](LICENSE) and component notices.

## Related

- [PrimeLink](https://github.com/AnCarsenat/PrimeLink) — the author's USB connectivity tool for the
  HP Prime (used to talk to HP OS over USB; separate project).
