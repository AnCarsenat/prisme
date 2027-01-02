# Installing Pr1sme — guide

> **Status: pre-alpha, for volunteers comfortable with opening electronics.** Everything can be
> tried in the simulator first: [Try it without a calculator](#try-it-without-a-calculator).
> On a real G2, in order: the **RAM-only first test**, which writes nothing
> ([First test on a G2](#first-test-on-a-g2-ram-boot-nothing-written), works on one unit); the
> **read-only backup** of the calculator's storage
> ([Backing up](#backing-up-the-calculators-storage-phase-1-read-only)); the
> [restore proof](#back-to-hp-os-fast-restore-from-the-backup); then
> [Pr1sme alone in the NAND](#pr1sme-alone-in-the-nand-install-and-boot), which **erases HP's
> firmware and HP OS's storage** until the restore puts them back. Each section says what has been
> tested on hardware.
>
> Sections 1 to 5 below describe the PrimeLink installer planned at first (ADR-0012, ADR-0013),
> with Pr1sme *next to* HP OS. That coexistence was found unsafe (HP's flash layer uses nearly
> the whole NAND, [install design §10](pr1sme/install-design.md)); steps marked **(planned)** do
> not exist.

## What installing does — and doesn't (the first plan)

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

**Charging** (being tested): U-Boot turns the PMIC's charger on at every start, so the battery
charges on USB under Pr1sme too ([Charging](#charging)). **What it does not do yet.** The display (milestone 2) showed its first picture on 2026-12-27 and
is being tuned ([Tuning the display](#tuning-the-display)): if the screen stays dark, everything still works in a terminal on the computer, over the same USB
cable.

**Confirmed on one unit (2026-12-27):** U-Boot and Linux boot from RAM, the USB console, the
keypad, the touch controller (Goodix GT5688), the battery voltage and MicroPython all work; the
screen stayed dark (no display driver in milestone 1). Details: `docs/HARDWARE.md`.

**Fast typing (since the kit after a149646).** The kernel's keypad driver now scans every 4 ms
and accepts a press or release after 8 ms (it was 30-40 ms, and fast taps were lost). To check on
the calculator: `dmesg | grep imx-keypad` shows `scan every 4000 us, 2 stable scans`; then
`timeout 10 cat /dev/input/event0 > /tmp/k; wc -c /tmp/k` while tapping one key quickly 20 times:
expect 1920 bytes (6 events of 16 bytes per tap). Each tap counts once; a key that seems to
press twice (contact bounce) would mean the 8 ms is too short for this unit (report it; the values
are in the G2 device tree, `pr1sme,scan-period-us` and `pr1sme,stable-scans`).

### Risks, read first

| Risk | What to do |
|---|---|
| Opening the case **voids HP's warranty**, and clips or screws can break. | Only on a calculator you accept to risk. |
| **Static electricity (ESD)** can kill the board while it is open. | Work on a bare table, touch a grounded metal object first, hold the board by its edges; an ESD wrist strap is best. |
| **Shorting the wrong pad** can damage the board. | Short only the BOOT_MODE1 pad shown in zephray's photo (below), to a ground point, with fine tweezers or a wire, only while pressing RESET. Do not touch anything else. |
| **Battery**: the test may run on battery; charging under Pr1sme is new and being tested. | Charge to **at least 50 %** first. Switch off after the test. |
| A loose cable can stop the load half-way. | Harmless (only RAM is loaded): press RESET without the short, start again. |

### Steps

**The easy way: PrimeLink.** [PrimeLink](https://github.com/AnCarsenat/PrimeLink) walks you through
these steps: `primelink pr1sme check` checks this computer read-only (the kit and its safety check,
uuu, USB access, disk), `primelink pr1sme ramboot` guides the opening, Serial Download mode, the
RAM boot (it runs this repository's `ramboot.sh`), the console and the report; `--dry-run` walks it
with a simulated calculator. The steps below are what it does, by hand.

1. **Build the kit** on a Linux computer (about an hour the first time, all in
   `~/.cache/prisme`, no sudo): `tools/image/build.sh g2`. It ends with
   `G2 kit check passed`; a kit that fails its check is deleted.
2. **Let your user reach the chip's ROM and the USB console without root**: create
   `/etc/udev/rules.d/71-pr1sme-g2.rules` (needs sudo once, your decision; the same rule as
   PrimeLink's, `primelink pr1sme udev-rule` prints it) containing these two lines:

   ```
   SUBSYSTEM=="usb", ATTR{idVendor}=="15a2", ATTR{idProduct}=="0080", MODE="0660", TAG+="uaccess"
   SUBSYSTEM=="tty", ATTRS{idVendor}=="0525", ATTRS{idProduct}=="a4a7", MODE="0660", TAG+="uaccess"
   ```

   then `sudo udevadm control --reload && sudo udevadm trigger` and replug. The first line is the
   i.MX boot ROM in Serial Download mode, the second the USB serial console of U-Boot and
   Pr1sme's Linux (`/dev/ttyACM0`); both only set permissions for the logged-in user.
3. **Check what will happen, without a calculator**: `tools/g2/ramboot/ramboot.sh --dry-run`.
4. **Open the calculator** (battery ≥ 50 %, switched off). Find the **BOOT_MODE1** pads: zephray
   marked them on this photo: <https://www.zephray.me/uploads/blog/2019/1565879188956-sdp-mode.jpg>
   (source: zephray's post <https://www.zephray.me/post/hp_prime_g2_linux/>, see
   `docs/HARDWARE.md` §1). On that photo, with the board held so that the USB connector
   (**J1201**) is at the top:
   - the two pads are near the top edge, slightly left of centre, straight above the main chip
     (**U501**), just left of a small vertical black component and the labels **Q605**/**D802**;
   - **RESET** is the button **SW501**, at the bottom centre;
   - the board is marked **EA656MB-6-03 03D** and dated **2018.02.05** (left edge). **If yours
     carries another marking, stop**: it may be another revision, with the pads elsewhere. Report
     it (a photo helps) instead of guessing.
5. **Enter Serial Download mode**: connect the USB cable to the computer. As zephray does, with
   the calculator **on**, short the BOOT_MODE1 pads, press and release RESET, then remove the
   short. `lsusb` must show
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
8. **Return to HP OS**: make sure nothing shorts the pad, then press RESET (unplugging first is
   fine). HP OS starts as before; your data is untouched (Linux and U-Boot have no NAND driver: it
   was never accessed). Pr1sme ran from RAM: its files are gone after the restart.

   From Pr1sme itself, **Settings > System > Restart to HP OS** does the same in software, once
   the screen works (milestone 2, untested on hardware): it asks first (Enter or OK restarts, Esc cancels),
   then Pr1sme closes and the chip is reset through its watchdog. From the console (or the Shell
   app) the same restart is **`reboot -h`** (plain `reboot` is `reboot -s`, step 9). **Remove any short on the BOOT_MODE1 pad first**, or the calculator
   restarts into USB loading mode (`15a2:0080`, dark screen) instead of HP OS; press RESET
   without the short to leave it. Not offered during Pr1sme's exam mode: leave the exam first
   (Settings > Exam, with its password). Not offered when Pr1sme was started from the NAND either
   (HP OS is erased then: [Using Pr1sme from the NAND](#using-pr1sme-from-the-nand)). Untested on hardware: whether a watchdog reset after a
   USB boot really starts HP OS, or the ROM keeps the USB mode it was started in, is an open
   question (`docs/HARDWARE.md`, open questions). Optional: try `reboot -h` in the console and
   report what happened (HP OS, or `15a2:0080` in `lsusb`).
9. **Next versions, no short**: in the console or the Shell app, run **`reboot`** (the same as
   `reboot -s`), then run the RAM boot again (step 6: `ramboot.sh` waits for `15a2:0080`) — no
   short, no opening. From Pr1sme's screen it is **Settings > System > USB loading mode**
   ("Restart into USB loading mode, for a new kit"): it asks first, then Pr1sme closes and the
   calculator waits for a computer, screen dark, until you run the RAM boot again or press RESET.
   `reboot -h` goes back to HP OS instead. **After a power-off or HP OS, the short is needed
   again** (the setting lives in the chip's reset controller until the power goes, never in its
   storage). `reboot --help` lists the options; any other option is refused. Not offered by
   Pr1sme's screen during an exam (like Restart to HP OS).

   How it works: Linux (the `pr1sme-reboot-usb` driver) sets the chip's boot-mode override, as
   U-Boot's `bmode usb` does (`SRC_GPR9 = 0x20`, `SRC_GPR10` bit 28, and `SRC_SCR` bit 0 so the
   reset is a warm one), then resets it through the watchdog. Nothing is written to the NAND,
   the fuses or the PMIC; the kit's check refuses any other write (`tools/g2/check`).
   **Untested on hardware** — please report what happened (below). If the dark screen does not
   show `15a2:0080` in `lsusb` within a few seconds, press RESET: with the short it gives USB
   loading mode as before, without it HP OS.

### What you should see now (milestone 2)

About 3 seconds after `== booting Linux from RAM`, the backlight comes on (half brightness) and
the **Pr1sme launcher** appears on the calculator's screen, as in QEMU (`tools/image/run-qemu.sh
--gui`): the app grid, the status bar with the battery level. The keypad and touch drive it; the
console stays usable. In the console:

- `dmesg | grep -i -E 'panel|mxsfb|drm|backlight|spi|serial RGB'` should show `HP Prime G2 panel
  on`, `[drm] Initialized mxsfb-drm`, `fb0: mxsfb-drmdrmfb frame buffer device`, and the timing
  and panel values in use (`serial RGB: first pixel 241 clocks after hsync …`, `panel setup: …`);
- `cat /sys/class/graphics/fb0/virtual_size` should read `320,240`;
- `cat /sys/class/backlight/backlight/brightness` (0–255) can be changed with `echo 40 > …`.

**If Pr1sme hangs**, from the console: `killall pr1sme`. Init starts it again a second later
(`pr1sme-session: pr1sme exited …; restarting`), your files are kept; `killall -9 pr1sme` if it
does not stop. From the screen, **Settings > System > Restart Pr1sme** does the same (it asks
first; not during an exam).

**Cut, copy and paste** work in every text entry and between apps: Shift+← → select (then the
arrows alone go on, Esc ends it), **Shift+Help** cuts, **Shift+View** copies, **Shift+Menu**
pastes (with nothing to paste, Shift+Menu numbers the soft keys as before). Exam mode empties
the clipboard. Details: [APPS.md](APPS.md#cut-copy-and-paste-shifthelp-shiftview-shiftmenu).

**Typing**: Shift and Alpha work as on a NumWorks (Alpha: one small letter, Alpha twice: small
letters locked, Shift+Alpha: a capital) and, **held down**, for every key pressed meanwhile: hold
Alpha and press sin, cos, tan to type `ghi`; hold Shift and Alpha for capitals, Shift alone for
the keys' second functions. Letting go leaves nothing pending. Details:
[APPS.md](APPS.md#typing-shift-and-alpha). Please report whether holding Alpha feels right on the
G2's keypad (the kernel reports each key's release, which the hold needs).

**The first test on a G2 (2026-12-27, with the kit of PR #74)** showed the launcher, sharp, but
shifted about one column to the left (the left column and the clock missing, a dark then a light
band on the right), with the colours wrong (the cream paper lavender, the red marks blue) and a
washed-out look. The kit now starts the picture 241 dot clocks after the line sync instead of
72: by our analysis (`docs/HARDWARE.md` §0) that one change fixes both the shift and the
colours. It is still **to be confirmed**: if anything is still off, tune it live (next section)
and report the values that look right.

What to report about the screen: a photo, and which of these you see:

| You see | Likely cause |
|---|---|
| The launcher, right colours, right way up, nothing cut off | it works: say so (and run `pr1sme-display --save`, report its output) |
| Cut off on one side, or a band at the edge | the horizontal or vertical start: `pr1sme-display left`/`right`/`up`/`down` (next section) |
| Wrong colours (red shown blue, paper tinted) | the byte order: `pr1sme-display dot`, then `swizzle=` (next section) |
| Washed out, too dark, banding in the grey steps | the panel's VCOM, contrast, brightness or gamma (next section) |
| Mirrored or upside down | the panel's scan direction: report it (not tunable yet) |
| Rolling, striped or noisy | the clock edge: `pr1sme-display clk=0`, then `clk=1` |
| White screen, no launcher, but the console works | run `pr1sme-display apply` (one display off/on cycle; the boot does it once since the first-boot white screen of 2026-12-28) and report it |
| Backlight on, but white or black, no picture | the panel gets less than 3.3 V (PMIC LDO1 at its 1.8 V default after a power cycle: the white screen of 2026-12-31) or did not take its setup (SPI). U-Boot's console prints `PMIC: LDO1 (panel) ...` at every start: send that line and `dmesg`; from U-Boot (a RAM boot: press a key during its 5 seconds) `i2c dev 0`, then one byte per command (this PF1550 does not auto-increment): `i2c md 0x08 0x4c 1`, `i2c md 0x08 0x4d 1` (read-only; 0x1f and bit 0 set = 3.3 V, on) |
| Completely dark, backlight off | the backlight did not start: `dmesg`, `ls /sys/class/backlight` |
| No `fb0` (`pr1sme-session: no /dev/fb0` in the console) | the display driver did not probe: `dmesg` |

### On and Off

**Confirmed on the owner's G2 (2027-01-01):** Off (Shift+On, suspend to RAM) and the quick wake
with On work.

The kit reads the **On** key through the chip's own ON/OFF button input (the SNVS), not through
the power chip (PMIC), which stays untouched. As on HP OS:

- **On**: turns the screen off (Pr1sme keeps running); On or any key turns it back on. While a
  Python script runs, On stops it.
- **Shift+On**: **Off**, at once, no question: the calculator goes to sleep (suspend to RAM)
  and **keeps everything**: open apps, files, settings, exam mode. **On** wakes it in about a
  second, as it was (the key that wakes it does nothing else). 15 minutes without a key does the
  same Off. While it sleeps it wakes itself every hour, screen dark, to look at the battery: at
  5 % or less, or after 3 days asleep, it **powers off** for real (below); never while the USB
  cable is in (charging, full, or running from USB): the checks go on, and the limits apply again
  once the cable is out.
- **Power off** (Settings > System, the last row): the real power-off, for storing the
  calculator. It asks first; the question depends on how Pr1sme was started:
  - RAM boot: *"Power off? Pr1sme runs from RAM: it and its files are lost; the next On starts
    the NAND's system (HP OS, if still there)."*
  - Pr1sme installed in the NAND ([below](#pr1sme-alone-in-the-nand-install-and-boot)): *"Power
    off? Your files are in RAM only and are lost; the next On starts Pr1sme again (about 20 s)."*
    Pr1sme has no NAND storage yet: `/home/user` lives in RAM, so **copy anything you want to
    keep to the computer first** (the USB console). Powering off is safe: HP OS being gone does
    not matter, the loader starts Pr1sme from the NAND.

  Enter (or OK) turns it off; Esc cancels. Allowed during an exam, as on HP OS (the exam ends
  with the power).
- Power off syncs the files, then asks the chip to switch the power off (one register of the
  SNVS, `SNVS_LPCR` DP_EN|TOP: the chip drops its PMIC_ON_REQ line and the PMIC turns off; no
  PMIC register is written). **Pressing On afterwards** goes through the boot ROM and the NAND,
  as RESET does: HP OS, or Pr1sme if it is installed there.
- If the power is **still on 5 seconds later**, the request did not reach the PMIC: Pr1sme says
  so in the console and **restarts the calculator** (`reboot -h`: HP OS, or Pr1sme from the NAND;
  HP OS turns itself off when idle).
- Holding On for about 5 s may cut the power by itself (the SNVS's long-press, now that it
  drives PMIC_ON_REQ): the next On starts the NAND's system again.

**If On does not bring the calculator back** after Off (Shift+On, the sleep) or Power off:
press On for a second or two, then plug in the USB cable, then press RESET (the hole on the
back). Report which one worked. RESET after a sleep that did not wake loses what was in RAM
(as a power-off). Only if none does, open the case and disconnect and reconnect the battery. If
the sleep misbehaves on your unit, `PRISME_OFF=standby` (a lighter sleep) or `PRISME_OFF=blank`
(the screen off only, as before) on the kernel command line turns it into something safer; the
steps to test it are in [`docs/HARDWARE.md`](HARDWARE.md) §1.5.

What to report (in the issue, with the console log):

- does **On** turn the screen off, and does On (or another key) turn it back on? In the
  console, `dmesg | grep -i -E 'snvs|pwrkey|input'` (the `snvs-pwrkey` input device) and, while
  pressing On, `cat /proc/interrupts | grep -i snvs` before and after;
- does **Shift+On** put it to sleep, and does **On** wake it with everything as it was? How
  long did the wake take? The console's `dmesg | tail -40` after the wake, and
  `grep 'off:' /var/log/pr1sme.log`;
- does **Settings > System > Power off, Enter** turn the calculator off (screen dark, the
  console's USB port gone in `lsusb`)? Or did it restart into HP OS about 6 seconds later (the
  console's last lines: `pr1sme-poweroff: still running … the power was not cut`)?
- after Off: what did **On** do (HP OS started? nothing?), and did you need the USB cable or
  RESET;
- the battery: its voltage (`cat /sys/bus/iio/devices/iio:device0/in_voltage1_raw`) just before
  Off, and how HP OS shows the battery after it (a calculator that stayed on in the dark would
  have drained it);
- whether holding On for 5 seconds (while Pr1sme runs) switches the calculator off.

### Charging

With HP OS gone nothing turned the PMIC's charger on: after a power-off it comes back in "system
from USB, battery not charged". Pr1sme's U-Boot now turns it on at every start (RAM boot and
NAND boot), with the approval of the calculator's owner (2027-01-01). The charge voltage (4.20 V)
is never written; if the chip reads above 4.20 V, Pr1sme leaves the charger alone and says so.
Being tested on one unit.

- **On a wall charger** (a phone charger, 1 A or more; the calculator tells it from a computer by
  the USB charger detection): 1000 mA charge current, the most this charger chip gives (half
  the battery's 2000 mAh an hour), with the battery's temperature watched (charging slows under
  15 °C and over 45 °C, stops under 0 °C and over 60 °C) and a 10-hour safety timer. **About
  2.5 hours from empty to full, 1.2 h from 20 % to 80 %**; an hour is not possible with this
  chip. Off (Shift+On) turns the screen off but does not sleep on a wall charger, so it keeps
  charging at full speed.
- **On a computer**: at most 500 mA from the port (what USB 2.0 allows), shared with the
  calculator's own use: about 4-5 hours, more while busy.
- **Charge to 90%** (Settings > Power, off by default, kept across restarts): the charger stops
  at 4.10 V instead of 4.20 V, about 90 %. The last, slow part of the charge (the chip cannot end
  it earlier by current: its end-of-charge current is at most 50 mA) is mostly skipped, and the
  battery lasts more years. Never a higher voltage than HP's.

- **Top bar**: an arrow into the battery while charging, a plug on USB without charging (the
  charger off, a fault, too hot), `full` when the charger is done. The percentage comes from the
  cell's voltage, which reads high while charging: it settles once the cable is out.
- **Settings > Power**, *Power from*: `USB, charging`, `USB, full`, `USB, not charging`,
  `battery`; *Charger*: `wall charger, 1500 mA in` or `computer port, 500 mA in`; *Charge
  current*; *Full in*: from how fast the level rose in the last 30 minutes (rough: the level
  reads high while charging and stops rising near the end). No drain estimate while on USB.
- **Off** on USB never powers off for real (the 5 % and 3-day limits apply on battery only).
- **Check it** (USB console): `cat /sys/class/power_supply/pf1550-battery/status` (`Charging`,
  `Full`, `Not charging`, `Discharging`), `cat /sys/class/power_supply/pf1550-usb/online`,
  `cat /sys/class/power_supply/pf1550-usb/usb_type` (`[SDP]` a computer, `[DCP]` a wall charger),
  `cat /sys/class/power_supply/pf1550-battery/constant_charge_current` (µA),
  `cat /sys/bus/i2c/devices/0-0008/registers` (the charger's registers), and
  `dmesg | grep pf1550`. At the U-Boot prompt (RAM boot): the `PMIC: charger ...` lines, and
  `run pr1sme_charger`. If the battery does not charge, report these lines
  (`docs/HARDWARE.md` §1.6 has the test plan).

### Tuning the display

`pr1sme-display` changes the screen's timing and the panel's picture settings **live**: no new
kit, no new RAM boot. Run it as root in the USB console (step 7), or in Pr1sme's **Shell** app
(key 5 in the launcher) if the console does not work for you. Each change turns the display off
and on for about a second; Pr1sme keeps running. Nothing is kept: the next RAM boot starts from
the kit's values (see "Keeping the values" below). It changes nothing but the display: the LCDIF's
timing registers, and the panel's VCOM, contrast, brightness and gamma registers, within the
panel driver's fixed list (never the panel's one-time-programmable registers; checked by
`tools/g2/check`). Pressing RESET or switching off undoes everything.

1. `pr1sme-display` shows the current values; `pr1sme-display --help` the commands.
2. `pr1sme-display pattern` draws a test picture (until the next key press): red, green and blue
   bands from the top, then 16 grey steps from black to white, a **white frame on all four
   edges** and 8 black ticks along the top, every 40 pixels.
3. **Position**: the white frame must be visible on all four sides.
   - `pr1sme-display left` / `right` moves the picture one pixel (`right 10`: ten pixels);
     `up` / `down` one line. Each prints the new values. Redraw the pattern after each move.
4. **Colours**: the top band must be red, then green, then blue.
   - If they are wrong but the frame is in place, try `pr1sme-display dot` (a third of a pixel,
     which rotates the colours: each `dot` turns red into green, green into blue, blue into red) once, twice, then — if still wrong —
     `pr1sme-display swizzle=0`, `swizzle=2`, `swizzle=3` (each again with `dot`). The default
     is `swizzle=1`.
   - Noise, flicker or stripes: `pr1sme-display clk=0`, then `clk=1` (default `-1`: as the
     panel driver asks).
5. **Picture** (washed out, too dark, grey steps merging): the panel's own settings, separate from
   the backlight (Settings, or `/sys/class/backlight/backlight/brightness`):
   - `vcom_amp=` (0–31, default 20) and `vcom_high=` (0–63, default 58): the panel's drive
     voltages; a wrong VCOM gives a washed-out, low-contrast or flickering picture. Try steps of
     2–4 around the defaults.
   - `contrast=` and `brightness=` (0–255; default 128, chosen on a real G2 where the chip's own values looked washed out; `-1` leaves the chip's value).
     Start from 128 and move by 16.
   - `vreg1out=` (0–24, i.e. 3.6–6.0 V; default `-1`, not written): the reference of the grey
     levels; only if the others do not help.
   - `gamma=167,85,113,113,115,85,24,98` (the default: 8 values 0–255, one per gamma register;
     each holds two 4-bit steps). Leave it unless you want to experiment.
   - `pr1sme-display --defaults` puts everything back.

   Several at once: `pr1sme-display vcom_amp=24 contrast=144`. Judge with the grey steps of the
   pattern: all 16 steps distinct, black black and white white.
6. **Report** what looked right: run `pr1sme-display --save` and paste its output into the
   issue (with a photo of the pattern, and of the launcher).

**Keeping the values.** `--save` prints the values as `key=value` lines and as kernel
command-line arguments. To build them into your next kit, put the lines in
`~/.cache/prisme/g2-display.txt` on the computer (or name another file with
`PRISME_G2_DISPLAY=…`) and run `tools/image/build.sh g2` (the whole `--save` output can go in as
it is: its `#` lines are comments, and line ends copied from the console log are fine; the lines
must start at the left margin): the kit applies them at boot, before
Pr1sme starts (`/etc/pr1sme-display.conf`, `KIT-INFO` lists them). Once confirmed, they become
the defaults in the repository.

### What to report

Open an issue on the Pr1sme repository with **the log file** `ramboot.sh` wrote in the current
folder (`g2-ramboot-*.log`: the whole console), and in particular:

- **pr1sme's own log**, `/var/log/pr1sme.log` (and `/var/log/pr1sme.log.1` if there is one):
  everything Pr1sme and its session printed, with the seconds since boot, even while the USB
  console was not being read (the console only gets what it takes without waiting: look for
  `pr1sme-log: [N lines dropped ...]`). In the USB console: `cat /var/log/pr1sme.log*`; or in
  the Shell app. It is in RAM: copy it before RESET or Off;

- the `hab_status` output (is secure boot open or closed on this unit?);
- the fuse and boot-mode registers (`md.l 0x021bc400`, `SRC_SBMR1`, `SRC_SBMR2`);
- both `i2c probe` lists (expected: `08` on bus 0 for the PMIC; `14`, `5D` or `26` on bus 1 for
  the touch controller) and the PF1550 registers;
- the Linux part: `dmesg`, whether the keypad (`imx-keypad`) and touch (`Goodix`) appeared;
- the screen (the table above), with a photo, and the output of `pr1sme-display --save`;
- On and Off: the questions of [On and Off](#on-and-off);
- the unit: serial number's first characters and date code from the back label, HP OS version.
- if you tried `reboot -h` in the console (step 8): did HP OS start, or did `15a2:0080` come back?
- if you tried `reboot` / `reboot -s` (step 9): did `15a2:0080` come back without the short (and
  did the next `ramboot.sh` load)? Or did the calculator start HP OS, or stay dark without
  `15a2:0080`? The console's last lines (`pr1sme-reboot-usb: restarting into USB loading mode
  (SRC_GPR9=…)`) help. If it failed, also try once more after
  `echo 0 > /sys/module/pr1sme_reboot_usb/parameters/warm_reset` (a cold reset instead of a
  warm one) and report both.
- the board marking (step 4), if it is not EA656MB-6-03 03D.
- **speed**: U-Boot's `CPU: … (running at N MHz)` line and pr1sme's `pr1sme: cpu: ARM core
  clock …` line (both in the log; read-only). Then, in the console, turn on the timing trace
  with `killall -USR1 pr1sme`, and in Pr1sme: press a few keys on the home screen, open Graph,
  press Plot, drag the plot with one finger for a few seconds, pinch with two fingers. Turn the
  trace off with `killall -USR1 pr1sme` again and paste the `pr1sme: trace:` lines (`draw`,
  `present`, `input to screen` in ms). Say whether keys and dragging still feel late, and
  whether the pinch zooms (fingers apart: in; together: out; fingers side by side: x only; one
  above the other: y only; diagonal: both).

If anything goes wrong (no `15a2:0080`, uuu errors, no console), press RESET without the short:
HP OS starts. Report what you saw.

## Backing up the calculator's storage (phase 1, read-only)

> **UNTESTED ON HARDWARE.** The first of four steps to put Pr1sme on the calculator next to HP OS
> (the route chosen: Pr1sme chain-loads HP's bootloader, HP's bytes untouched). Each step waits for
> the owner's go: (1) this backup, (2) its analysis on the computer, (3) [proving a restore](#phase-3-proving-a-restore-block-3-only),
> (4) the install. This step **reads** the calculator's storage and **writes nothing to it**.

**What it does.** The same RAM boot as the [first test](#first-test-on-a-g2-ram-boot-nothing-written),
with another kit, the *NAND backup kit*: its Linux can read the calculator's storage (the NAND
chip: HP's bootloader, HP OS, your programs and data) and sends all of it, byte for byte, to the
computer over the same USB cable. Then it reads it all **a second time** and compares: a block that
reads differently is read twice more and reported, never silently accepted. The copy is kept in
**two places** on the computer, checked. It is what makes every later step reversible: whatever
happens later, this copy can put the calculator back exactly as it is today.

**Why it cannot write.** It is the first time Pr1sme touches the NAND, so writing is ruled out at
every level, and the kit's check (`tools/g2/check.sh`) refuses to run a kit where any level is
missing: the whole chip is one **read-only** partition; the kernel refuses every write, erase and
bad-block mark, sends the chip only read commands, and keeps the chip's write-protect pin
asserted; no bad-block table is ever written (it is kept in memory); the kit carries no tool that
writes flash; the program that reads it opens it read-only. Details: [`tools/g2/backup`](../tools/g2/backup/README.md).

**What it does not do.** It changes nothing on the calculator, and it is not yet a way to restore
(step 3 proves that, on the computer first). The copy holds HP's firmware and your data: it stays
on your computer.

### Before you start

- Have done the [first test](#first-test-on-a-g2-ram-boot-nothing-written) once (the same risks
  apply: opening the case, static electricity, the pad short; read them there).
- Battery **above 50 %**, or charging.
- About **1.2 GB free** on the computer (the copy is about 0.6 GB, kept twice); ideally a USB stick
  for a third copy.
- **Update the udev rule** of the first test (step 2 there) so that the modem manager of some
  Linux desktops leaves the calculator's ports alone (it would otherwise send `AT` commands to
  them while the copy runs): the second line becomes

  ```
  SUBSYSTEM=="tty", ATTRS{idVendor}=="0525", ATTRS{idProduct}=="a4a7", MODE="0660", TAG+="uaccess", ENV{ID_MM_DEVICE_IGNORE}="1"
  ```

  then `sudo udevadm control --reload && sudo udevadm trigger` (your decision, as before).

### Steps

1. **Build the backup kit** (about an hour the first time, in `~/.cache/prisme`, no sudo; the
   RAM-boot kit is left as it is): `tools/image/build.sh g2-backup`. It must end with
   `G2 kit check passed` and the kit's folder (`~/.cache/prisme/image/out-g2-backup/kit`).
2. **See the plan without the calculator**: `tools/g2/backup/backup.sh --dry-run`. It checks the
   kit, names the two folders and the time it will take.
3. **Enter Serial Download mode** exactly as in the first test, steps 4 and 5 (case open, short
   BOOT_MODE1, press RESET, remove the short; `lsusb` shows `15a2:0080`).
4. **Run the backup**: `tools/g2/backup/backup.sh --serial ABCD` (`ABCD`: a short name for this
   calculator, e.g. the last characters of the serial number on its back label; add
   `--copy /media/…/your-stick` to put the second copy on a USB stick). Type `RAM BOOT` when asked.
   Then do not touch the cable: progress lines show the block count and the time left.
   - The RAM boot: under a minute. U-Boot and Linux start: about 30 seconds.
   - The first read of the whole chip (528 MiB): **about 3 to 10 minutes** (the USB serial
     port's speed).
   - The boot area through ECC, then the second read and comparison: **2 to 5 minutes**.
5. **Read the summary** it prints (also `summary.txt`): `complete, both reads agree` is the good
   result. It names the two folders (`~/.local/share/pr1sme/backups/ABCD-<date>-<time>` and
   `~/Pr1sme-backups/ABCD-<date>-<time>`), both checked against their `SHA256SUMS`.
6. **Return to HP OS**: make sure nothing shorts the pad, press RESET. HP OS starts as before.
7. **Keep the copies.** Put one more on a USB stick or another computer. Never edit them.

### What to send back

From the backup folder: **`summary.txt`, `manifest.txt`, `layout.txt` and `console.log`** (an
issue on the Pr1sme repository). **Not the image** (`nand-raw.bin`): it holds HP's firmware and your
own data; nobody needs it but you.

**Step 2, the layout, is read on your computer** from the image: `backup.sh` runs
`tools/g2/layout` at the end and writes `layout.txt` (the boot ROM's FCB and DBBT, where HP's boot
images are and their header fields, the true bad blocks, which blocks are used or erased). It
contains field values and block numbers only, none of HP's bytes or your data. For a backup made
before this step existed: `cargo run --release -p prisme-g2-layout --
~/.local/share/pr1sme/backups/ABCD-…/nand-raw.bin --manifest …/manifest.txt > layout.txt`. The
first unit's results are in `docs/HARDWARE.md` ("NAND layout of the stock G2"), and what they mean
for the install in `docs/pr1sme/install-design.md`.

If it fails (no data port, many damaged frames, a timeout): nothing was written to the calculator;
press RESET without the short and HP OS starts as before. The partial download is left in a
hidden `.…partial` folder next to the backups (not a backup: delete it). Report the messages and
the console log.

## Phase 3: proving a restore (block 3 only)

> **UNTESTED ON HARDWARE. THE FIRST WRITE TO THE CALCULATOR'S STORAGE.** Step 3 of the four (backup,
> analysis, **prove a restore**, install), approved by the owner on 2026-12-28. It writes **one block**
> of the NAND, and writes back exactly what is already there.

**What it does.** The backup of step 1 only makes later steps reversible once a restore has been
seen to work. This step writes back **block 3** from your backup and checks it byte for byte.
Block 3 holds the fourth copy of the boot ROM's FCB, the table that tells the ROM where HP's
bootloader is; the ROM reads that copy **only if copies 0, 1 and 2 all fail**, so HP OS starts from
copy 0 whatever happens to copy 3. Block 3 already holds exactly the backup's bytes: when it works,
**the calculator is exactly as before** — nothing visible changes. What you get is the proof (and
the log) that the restore path works on your calculator: erase, raw program, read back, compare.

**What stops anything else from being written.** The kit is the backup kit with one change, and
`tools/g2/check.sh` refuses to use it unless every layer holds: the whole chip is still one
read-only partition, plus one writeable partition holding block 3 alone; the kernel refuses every
erase and write outside block 3 (in three places, down to the commands sent to the chip, which
must name a page of block 3), every bad-block mark, every lock, and keeps the chip's write-protect
pin asserted except while block 3 is being erased or programmed; the only tool that writes can
write only block 3, and only after the computer sends it with its checksum; the computer sends it
only if the calculator's blocks 0..3 read **exactly** as in your backup, and only after you type
`WRITE BLOCK 3`. Details: [`tools/g2/restore`](../tools/g2/restore/README.md).

### Before you start

- Steps 1 and 2 done: a backup in two places (`~/.local/share/pr1sme/backups/ABCD-…` and
  `~/Pr1sme-backups/ABCD-…`), both matching their `SHA256SUMS`.
- The same set-up as the backup (case open, the pad short, the udev rules), battery above 50 %.
- Nothing else connected that shows up as `15a2:0080` or `0525:a4a7`.

### Steps

1. **Build the restore kit** (in `~/.cache/prisme`, no sudo; the other kits are left as they are):
   `tools/image/build.sh g2-restore`. It must end with `G2 kit check passed` and the kit's folder
   (`~/.cache/prisme/image/out-g2-restore/kit`).
2. **See the plan without the calculator**:
   `tools/g2/restore/restore.sh --backup ~/.local/share/pr1sme/backups/ABCD-… --block 3 --dry-run`.
   It checks the backup (its `SHA256SUMS`, then block 3 against `blocks.tsv`), checks the kit, and
   prints what will happen. Only `--block 3` is accepted.
3. **Enter Serial Download mode** as for the backup (short BOOT_MODE1, press RESET, remove the
   short; `lsusb` shows `15a2:0080`).
4. **Run it**: the same command without `--dry-run`. Type `RAM BOOT` when asked (the RAM boot, as
   before). After about a minute it prints, for blocks 0, 1, 2 and 3, what the calculator holds now
   next to the backup: **all four must say `same`**; if any differs it stops and writes nothing
   (the calculator changed since the backup: take a new backup first).
5. **Type `WRITE BLOCK 3`** when asked (anything else cancels; nothing is written). The restore takes
   a few seconds.
6. **Read the summary**: every line `ok`, and `RESTORE PROVEN`: block 3 erased (and read back
   erased), its written pages programmed, the erased ones left, read back byte for byte equal to the
   backup (on the calculator and again on this computer), blocks 0..2 unchanged.
7. **Return to HP OS**: nothing shorts the pad, press RESET. HP OS starts as before.

### What to send back

The two log files written **next to** the backup folder (not inside it, so its `SHA256SUMS` still
holds): `ABCD-…-restore-block3-<date>.log` (the calculator's report, the checks, the summary) and
`ABCD-…-restore-block3-<date>-console.log` (the USB console: the kernel's `pr1sme: write window
blocks 3..3 …, write-protect pin asserted` line). They hold block checksums and kernel messages,
none of HP's bytes or your data. **Not** the backup.

**If it fails** (any `FAIL` line): HP OS still starts from FCB copy 0, which the restore never
touches (the log shows blocks 0..2 before and after). Press RESET without the short; HP OS should
start as before. Do not go on to step 4; send the logs. If block 3 itself is left wrong (the
summary says which pages differ), the calculator still boots; the same command can be run again,
and the backup still holds the right bytes.

## Phase 4a: installing the loader

> **UNTESTED ON HARDWARE. IT REWRITES THE BOOT AREA (blocks 0..3).** Step 4 of the four (backup,
> analysis, prove a restore, **install**), part a: a small loader of Pr1sme's, started by the boot
> ROM, that starts HP OS exactly as before when no key is held, and gives the **USB loading mode
> without opening the case** when **2** is held. Nothing of Pr1sme itself goes into the NAND yet
> (that comes after the evidence of `install-design.md` §8.1). Needs the owner's go, and this PR's
> review.

**What it writes.** Blocks 0..3 hold the four copies of the boot ROM's FCB (the table that tells
the ROM what to boot). The install rewrites each of them as: **HP's FCB with four fields changed**
(Firmware 1 = the loader, in the same block; Firmware 2 = HP's own bootloader, unchanged on the
chip), then the loader's pages (at most 9 pages, 18 KiB: what the ROM loads; and, from page 16,
the boot menu's image, which only the loader reads). **Nothing else is written**: HP's
bootloader, HP OS and its data are not touched. If the ROM cannot read the loader, it starts HP's
bootloader itself (its Firmware 2).

**What the calculator does afterwards** (the loader, `platform/g2-loader`):

| At power-on or RESET | What happens |
|---|---|
| no key | HP OS starts, as before (the loader reads HP's bootloader from NAND as the ROM did and starts it) |
| **1** held | HP OS, once you let go of 1 |
| **2** held | **USB loading mode**: the computer shows `15a2:0080`; RAM-boot any kit as usual, **without opening the case** |
| **3** held | the **boot menu** (phase 4b, [below](#phase-4b-the-boot-menu)); with a 4a loader: USB loading mode |
| **4** held | (diagnostics, this PR's loader on) the **GPMI facts**: the NAND controller's set-up as the ROM left it, into the breadcrumb's registers, then the USB loading mode ([below](#the-gpmi-facts-4--reset)) |
| **5** held | (diagnostics) the **dry run**: everything HP's start does (self-test, HP's image loaded into memory) except the jump, then the USB loading mode with the breadcrumb ([below](#the-92-white-screen-back-to-a-known-good-loader-then-the-next-tests)) |
| any other key (HP's Symb, C+F+O...), or several keys | HP OS at once, the keys still held for HP |

If the loader cannot start HP itself (it checks its own NAND reader first, then every page and
header), it goes to the **USB loading mode** with its breadcrumb kept, so `read-crumbs.sh` says why
at once and the computer can always uninstall. (Loaders up to #92 asked the ROM to start HP's
bootloader first; on the owner's G2 that hid the breadcrumb, `install-design.md` §9.6.) It never
writes the NAND, the fuses or the PMIC.

**What stops anything else from being written.** The install kit is the restore kit of phase 3
with the window widened to **blocks 0..3** (`tools/g2/check.sh` refuses it otherwise): the whole
chip one read-only partition plus one writeable partition of blocks 0..3; the kernel refuses every
erase and write outside them, down to the commands sent to the chip; the write-protect pin is
released only while one of them is erased or programmed. The tool on the calculator writes only in
a plan the computer declares (block 3 first, block 0 last); the computer writes only if blocks 0..3
are **exactly** your backup's, only images it built from your backup and checked by decoding them
again (the whole chip after the install, as the ROM would read it), and only after you type
`INSTALL LOADER`. Each block is erased, programmed, read back and compared before the next one;
**block 0, the copy the ROM reads first, is written last**: until then HP boots from its own,
untouched copy. Details: [`tools/g2/install`](../tools/g2/install/README.md).

### Before you start

- Phases 1 and 3 done: a backup in two places, and `RESTORE PROVEN` on this calculator.
- The same set-up (case open, the pad short, udev rules; add `0525:a4a7` interface 02 as for the
  restore), battery above 50 %, nothing else showing up as `15a2:0080` or `0525:a4a7`.
- Keep the case open for this first install: the pad short is the way back if anything goes wrong.

### Steps

1. **Build the install kit**: `tools/image/build.sh g2-install` (ends with `G2 kit check passed`,
   kit in `~/.cache/prisme/image/out-g2-install/kit`).
2. **See the plan without the calculator**:
   `tools/g2/install/install.sh --backup ~/.local/share/pr1sme/backups/ABCD-… --dry-run`. It checks
   the backup, builds the loader (`build-loader.sh`) and the install images, and checks them: every
   line `ok`, in particular `the loader's own logic over that chip ... = tools/g2/layout's reading:
   yes`. The images go next to the backup (`ABCD-…-loader-images`).
3. **RAM-test the loader first** ([below](#ram-test-the-loader-before-every-install)): install.sh
   refuses loader images that were not RAM-tested OK on this calculator.
4. **Enter Serial Download mode** (short BOOT_MODE1, RESET, remove the short; `lsusb` shows
   `15a2:0080`).
5. **Run it** without `--dry-run`. Type `RAM BOOT`. After about a minute it shows blocks 0..3:
   **all four must say `HP's (the backup's bytes)`**, or it stops and writes nothing.
6. **Type `INSTALL LOADER`.** It writes blocks 3, 2, 1, 0 (a few seconds), then reads them back.
7. **Read the summary**: every line `ok`, and `INSTALLED`.
8. **First start**: remove the short, press **RESET with no key held**: HP OS should start as before
   (perhaps half a second later). Then **hold 2, press RESET, keep 2 held a second**: `lsusb` shows
   `15a2:0080`; `tools/g2/ramboot/ramboot.sh` RAM-boots Pr1sme as usual, case closed.
9. Try **1** + RESET (HP once you let go) and **3** + RESET (USB mode with the 4a loader; the boot
   menu with the 4b one).

### RAM-test the loader before every install

**The rule since the 4b incident** (`install-design.md` §9): a loader is installed only after it
ran on this calculator from RAM. `tools/g2/install/try-loader.sh --backup ~/.local/share/pr1sme/backups/ABCD-…`
(the same `--hp-start` / `--menu-on-reset` options as the install) builds exactly the images
install.sh would write, then sends the loader into the calculator's RAM over USB, four times;
**nothing is written to the NAND**:

1. Enter Serial Download mode (pad short + RESET, or 2 + RESET with a working loader installed);
   the short can be removed once `lsusb` shows `15a2:0080`.
2. Run `try-loader.sh`. It asks you, in turn:
   - **hold 2**, press Enter: the loader must give the USB loading mode (checked by the script);
   - **hold 3**, press Enter: the same (a RAM test has no menu in the NAND; checked);
   - **no key**: it sends the loader; it must read HP's image from the NAND itself and start
     **HP OS**; say whether it did;
   - Serial Download mode again (pad short + RESET, or 2 + RESET with a working loader installed),
     **no key**: it sends the boot menu on its own; say whether the menu is on the screen, then
     choose **USB loading mode** in it (checked).
3. If all four pass, type `TESTED OK`: the images' SHA-256s go into
   `~/.local/share/pr1sme/loader-tested.txt`, and install.sh accepts these images (and only these)
   for this calculator.

What a RAM test cannot show: the ROM loads the loader over USB, not from the NAND, so the ROM's NAND
load itself (what failed with 4b) is not exercised; the size and memory limits that avoid it are
checked by the build and by install.sh instead. `install.sh --untested-loader` installs anyway,
with a warning: don't, except to put back a loader that already ran on this calculator.

What is sent is the loader's **RAM-test build** (the same sources plus the NAND controller start-up
the ROM's USB mode leaves undone, and a fuller breadcrumb when reading the NAND fails); it can never
be installed. What is recorded as tested is still the install images.

**Re-running after a failure** (RAM test 1, 2026-12-29, failed at step 3 with error 0x30): Pr1sme's
USB loading mode (Settings > System, or `reboot -s`), or with a loader installed 2 + RESET, gives
Serial Download mode, no pad short needed. Then
`tools/g2/install/try-loader.sh --backup … --step 3` runs step 3 alone (nothing recorded); if it
fails, send **everything it prints from "== reading SRC_GPR3"** to the end (the breadcrumb now names
the exact cause: `error: 0x3x, self-test failed: …`, the `clocks:`, `raw page:` and `GPMI:` lines),
and the file `uuu.log` it names. These are register values and counts; the only bytes of HP's image
in them are the four where an IVT header should be (`d1 00 20 41` when read right). Then run all
four steps without `--step` to record the images.

**RAM test 3** (#96, 2026-12-29: `error: 0xe0, CPU exception`): #96 had the APBH-DMA (the NAND
controller's DMA block) at a wrong address, 0x01800000, where nothing answers on the i.MX6ULL; it is
at 0x01804000 (`install-design.md` §9.7). With this fix, run step 3 again the same way:
`try-loader.sh --backup … --step 3`, from the ROM's USB loading mode. A CPU exception in the RAM-test
build now prints where: `exception:` (data abort, prefetch abort, undefined instruction), the fault
status, `fault address:` and `faulting instruction: … = function + offset`; send those lines too.
`error: 0x2a` means a clock gate of the NAND blocks did not read back on (nothing of them touched).

### #96 installed: every RESET gives the USB loading mode (error 0x10)

The configuration block was refused on every NAND boot: most likely the ROM does not swap the NAND
bad-block marker byte back, which corrupts two bytes per page of the loader as the ROM loads it
(`install-design.md` §9.8). From the USB loading mode, **before pressing RESET again**:

1. `tools/g2/install/read-crumbs.sh --image ~/.local/share/pr1sme/backups/ABCD-…-loader-images/loader.img`
   (reads only): send the `swap position` lines and the `verdict:` line.
2. To get HP back meanwhile: `uninstall.sh`, then `install.sh --backup … --no-ramboot --loader-commit 278d97a`.
3. The fixed loader (this PR or later): `install.sh --backup … --no-ramboot --untested-loader`, then
   5 + RESET (dry run) and `read-crumbs.sh` (`last step: 18` expected), then 3 + RESET, then RESET.

### After a failure or a hang: the breadcrumb

(After a black screen, see [the trail](#the-black-screen-9798-the-trail): 2 + RESET, then
`read-crumbs.sh --trail`.)

The loader notes what it was doing in six registers of the reset controller (`SRC_GPR3..8`), which a
warm reset keeps. Every way the loader itself ends in the USB loading mode is a warm reset: 2 held,
4 held, 5 held, and every failure of HP's start. Then, **before pressing anything**, run
`tools/g2/install/read-crumbs.sh`: it only **reads** registers over USB and prints the last step,
the key choice and the error (e.g. `last step: 7, HP: loading HP's firmware 1` / `error: 0x56,
HP's firmware 1 refused: DCD`). try-loader.sh reads them itself after each step.

**RESET clears them on this calculator** (the owner's G2, 2026-12-29: after a white screen, RESET,
then 2 + RESET, they read zero: RESET is a power-on reset, hardware fact H1). So after a hang
(nothing on USB), the breadcrumb of that start is lost; the dry run (5 + RESET) is the way to see how
far HP's start gets, with the breadcrumb readable at once.

### The NAND read, register by register from the PC (the probe)

To find out why the loader's NAND reader gets no data (error 0x33), `tools/g2/probe/probe.py`
drives the NAND controller from the PC while the calculator is in the USB loading mode, and
prints every register value (`tools/g2/probe/README.md`). Its writes are limited to an
allow-list (clock gates, the NAND pads, the GPMI/BCH/APBH-DMA controls); the only NAND commands
are READ0, READSTART, READID, READ STATUS and RESET; the write-protect pin stays asserted.
Nothing is ever programmed or erased. If the calculator stops answering, press RESET.

1. The USB loading mode (2 + RESET; `lsusb` shows `15a2:0080`).
2. `python3 -I tools/g2/probe/probe.py regs` (reads only), then
   `python3 -I tools/g2/probe/probe.py readid`: `PASS: READID AD DC …` means the PC can read the
   NAND chip's ID by programmed I/O.
3. `python3 -I tools/g2/probe/probe.py read-page 1`, then `--variant all` (a few minutes).
4. Send the outputs (`… 2>&1 | tee probe-readid.txt`).

### The #92 white screen: back to a known-good loader, then the next tests

**What happened** (2026-12-29): the #92 loader, installed, gave a **white screen with no key**
(HP OS did not start); 2 + RESET still gave the USB loading mode. #90's loader, installed the same
way the same day, started HP. What differs on the no-key path, and what this PR changes:
`install-design.md` §9.6.

**All of the following start from Pr1sme's USB loading mode, no keys, no pads**: in Pr1sme,
**Settings > System > USB loading mode** (or `reboot -s` in its shell); in the install kit's Pr1sme
(it runs on the calculator during install/uninstall) the same. `lsusb` shows `15a2:0080`.

**1. Back to a known-good loader** (HP OS starting again; no pads):

1. Pr1sme's USB loading mode (above). If HP OS does not start at all, 2 + RESET gives it too.
2. `tools/g2/install/uninstall.sh --backup ~/.local/share/pr1sme/backups/ABCD-…`: type `RAM BOOT`,
   check the blocks, type `UNINSTALL LOADER`; it ends with `UNINSTALLED` (blocks 0..3 = your backup:
   HP's own boot, no loader). The install kit is still running: **no RESET now**.
3. `tools/g2/install/install.sh --backup … --no-ramboot --loader-commit 278d97a` (phase 4a), or
   `--loader-commit dc12b17` (#90: 4a plus the boot menu's first stage). It builds that commit's
   loader with that commit's own tools (`git archive`: nothing in your clone changes), makes the
   images and checks them; `2b.` must say `a known-good loader: these images ... are byte for byte
   the ones that were installed on this calculator`. Type `INSTALL LOADER`.
4. RESET with no key: HP OS. Only the commits in `tools/g2/install/known-good-loaders.tsv` are
   accepted.

**2. The next tests of this PR's loader** (after its RAM test, `try-loader.sh`, all four steps):

1. From Pr1sme's USB loading mode: `uninstall.sh` (if a loader is installed), then
   `install.sh --backup … --no-ramboot` (this PR's loader).
2. **5 + RESET** (hold 5, press RESET, keep 5 held a second): the dry run. No screen change is
   expected; `lsusb` shows `15a2:0080`. Run `read-crumbs.sh` **before anything else**, send its
   output. `last step: 18, dry run ... the jump NOT taken` with `error: ... proven (block N)` and
   `keys: 0x00000001` means the loader read HP's firmware 1 completely: only the jump remains.
3. **RESET with no key**: HP OS (this loader clears `SRC_GPR3..8` before the jump, as #90's did).
   If it does not start: the white screen again; a failure before the jump would have given the USB
   loading mode instead, so it is after the jump. Then 2 + RESET, `uninstall.sh`, back to 1.
4. **4 + RESET**: the GPMI facts ([below](#the-gpmi-facts-4--reset)), `read-crumbs.sh --gpmi-facts`.
5. 3 + RESET (the menu), as in phase 4b's list.

### #99 installed: 3 + RESET error 0x33; Restart to HP OS hangs (§9.10)

The loader now reads the NAND with the DMA (as U-Boot does), and every restart of Pr1sme is a
warm reset (the cold one never restarted this calculator). **The kernel changes too**: rebuild the
kit (`tools/image/build.sh g2`) for "Restart to HP OS".

1. **A test with the kit you have** (nothing written, tells whether cold resets work at all): in
   Pr1sme's shell `echo 0 > /sys/module/pr1sme_reboot_usb/parameters/warm_reset`, then `reboot -s`.
   USB `15a2:0080` within a few seconds: the cold reset works (then send it, it changes the
   diagnosis); the screen stays as it was, nothing on USB: confirmed (2 + RESET to recover).
2. Install this loader: from the USB loading mode, `uninstall.sh --backup …`, then
   `install.sh --backup … --no-ramboot --untested-loader --hp-start rom` (safe mode) or without
   `--hp-start rom` (the loader's own reader).
3. **3 + RESET** (the menu: the reader's first DMA reads). Then, from the USB loading mode,
   `read-crumbs.sh --trail` and send it: `self-test ok` and the menu on screen, or the error with
   the descriptor it stopped on (`stopped: ... descriptor N`) and the trail's last value.
4. **5 + RESET** (dry run) with `read-crumbs.sh --trail`; then **RESET with no key** (HP OS).
5. With the rebuilt kit: RAM-boot Pr1sme, **Settings > Restart to HP OS**: HP OS. If not: 2 +
   RESET, `read-crumbs.sh --trail`: the previous trail's first event `ENTRY: the ROM started the
   loader; SRC_SRSR …` says the loader ran (and how it was reset); no trail means it did not.

### The black screen (#97/#98): the trail

**What happened** (2026-12-29): with the #97/#98 loader installed, RESET with no key, 4 + RESET and
5 + RESET gave a black screen and nothing on USB; 2 + RESET worked. The loader's own NAND reader ran
on a NAND boot for the first time (every earlier version had its configuration refused there, so
the ROM started HP: `install-design.md` §9.8, §9.9) and stalled the chip's bus: no error, no USB
mode, and RESET (a power-on reset here) erased the breadcrumb.

**This loader** never makes a NAND-controller access that can stall (a failure gives the USB
loading mode with its breadcrumb), and keeps a **trail** of where it was in the on-chip RAM, which a
RESET does not clear while the battery is in: after a black screen, **2 + RESET** shows the stalled
start's last steps.

**Safe mode meanwhile** (HP OS as with #90's loader, the NAND reader not used with no key): from
the USB loading mode, `uninstall.sh --backup …`, then `install.sh --backup … --no-ramboot
--untested-loader --hp-start rom`. RESET with no key: HP OS through the ROM's own secondary boot.

**`reboot -h` (Restart to HP OS) gave a white screen** with `--hp-start rom`: Linux's restart is a
warm reset, which leaves the DRAM controller set up, and HP's DCD then ran over it. This loader
does a cold reset first in that case (one more short black moment, then HP). Test it after the
install: start Pr1sme (or the install kit), `reboot -h`: HP OS must start.

**The test of this loader** (each step from the USB loading mode: 2 + RESET, or Pr1sme's):

1. `tools/g2/install/uninstall.sh --backup ~/.local/share/pr1sme/backups/ABCD-…`, then
   `tools/g2/install/install.sh --backup … --no-ramboot --untested-loader` (the RAM test cannot show
   a NAND boot). Type `INSTALL LOADER`; `INSTALLED`.
2. **4 + RESET** (hold 4, press RESET, keep 4 a second). Expected: `lsusb` shows `15a2:0080`; run
   `tools/g2/install/read-crumbs.sh --gpmi-facts --trail` and send the output (if 4 was read as 4,
   the facts; if `SRC_GPR3` has the "P1" mark instead, 4 was not seen as 4: the breadcrumb says
   which choice was made).
3. **5 + RESET** (the dry run): `lsusb` shows `15a2:0080`; `read-crumbs.sh --trail`; send it
   (`last step: 18` = HP's image read completely, only the jump left; `error: 0x3x` = the reader
   failed, the `GPMI:` line and the trail say where).
4. **RESET with no key**: HP OS, or a black screen. Then **`reboot -h`** from Pr1sme or the install
   kit: HP OS (through a cold reset).
5. **After any black (or white) screen**: hold **2**, press RESET, keep 2 a second; `lsusb` shows
   `15a2:0080`. Then `tools/g2/install/read-crumbs.sh --trail` **before anything else**, and send
   all of it: `the previous start's trail ... its LAST event: 0x0180xxxx about to access GPMI_...`
   names the register the stalled start was waiting on (or `DRAM`/`MMDC`: HP's DCD or its copy;
   `step 9 jumped to HP`: the stall is in HP's own start). `trail at 0x0090F900: no trail` means the
   on-chip RAM did not keep it across the RESET (then the breadcrumb's words 3..5 are all there is).

### The GPMI facts (4 + RESET)

The RAM test's step 3 fails because the loader, started over USB, has to start the NAND controller
(the GPMI) itself, and its start-up still differs from what the ROM's NAND boot leaves (RAM test 2:
`error: 0x33 ... no data came`, the controller stuck in a read). With an installed loader of this PR
or later, **hold 4 and press RESET**: the loader copies, before touching anything, the GPMI's
CTRL0, CTRL1, TIMING0, TIMING1, the APBH-DMA's control register and the clock divider `CCM_CS2CDR`
into `SRC_GPR3..8` (reads only) and goes to the USB loading mode. Then:

#96's loader read the APBH-DMA at its wrong address here (`install-design.md` §9.7): with it
installed, 4 + RESET gives `error: 0xe0` instead. Use a loader of this fix or later.

1. `tools/g2/install/read-crumbs.sh --gpmi-facts`: it decodes them and prints four lines
   `pub const ROM_GPMI_... = Some(0x...);`. Send its output.
2. Those lines go into `platform/g2-loader/src/regs.rs` (replacing the `None`s); the RAM-test build
   then starts the GPMI with the ROM's values (`RAMTEST_*`), not the reasoned defaults.
3. Rebuild and RAM-test: `try-loader.sh --backup … --step 3` (from Pr1sme's USB loading mode).
   The production loader is unchanged by them (it never starts the GPMI; its images, and their
   RAM-test record, stay the same).

### Uninstalling (the undo)

`tools/g2/install/uninstall.sh --backup ~/.local/share/pr1sme/backups/ABCD-…`: get the calculator
into USB loading mode (from Pr1sme: **Settings > System > USB loading mode** or `reboot -s`; or
**hold 2 at RESET**; or the pad short), type `RAM BOOT`, check what blocks
0..3 hold, type `UNINSTALL LOADER`: every block that differs from the backup is put back (3, 2, 1, 0),
read back and compared. `UNINSTALLED` means blocks 0..3 are byte for byte the backup's: the NAND is
exactly as backed up. It needs only the backup (no loader build). Right after a failed install, while
the install kit still runs, add `--no-ramboot`. If a block holds something it does not recognise (an
interruption in the middle of a page), it asks for `--allow-unknown`.

### If something goes wrong

- **The install stops with `FAIL`**: unless the summary says block 0 was written, HP's own FCB copy 0
  is untouched and HP boots as before. Run `uninstall.sh --backup … --no-ramboot` right away.
- **HP does not start after the install** (blank screen, nothing): hold **2** and press RESET; if
  `15a2:0080` shows, run `uninstall.sh`. If not (the keypad is not read as expected), use the pad
  short + RESET (the ROM's Serial Download does not depend on the NAND at all), then **first**
  `read-crumbs.sh` (above: what the loader last did), then `uninstall.sh`. Send both outputs and
  the logs.
- **Power lost during the install or uninstall**: at most one block is half written; the others hold
  a whole FCB (HP's or ours, both start HP). Run `uninstall.sh` (with `--allow-unknown` if asked).

### What to send back

The logs next to the backup folder: `ABCD-…-install-<date>.log` (and `.log.hello`), `…-console.log`
(the kernel's `pr1sme: write window blocks 0..3 …` line), the same for an uninstall. Block checksums
and kernel messages only. **Not** the backup, **not** the `-loader-images` folder (it holds HP's FCB).

## Phase 4b: the boot menu

> **UNTESTED ON HARDWARE.** The phase 4a loader with a boot menu. Installing it is the same
> procedure as phase 4a (the install rewrites blocks 0..3 with the new loader; the uninstall puts
> the backup back). What 4a does is unchanged: no key starts HP OS, 1 HP OS once let go, 2 the USB
> loading mode, any other key HP OS at once.

**Opening the menu**: hold **3** and press **RESET**, keep 3 held about a second, let go. (A plain
RESET opens it too only if you install with `--menu-on-reset`, below; by default a plain RESET and
On start HP OS.)

![The boot menu](../platform/g2-loader/tests/golden/menu.png)

| Key | What |
|---|---|
| **Up**, **Down**, then **Enter** | choose the highlighted line |
| **1** | HP OS: the screen goes dark, the calculator resets once, HP OS starts as at power-on |
| **2** | Pr1sme: the USB loading mode (`lsusb` shows `15a2:0080`; `tools/g2/ramboot/ramboot.sh` sends Pr1sme), until Pr1sme lives in the calculator |
| **3** | USB loading mode, the same, for the computer's tools (backup, install, uninstall) |
| **4** | Power off (On starts HP OS again). On USB power the calculator may stay on: the menu then says so |

The menu waits as long as you like (no timeout) and remembers nothing yet: On always starts HP OS.

**Installing it**: first the RAM test ([above](#ram-test-the-loader-before-every-install)): the
first 4b loader (13 pages) hung on the calculator (white screen, no USB, even with 2 held;
`install-design.md` §9); this one keeps the part the ROM loads at 4a's size (9 pages) and the menu
in a second image. Then: the installer writes only over blocks 0..3 that are exactly your backup's,
so first **uninstall the 4a loader** (`uninstall.sh --backup …`, 2 + RESET for the USB loading
mode; it ends with `UNINSTALLED`), then, with the install kit still running (no RESET in between),
`install.sh --backup … --no-ramboot` (its summary shows `loader: 9 pages` and `boot menu: N pages
at pages 16..`). If the calculator was reset in between, blocks 0..3 are HP's again: the USB loading
mode then needs the pad short, as for the first install.

**What to test, in this order** (case still open, the backup at hand; each step can be undone by
holding 2 at RESET, or the pad short, then `uninstall.sh`):

1. **No key + RESET**, **1 + RESET**, **2 + RESET**: exactly as with 4a.
2. **3 + RESET**: the menu appears (cream background, red digits). Report: is it shown at all
   (backlight on? the picture where it should be, colours right, sharp?), how long after RESET.
   If the screen stays dark, the keys still work blind: 1 starts HP OS, 3 the USB loading mode.
3. **Down, Down, Up, Enter** on "Pr1sme": `15a2:0080` on the computer, then a RAM boot as usual.
4. **3 + RESET, then 1**: the screen goes dark, HP OS starts (one extra reset, under a second).
5. **3 + RESET, then 4** on battery (USB unplugged): the calculator turns off; On starts HP OS.
6. **On from off**: HP OS, never the menu.

**Turning on "RESET opens the menu" (`--menu-on-reset`)**: needs the facts H1/H2 below. The
loader would read the reset status at its start; the facts read the same registers when the ROM
goes straight to its serial downloader, so take them **with the pad short** (not with 2 + RESET,
which adds the loader's own watchdog reset to the reading):

| Label | Just before |
|---|---|
| `on` | off, then On with the short held |
| `reset` | RESET with the short held |
| `watchdog` | in Pr1sme, `reboot -s` (a watchdog reset into the USB loading mode) |
| `reset` again | right after the `watchdog` one, RESET with the short |

Send the logs back. If a bit of `SRC_SRSR`, `SNVS_HPSR` or `SNVS_LPSR` is set after every RESET and
clear after On and after the watchdog reset, the rule is `REG:MASK:VALUE` for it (e.g.
`srsr:0x18:0x08`), and the install becomes `install.sh --backup … --menu-on-reset srsr:0x18:0x08`
(the summary prints the rule). Without such a bit it stays off: the menu is 3 + RESET.

**What to send back**: photos of the menu on the screen (and of anything wrong), what each test
step did, the install logs, and the facts logs.

## Phase 4b facts (read-only)

The boot menu (RESET opens it, `install-design.md` §8.2) needs facts only the calculator can give
(H1..H7). `tools/g2/facts/facts.sh --label NAME` RAM-boots the **normal** kit, stops U-Boot at its
prompt and sends only `md` (memory display) commands: the reset status, the boot-mode registers,
the SNVS registers, the watchdog's reset reason, the keypad, on-chip RAM, and the loader's
breadcrumb (`SRC_GPR3..8`; `read-crumbs.sh` decodes it). Nothing is written. Run it once per situation, each time getting into
Serial Download mode the way the label says (pad short, or after the install by holding 2):

| Label | How the calculator was started just before | Fact |
|---|---|---|
| `on` | from off, with On | H1, H2, H3 |
| `reset` | with RESET | H1, H2, H3 |
| `reset-1`, `reset-2`, `reset-3` | RESET while holding 1, 2 or 3 (and the short) | H6: is the key still read as held? (with the 4b loader installed, 3 opens the menu: use the short) |
| `watchdog` | `reboot -s` in Pr1sme | H2 |
| `after-hp` | after HP OS ran a while (then RESET + short) | H7: SNVS registers HP uses |

`--dry-run` prints the commands without touching USB. Send back the files in
`~/.local/share/pr1sme/facts/` with their labels.

## Back to HP OS: fast restore from the backup

**Untested on hardware.** The quick way back to HP OS once Pr1sme owns the NAND (install-design
§10), and, first, its **proof** with HP OS still in place. It puts blocks **4..4095** back from your
backup (HP's DBBT, firmware images and storage), **only the blocks that differ**; blocks 0..3 (the
loader) are never written, nor a bad block (2018 and 3707 on your unit). Everything happens from
the USB loading mode: **2 + RESET** with the loader installed (no pads).

### Before you start

- The backup folder (`~/.local/share/pr1sme/backups/G2-20261228-1509`) and its copy.
- Build the kit once: `tools/image/build.sh g2-hprestore` (about 20 minutes the first time; it is
  checked by `tools/g2/check.sh` and deleted if a check fails).
- `tools/g2/restore/restore-hp.sh --backup DIR --dry-run` checks the backup and the kit, touches no
  USB device.

### The proof (do this now: HP OS stays as it is)

The proof rewrites a range of blocks that **already hold exactly the backup's bytes** (the tool
checks every block of the range on the calculator first and refuses, writing nothing, if any
differs: HP wrote there since the backup). Nothing visible changes.

1. Hold **2**, press RESET (the USB loading mode), connect the cable.
2. Proof A, erase only (blocks erased in your backup, above HP's used span):
   `tools/g2/restore/restore-hp.sh --backup DIR --prove 2100..2300`; type `PROVE RESTORE`.
   If it says HP has written there, pick another range of the backup's erased blocks (`3000..3200`).
3. RESET with no key: HP OS starts as before.
4. Proof B, real data rewritten identically (the end of HP's firmware 1, blocks 60..73):
   2 + RESET, then `tools/g2/restore/restore-hp.sh --backup DIR --prove 60..73`; type
   `PROVE RESTORE`. If it ever failed half-way, HP's firmware 1 would be damaged: the loader's
   USB loading mode (2 + RESET) stays, and the full restore below puts it back.
5. RESET with no key: HP OS starts as before. Send the logs (next to the backup folder: block
   hashes and the kernel's messages, none of your data).

### The restore (after Pr1sme took the NAND, or any time)

1. 2 + RESET (or the menu's "USB loading mode"), connect the cable.
2. `tools/g2/restore/restore-hp.sh --backup DIR`: it prints how many blocks are already the
   backup's, how many it will erase and write; type `RESTORE HP OS`.
3. A minute for the RAM boot, about two for the hashes, then about a second per block written (HP's
   used span is about 1 100 blocks: a few minutes at most). Interrupted? Run it again: only what
   still differs is written.
4. RESET with no key: the loader starts HP OS, exactly as backed up (your files as they were at the
   backup). For the stock calculator without the loader: `tools/g2/install/uninstall.sh`.

If it refuses because blocks 4..7 (the DBBT, written at the factory) differ from the backup, it is
not this calculator's backup: stop. A block that went bad since the backup is skipped and named.

## Pr1sme alone in the NAND: install and boot

**Works on the owner's G2 (2027-01-01):** installed, it starts from RESET with no key (the loading
bar, then Pr1sme in about 20 s). Files kept on the NAND (below, #120) are still being tested on
hardware. Pr1sme written into the NAND, started without a computer. **HP's firmware
images and HP OS's storage are erased** (your HP files, apps, settings): nothing can start HP until
`tools/g2/restore/restore-hp.sh` (above, proven on your G2) puts them back. Blocks 0..11 (the loader,
the DBBT) are not touched. Blocks 512..4095 are Pr1sme's own storage: after a NAND boot your files
live there and survive Off, RESET and power cuts (`install-design.md` §10.5).

### Before you start

- The backup folder and its copy; the HP restore kit (`tools/image/build.sh g2-hprestore`) ready.
- Build, from this branch: the G2 kit whose U-Boot boots at once after the menu
  (`tools/image/build.sh g2`), the Pr1sme install kit (`tools/image/build.sh g2-osinstall`), and the
  loader with the new menu (`tools/g2/install/build-loader.sh`, as for phase 4b).
- `tools/g2/osinstall/install-pr1sme.sh --backup DIR --os-kit OSKIT --kit KIT --dry-run` checks
  everything (both kits, the image built and read back with the menu's own code), touches no USB
  device.

### Steps

1. **The loader with the new menu, a start with no key handed to it**: 2 + RESET, then
   `tools/g2/install/try-loader.sh --backup DIR` (the RAM test, as always), then
   `tools/g2/install/install.sh --backup DIR --menu-on-reset srsr:0x80000000:0`. Until Pr1sme is
   installed, RESET with no key shows the menu (1 there starts HP).
2. **The install**: 2 + RESET (USB loading mode), then
   `tools/g2/osinstall/install-pr1sme.sh --backup DIR --os-kit OSKIT --kit KIT` (add `--default menu`
   for the menu instead of Pr1sme at once). It prints the plan (blocks to write, to erase: HP's
   firmware and storage, already as wanted, kept: Pr1sme's storage, bad) and what happens to blocks
   512..4095: with `--storage auto` (the default) they are **kept** when they already hold Pr1sme's
   files (a reinstall or an update keeps your files), **erased** when they hold something else (HP
   OS's data after a restore); `--storage keep` keeps them whatever they hold, `--storage wipe`
   erases them (Pr1sme starts with no files). It writes every block's action and hashes into
   `…-install-pr1sme-….log.plan` next to the backup. Read it, then type `INSTALL PR1SME`. A few
   minutes: about a second per block written or erased.
3. **Boot**: press RESET with no key: the loading screen fills while every part is read and checked;
   then U-Boot and Linux, as after a RAM boot. 3 + RESET: the menu (Pr1sme highlighted; HP OS says to
   restore it from the computer). 2 + RESET: the USB loading mode, as always.
4. **Changing the default**: run step 2 again with the other `--default` (only the two header blocks
   are rewritten).

### Using Pr1sme from the NAND

- **Your files are kept**: after a NAND boot `/var/lib/pr1sme` (the home folder `/home/user`, the
  exam store, custom apps) is a UBIFS volume on blocks 512..4095, formatted by itself on the first
  boot (`dmesg | grep pr1sme-storage` says `first start on this NAND: creating the volume pr1sme`,
  then `files kept on the NAND`). Power off's question says "Your files are kept". Power off, the
  restarts and RESET sync first; a power cut loses at most the last seconds of writes (UBIFS's
  journal). If the storage could not be mounted (`cat /run/pr1sme-storage`: `refused` when blocks
  512.. hold something else, `error` otherwise; the reason in `dmesg`), the files stay in RAM as
  before and Power off says they are lost: run the install again with `--storage wipe`.
- **Off** (Shift+On) is a sleep: everything is kept, On wakes it. **Power off** (Settings >
  System) is safe: the next On starts Pr1sme again (or the menu, with `--default menu`), in
  about 20 s. A RAM boot (`tools/g2/ramboot`) never touches the NAND: its files stay in RAM.
- **Settings > System**: *Restart to HP OS* reads "HP OS erased" and is not a choice (HP's firmware
  is gone; Pr1sme refuses any app that asks). *Restart Pr1sme* and *USB loading mode* work as after
  a RAM boot. Pr1sme knows it was started from the NAND because U-Boot adds `PRISME_BOOT=nand` to
  the kernel command line (`cat /proc/cmdline` in the console; the log says `boot source: Nand`).

### Back to HP OS

2 + RESET, then `tools/g2/restore/restore-hp.sh --backup DIR` (type `RESTORE HP OS`): HP's firmware and
storage come back, over Pr1sme's storage: **Pr1sme's files are gone** (copy them first over the USB
console, e.g. `tar c -C /var/lib/pr1sme home | base64`). The next Pr1sme install erases HP's data in
blocks 512.. (`--storage auto`). Then RESET (with the rule, the menu; 1 starts HP). For RESET to start HP directly
again, reinstall the loader without `--menu-on-reset`.

## Try it without a calculator

The quickest: [the simulator in your browser](https://ancarsenat.github.io/prisme/sim/), nothing
to install (the CAS and Python are not in it yet; how it is built: [`tools/websim/README.md`](../tools/websim/README.md)).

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

### Doom, as a custom app

`PRISME_APPS=doom tools/image/build.sh` puts the Doom bundle (doomgeneric + Freedoom, about
10 MiB more in the image) in `/usr/share/pr1sme/apps`, not installed. In the Shell app (or the
console), `pr1sme --install-app /usr/share/pr1sme/apps/doom.p1app` installs it; it appears on
the home screen. Controls, your own WAD, exam mode: [APPS.md](APPS.md#doom-freedoom).

## What this guide is waiting for

| Step | Waiting for |
|---|---|
| Check / install / uninstall / recover commands | PrimeLink's Pr1sme backend (ADR-0012) and the installer (ADR-0013) |
| How the installer reaches the boot area | Validating a route on real units (open question in `DECISIONS.md`) |
| Boot menu (RESET opens it; 1, 2 or 3 held while pressing RESET) | Phase 4a (the loader: 1 = HP, 2 = USB mode) [works on the owner's G2](#phase-4a-installing-the-loader); the [menu (4b)](#phase-4b-the-boot-menu) with 3 + RESET is implemented, untested on hardware; RESET alone opening it waits for the [facts H1/H2](#phase-4b-facts-read-only), remembering the last choice for H7 |
| Supported HP OS builds | Validation on real units |
| The first RAM boot on a real G2 | A volunteer with a G2 ([First test](#first-test-on-a-g2-ram-boot-nothing-written)) |
| The first full backup of a G2's NAND | The owner's go, then [Backing up](#backing-up-the-calculators-storage-phase-1-read-only); then phases 2-4 (analysis, restore, install) |
