# tools/image — the Pr1sme Linux image

Builds the system the calculator will run (Phase 2, ADR-0003) and boots it in QEMU's
`mcimx6ul-evk` (i.MX6UL, Cortex-A7: the G2's SoC family). Everything is downloaded, checked and
built in `~/.cache/prisme` (`PRISME_CACHE`): no sudo, nothing installed on the system.

```sh
tools/image/build.sh               # build the QEMU image (first time: ~1 h with Giac, later: seconds)
tools/image/run-qemu.sh --gui      # boot it in a window: PC keyboard and mouse drive pr1sme
tools/image/run-qemu.sh            # boot it headless, serial console here (Ctrl-A X quits)
tools/image/run-qemu.sh --smoke    # the smoke test: exit 0 when every check passes
tools/image/build.sh qemu source   # only download every source and check its hash
```

Needs: Rust (rustup, with the targets of `rust-toolchain.toml`), `qemu-system-arm` 11.1 or
later (for the display), and what Buildroot needs on the host (gcc, g++, make, perl, python3,
rsync, cpio, unzip, file, wget, which). GNU `bc` is built into the cache if missing.

## What is built

| Part | Version | Licence | From |
|---|---|---|---|
| Buildroot | 2026.11 | GPL-2.0-or-later | buildroot.org, SHA-256 pinned in `build.sh` (and its GPG-signed hash checked when pinned) |
| Linux | 6.18.66 (long-term), `imx_v6_v7_defconfig` + [`linux.fragment`](external/board/common/linux.fragment) | GPL-2.0 | kernel.org, hash from Buildroot |
| Device tree | `imx6ul-14x14-evk.dtb` (in-tree) | GPL-2.0 / MIT | the kernel |
| BusyBox | 1.38.0 (init, shell, tools) | GPL-2.0 | busybox.net, hash from Buildroot |
| C library | musl 1.2.6 (from the toolchain) | MIT | Bootlin toolchain, `tools/giac/build-arm.sh` |
| MicroPython | v1.29.0, static (`tools/micropython/build.sh --arm`) | MIT | pinned commit |
| `/usr/bin/pr1sme` | `prisme-device` with Giac 2.1.0 linked in, stripped | GPL-3.0-or-later | this repository |

The toolchain is the project's Bootlin armv7-eabihf musl one (GCC 15.3), used by Buildroot as
an external toolchain, so Giac, MicroPython, pr1sme and the rootfs share one C library.
`PRISME_BIN=path` puts another ARM binary in as `/usr/bin/pr1sme`; `PRISME_NO_GIAC=1` builds it
without Giac.

Kernel fragment: no modules (all drivers built in), tickless (`NO_HZ_IDLE`), initramfs, evdev,
DRM fbdev emulation (`/dev/fb0`), suspend, Landlock (it keeps Python scripts in the home
folder, away from what an exam hides: `docs/PYTHON.md`), no framebuffer console (the
launcher owns the screen; the console is the serial port), and the i.MX watchdog driver for its
restart handler only (`reboot -h`: Settings > Restart to HP OS; nothing starts the watchdog, and
one left running before Linux is fed forever, so it never resets the calculator by itself).
`board/common/linux/patches` adds `pr1sme-reboot-usb`, the restart into the boot ROM's USB
loading mode (`reboot -s`, plain `reboot`: Settings > USB loading mode): on the restart command
`usb` only, it sets the SRC boot-mode override (`SRC_GPR9 = 0x20`, `SRC_GPR10` bit 28, as U-Boot's
`bmode usb`) and `SRC_SCR`'s warm-reset enable; any other restart clears the override. The
`reboot` command is Pr1sme's (`package/pr1sme-reboot-usb`, in place of BusyBox's link):
`-s` (default), `-h`, `--help`, anything else refused. `build.sh` rebuilds the kernel when
the fragment changed since the last build.

### Sizes (QEMU image, 2026-12-24)

| File | Size |
|---|---|
| `zImage` | 11.2 MiB |
| `imx6ul-14x14-evk.dtb` | 32 KiB |
| `rootfs.cpio.gz` (initramfs) | 13.0 MiB |
| root filesystem unpacked | 26.9 MiB, of which `pr1sme` 22.4 MiB (Giac is most of it), MicroPython 0.5 MiB, BusyBox 0.9 MiB, shared libraries 0.8 MiB |

The kernel is the generic i.MX one; the G2's is trimmed to 3.6 MiB (below).

### Build time and disk

