# platform/g2-loader — Pr1sme's NAND chain-loader for the HP Prime G2 (phase 4a)

**Critical path (it is what the boot ROM starts). Untested on hardware.** Installed in blocks 0..3
by [`tools/g2/install`](../../tools/g2/install/README.md) (human procedure:
[`docs/GUIDE.md`](../../docs/GUIDE.md#phase-4a-installing-the-loader); design:
[`docs/pr1sme/install-design.md`](../../docs/pr1sme/install-design.md) §2, §4).

| | |
|---|---|
| `src/` (`prisme-g2-loader`, a workspace crate, `no_std`) | the logic, tested on the host: the configuration block from HP's FCB (`config`), BCH4 over GF(2^13) (`bch`, checked against `tools/g2/layout`'s codec), the page layout with the marker swap (`page`), the IVT/boot data/DCD header rules (`image`), the DCD run as the ROM does under its address rules (`dcd`), HP's start (`boot`: DBBT, first page, DCD, copy across bad blocks, the self-test), the key decision (`keys`), and the list of every register the loader writes (`regs`) |
| `firmware/` (`prisme-g2-loader-fw`, armv7a-none-eabi, outside the workspace like the boot probe) | the program: start-up and exception vectors in the on-chip RAM (`link.x`: image at `0x00907000`, entry `0x00907800`, ≤ 32 pages), the hardware (`hw.rs`: KPP scan, GPMI reads by programmed I/O, SRC/WDOG resets, all through one register enum), the flow (`main.rs`); feature `qemu-test` (never installed) replaces GPMI and KPP with RAM stand-ins for QEMU; `fake_hp.rs` is the QEMU test's stand-in for HP's image |

**Language**: Rust `no_std`, no dependency: the logic shares one implementation between the host
tests, the installer (which writes the configuration block and simulates the loader over the real
chip image) and the device, and the type system holds the hardware writes to one documented enum.
**Size**: about 16 KiB of code (9 pages with the header) of the 32-page budget.

What it does at every power-on/RESET, the key mapping and every fallback: `firmware/src/main.rs`.
What it writes: `src/regs.rs` (KPP and its pads and clock gate, put back; two GPMI bits, put back;
SRC GPR9/GPR10/SCR and WDOG1 WCR for the two resets), HP's DCD (CCM, CCM analog, IOMUXC, MMDC,
DRAM only) and HP's image (DRAM only). Never the NAND (READ0/READSTART only, write-protect pin
asserted), the fuses, the PMIC, the SNVS; no watchdog is armed.

Tests: `cargo test -p prisme-g2-loader`; `tools/g2/install/tests/qemu-loader-test.sh` (the firmware
on QEMU mcimx6ul-evk: HP's start across a bad block, every key, every fallback, the production
build's fault handling); `tools/g2/check` (`check_loader_source`: the hardware writes).
