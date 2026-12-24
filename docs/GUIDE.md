# Installing Pr1sme — guide

> **Status: not installable yet. Do not try to install Pr1sme on a calculator today.**
> This guide describes how installing *will* work and the safety rules it follows
> (ADR-0013). Steps marked **(planned)** do not exist yet. The guide is completed only with
> steps that have been validated on the project's own calculators. Meanwhile, everything can be
> tried in the simulator: see [Try it without a calculator](#try-it-without-a-calculator).
> The one thing prepared for a real G2 is a **RAM-only first test** that writes nothing:
> [First test on a G2](#first-test-on-a-g2-ram-boot-nothing-written) (untested on hardware).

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

## First test on a G2 (RAM boot, nothing written)

> **UNTESTED ON HARDWARE.** This is the project's first test on a real calculator (roadmap
> phase 4, ADR-0007, ADR-0013 step 1). It has been prepared and checked on a computer only; nobody
> has run it on a G2 yet. It is for a volunteer comfortable with opening electronics. It installs
> nothing: Pr1sme runs from the calculator's RAM until it is switched off.

**What it does.** The i.MX6ULL chip inside the G2 has a boot ROM that can receive a program over
USB into its RAM (NXP's *Serial Download* mode). The kit loads U-Boot, Linux and Pr1sme's root
filesystem that way, then U-Boot prints read-only facts about the unit (is secure boot open, the
fuse settings, which chips answer on the I2C buses) and starts Linux. **Nothing is written to the
calculator's flash memory (NAND), to its fuses or to its power chip (PMIC):** the kit's safety
check (`tools/g2/check.sh`) refuses to run otherwise. Switch off or press RESET and it is a
stock HP Prime again.

**What it does not do yet.** The screen stays dark: Linux has no driver for the G2's display mode
yet. The On key is not read (its chip is deliberately left alone). Everything happens in a
terminal on the computer, over the same USB cable.

### Risks, read first

| Risk | What to do |
|---|---|
| Opening the case **voids HP's warranty**, and clips or screws can break. | Only on a calculator you accept to risk. |
| **Static electricity (ESD)** can kill the board while it is open. | Work on a bare table, touch a grounded metal object first, hold the board by its edges; an ESD wrist strap is best. |
| **Shorting the wrong pad** can damage the board. | Short only the BOOT_MODE1 pad shown in zephray's photo (below), to a ground point, with fine tweezers or a wire, only while pressing RESET. Do not touch anything else. |
| **Battery**: the test runs on battery and the charger is not enabled. | Charge to **at least 50 %** in HP OS first. Switch off after the test. |
| A loose cable can stop the load half-way. | Harmless (only RAM is loaded): press RESET without the short, start again. |

### Steps

1. **Build the kit** on a Linux computer (about an hour the first time, all in
   `~/.cache/prisme`, no sudo): `tools/image/build.sh g2`. It ends with
   `G2 kit check passed`; a kit that fails its check is deleted.
2. **Let your user reach the chip's ROM without root**: create
   `/etc/udev/rules.d/70-imx-sdp.rules` (needs sudo once, your decision) containing
   `SUBSYSTEM=="usb", ATTR{idVendor}=="15a2", ATTR{idProduct}=="0080", MODE="0660", TAG+="uaccess"`,
   then `sudo udevadm control --reload`. The USB console (`/dev/ttyACM0`) needs your user in the
   `uucp` group (Arch) or `dialout` (Debian, Ubuntu).
3. **Check what will happen, without a calculator**: `tools/g2/ramboot/ramboot.sh --dry-run`.
4. **Open the calculator** (battery ≥ 50 %, switched off). Find the **BOOT_MODE1** pad: zephray
   marked it on this photo: <https://www.zephray.me/api/media/1565879188956-sdp-mode.jpg>
   (source: zephray's prinux, see `docs/HARDWARE.md` §1). The **RESET** button is on the back.
5. **Enter Serial Download mode**: connect the USB cable to the computer, short BOOT_MODE1 to
   ground, press and release RESET, then remove the short. `lsusb` must show
   `15a2:0080` (often named "SE Blank 6ULL"). If not, try again; nothing has happened yet.
6. **Run the kit**: `tools/g2/ramboot/ramboot.sh`. It checks the kit again, shows the plan,
   finds exactly one `15a2:0080` device, and asks you to type `RAM BOOT`. uuu then sends the four
   files (about 15 MB; under a minute) and starts U-Boot; the script opens the USB console.
7. **Watch the console.** U-Boot prints its banner and the diagnostics, waits 5 seconds (press a
   key to stay at its prompt; type `run pr1sme_diag` to repeat them, `run pr1sme_linux` to boot),
   then boots Linux. The console disconnects and reconnects as Linux's USB port appears; press
   Enter for a root shell. Try: `uname -a`, `dmesg | tail -50`, `cat /proc/cpuinfo`,
   `ls /dev/input`, `cat /sys/bus/iio/devices/iio:device0/in_voltage1_raw`,
   `micropython -c "print(2**100)"`, `pr1sme --python "print(1+1)"`.
8. **Return to HP OS**: unplug, make sure nothing shorts the pad, press RESET. HP OS starts as
   before; your data is untouched (Linux and U-Boot have no NAND driver: it was never accessed).

### What to report

Open an issue on the Pr1sme repository with **the log file** `ramboot.sh` wrote in the current
folder (`g2-ramboot-*.log`: the whole console), and in particular:

- the `hab_status` output (is secure boot open or closed on this unit?);
- the fuse and boot-mode registers (`md.l 0x021bc400`, `SRC_SBMR1`, `SRC_SBMR2`);
- both `i2c probe` lists (expected: `08` on bus 0 for the PMIC; `14`, `5D` or `26` on bus 1 for
  the touch controller) and the PF1550 registers;
- the Linux part: `dmesg`, whether the keypad (`imx-keypad`) and touch (`Goodix`) appeared;
- the unit: serial number's first characters and date code from the back label, HP OS version.

If anything goes wrong (no `15a2:0080`, uuu errors, no console), press RESET without the short:
HP OS starts. Report what you saw.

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
| The first RAM boot on a real G2 | A volunteer with a G2 ([First test](#first-test-on-a-g2-ram-boot-nothing-written)) |
