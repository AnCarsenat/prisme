# Design decisions (ADRs)

This is the most important document in the repo. It records *why* Prisme is shaped the way it is.
Each decision is reversible only at a cost, so each is argued, not asserted. New decisions append;
superseded ones are marked, not deleted.

Format: Context → Options → Decision → Consequences.

---

## ADR-0001 — Non-destructive dual-boot is a hard requirement

**Context.** The SoC is open enough to replace everything, but the people who would use Prisme own
an expensive calculator they still need: for class, for exams, for HP's own apps and CAS. A
platform that demands wiping HP OS has a tiny audience and a high fear cost.

**Options.**
- (a) Replace HP OS with Prisme.
- (b) Boot Prisme *alongside* HP OS, HP OS always intact and always selectable.

**Decision.** (b). HP OS is never modified. The NAND region holding it is treated as read-only by
every normal operation. A menu selects HP OS or a Prisme payload at power-on.

**Consequences.**
- Adoption and trust go up; the downside of trying Prisme is "reboot into HP OS", not "lose my
  calculator".
- Constrains NAND layout: HP OS region is sacred; Prisme lives in its own slots.
- Requires chainloading HP OS from our bootloader. The Lefony project showed a shared-bootloader
  dual-boot works on this hardware, so the approach is viable. **We do not copy Lefony's core code**:
  it is CC BY-NC-SA 4.0, which is incompatible with GPL-3.0 (non-commercial + different
  share-alike). We reimplement from public hardware knowledge; only Lefony's separately
  GPL-licensed standalone tools could be reused, after checking each one.
- We inherit HP OS's own integrity behavior — we must launch it the way it expects, or it refuses
  to run. That handoff is a security-critical, human-reviewed path.

---

## ADR-0002 — Platform and payload are separate layers

**Context.** The user asked for (1) multiboot, (2) native code, (3) a default UI with CAS and apps,
and (4) the ability for other people to develop their own firmware. Bundling all of that into one
monolith makes every change risky and forces a single OS choice on everyone.

**Options.**
- (a) One firmware image that does everything.
- (b) A thin, stable **platform** (bootloader + boot contract + drivers) that *hosts* interchangeable
  **payloads**, one of which is our default calculator OS.

**Decision.** (b). The platform is the product's spine and public contract. Payloads — including our
own — are guests.

**Consequences.**
- Requirement (4) falls out for free: "develop your own firmware" = "ship a conforming payload".
- The Linux-vs-bare-metal question (ADR-0003) stops being existential: both are just payloads, and
  the menu can list both. We are not betting the project on one OS.
- The platform must define and freeze a **boot contract** early (ADR-0006). Churn there breaks
  everyone's payloads, so it is the most conservative, most reviewed part of the tree.
- Slightly more up-front structure than a monolith. Worth it.

---

## ADR-0003 — Default payload is Linux, tuned to feel like a calculator

**Context.** The default experience needs a strong CAS, a touch GUI, and native apps, and it must
use the G2's hardware (color touch, RAM, NAND) — not emulate a weaker device. Two honest paths:
Linux, or a hand-written bare-metal OS/RTOS.

**Options.**
- **A. Linux-based.** i.MX6ULL is mainline-supported. Get MMU, multitasking, full libc, and the
  ability to build **desktop-class Giac/Xcas** and any ARM-Linux app. Risk: boot time and battery —
  the classic "Linux on a calculator is sluggish and drains overnight" failure.
- **B. Bare-metal / tiny RTOS.** Best responsiveness, battery, instant-on, total control. Cost: we
  write the GUI, the app framework, *and* port Giac to bare metal (large C++, manual heap) — a
  person-year, and the same "build everything from scratch" mountain, just aimed correctly.

**Decision.** **A is the default payload.** B stays a valid future payload (ADR-0002) for an
instant-on purist build, but is not the first target.

**Why A's weaknesses are engineering problems, not dead ends:**
- A calculator does not shut down, it **suspends**. i.MX6ULL deep-sleep (DSM) holds DRAM in
  self-refresh with the CPU off; resume is sub-second. The "off" button maps to suspend-to-RAM, not
  poweroff — so the common case is instant-on, and cold boot is rare.
- Cold boot is still made fast: **U-Boot falcon mode** (SPL jumps straight to the kernel), drivers
  built in (no initramfs module probing), appended DTB, and **no init system** beyond one minimal
  launcher process. Target: a few seconds.
