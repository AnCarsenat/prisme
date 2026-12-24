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
folder, away from what an exam hides: `docs/PYTHON.md`), and no framebuffer console (the
launcher owns the screen; the console is the serial port). `build.sh` rebuilds the kernel when
the fragment changed since the last build.

### Sizes (QEMU image, 2026-12-24)

| File | Size |
|---|---|
| `zImage` | 11.2 MiB |
| `imx6ul-14x14-evk.dtb` | 32 KiB |
| `rootfs.cpio.gz` (initramfs) | 13.0 MiB |
| root filesystem unpacked | 26.9 MiB, of which `pr1sme` 22.4 MiB (Giac is most of it), MicroPython 0.5 MiB, BusyBox 0.9 MiB, shared libraries 0.8 MiB |

The kernel is the generic i.MX one; trimming it for the G2 is future work.

### Build time and disk

On this 12-thread machine with `make -j4`: about **16 minutes** for a clean Buildroot build
(host tools, kernel, BusyBox, root filesystem), plus Giac for ARM (`tools/giac/build-arm.sh`,
10–20 minutes, once) and MicroPython (a minute, once). Rebuilding after a change to pr1sme takes
about 30 seconds. Disk: 316 MB of sources, 3.3 GB of build output (`~/.cache/prisme/image`).

## The running system

- `/init` (Buildroot) mounts devtmpfs, then BusyBox init reads
  [`/etc/inittab`](external/board/common/rootfs-overlay/etc/inittab): mounts, `rcS`, then
  `/usr/sbin/pr1sme-session` with `respawn` (it runs `/usr/bin/pr1sme` and pauses a second if
  it exits, so init restarts it without a tight loop), and a root shell on the serial console
  (press Enter).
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

### What works in QEMU

| | |
|---|---|
| Serial console, shell | yes (`ttymxc0`) |
| Display | yes: QEMU 11.1+ models the i.MX6UL LCDIF; mainline DRM mxsfb gives `/dev/fb0`, 480×272 XRGB8888 (the EVK panel); pr1sme draws its 320×240 screen top-left |
| Keyboard, touch | yes, as a USB keyboard and a USB tablet (`-device usb-kbd`, `usb-tablet`) |
| CAS (Giac), MicroPython | yes |
| G2 keypad, Goodix touch, PF1550 PMIC, battery, NAND | not modelled by QEMU |
| Suspend to RAM | not tested |

`run-qemu.sh --smoke` checks: pr1sme starts (its `started` log line), the screen shows the
launcher and changes after a key press (screenshots through the QEMU monitor), MicroPython runs,
the home folder exists, and init restarts pr1sme after `killall`. About 20 seconds.

## The HP Prime G2

`tools/image/build.sh g2` refuses for now: the G2 board files are **pending hardware facts**.
See [`external/board/g2/README.md`](external/board/g2/README.md) and
[`docs/HARDWARE.md`](../../docs/HARDWARE.md). In short:

- SoC i.MX6ULL, 256 MiB DDR3 at `0x80000000`. Mainline Linux has no HP Prime device tree. The
  starting point is zephray's prinux (GPL-2.0): `zephray/linux-imx-pne`,
  `imx6ull-14x14-prime.dts` and its `-nobbt` variant, and a display patch (ILI9322 panel,
  LCDIF 8-bit serial RGB) that mainline DRM mxsfb probably lacks. Nothing is copied yet.
- Same toolchain, BusyBox, MicroPython, pr1sme and initramfs as the QEMU image; the G2 image
  only adds a device tree and a kernel fragment.
- **Safety rules** for every G2 image (listed in
  [`external/configs/pr1sme_g2_defconfig.pending`](external/configs/pr1sme_g2_defconfig.pending)):
  RAM boot via initramfs only; the NAND controller (`gpmi`) disabled in the device tree (the
  stock Prime DTS has `nand-on-flash-bbt`, which would *write* a bad-block table into a stock
  unit's NAND); no OCOTP (fuse) writes and no U-Boot `nand`/`fuse` commands; no PMIC voltage
  writes in early tests. `build.sh g2` is to check the DTB and kernel config for these.
- Size: prinux's RAM-boot script loads the root filesystem at `0x86800000` with room for about
  15 MB; ours is 13 MB compressed. The load addresses will be ours to choose, but the kernel
  (11 MB, generic) should be trimmed.

## For CI (advice, not wired in)

A full build is too slow for every pull request. Suggested: a separate workflow (nightly and on
changes to `tools/image/`, `payloads/linux-calc/device/`, `crates/hal-linux/`) that caches
`~/.cache/prisme/image/dl` (keyed on Buildroot's version), `~/.cache/prisme/giac-arm/install`
(keyed on `tools/giac/build-arm.sh`), the MicroPython build (keyed on
`tools/micropython/build.sh`), and optionally `out-qemu/host` and `out-qemu/build` (keyed on the
defconfig, fragment and Buildroot version), then runs `build.sh` and `run-qemu.sh --smoke`.
With warm caches the run is a few minutes; cold, about 40 minutes on a 4-core runner.
