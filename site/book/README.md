# Pr1sme documentation

Pr1sme is open firmware for the HP Prime G2: its own NAND loader and boot menu, U-Boot, a small
Linux, and `pr1sme`, a calculator environment in Rust on the Giac computer algebra system.
[Back to the Pr1sme home page](../).

Pr1sme is pre-alpha. **Installing it in the NAND erases HP's firmware and HP OS's storage**; HP OS
comes back only through the restore from the backup you take first. Read the guide before you do
anything on a calculator.

## Using Pr1sme

- [The simulator in your browser](../sim/): try Pr1sme without installing anything.
- [Guide](GUIDE.md): the simulator, the RAM boot on a G2 (nothing written), the backup, the
  install and the way back to HP OS.
- [The apps](APPS.md): Calc, CAS, Graph, Stats, Matrices, Solve, Sheet, Shell, custom apps, typing
  and the clipboard.
- [Python](PYTHON.md): the Program app and the `prisme` module.
- [Writing an app in Rust](SDK.md): the SDK and the template app.

## How it works

- [Architecture](ARCHITECTURE.md): boot chain, platform, payloads, host tools.
- [Decisions](DECISIONS.md): why things are the way they are (ADR-0001 onwards).
- [Hardware facts](HARDWARE.md): what is known about the G2, with sources and confidence.
- [Install design](pr1sme/install-design.md): the NAND loader, the install and the restore.
- [HP OS parity](HP-PARITY.md): what Pr1sme copies from HP OS, and what it keeps.

## Project

- [Roadmap](ROADMAP.md) and [Security, safety and recovery](SECURITY.md).
- Source, issues and contributing: [github.com/AnCarsenat/prisme](https://github.com/AnCarsenat/prisme).

Pr1sme is an independent project, not affiliated with, endorsed by or supported by HP Inc.
"HP" and "HP Prime" are trademarks of their owner, used only to name the calculator Pr1sme runs
on. Licence: GPL-3.0-or-later.