- Battery: **tickless kernel** (NO_HZ_IDLE), cpuidle, cpufreq/DVFS, and disciplined backlight
  control. In active use the LCD backlight dominates and is identical on any firmware; standby is
  self-refresh leakage. Target: within ~10% of a bare-metal build.

**Consequences.**
- Fastest path to a real CAS on real hardware; the hard part (Giac) is far easier under Linux than
  bare metal.
- We take on kernel config, power management, and a minimal userspace as first-class work, not
  afterthoughts. Suspend/resume correctness is a headline feature, tracked from day one.
- If battery or feel ever prove unfixable under Linux, ADR-0002 lets us ship B without throwing away
  the platform.

---

## ADR-0004 — New code in Rust; keep Giac in C++ via FFI

**Context.** We write a launcher, apps, drivers/glue, and host-side tooling. We also need a CAS.

**Options for new code.** C, C++, or Rust.
**Options for the CAS.** Rewrite in Rust, use NumWorks' Poincaré, or reuse Giac/Xcas (C++).

**Decision.**
- **Rust for everything we write**: the launcher and apps (`armv7-unknown-linux-gnueabihf`), host
  tooling, and — if B happens — a `no_std` bare-metal payload. Memory safety without a GC, strong
  cross-compilation, good module boundaries for parallel agent work.
- **Giac/Xcas stays C++**, linked via a thin Rust FFI wrapper. We do **not** rewrite a CAS.

**Why.**
- Giac is the gold-standard engine and *already the Prime's native CAS*. Poincaré is weaker; a
  from-scratch Rust CAS is a multi-year research project with no payoff. Reuse wins decisively.
- Rust's safety matters most exactly where bugs are expensive here: long-running launcher, drivers,
  suspend/resume, flashing tools.