On this 12-thread machine with `make -j4`: about **16 minutes** for a clean Buildroot build
(host tools, kernel, BusyBox, root filesystem), plus Giac for ARM (`tools/giac/build-arm.sh`,
10–20 minutes, once) and MicroPython (a minute, once). Rebuilding after a change to pr1sme takes
about 30 seconds. Disk: 316 MB of sources, 3.3 GB of build output (`~/.cache/prisme/image`).

## The running system

- `/init` (Buildroot) mounts devtmpfs, then BusyBox init reads
  [`/etc/inittab`](external/board/common/rootfs-overlay/etc/inittab): mounts, `rcS`, then
  `/usr/sbin/pr1sme-session` with `respawn` (it runs `/usr/bin/pr1sme` and pauses a second if
  it exits, so init restarts it without a tight loop; exit status 10, Settings > Restart to HP
  OS, makes it `reboot -h` instead, 11, Settings > USB loading mode, `reboot -s`), and a root shell on the serial console (press Enter).
- pr1sme keeps the apps' files under `/var/lib/pr1sme` (its default `PRISME_ROOT`, in RAM: the
  initramfs) and seeds its home folder there on start. The rootfs also has a real `/home/user`
  (`programs/hello.py`, `notes.txt`) owned by an unprivileged `user` (uid 1000, in the
  overlay's `/etc/passwd` and `/etc/group`; ownership and modes set by
  [`permissions.txt`](external/board/common/permissions.txt)), so moving pr1sme to
  `PRISME_ROOT=/` is a small change. Python scripts see the apps' `/home/user` (that is,
  `/var/lib/pr1sme/home/user`) and nothing else, enforced by Landlock; the smoke test checks
  both with `pr1sme --python CODE`.
- Settings come from the environment; kernel command-line `NAME=value` words reach pr1sme
  through init (`run-qemu.sh` passes `PRISME_IDLE_OFF=0`). See
  [`payloads/linux-calc/README.md`](../../payloads/linux-calc/README.md).
- The NAND kits (`g2-backup`, `g2-restore`, `g2-install`, `g2-hprestore`, `g2-osinstall`) never
  power off on idle: their `/etc/default/pr1sme-kit` (read by `pr1sme-session` last) sets
  `PRISME_IDLE_OFF=0`, and their `/etc/inittab` creates the idle inhibit file
  `/run/pr1sme-idle-inhibit`. A long NAND job is driven from the computer and nobody presses a
  key meanwhile; `tools/g2/check` refuses a NAND kit without both. The inhibit file also keeps
  Shift+On from suspending (the screen only goes off). The RAM-boot kit (`g2`) keeps its
  15-minute idle Off (a suspend, `PRISME_OFF=mem`; the battery guard powers it off).

### What works in QEMU

| | |
|---|---|
| Serial console, shell | yes (`ttymxc0`) |
| Display | yes: QEMU 11.1+ models the i.MX6UL LCDIF; mainline DRM mxsfb gives `/dev/fb0`, 480×272 XRGB8888 (the EVK panel); pr1sme draws its 320×240 screen top-left |
| Keyboard, touch | yes, as a USB keyboard and a USB tablet (`-device usb-kbd`, `usb-tablet`) |
| CAS (Giac), MicroPython | yes |
| G2 keypad, Goodix touch, PF1550 PMIC, battery, NAND | not modelled by QEMU |
| Suspend to RAM | the code path: the smoke test's Off runs with `/sys/power/pm_test` = `core` (every driver suspended and resumed; QEMU cannot wake a suspended board, so the platform's last step is skipped) |

`run-qemu.sh --smoke` checks: pr1sme starts (its `started` log line), the screen shows the
launcher and changes after a key press (screenshots through the QEMU monitor), MicroPython runs,
the home folder exists, init restarts pr1sme after `killall`, and Settings > System > Restart to
HP OS, typed on the emulated keyboard, reboots the machine (pr1sme exits 10, the session script
reboots, the emulated watchdog resets the chip, QEMU boots the image again). About a minute.

## The HP Prime G2

`tools/image/build.sh g2` builds **milestone 1, the RAM-boot kit** (untested on hardware): the
same toolchain, BusyBox, MicroPython, pr1sme and initramfs as the QEMU image, plus

