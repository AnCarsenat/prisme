# payloads/linux-calc/ — default payload

Minimal Linux calculator: tickless kernel, single-launcher init, Rust touch-GUI launcher, and
Giac/Xcas via a Rust FFI crate (ADR-0003/0004/0005). Userspace above the FFI boundary is
auto-mergeable; kernel/power bits touching suspend are reviewed.

| Folder | What |
|---|---|
| `launcher/` | home screen, global keys, the main loop (`run`, `run_with_fs`) |
| `apps/` | the apps (Calc, CAS, Graph, Python, Shell, …); `apps/external`: custom apps (installed in `/home/user/apps`, run as confined processes, ADR-0019) |
| `device/` | `pr1sme`, the program the image starts, on the Linux backend (`crates/hal-linux`) |

## The device program: `pr1sme`

The image starts `/usr/bin/pr1sme` (as root, from init). It is one static ARMv7 binary (musl),
no shared libraries needed:

```sh
cargo build --release -p prisme-device --target armv7-unknown-linux-musleabihf
# -> target/armv7-unknown-linux-musleabihf/release/pr1sme   (about 1.3 MB stripped, without Giac)
```

```text
pr1sme [--dark] [--root DIR | --mem]
pr1sme [--root DIR] --python CODE
pr1sme [--root DIR] --install-app BUNDLE
pr1sme --log-forward [--console DEV] [LOG]
```

- `--dark`: dark theme.
- `--install-app BUNDLE`: install a custom app's bundle folder (`NAME.p1app`) as
  `/home/user/apps/NAME` and exit (`apps/external/README.md`); refused while an exam keeps files
  aside. Custom apps run only with the files on disk and Landlock in the kernel; each start and
  end is logged (`app doom: started (pid N), confined to ... (Landlock N)`, `app doom: ended
  (N frames in T s, F frames/s)`).
- `--python CODE`: run one script as the Python app would (in `/home/user`, confined), print
  its output and exit (1 on an error), without the screen; for system tests.
- Files: the apps see `/home/user/...`, `/tmp`, `/etc/hostname` (Shell, Files, Program, Python
  programs in `/home/user/programs`). On disk they live under a root folder, `--root` or
  `$PRISME_ROOT`, default **`/var/lib/pr1sme`**: the app path `/home/user/notes.txt` is the file
  `/var/lib/pr1sme/home/user/notes.txt`. The starting tree (home folder, `programs/hello.py`,
  `notes.txt`, `/etc`, `/tmp`) is written on first start only; user files are never
  overwritten. Mount the writable partition there, or pass `--root /` to map paths one to one
  (then the built-in Shell can delete system files). `..` never leaves the root. If the root cannot be
  created (read-only filesystem), files are kept in memory and a line is logged. `--mem` forces
  that.
- Shell: the Shell app is a real login shell, `$SHELL -l` (else `/bin/sh -l`, BusyBox ash), as
  root like `pr1sme`, on a pseudo-terminal (`TERM=vt102`, 52 × 19), starting in the home
  folder (`$PRISME_ROOT/home/user`, `$HOME`; `/` with `--mem`). Its environment is fresh:
  `PATH` and `TZ` from `pr1sme`, `HOME`, `SHELL`, `TERM`, `LANG=C.UTF-8`, a prompt showing the
  folder (`/etc/profile.d/pr1sme.sh`). **Never during exam mode**: an exam starting kills it
  and everything it started; during an exam the Shell app is the built-in shell (if the exam
  allows the Shell) (ADR-0018). Each start is logged (`shell: started (pid N)`). The kernel
  needs `CONFIG_UNIX98_PTYS` (in `imx_v6_v7_defconfig`) and `devpts` on `/dev/pts` (Buildroot's
  `/etc/fstab`).
- Logs go to stderr, one line each, prefixed `pr1sme:`: the display mode, each input device and
  what it was taken for, backlight and battery sources, failures. A failed write (no reader,
  a full pipe) is ignored: logging never stops or kills `pr1sme`.