- Caveat: Cortex-A7 bare-metal Rust is less turnkey than Cortex-M (we'd own MMU, caches, interrupts).
  Acceptable, and only relevant if B is pursued.

**Consequences.**
- A stable C++↔Rust FFI boundary around Giac is a deliverable; it is tested and version-pinned.
- Build system must cross-compile both Rust and a C++ library and link them. CI covers this.

---

## ADR-0005 — CAS is Giac/Xcas, and the real upgrade is a *newer* Giac

**Context.** The G2's HP firmware already ships Giac/Xcas **1.5.0**. "Add a CAS" is therefore not
the win — matching HP's CAS is a tie. The only way Prisme's CAS beats native HP is to ship a
**newer, more capable Giac** than 1.5.0, plus a better scripting/UI around it.

**Decision.** Build a current upstream Giac for the Linux payload and expose it through the launcher
and a Python `cas`-style binding. Track upstream Giac rather than forking.

**Consequences.**
- Clear, honest value proposition: not "a CAS" but "a *newer* CAS than HP ships, with native apps".
- Memory and performance must be measured on-device; a desktop Giac build can be heavy. Trimming
  features to fit is expected and tracked.
- GPL-3.0 obligation flows from Giac (ADR-0008).

---

## ADR-0006 — Multiboot via U-Boot + FIT images; a documented boot contract

**Context.** Requirement (4) — let others ship firmware — needs a stable, boring image format and a
menu, not a bespoke loader.

**Options.**
- (a) Custom loader + custom image header.
- (b) **U-Boot** (already ported to the G2) with **FIT images** and its built-in boot menu.

**Decision.** (b). A Prisme firmware = a **FIT image** (standard U-Boot format: multiple components,
load/entry addresses, hashes, optional signatures, multiple configurations). The boot menu lists
HP OS, our payloads, community FIT images, and a recovery entry.

**Consequences.**
- Mostly configuration of an existing, well-understood bootloader — not new trusted code.
- The **boot contract** (partition map, FIT layout, required nodes, how a payload is handed the
  display/keyboard/touch state) is a frozen, versioned, human-reviewed spec. Breaking it breaks the
  ecosystem.
- FIT hashes give integrity; optional FIT signatures let us refuse corrupt images without imposing a
  closed root-of-trust on users.
- Recovery and known-good slots are first-class menu entries, never overwritten by normal updates.

---

## ADR-0007 — Emulator-first development; hardware flashing is a gated human step

**Context.** On-hardware mistakes can brick a device and may need the physical SDP recovery path
(opening the case). That is slow, risky, and does not scale to autonomous/agent development.

**Decision.** Nearly everything is built and tested in an **emulator**: QEMU's `mcimx6ul-evk`
machine (i.MX6UL, Cortex-A7, the G2's SoC family) for boot-level work, `qemu-arm` user mode for
running ARM test binaries, plus a display/input harness for the G2's panel, keyboard and touch,
which QEMU does not model. CI boots images in the emulator and runs smoke tests. **Flashing to a
real G2 is a manual, human-run, explicitly gated step**, never done by automation.

**Consequences.**
- Enables the low-human-intervention workflow in [`AGENTS.md`](../AGENTS.md): agents can build,
  test, and merge safely because the dangerous action (flashing) is out of their hands.
- Requires investment in an emulator harness early (roadmap phase 1).
- Some hardware-specific bugs (real NAND timing, power rails, panel quirks) only surface on device;
  those are batched into deliberate, logged hardware sessions.

**Update (2026-12).** QEMU master now models the i.MX6UL display controller (LCDIF), so a
framebuffer can be tested in emulation; the keypad, touch, PMIC, ADC and NAND are still not
modelled, and the boot ROM (SDP) cannot be emulated. First contact with a stock G2 needs SDP,
which means opening the case ([HARDWARE.md](HARDWARE.md) §1).

---

## ADR-0008 — License: GPL-3.0-or-later

**Context.** Linking Giac (GPL-3.0) makes any linked work GPL-3.0. U-Boot is GPL-2.0-or-later
(compatible with GPL-3). The Linux kernel is GPL-2.0-only but is a separate program we run, not link
into, so it does not relicense our userspace.

**Decision.** Prisme's own code is **GPL-3.0-or-later**. Component licenses are preserved and noted.
Host-side tools that do not link Giac may be offered under a more permissive license case by case,
documented per directory.

**Consequences.**
- Fully open, matches the ecosystem and the author's other projects (PrimeLink, PLEDIT).
- No proprietary blobs in the tree. Any firmware-derived bytes from HP are never redistributed
  (ADR-0001, SECURITY).

---

## ADR-0009 — Ethics and exam integrity are an explicit non-goal boundary

**Context.** A device that boots an arbitrary hidden OS is adjacent to exam cheating. We choose a
clear stance rather than ignore it.

**Decision.** Prisme is an educational and engineering platform. We do **not** build features whose
purpose is to defeat exam lockdown or to disguise Prisme as HP OS to a proctor. HP's exam
certification applies to HP OS and is out of scope; running Prisme is the user's responsibility.

**Consequences.**
- No "fake HP OS" or stealth modes. The boot menu and running OS are honestly identifiable.
- Documentation states the user's responsibility for where and when they run custom firmware.

---

## ADR-0010 — Two-tier emulation: a fast simulator over a hardware-abstraction layer, QEMU for fidelity

**Context.** Development must be quick: changing a launcher screen and seeing it should take
seconds, not a firmware build, a QEMU boot and a guess. QEMU's `mcimx6ul-evk` runs the G2's SoC
family but models none of its panel, keyboard or touch, and booting a kernel on every UI change is
slow. Flashing a real G2 is out of the loop entirely (ADR-0007).

**Options.**
- (a) QEMU only: highest fidelity, slow, blind to G2 peripherals.
- (b) A desktop simulator only: fast, but never exercises the boot chain, kernel or ARM code.
- (c) Both, split by what they test.

**Decision.** (c).
- **Tier 1 — simulator (`prisme-sim`).** Payload userspace (launcher, apps, CAS glue) is written
  against a small **hardware-abstraction layer** (`prisme-hal`): a 320×240 RGB565 framebuffer, a
  G2 key/touch event stream, and power controls (backlight, suspend). Backends:
  `sim` (a desktop window, PC keys mapped to G2 keys, mouse = touch), `headless` (in-memory,
  scripted input, PNG snapshots — used by CI), and later `fbdev` (the real device: `/dev/fb0` +
  evdev). The same app code runs on all three. Edit → run in seconds.
- **Tier 2 — emulator.** QEMU `mcimx6ul-evk` for U-Boot, FIT, falcon boot and the kernel;
  `qemu-arm` user mode to run the ARM builds of our tests, so ARM-specific bugs are caught without
  hardware.
- Drawing uses **`embedded-graphics`** (MIT/Apache-2.0): works on a desktop framebuffer, on
  `/dev/fb0`, and in `no_std`, so a future bare-metal payload (ADR-0003 B) reuses the same UI code.

**Consequences.**
- Apps must never touch hardware directly — only through `prisme-hal`. That boundary is what makes
  the simulator honest; it is checked in review.
- The simulator can drift from the device (timing, real panel colors, touch noise). Tier 2 and the
  gated hardware sessions catch that; known differences are listed in `tools/sim/README.md`.
- CI gets golden-image tests for free: render a screen headless, compare with a committed PNG.

---

## ADR-0011 — HP Prime interaction model, Textbook / Algebraic / RPN entry

**Context.** People who own a G2 already know how it works. Pr1sme should feel familiar, not
make them relearn: same keys, same places for modes, same way to type letters.

**Decision.**
- **Top bar on every screen**, like the Prime's title bar: time, date, angle measure, CAS mode,
  battery. Tapping RAD/DEG or EXACT/APPROX switches it; tapping the time or battery opens the
  **status panel** (also **Shift+Home**, the Prime's settings key): full date, time, battery, and
  toggles for angle, CAS mode, entry and theme.
- **Soft-key menu**: six touch buttons at the bottom of every app.
- **Global keys**: On suspends, Apps/Home return to the home screen.
- **Typing**: NumWorks' rules (changed from the Prime's at the owner's request) — Alpha (one
  small letter), Alpha Alpha (lock), Shift+Alpha or Alpha+Shift (capitals), Shift in a lock
  switches case, Shift for second functions. Held down, Shift and Alpha give every key pressed
  meanwhile, and letting go leaves nothing pending (`prisme_ui::held`). The simulator sends PC
  letters as those same sequences.
- **Entry modes**, a system setting as on the Prime: **Textbook** (default), **Algebraic**, **RPN**.
  The RPN stack is shown TI-style: values right-aligned, level 1 next to the input line.
- **Shared engine** (`prisme-math`): one numeric evaluator and RPN stack for Calc and Shell, so
  results match everywhere. Symbolic work remains Giac's (ADR-0005).

**Consequences.**
- Textbook v1 *displays* entries in 2D (fractions, exponents, radicals) after Enter; typing is
  still one line. True 2D editing (templates, a cursor that moves into a fraction) is the next
  step and needs an editable expression tree, not a text line.
- Apps implement one small trait (`prisme_ui::App`); the host owns the top bar, soft keys, panel
  and global keys, so every app behaves the same.

---

## ADR-0012 — Desktop integration: MTP for files, a Pr1sme link for the rest, PrimeLink as the desktop app

**Context.** The calculator should feel like part of the computer: plug it in, its files appear
in the file manager, programs can be dragged across, the screen can be mirrored, apps and
firmware installed — on Linux, Windows and macOS, ideally without installing a driver. Under
HP OS this already exists through PrimeLink (USB protocol, a mounted folder, GUI and CLI); under
Pr1sme it must too.

**Options for files.**
- (a) **USB mass storage**: the computer sees a disk. But a disk can only be mounted by one side:
  the calculator would have to unmount its own files while plugged in, and a cable pulled during a
  write corrupts the filesystem. Rejected.
- (b) **MTP** (what phones use): the calculator keeps its filesystem and answers file requests;
  Windows Explorer, macOS (via an MTP app) and Linux file managers (GVfs/KIO) show it as a device
  with no driver. Files stay usable on the calculator while connected; a pulled cable loses one
  transfer, not the filesystem.
- (c) **USB networking** (CDC-NCM) + SSH/SFTP: powerful, but setup-heavy for most users.

**Decision.** The Pr1sme payload presents a **composite USB gadget** (Linux configfs):
1. **MTP** exposing the home folder — the "pseudo mount" that works everywhere out of the box.
2. A **Pr1sme link** interface (vendor bulk endpoints, documented protocol): screenshots and live
   screen mirroring, remote keys, logs, settings sync, app install, and firmware update.
3. USB networking (SSH/SFTP) as an opt-in developer setting, off by default.

The desktop side is **PrimeLink**, the author's existing connectivity tool: it already mounts the
calculator as a folder (FUSE), has a GUI and CLI, and speaks HP OS's protocol. It gains a Pr1sme
backend over the link, so one app serves the calculator in either OS: a mounted folder with real
paths, screen mirroring, drag-and-drop apps, backups, and the **installer** (ADR-0013, GUIDE).

**Consequences.**
- The MTP responder is third-party code: its licence must be checked before import (AGENTS.md).
- The link protocol is a public, versioned contract like the boot contract; changing it needs a
  version bump.
- PrimeLink and Pr1sme release together when the link protocol changes.

---

## ADR-0013 — Installing must be reversible, verified, and refused when unsure

**Context.** "Easy and risk free" is the goal. No flashing is ever free of risk, so the honest
promise is: **every step can be undone, nothing is written that was not verified, and the
installer stops rather than guesses.**

**Decision.** The installer (a PrimeLink command and GUI wizard) follows fixed gates:
1. **Probe, read-only**: identify the unit (G2 revision, NAND layout, HP OS build). Unknown unit:
   stop.
2. **Full backup** of the calculator's data (PrimeLink backup, exists today) and a **raw dump of
   every NAND region the install will touch**, checksummed, kept on the computer.
3. **Verify the image**: hashes (and signature, for releases) before anything is written.
4. **Write only Pr1sme's slots and boot entry.** The HP OS region is never written (ADR-0001).
5. **Read back and compare** every written block; any mismatch: restore from the dump.
6. **Boot test**: the calculator boots the menu; HP OS must still start before the install is
   called done.
7. **Uninstall is one command**: restore the dumped regions, back to stock.

**Consequences.**
- The installer refuses units and HP OS builds it has not been validated on. Coverage grows
  only through hardware sessions (ADR-0007).
- How the installer reaches the bootloader area (a USB path, or the SoC's recovery mode, which
  requires opening the case) is still an open question; `docs/GUIDE.md` will only describe a
  route once it is validated on the project's own units.

---

## ADR-0014 — Exam mode, and an honest build check

**Context.** Pr1sme will be used where exams happen. A proctor needs to know two things: are the
risky apps off, and is this firmware the real release or something modified?

**Decision.**
- **Exam mode** (Settings > Exam, confirmed on entry and exit) blocks CAS, Python, Shell, Editor
  and Files; the top bar shows a red **EXAM** badge on every screen; blocked apps are greyed on
  the home screen and refuse to open.
- **Build check**: at build time the firmware records its commit, whether the tree had local
  changes, and whether that commit is exactly the latest release tag (`v*`). Only a clean build of
  the latest release is called "official"; anything else says, in red, that it is not valid for
  exams.

**Consequences.**
- This is an *indicator*, not tamper-proofing: someone building from modified source can make it
  say anything. The real guarantee needs signed release images verified at boot (ADR-0006,
  ADR-0013); exam mode will show that signature status once it exists.
- In line with ADR-0009: nothing here hides Pr1sme or imitates HP's exam mode. Which firmware is
  allowed remains the exam's decision.

---

## ADR-0015 — Python runs in its own process: MicroPython on the calculator

**Context.** The HP Prime's Python app is MicroPython. Students expect the same language and the
same speed of start-up, and a script with an endless loop or a crash must not take the calculator
down with it.

**Decision.**
- The Python app talks to an engine trait (`prisme-python`), like the CAS. The real engine runs
  the interpreter as a **child process** and drives it over stdin/stdout with a small driver
  script: code in, printed output and a one-line error out.
- On the calculator the interpreter is **MicroPython** (MIT), shipped in the payload's rootfs. On a
  desktop the simulator uses `micropython` if installed, else `python3`; `PRISME_PYTHON` overrides.
- A run is stopped after 10 s; the interpreter is killed and a fresh one starts (variables lost,
  and the console says so).
- `from math import *` is done for you and `ln` is `log`, as students type on a calculator.
- `input()` refuses for now instead of hanging; interactive input comes with a proper prompt UI.

**Consequences.** No interpreter is linked into the launcher, so its licence and size stay apart;
a separate process costs a few MB of RAM, acceptable on 256 MB. Python stays blocked in exam mode
(ADR-0014). Cross-building MicroPython for the rootfs joins the ARM Giac build in the payload work.

*Update.* Pinned to MicroPython **v1.29.0** (commit `0fd6c573`, MIT), built from its own GitHub
repository by `tools/micropython/build.sh`: the unix port, without ffi, ssl, btree and frozen
modules (they need other repositories or system libraries), static for ARMv7 musl with the Giac
toolchain (about 530 KB, stripped). The Python tests pass on it, on the host and as the ARM build
under `qemu-arm` (`tools/micropython/test.sh`); `docs/PYTHON.md` lists what differs from CPython.

## ADR-0016 — Exam settings: blocked apps, files, password, time limit

**Context.** Exams differ: some allow a CAS, some only a scientific calculator; some want the
memory empty. Teachers asked for control, students for their files back afterwards.

**Decision.** Exam mode is configured in Settings > Exam before it starts and locked while it
runs (ADR-0014 still applies: the EXAM badge is always shown, nothing is hidden from a proctor).
- **Blocked apps**: one switch per app (CAS, Calc, Graph, Python, Shell, Editor, Files). Settings
  and About are never blocked: Settings is the way out. Kept state of blocked apps is dropped.
- **Your files** (`/home/user`): *Keep*; *Hide* (set aside, an empty home during the exam, back
  afterwards with the exam's files in `~/exam`); *Erase* (deleted at the start, after a warning).
- **Password to leave**: optional digits; leaving early needs them.
- **Time limit**: exam mode ends by itself after 30 min to 4 h, measured on the clock.

**Consequences.** The password and the running exam live in memory: a restart ends exam mode,
which a proctor sees (no badge). Persisting exam state across a restart comes with the device's
storage work. The password stops a student leaving by accident or casually, not a determined one
with a computer; proctors rely on the badge, not on it.

*Update (Python and files).* Scripts read and write the apps' files (`docs/PYTHON.md`), so a
script must not reach what *Hide* sets aside. Scripts reach `/home/user` only, always: the
interpreter starts there, `driver.py` maps app paths onto the disk folder and refuses others, and
on Linux the kernel enforces it (Landlock, applied before `exec`, inherited by anything the
script starts: no other folder of the apps' tree, no symbolic links). The exam store
(`/var/exam-hidden`) is outside the home folder, so out of reach. If the kernel has no Landlock,
scripts still run while nothing is hidden, and are refused while the store exists. `DiskFs`
refuses links that lead out of its root. Run as root (the image), the interpreter also loses
every capability. Landlock, not a separate uid: `pr1sme` runs as root and writes the files, so a
script user would need every file's owner and mode kept right through each copy and move.

*Update (failing disks).* *Hide* and *Erase* fail closed (`launcher/src/exam_files.rs`). The
rule: **during an exam, the home folder never holds an old file, and no file is ever lost.**
- *Hide* renames the home folder to the store: one `rename(2)`, all or nothing. Only across
  two filesystems (`EXDEV`) is it copied (byte for byte), the copy checked (names, kinds,
  sizes), then the original removed. If that fails part-way, whatever moved is put back and
  **exam mode does not start**; Settings > Exam says why (and the device logs
  `pr1sme: exam: …`). Refusing beats a second store: what stops a move (a full or failing
  disk, a file that will not go) would stop the second one too, and a refused start is
  visible to the proctor (no badge) where a half-hidden home is not.
- *Erase* renames the home folder to `/var/exam-erased`, gives the exam a fresh home, then
  deletes that folder; what will not go waits there, out of scripts' reach like the store,
  and goes when the exam ends or Pr1sme starts. If the home folder cannot be set aside or
  deleted in place, exam mode does not start.
- At the end, the exam's files move into the store as `exam` (`exam-2`… if taken: an
  earlier exam's work is never replaced), then the store becomes the home folder again. If
  that fails, the store is kept and Settings says so; it is put back (merged entry by entry,
  never over a file: a different file of the same name gets `name-2`) when the next exam
  ends or starts, and when Pr1sme starts, so a restart during an exam brings the files back
  too. A store is never deleted (it was before, when a new exam began).

## ADR-0017 — Prisme Sans: our own proportional bitmap font

**Context.** The UI used embedded-graphics' X11 fixed fonts (6×9, 5×7): monospace, ASCII only,
0 and O alike, I l 1 | close. HP OS uses proportional text; a maths device needs every
confusable character told apart. Candidate fonts were compared side by side; the two that
passed (simple1, mercutio) come with licences we could not confirm, which a GPL project can't
ship on trust.

**Decision.** Pr1sme draws its own font, **Prisme Sans** (`tools/font/prisme_sans.py`, the
source; `crates/ui/src/prisme_sans.rs`, generated), GPL-3.0-or-later like the rest:
- proportional; caps 7 px, x-height 5, descenders 2 (a 10 px line); digits all 5 px wide;
- 0 slashed / O round, I serifed / l tailed / 1 flagged / | below the baseline, 5/S, 2/Z, 8/B,
  rn/m, x/× all distinct (tested);
- maths symbols (π θ √ ≤ ≥ ≠ × ÷ ² ³ ° ± ∞ →) and French accents.
- Code and the terminal (Shell, Python, Editor) draw the same glyphs in fixed 6 px cells
  (`font::CODE`), so columns and indentation line up. Exponents keep a small 5×7 face.

**Consequences.** One font to maintain, ours to extend (more scripts, sizes). Every width is
measured (`font::width`, `fit`, `wrap`); no screen assumes a character width any more.

**Revision (font review).** Digits stay tabular (all 5 px), so number columns in Stats, Matrices
and the solvers line up when right-aligned. Accents are two-pixel marks over a blank row, so é è
ê, à â and î ï no longer look alike (î and ï were the same glyph); the dot of i sits over its
stem; ≤ ≥ rest on the baseline; → has a real head, with ← ↑ ↓ beside it. Added … (Solve cuts
long text with it; it showed `?`), ≈ ∫ ∂ □ and the Greek letters physics uses (η κ ν ρ τ χ ψ,
Γ Λ Π). The small face now has every glyph of the normal one except accented letters, ² ³ and
arrows, since an exponent may hold anything typed. A character without a glyph draws a dotted
box instead of `?`, and a test scans every string literal in the tree so a new character
cannot ship without its glyph.

## ADR-0018 — The Shell app is a real shell, never during an exam

**Context.** On the calculator the Shell app was a built-in imitation of a shell (a few commands
on the apps' files). The image has a real one (BusyBox), and the people using Pr1sme on a G2 want
it: `dmesg`, `ls /dev/input`, `reboot`, `micropython`, `vi`, without a serial cable. But
`pr1sme` runs as root, so the shell does too, and a root shell can read anything, including the
files an exam hides (ADR-0016) and the exam store's replacement home.

**Decision.**
- Where the platform can start one (the Linux device backend, `Platform::terminal`: the G2 and
  QEMU), the Shell app is a terminal on a pseudo-terminal running `$SHELL -l` (else `/bin/sh
  -l`, BusyBox ash) as root, in the apps' home folder. The emulator (`apps/shell/src/term.rs`)
  covers the VT100/ANSI subset BusyBox uses; the pty code (`crates/hal-linux/src/pty.rs`) is the
  one place with its `unsafe`. The desktop simulator keeps the built-in shell (`--real-shell`
  opts in, on Linux); the built-in shell stays, tested.
- **Exam rule, whatever the exam configuration**: no real shell runs during an exam. An app says
  it must not (`App::exam_safe`); when exam mode starts, before the files are hidden, the
  launcher drops every such app, open or kept, and dropping the shell kills its process group
  and every other process of its session (`SIGKILL`, found in `/proc`), then reaps it. During
  an exam, opening the Shell gives the built-in shell if the exam allows the Shell, else the
  blocked-app screen; after the exam, the real one again. The app also kills its own shell if it
  ever sees exam mode on.

**Consequences.**
- A real root shell outside exams means a user can change anything on the running system,
  including Pr1sme itself; that was already true with a serial cable or a USB keyboard on the
  console. A process detached on purpose before an exam (`setsid`, a daemon) is outside the
  shell's session and is not killed: like a modified build, that is a determined user, which
  the honest build check and the badge address (ADR-0014), not this rule.
- Kept in the background, the shell is not read: a command that prints a lot waits until the
  app is open again.
- Tests: the emulator's sequences; a real `/bin/sh` on a real pseudo-terminal (host and
  `qemu-arm`); the exam kills a real shell and its jobs; no shell starts during an exam; golden
  images from a scripted terminal; the QEMU smoke types a command into the Shell app.

## ADR-0019 — Custom apps are confined processes in the home folder; Doom is one

**Context.** The owner asked "can it run Doom?", and that Doom be a **custom** app the owner
installs, not a built-in one, gone during exams like the rest of their files. Until now every
app was Rust compiled into `pr1sme` (the SDK, `templates/app`). Doom is C (doomgeneric, GPL-2.0+)
with 28 MiB of game data (Freedoom, BSD-3-Clause), and a native program from the home folder
runs as root unless something stops it.

**Decision.**
- A **custom app** is a folder `/home/user/apps/NAME` (NAME: a-z 0-9 -) with a `manifest`
  (format 1: name, about, icon, program, arguments, help line), its program and its files
  (`payloads/linux-calc/apps/external`). The launcher lists the valid ones after the built-in
  apps (as many as the grid's 15 cells hold) and logs the others once. A bundle `NAME.p1app`
  is installed with `pr1sme --install-app PATH` (hard-linked, or copied from another file
  system; links refused; one rename; its `data`
  folder kept on reinstall; refused while an exam store exists). Uninstalling is deleting the
  folder.
- **pr1sme keeps the screen and the keys.** The app's process gets two pipes: it sends 320 × 200
  palette-indexed frames (and the palette when it changes), waits for each frame's
  acknowledgement, and gets the calculator's keys (HP's numbers, down and up). pr1sme draws the
  frame under its top bar, above the app's help line and the soft keys (quit). The global keys
  (On, Shift+On, Apps, Home, CAS, Shift+Menu) never reach the app, and nothing has to "give the
  screen back" when it crashes. While it is not on screen it is not read, so it waits: paused.
  The alternative, handing `/dev/fb0` and the input devices to the child and suspending
  pr1sme's drawing, needs device access in the sandbox and a recovery path for an app that
  dies holding them; a 64 KB pipe write per frame is cheap at Doom's 35 frames a second.
- **Confined** (`prisme_external::process`, with Python's Landlock code, ADR-0015): no new
  privileges, no capabilities, dies with pr1sme; Landlock grants reading and running its own
  folder and writing its `data` folder, nothing else (no `/dev`, no other file, no exam store);
  TCP refused (Landlock 4+). **No Landlock, no custom app** (it is native code running as root;
  Python, interpreted, still runs then).
- **Exam mode**: a custom app is never exam-safe: when an exam starts it is ended first (open or
  kept), then its files go with the home folder (Hide: back after the exam; Erase: gone). During
  an exam none is listed and none opens, even one installed meanwhile; if the home folder cannot
  be emptied the exam does not start (exam_files.rs, fail closed, unchanged).
- **Doom** is built by two Buildroot packages, `pr1sme-doom` (doomgeneric at a pinned commit,
  its tarball's SHA-256 checked, plus `doomgeneric_pr1sme.c`, the platform layer and the key
  map) and `pr1sme-freedoom` (Freedoom 0.13.0, the SHA-256 Freedoom publishes), into
  `images/apps/doom.p1app`. It is **not in the image** unless the build asks (`PRISME_APPS=doom`
  puts the bundle, not installed, in `/usr/share/pr1sme/apps`). No id Software WAD is shipped;
  the owner may put their own IWAD in the app's `data` folder. No sound (no audio driver).

**Consequences.**
- The base image, kernel and kit budgets do not change; an image with the bundle is about
  10 MiB larger compressed and holds 29 MiB more in RAM. Installing links the bundle's files
  (same RAM file system) instead of copying them: the initramfs has room for one Doom, not two
  (a copy failed with "No space left on device" in QEMU's 256 MiB).
- Any native program can be a custom app (the protocol is small: `proto.rs`); its icon is its
  own 12 × 12 pixel art in the manifest.
- Tests: the manifest and the protocol; a fake app (a script) started confined, drawing,
  getting keys and refused files, TCP and the rest of the home folder; a crash and a protocol
  error end it; install; the launcher lists, opens, hides (Hide, Erase, a disk that fails);
  the QEMU smoke installs the Doom bundle, plays it and quits it.

## Open questions (not yet decided)

- Exact RAM size and NAND OOB layout per G2 revision (affects slot sizing; needs hardware).
- Install path: Lefony's USB installer needs exact HP build 15751 and its mechanism is not public to
  us. Until we have our own, the only known path is SDP (case open, test pad). Decides how
  approachable Pr1sme is for users.
- Display/input handoff details between U-Boot and a payload (part of freezing the boot contract).
- Minimum viable Giac feature set that fits comfortably in RAM on-device.