- **U-Boot** v2026.10 (mainline, Buildroot's hashed release) with the `mx6ull_prime` board and a
  read-only command set ([`external/board/g2/uboot`](external/board/g2/uboot)), output
  `u-boot-dtb.imx` (IVT + zephray's DRAM DCD, for the ROM's USB download mode);
- **Linux 6.18** with a G2 device tree, kernel fragment and display patches
  ([`external/board/g2/linux`](external/board/g2/linux)): gzip; the display (milestone 2,
  untested on hardware) is DRM `mxsfb` in 8-bit serial RGB with the `panel-hp-prime-g2` driver;
  the QEMU kernel takes the same patches (its parallel EVK panel shows they leave other panels
  alone);
- `rootfs.cpio.uboot`: the initramfs wrapped with its size and CRC32 for U-Boot's `bootz`.

It then assembles `~/.cache/prisme/image/out-g2/kit` (those files, U-Boot's DTB and both
`.config`s, `tools/g2/ramboot/ramboot.uu`, `KIT-INFO`, `SHA256SUMS`) and runs
[`tools/g2/check.sh`](../g2/check.sh) on it; a kit that fails is deleted. The safety rules
(no NAND, fuse or PMIC write path), what works and the provenance of the board files:
[`external/board/g2/README.md`](external/board/g2/README.md). The human procedure:
[`docs/GUIDE.md`](../../docs/GUIDE.md#first-test-on-a-g2-ram-boot-nothing-written).

### The NAND backup kit (phase 1 of writing Pr1sme to the calculator, read-only)

`tools/image/build.sh g2-backup` builds the **read-only NAND backup kit** in its own output,
`~/.cache/prisme/image/out-g2-backup/kit` (the RAM-boot kit is untouched): the same U-Boot,
RAM layout and root filesystem, but a Linux that can **read** the NAND —
[`external/board/g2-backup`](external/board/g2-backup): the NAND controller enabled in this kit's
device tree only (no `nand-on-flash-bbt`, the whole chip one `read-only` partition), the kernel
patch `CONFIG_PR1SME_NAND_READONLY` (every write, erase and bad-block mark refused in the MTD core,
the raw NAND core and the GPMI driver; only read commands reach the chip; the write-protect pin
kept asserted), no UBI, UBIFS, JFFS2, mtdblock or MTD tests, BusyBox without its MTD writing
applets, a second USB serial port for the data, and the reader `pr1sme-nanddump`
([`tools/g2/backup`](../g2/backup)). The kit adds `busybox.config` and `nand-readonly.patch`
(checked as text, and against the built kernel source by `build.sh`), and
[`tools/g2/check.sh`](../g2/check.sh) refuses it unless every read-only layer holds. The human
procedure: [`docs/GUIDE.md`](../../docs/GUIDE.md#backing-up-the-calculators-storage-phase-1-read-only).

`tools/image/build.sh qemu-nandtest` builds a **test image, never a kit**: the QEMU kernel with
the backup kit's MTD options and patch plus `nandsim` (a simulated NAND), BusyBox, the reader and
a write prober; [`tools/g2/backup/tests/qemu-readonly-test.sh`](../g2/backup/tests/qemu-readonly-test.sh)
boots it and proves the read-only layers on a running kernel and the whole backup pipeline.

### The NAND restore kit (phase 3, writes block 3 only)

`tools/image/build.sh g2-restore` builds the **NAND restore kit** in its own output,
`~/.cache/prisme/image/out-g2-restore/kit` (the RAM-boot and backup kits are untouched): the backup
kit with one change, a write window of block 3 (the fourth FCB copy):
[`external/board/g2-restore`](external/board/g2-restore) and the kernel patch and tree in
[`platform/nand/g2-write-window`](../../platform/nand/g2-write-window) (applied instead of the
read-only patch), and `pr1sme-nandrestore` ([`tools/recovery/g2-restore`](../recovery/g2-restore))
on the data port. The kit adds `busybox.config` and `nand-write-window.patch`; `build.sh` checks
every window line of the patch is in the built kernel and that the read-only patch is not, then
`tools/g2/check.sh` the whole kit ([`tools/g2/restore`](../g2/restore)).

`tools/image/build.sh qemu-nandrestore` builds a **test image, never a kit**: the QEMU kernel with
the restore kit's MTD options and window patch plus `nandsim`, BusyBox, the restore tool and a
window prober; [`tools/g2/restore/tests/qemu-restore-test.sh`](../g2/restore/tests/qemu-restore-test.sh)
boots it and proves the window on a running kernel and the whole restore pipeline.

## For CI (advice, not wired in)

A full build is too slow for every pull request. Suggested: a separate workflow (nightly and on
changes to `tools/image/`, `payloads/linux-calc/device/`, `crates/hal-linux/`) that caches
`~/.cache/prisme/image/dl` (keyed on Buildroot's version), `~/.cache/prisme/giac-arm/install`
(keyed on `tools/giac/build-arm.sh`), the MicroPython build (keyed on
`tools/micropython/build.sh`), and optionally `out-qemu/host` and `out-qemu/build` (keyed on the
defconfig, fragment and Buildroot version), then runs `build.sh` and `run-qemu.sh --smoke`.
With warm caches the run is a few minutes; cold, about 40 minutes on a 4-core runner.
