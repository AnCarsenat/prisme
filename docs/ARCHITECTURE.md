# Architecture

Companion to [`DECISIONS.md`](DECISIONS.md), which argues the choices. This document describes the
resulting system.

## Boot chain

```
i.MX6ULL boot ROM
  │   (on reset: tries NAND; SDP/USB if forced — recovery path)
  ▼
U-Boot SPL
  │   falcon mode: for the default payload, SPL can load and jump straight
  │   to a prepared kernel image + DTB, skipping full U-Boot, for fast cold boot.
  │   Held/menu request falls through to full U-Boot.
  ▼
U-Boot proper  ──────────────  the platform / boot contract
  │   presents the FIT boot menu; validates FIT hashes; hands off.
  ├─► HP OS            chainloaded, unmodified, always present
  ├─► Prisme Linux     default payload (falcon-boostable)
  ├─► community FIT    any conforming image
  └─► recovery         known-good, write-protected against normal updates
```

- **Falcon mode** keeps the common cold boot short; the menu is still reachable by holding a key at
  power-on.
- **Suspend-to-RAM** is the normal "off". Most power cycles never touch this chain at all — the
  device resumes from DRAM self-refresh.

## NAND layout (draft — sizes TBD on hardware)

| Region | Writable by updates | Notes |
|---|---|---|
| HP OS | no | sacred; read-only in all normal ops (ADR-0001) |
| U-Boot / SPL | gated | platform; changing it is a high-risk, reviewed op |
| Boot env / menu config | yes | lists payloads |
| Payload slot(s) | yes | Prisme Linux + community firmwares |
| Recovery (known-good) | no | never overwritten by normal updates (ADR-0006) |

An update writes only payload slots and env. The bootloader and recovery regions change only in
explicit, human-run, backed-up operations.

## Boot contract (to be frozen early)

A Prisme-bootable firmware is a **FIT image** providing:
- a kernel (or bare-metal) image node with declared load + entry addresses,
- optional DTB node,
- a configuration node selecting them,
- FIT hashes (integrity), optional FIT signatures.

The platform guarantees a defined machine state at handoff: clocks up, DRAM initialized, display
panel initialized to a known mode, keyboard/touch controllers reachable at documented addresses,
and a documented memory map. Payloads must not assume anything not in the contract. The frozen spec
will live in `boot/CONTRACT.md`.

## Platform hardware support (`platform/`)

Bring-up, mostly reused/adapted from existing G2 work (U-Boot forks, zephray's Linux port) and
mainline i.MX6ULL support:

- **DRAM init** (SPL / DCD).
- **NAND** driver + the correct OOB layout for the unit (varies — see open questions).
- **Display**: 320×240 16-bit panel init + framebuffer.
- **Keyboard**: matrix scan.
- **Touch**: controller driver.
- **Power/suspend**: deep-sleep (DSM) entry/exit, DRAM self-refresh, wake sources, backlight control.
  This is a headline feature, not an afterthought (ADR-0003).

## Default payload: Prisme Linux (`payloads/linux-calc/`)

- **Kernel**: minimal i.MX6ULL config, drivers built in, tickless (NO_HZ_IDLE), cpuidle + cpufreq,
  suspend-to-RAM enabled and tested.
- **Rootfs**: minimal. No systemd. A single init that launches the GUI; busybox for the rest.
- **Launcher** (Rust, `armv7-unknown-linux-gnueabihf`): full-screen touch grid; opens apps; owns
  suspend-on-"off", backlight, battery readout.
- **Apps**: CAS (Giac via Rust FFI, ADR-0004/0005), a calculator, graphing/plots, a Python
  environment with a `cas` binding, a code editor. Apps are separate processes or launcher modules;
  TBD.
- **CAS integration**: a thin Rust crate wraps libgiac; the launcher and Python both call through it.

### Device backend (`crates/hal-linux`, `payloads/linux-calc/device`)

The launcher talks to a `prisme_hal::Platform`. On Linux that is `prisme-hal-linux`: `/dev/fb0`
(fbdev, 16/24/32 bpp), evdev keys and touch found by capability, sysfs backlight and battery
(power_supply, or the G2's ADC voltage through IIO), `poll(2)` for waiting. It is a separate
crate so `prisme-hal` stays `no_std` without `libc`. The `pr1sme` binary (`/usr/bin/pr1sme` in
the image) opens it, keeps the apps' files on disk with `prisme_fs::DiskFs`, and runs the
launcher until SIGTERM. Off (Shift+On, and an idle timer) suspends to RAM on the G2
(`PRISME_OFF=mem`, to be proven on a unit: `docs/HARDWARE.md` §1.5); while asleep the RTC wakes
it hourly to check the battery, and it runs `pr1sme-poweroff` at a low battery or after 72 h so a
forgotten calculator does not drain its cell (the SNVS power-off request, no PMIC driver);
Settings > System > Power off runs it too. Keymap, settings and
file layout: [`payloads/linux-calc/README.md`](../payloads/linux-calc/README.md).

## Optional payload: bare-metal (`payloads/baremetal/`)

Reserved by ADR-0002/0003 for a later instant-on build. Would be `no_std` Rust on Cortex-A7 with its
own GUI and a bare-metal Giac port. Not an initial target.

## Host tooling (`tools/`)

- **Emulator harness**: QEMU-class i.MX6ULL model plus a display/input shim, so images boot and are
  smoke-tested without hardware (ADR-0007). Used by CI.
- **Image builder**: assembles FIT images from kernel/rootfs/payload artifacts.
- **Flashing / recovery helpers**: host-side, for the gated human hardware step — including SDP
  recovery and known-good restore. These never run in automation.

## Data flow for "turn it on and compute"

1. Resume from suspend (sub-second) → launcher already in RAM. (Cold path: falcon boot → launcher.)
2. Tap the CAS app → launcher starts/raises it.
3. Input via keyboard/touch → Rust app → libgiac FFI → result rendered to the framebuffer.
4. "Off" → launcher triggers suspend-to-RAM; backlight off; DRAM self-refresh.
