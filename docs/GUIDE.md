# Installing Pr1sme — guide

> **Status: not installable yet. Do not try to install Pr1sme on a calculator today.**
> This guide describes how installing *will* work and the safety rules it follows
> (ADR-0013). Steps marked **(planned)** do not exist yet. The guide is completed only with
> steps that have been validated on the project's own calculators. Meanwhile, everything can be
> tried in the simulator: see [Try it without a calculator](#try-it-without-a-calculator).

## What installing does — and doesn't

- **Your HP Prime stays an HP Prime.** Pr1sme is added *next to* HP OS. At power-on a menu lets
  you choose HP OS or Pr1sme. HP OS, its apps and your data are never modified.
- **You can go back at any time.** Uninstalling restores the calculator exactly as it was,
  from a copy taken before installing.
- **Nothing unverified is written.** The installer checks the image before writing, reads
  back everything it wrote, and stops instead of guessing when anything is unexpected.
- **Exams:** HP's exam mode certifies HP OS. Boot HP OS for exams; check your exam's rules before
  using any custom firmware.

## Before you start

| You need | Why |
|---|---|
| An HP Prime **G2** | Pr1sme targets the G2 only. The installer checks the model and stops on anything else. |
| Battery above 50 %, or the calculator charging | Power loss during a write is the main risk. |
| A **good USB data cable**, plugged straight into the computer (no hub) | A loose or charge-only cable is the second risk. If the calculator disconnects when the cable moves, change cable or port first. |
| [PrimeLink](https://github.com/AnCarsenat/PrimeLink) on Linux, Windows or macOS | It does the backup, the install, the check and the uninstall. |
| About 20 minutes | Most of it is the backup and the verification. |

## 1. Back up your calculator (works today)

This is worth doing whether or not you ever install Pr1sme:

```
primelink backup -o ~/prime-backup
```

or, in the PrimeLink window: **Backup**. It saves your programs, apps, notes, variables and
settings to a folder you can restore from with `primelink push`.

## 2. Check your calculator (planned)

```
primelink pr1sme check
```

Read-only. Reports the model, the HP OS build and whether this Pr1sme release supports them.
If it says *not supported*, stop here — nothing has been changed.

## 3. Install (planned)

```
primelink pr1sme install pr1sme-<version>.img
```

or **Install Pr1sme** in the PrimeLink window. The installer:

1. Checks the image (hashes, and the signature for official releases).
2. Saves a raw copy of every area of the calculator's memory it is about to change, with
   checksums, in PrimeLink's data folder. **This copy is what makes uninstalling possible —
   keep it.** The installer also tells you where it is.
3. Writes only Pr1sme's own area and the boot menu entry. HP OS is never written.
4. Reads everything back and compares. On any difference, it puts the saved copy back and stops.
5. Restarts the calculator into the boot menu and asks you to start **HP OS once**, to confirm
   it still works, before calling the install done.

**Do not unplug the cable or press On while the installer says "writing".** If it happens
anyway, see [Recovery](#recovery).

## 4. Using both systems

- **Power on**: the boot menu appears for a moment; the last choice starts automatically.
  *(Key to hold for the menu: to be decided with the hardware.)*
- **In Pr1sme**: plug the calculator in, and its files appear in your file manager like a
  phone's (MTP). PrimeLink also mounts it as a folder, mirrors the screen, and installs apps.
- **In HP OS**: PrimeLink works as it does today.

## 5. Uninstall (planned)

```
primelink pr1sme uninstall
```

Puts back the copy saved in step 3.2, verifies it, and restarts into HP OS. The calculator is
then exactly as it was before installing.

## Recovery

If an install is interrupted (cable pulled, battery empty):

1. Plug the calculator in and charge it.
2. Run `primelink pr1sme recover`. *(planned)* It finds the saved copy and restores it.

If the calculator does not respond over USB at all, recovery goes through the SoC's own
recovery mode. **That route will only be written here once it has been tested on the
project's calculators.** Until then, do not try it from instructions found elsewhere — open an
issue on the Pr1sme repository instead.

## Try it without a calculator

Everything in Pr1sme today runs in the desktop simulator (Rust needed):

```
git clone https://github.com/AnCarsenat/prisme
cd prisme
cargo run -p prisme-sim            # light theme
cargo run -p prisme-sim -- --dark  # dark theme
```

Keys: [`tools/sim/README.md`](../tools/sim/README.md).

### The real system image, in QEMU

To try the Linux system the calculator will run (Linux, BusyBox, MicroPython and Pr1sme with
Giac, in an initramfs), boot it in QEMU's i.MX6UL machine, the G2's chip family. Linux only;
needs Rust and `qemu-system-arm` 11.1 or later. The first build downloads and compiles
everything (about an hour, 4 GB, all in `~/.cache/prisme`, no sudo):

```
tools/image/build.sh            # downloads (checked against pinned hashes) and builds
tools/image/run-qemu.sh --gui   # boots it in a window; your keyboard and mouse drive Pr1sme
```

Your PC keyboard types as in the simulator; the mouse is the touch screen. Details, sizes and
what QEMU does not model (the G2's own keypad, battery): [`tools/image/README.md`](../tools/image/README.md).

## What this guide is waiting for

| Step | Waiting for |
|---|---|
| Check / install / uninstall / recover commands | PrimeLink's Pr1sme backend (ADR-0012) and the installer (ADR-0013) |
| How the installer reaches the boot area | Validating a route on real units (open question in `DECISIONS.md`) |
| Boot menu key | Hardware bring-up (roadmap phase 4) |
| Supported HP OS builds | Validation on real units |