- **Where the messages go** (the image): `pr1sme` never writes to the console itself. On the G2
  the console is the USB serial port, and a write to it blocks while the computer is not
  reading it (cable out, terminal closed): on 2026-12-28 a Giac warning froze the calculator
  for six minutes that way. `pr1sme-session` starts `pr1sme` with stdin `/dev/null` and its
  stdout and stderr (and the session's own messages) on a pipe to **`pr1sme --log-forward`**,
  which:
  - keeps every line, with the seconds since boot, in **`/var/log/pr1sme.log`** (in RAM; moved
    to `/var/log/pr1sme.log.1` at 256 KiB, so at most 512 KiB);
  - copies it to `/dev/console` **best-effort**: opened non-blocking, a line the console
    refuses is dropped and counted, and `pr1sme-log: [N lines dropped: ...]` is written once
    it takes text again (tried every second). The file always has everything.

  If the forwarder dies, writes to the pipe fail and are ignored (never the console, never a
  wait) until init starts the session again. Children never get the console either: Giac runs
  inside `pr1sme` and its warnings (`Warning : using implicit multiplication for (...)(...)`)
  are captured and shown in the CAS app under the answer, in small grey text; MicroPython's
  stdout is a pipe to `pr1sme` and its stderr `/dev/null`; the Shell app's shell has its own
  pseudo-terminal; the idle and power-off commands inherit the forwarder's pipe and
  `/dev/null` as stdin. Read the log in the USB console or the Shell app:
  `cat /var/log/pr1sme.log`; `tail -f /var/log/pr1sme.log` follows it.
- SIGTERM or SIGINT: the main loop ends, the console is put back in text mode, exit 0.
- Exit codes:

  | Status | Meaning | What `/usr/sbin/pr1sme-session` does |
  |---|---|---|
  | 0 | stopped (SIGTERM, SIGINT) | starts it again after a second |
  | 1 | the framebuffer could not be opened (or a `--python` script failed) | starts it again after a second |
  | 2 | bad argument | starts it again after a second |
  | **10** | **restart to HP OS**: the user chose Settings > System > Restart to HP OS and confirmed; the console is back in text mode and the files are synced (`sync(2)`) | `reboot -h` |
  | **11** | **restart into USB loading mode**: Settings > System > USB loading mode, confirmed; the same, files synced | `reboot -s` |
  | **12** | **restart Pr1sme**: Settings > System > Restart Pr1sme, confirmed; the same, files synced | starts it again at once (no pause, no reboot) |

  There is no exit code for **Off** (Shift+On, a suspend) nor for **Power off** (Settings):
  `pr1sme` suspends or runs the power-off itself (`PRISME_POWEROFF_CMD`, below), so that if the
  power stays on, the same process goes on, an exam still running (an exit and a restart would
  end it and bring hidden files back). See *Power*.

  `pr1sme` never reboots by itself (nor do its tests); only the session script acts on 10, 11
  and 12 (`EXIT_RESTART_HP_OS`, `EXIT_RESTART_USB_LOADING`, `EXIT_RESTART_PRISME` in
  `device/src/main.rs`; a host test runs the script with stand-ins and keeps them
  in step). `reboot` is Pr1sme's (`tools/image/external/package/pr1sme-reboot-usb`): `-h` is a
  plain restart (BusyBox's `reboot -f`), `-s` (the default) restarts with the kernel command
  `usb`, which makes the `pr1sme-reboot-usb` driver set the chip's boot-mode override so the
  boot ROM comes back in Serial Download mode (USB `15a2:0080`) for the next RAM boot. The reboot goes
  through the i.MX watchdog's restart handler (`CONFIG_IMX2_WDT`, `wdog1`): the chip resets and
  its boot ROM starts HP OS from the NAND, unless the BOOT_MODE1 pad is still shorted (then the
  ROM's USB loading mode). The launcher refuses all three restarts during exam mode, and the
  restart to HP OS after a NAND boot (HP's firmware is erased then; Settings shows "HP OS erased").
- Boot source (`Platform::boot_source`): U-Boot's kernel command line says where Pr1sme was
  started from. `PRISME_BOOT=nand` (added by `pr1sme_nand`, the NAND boot after the loader's menu):
  **NAND**; `PRISME_BOARD=g2` without it: **RAM** boot; neither (QEMU): unknown. The kernel passes
  both to init as variables; `pr1sme` also reads `/proc/cmdline` when they are missing, and logs
  `boot source: …` at start. Off's question and Settings > System follow it.
- Python: the apps start `$PRISME_PYTHON`, else `micropython`, else `python3`, from `PATH`.
  With files on disk, scripts start in `$PRISME_ROOT/home/user` and see it as `/home/user`
  (`docs/PYTHON.md`), and nothing else: the interpreter runs under **Landlock** (granted: the
  home folder, read-only `/usr`, `/lib`, `/bin`, `/etc`... and its own installation;
  `$PRISME_PYTHON_PATHS`, `:`-separated, adds read-only paths that do not hold the root) and,
  as root, with no capabilities. Without Landlock in the kernel a line is logged, and scripts
  are refused while an exam keeps files aside (`$PRISME_ROOT/var/exam-hidden`, and
  `var/exam-erased` while erased files wait to be deleted). Exam-mode trouble with the files
  (an exam that could not start, files kept aside) is logged as `pr1sme: exam: …`.

### What the image needs for Python

- Kernel: `CONFIG_SECURITY_LANDLOCK=y`, and `landlock` in the active LSMs (`CONFIG_LSM`
  containing `landlock`, or `lsm=...,landlock` on the command line). Landlock ABI 1 (Linux 5.13)
  is enough; 2+ allows renaming across folders, 3+ handles truncation. `pr1sme` logs
  `python: scripts confined to ... (Landlock N)` when it works.
- `/usr/bin/micropython` (static, `tools/micropython/build.sh --arm`), or `PRISME_PYTHON`.
- Keep `PRISME_ROOT` at its default `/var/lib/pr1sme`, the writable partition's mount point
  (the rootfs is in RAM). `--root /` works too (scripts then see their real paths), but the
  Shell could then delete system files.

### Settings (environment)

| Variable | Default | Meaning |
|---|---|---|
| `PRISME_ROOT` | `/var/lib/pr1sme` | where the apps' files live (see above) |
| `PRISME_PYTHON` | `micropython`, then `python3` | the Python interpreter |
| `PRISME_PYTHON_PATHS` | — | extra read-only paths for the interpreter under Landlock, `:`-separated |
| `PRISME_FB` | `/dev/fb0` | framebuffer device |
| `PRISME_INPUT` | `/dev/input` | folder scanned for `event*` devices |
| `PRISME_SYSFS` | `/sys` | sysfs root |
| `PRISME_PROC` | `/proc` | procfs root (CPU, processes, interrupts for Settings > Power) |
| `PRISME_TTY` | `/dev/tty0` | console switched to graphics mode (`KDSETMODE`) so fbcon stops drawing; `none` to leave it |
| `PRISME_TOUCH` | — | touch calibration: comma list of `swap-xy`, `invert-x`, `invert-y` |
| `PRISME_BATTERY` | — | `off`: no battery readout |
| `PRISME_BATTERY_ADC` | first `/sys/bus/iio/devices/iio:device*/in_voltage1_raw` | IIO raw voltage file of the battery |
| `PRISME_BATTERY_RATIO` | `2` | cell voltage ÷ ADC voltage (the board's divider): **provisional**; the G2 image sets `1.378` (`/etc/default/pr1sme`, calibrated on one unit: `docs/HARDWARE.md` §0) |
| `PRISME_BATTERY_CURVE` | `3300:0,3500:5,3600:10,3700:30,3750:45,3800:55,3850:65,3900:72,4000:84,4100:94,4200:100` | cell `mV:%` points, linear between: **provisional**, generic Li-ion |
| `PRISME_OFF` | `blank` (the G2 image: `mem`) | what **Off** (Shift+On, the idle timer) does: `mem` (suspend to RAM via `/sys/power/state`), `standby` (lighter: the core stopped but powered, no PMIC standby), `freeze` (suspend-to-idle), or `blank` (backlight off, wait for a key or touch, as the On key). The screen off if the kernel refuses |
| `PRISME_OFF_MAX` | `72` | hours asleep in one Off before a real power-off (at the next battery check); `0`: never |
| `PRISME_OFF_CHECK` | `60` | minutes between battery checks while asleep (an RTC alarm, the screen stays dark); at least 1 |
| `PRISME_LOW_BATTERY` | `5` | a check at this charge or less, not charging, powers off; `0`: never |
| `PRISME_WAKE` | `on` | what wakes an Off: `on` (the On key only, as HP OS) or `keys` (the keypad too: `power/wakeup` of the `imx-keypad` device) |
| `PRISME_IDLE_OFF` | `15` | minutes without input (on or with the screen off) before Off; without a suspend (`blank`, or refused) `PRISME_IDLE_OFF_CMD` runs instead; `0`: never |
| `PRISME_IDLE_OFF_CMD` | `pr1sme-poweroff` | the idle power-off when there is no suspend: run with `/bin/sh -c`; the panel is blanked first |
| `PRISME_IDLE_INHIBIT` | `/run/pr1sme-idle-inhibit` | while this file exists the idle Off waits (the timer starts over) and Shift+On only turns the screen off (no suspend under a long job); the NAND kits create it at boot and also set `PRISME_IDLE_OFF=0` (`/etc/default/pr1sme-kit`); `none`: no inhibit |
| `PRISME_POWEROFF_CMD` | `pr1sme-poweroff` | Power off (Settings > System, confirmed; the battery guard of a sleeping Off): run with `/bin/sh -c` after a `sync`; if it returns, Off (a suspend) instead |
| `PRISME_OFF_WAIT` | `5` | `pr1sme-poweroff`: seconds to wait after the power-off request before deciding the power stayed on |
| `PRISME_TRACE` | — | `1`: one timing line per frame on stderr (below); `killall -USR1 pr1sme` switches it on or off at any time |

Suspend is opt-in in the code (`blank` by default, safe on any board) and on in the G2 image
(`/etc/default/pr1sme`: `PRISME_OFF=mem`). It is not proven on a G2 yet (the steps are in
`docs/HARDWARE.md` §1.5): a calculator that suspends but cannot wake needs RESET and loses its
RAM. If `mem` misbehaves on a unit, `PRISME_OFF=standby` or `blank` on the kernel command line.

### Display

`/dev/fb0` through `FBIOGET_VSCREENINFO`/`FBIOGET_FSCREENINFO` and `mmap`. The launcher draws
320×240 RGB565; the backend converts to what the driver reports: 16 bpp (copied as is when it is
RGB565), 24 or 32 bpp (XRGB8888, which the known G2 Linux port uses), any channel order, using
`line_length` and the pan offset. A larger framebuffer (QEMU, a PC) shows the panel at its
top-left; a smaller one its top-left part.

Only what changed is written: a row equal to the one on screen is skipped, a changed row is
written from its first to its last changed pixel. Pixels are converted through three small
tables (512 bytes, exactly the per-pixel formula) into a row buffer in cached memory, then
copied to the framebuffer in one go: the mapping is uncached, write-combined memory. Under the
G2's Linux (DRM `mxsfb`, fbdev emulation `drm_fbdev_dma`), `/dev/fb0` *is* the scanout buffer:
the driver's framebuffer has no `dirty` hook, so there is no shadow copy and no deferred-I/O
delay, and a write is on the panel at the next refresh (about 55 Hz).

### Frame timing (`PRISME_TRACE`)

With `PRISME_TRACE=1` (or after `killall -USR1 pr1sme`), each frame logs one line:

```
pr1sme: trace: frame 12 draw 9.8 ms, present 2.1 ms (35 rows); input to screen 14.6 ms (waiting to be read 0.4 ms, 3 events)
```

- **draw**: from the launcher getting its event (or its tick) to the frame being handed over:
  handling the input, the app's work, drawing the 320×240 back buffer.
- **present**: copying it to the framebuffer; **rows**: how many changed.
- **input to screen** (when input caused the frame): from the kernel's timestamp of the oldest
  event shown to the end of the present (event timestamps are on `CLOCK_MONOTONIC`,
  `EVIOCSCLOCKID`); **waiting to be read**: how long it sat in the kernel before pr1sme read it
  (large means the loop was busy); **events**: how many this frame took in.

The keypad's own scan comes before the timestamp (`imx-keypad` waits for a key to be stable over
a few 10 ms scans), so a key's real latency is a few tens of milliseconds more than "input to
screen".

The run loop draws once for all the moves (and pinch steps) already waiting: a finger sends
about a hundred a second, and a frame for each fell further and further behind it, delaying
every key pressed after it. Other events still get a frame each.

At start, pr1sme logs the processor's clock and core voltages, read-only:
`cpu: ARM core clock 396 MHz, ARM PLL 792 MHz, vddarm 1.150 V, vddsoc 1.175 V` (the clock from
debugfs, which the images mount read-only, the voltages from the i.MX's internal regulators in
`/sys/class/regulator`). Pr1sme never changes either: `docs/HARDWARE.md` §1.3.

### Input

Every `/dev/input/event*` is examined (`EVIOCGBIT`); with none, the folder is scanned again
every 2 s. A device is used as:

- **touch** if it has `ABS_X`+`ABS_Y` or `ABS_MT_POSITION_X`+`_Y` (Goodix GT5688/GT928 on the
  G2, QEMU's `usb-tablet`, a USB touchscreen). The axis ranges (`EVIOCGABS`) are scaled to
  320×240, then `PRISME_TOUCH` applies. `BTN_TOUCH`/`BTN_LEFT` or the first MT slot's tracking
  id say whether the finger is down; one Down/Move/Up per `SYN_REPORT`, for the first finger.
  **Two fingers pinch** on a device with multitouch slots (`ABS_MT_SLOT`, the G2's Goodix):
  every slot's tracking id and position are followed (up to 10), and while two fingers are down
  each report gives `Event::Pinch` around the point between the first two, with the change in
  their distance since the last step sent (`scale_milli`, 1000 = none, above = apart: Graph and
  Stats zoom in), once it is at least 3 % (the dead zone; the steps multiply to the whole
  spread). The first finger's touch ends silently when the second lands (no Up, so no tap; a
  soft key it held is let go), and the finger left when the other lifts sends nothing until it
  lifts too. One finger behaves as before. Lost records (`SYN_DROPPED`) end a pinch.
- **PC keyboard** if it has the letter keys (QEMU, USB): read like the simulator reads one —
  what the key types on a **US layout** becomes the G2 keys that type it (`a` → Alpha,
  Vars; `A` → Shift, Alpha, Vars; in an Alpha lock just the key, the lock stays on), Ctrl+letter is a maths key (Ctrl+S sin, O cos, T tan, L ln, G log,
  P x^y, Q x², N (−), E EEX, K x,t,θ,n, A a b/c), Ctrl+X, C, V cut, copy and paste,
  Shift+arrows select, Ctrl+1…6 press a soft key, Tab is Shift, Alt is Alpha, Delete is
  Shift+Backspace, Pause is On; the other keys as in the table below.
- **G2 keypad** if it has any key of the table below and no letter keys (the matrix keypad, the
  SNVS power key: On). Presses and releases pass through, so held keys work.

#### Keymap for the device tree

The G2 keypad is the i.MX keypad controller (`imx-keypad`, 8×8 matrix, 50 keys). Its node's
`linux,keymap` must give each key the code below, `MATRIX_KEY(row, col, code)`; rows and columns
come from the board. **On is not in the matrix**: it is the i.MX6ULL's ON/OFF button input, read
by the SNVS (`snvs-pwrkey`), which sends `KEY_POWER` (no PMIC driver: docs/HARDWARE.md). The table lives in one place, `crates/hal-linux/src/keymap.rs` (`G2_KEYPAD`),
with a test that every key has one code and no code two keys. Every code means the same on a PC
keyboard (F1–F12 are the simulator's function keys; F13–F23 do not exist on PC keyboards).

| G2 key | HP code | Linux code | | G2 key | HP code | Linux code |
|---|---|---|---|---|---|---|
| Apps | 0 | `KEY_F2` | | Ln | 24 | `KEY_F19` |
| Symb | 1 | `KEY_F3` | | Log | 25 | `KEY_F20` |
| Up | 2 | `KEY_UP` | | x² | 26 | `KEY_F21` |
| Help | 3 | `KEY_F1` | | (−) | 27 | `KEY_F22` |
| Esc | 4 | `KEY_ESC` | | ( ) | 28 | `KEY_KPLEFTPAREN` |
| Home | 5 | `KEY_HOME` | | , | 29 | `KEY_KPCOMMA` |
| Plot | 6 | `KEY_F4` | | Enter | 30 | `KEY_ENTER` |
| Left | 7 | `KEY_LEFT` | | EEX | 31 | `KEY_F23` |
| Right | 8 | `KEY_RIGHT` | | 7 8 9 | 32–34 | `KEY_KP7` `KEY_KP8` `KEY_KP9` |
| View | 9 | `KEY_F6` | | ÷ | 35 | `KEY_KPSLASH` |
| CAS | 10 | `KEY_F7` | | Alpha | 36 | `KEY_LEFTALT` |
| Num | 11 | `KEY_F5` | | 4 5 6 | 37–39 | `KEY_KP4` `KEY_KP5` `KEY_KP6` |
| Down | 12 | `KEY_DOWN` | | × | 40 | `KEY_KPASTERISK` |
| Menu | 13 | `KEY_F8` | | Shift | 41 | `KEY_LEFTSHIFT` |
| Vars | 14 | `KEY_F9` | | 1 2 3 | 42–44 | `KEY_KP1` `KEY_KP2` `KEY_KP3` |
| Toolbox | 15 | `KEY_F10` | | − | 45 | `KEY_KPMINUS` |
| Template | 16 | `KEY_F11` | | **On** | 46 | `KEY_POWER` (SNVS power key) |
| x,t,θ,n | 17 | `KEY_F13` | | 0 | 47 | `KEY_KP0` |
| a b/c | 18 | `KEY_F14` | | . | 48 | `KEY_KPDOT` |
| Backspace | 19 | `KEY_BACKSPACE` | | Space | 49 | `KEY_SPACE` |
| x^y | 20 | `KEY_F15` | | + | 50 | `KEY_KPPLUS` |
| sin | 21 | `KEY_F16` | | | | |
| cos | 22 | `KEY_F17` | | | | |
| tan | 23 | `KEY_F18` | | | | |

Also accepted from any keyboard: `KEY_KPENTER` (Enter), `KEY_HELP` (Help), `KEY_MENU` (Menu),
`KEY_F12` (On), `KEY_RIGHTALT` (Alpha).

### Power

- Backlight: the first `/sys/class/backlight/*`, level 0–255 scaled to `max_brightness` (0 is
  off, any other level at least 1). On the G2: PWM7.
- Battery: a `power_supply` of type `Battery` with `capacity` if there is one (boards with a
  gauge). The G2 has none: its cell voltage is on ADC1 channel 1, read through IIO
  (`in_voltage1_raw` × `in_voltage1_scale` or `in_voltage_scale` × `PRISME_BATTERY_RATIO`), then
  `PRISME_BATTERY_CURVE`. "Charging" is shown when a `power_supply` reports `status` =
  `Charging` (the PF1550 charger), not merely when USB is plugged in: the PF1550 does not charge
  until the OS enables it. Read at most every 10 s.
- Power readout (Settings > Power, `crates/hal-linux/src/power.rs`), read-only, every 10 s and
  just before and after each Off: the cell voltage averaged over 8 ADC readings and its charge
  to 0.001 %, charging, USB power (a `USB`/`Mains` `power_supply`'s `online`, else
  `/sys/class/udc/*/state`; provisional: whether the G2's gadget controller reports
  `not attached` without a cable is still to check), `/proc/stat` (busy/total ticks),
  `/proc/<pid>/stat` and `cmdline` (each process's CPU time; a Python interpreter is named by its
  script), `/proc/interrupts`, the core clock (cpufreq if the kernel has it, else debugfs
  `clk/arm/clk_rate`), and the time asleep (`CLOCK_BOOTTIME − CLOCK_MONOTONIC`). The launcher
  turns the differences into the drain estimates and the high-power mark
  (`crates/ui/src/power.rs`, `docs/APPS.md` > Settings); the Offs' drain is kept in
  `/var/power` under `PRISME_ROOT`. Nothing is written to the hardware.
- Clock: local time from the system clock and `TZ`/`/etc/localtime`. `millis` (timers,
  animations): `CLOCK_MONOTONIC` since `pr1sme` started.
- **On and Off**, as on HP OS: **On** turns the screen off (any key or On wakes it, a touch
  too) or stops a running script. **Shift+On** is **Off**, at once and with no question: a
  suspend to RAM (`PRISME_OFF=mem`) that keeps everything: the open apps, the files, the
  settings, exam mode and its time limit. The On key wakes it (the keypad too with
  `PRISME_WAKE=keys`) in about a second, as it was; the key that wakes it does nothing else.
  The idle timer (`PRISME_IDLE_OFF`, 15 minutes) does the same Off. Off syncs the files first,
  in case the battery runs out while asleep. In detail (`crates/hal-linux/src/sleep.rs`):

  | Step | What happens |
  |---|---|
  | Off | backlight off, `sync`, the SNVS RTC alarm (`/sys/class/rtc/rtc0/wakealarm`) set for the next battery check, `mem` into `/sys/power/state`: the kernel freezes the processes, suspends the drivers (the display: the panel to standby and its supply released, LCDIF stopped; touch, keypad, USB), puts the DDR in self-refresh and powers the ARM core down |
  | the On key | the kernel resumes the drivers (the panel is reset and set up again), `pr1sme` drops the waking key, clears the alarm and redraws; the backlight comes back |
  | the alarm (every `PRISME_OFF_CHECK`, 60 min) | the screen stays dark: `pr1sme` reads the battery and suspends again, or powers off for real (below) at `PRISME_LOW_BATTERY` (5 %) or less, not charging, or after `PRISME_OFF_MAX` (72 h) asleep in all. The alarm is always cleared before a power-off: the SNVS alarm can turn a powered-off i.MX6 back on |
  | the kernel refuses the suspend | `off: suspend refused` in the log; the screen off instead (a key wakes it); the idle timer then runs `PRISME_IDLE_OFF_CMD` (a power-off) |
  | a long job (`PRISME_IDLE_INHIBIT` exists: a NAND kit) | no suspend: the screen off |

  **Power off**, the real one, is in Settings > System (last row): it asks, after a RAM boot,
  *"Power off? Pr1sme runs from RAM: it and its files are lost; the next On starts the NAND's
  system (HP OS, if still there)."*, after a NAND boot *"Power off? Your files are in RAM only
  and are lost; the next On starts Pr1sme again (about 20 s)."* (`off_question`; Enter or OK:
  off; Esc or cancel: stay on). It syncs the files and runs `PRISME_POWEROFF_CMD`,
  `/usr/sbin/pr1sme-poweroff`, as does the battery guard of a sleeping Off:

  | Case | What happens |
  |---|---|
  | a power-off driver is bound (`/sys/bus/platform/drivers/syscon-poweroff`: the G2's and QEMU's SNVS power-off) | `poweroff -f`: the kernel stops the devices and sets `SNVS_LPCR` DP_EN\|TOP, the SNVS drops PMIC_ON_REQ and the PMIC turns off. Pressing On later starts what the NAND holds: HP OS, or Pr1sme when installed there (its files are lost either way: they live in RAM) |
  | the power stayed on `PRISME_OFF_WAIT` s (5) later | logged (console, `dmesg`), then `reboot -h`: the kernel had already stopped the display and the USB port, so the NAND's system is started (HP OS turns itself off when idle) |
  | no power-off driver | exit 3, nothing stopped: `pr1sme` logs `off: … still on` and does Off (a suspend) instead |

  Exam mode: Off keeps it (the exam is in RAM, and nothing restarts: after the wake the same
  exam runs, its blocked apps and hidden files as they were, its time limit counted in wall
  time, asleep included). Power off is allowed during an exam, as on HP OS: it ends Pr1sme and
  the exam with it. If the power stays on without a restart (no driver), the exam goes on.

  The suspend current cannot be measured here (no meter on the cell, and the PF1550's standby
  rails are its OTP's): the battery checks are what protect the cell, and a measurement on a
  unit is one of the device tests (`docs/HARDWARE.md` §1.5).
- Nothing here writes NAND, fuses or PMIC registers. The only writes are the backlight
  `brightness`, `/sys/power/state` (with `PRISME_OFF=mem`), the RTC's `wakealarm`, the keypad's
  `power/wakeup`, and the idle and power-off command (the kernel's power-off writes one SNVS
  register, `SNVS_LPCR`, not the PMIC; its suspend asserts the PMIC_STBY_REQ line, no register).

### Testing

The pure parts are unit tests that run on the host and, in the gauntlet's `arm` stage, under
`qemu-arm`: keymap, evdev decoding from byte buffers, touch scaling and calibration, pixel
conversion and `line_length` handling, sysfs parsing on fake trees, settings, the idle timer,
`DiskFs` against `MemFs`, arguments. No test opens `/dev/fb0` or `/dev/input`. Running the whole
program needs a framebuffer: in QEMU (`-device usb-kbd -device usb-tablet` give a PC keyboard and
a touch) or on the G2. That is the image's system test.
