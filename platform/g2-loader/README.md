# platform/g2-loader — Pr1sme's NAND chain-loader for the HP Prime G2 (phases 4a, 4b)

**Critical path (it is what the boot ROM starts).** Phase 4a works on the owner's G2 (HP through
the loader, 2 at RESET for the USB loading mode); the boot menu (phase 4b) is **untested on
hardware**. Installed in blocks 0..3
by [`tools/g2/install`](../../tools/g2/install/README.md) (human procedure:
[`docs/GUIDE.md`](../../docs/GUIDE.md#phase-4a-installing-the-loader); design:
[`docs/pr1sme/install-design.md`](../../docs/pr1sme/install-design.md) §2, §4).

| | |
|---|---|
| `src/` (`prisme-g2-loader`, a workspace crate, `no_std`) | the logic, tested on the host: the configuration block from HP's FCB (`config`), BCH4 over GF(2^13) (`bch`, checked against `tools/g2/layout`'s codec), the page layout with the marker swap (`page`), the IVT/boot data/DCD header rules (`image`), the DCD run as the ROM does under its address rules (`dcd`), HP's start (`boot`: DBBT, first page, DCD, copy across bad blocks, the self-test), the key decision (`keys`), and the list of every register the loader writes (`regs`); phase 4b: the boot menu's entries, keys and picture (`menu`), its text (`font`: Prisme Sans, Pr1sme's own font, ASCII; a test keeps it equal to the UI's), the display as data (`display`: Pr1sme's DRAM set-up, the panel's allow-list and sequences, the LCDIF's 8-bit serial RGB values, the pixel clock, the backlight, the pads), `--menu-on-reset`'s rule (`config::ResetRule`) |
| `firmware/` (`prisme-g2-loader-fw`, armv7a-none-eabi, outside the workspace like the boot probe) | the program: start-up and exception vectors in the on-chip RAM (`link.x`: image at `0x00907000`, entry `0x00907800`, ≤ 32 pages), the hardware (`hw.rs`: KPP scan, GPMI reads by programmed I/O, SRC/WDOG resets, all through one register enum), the flow (`main.rs`); feature `qemu-test` (never installed) replaces GPMI and KPP with RAM stand-ins for QEMU; `fake_hp.rs` is the QEMU test's stand-in for HP's image |

**Language**: Rust `no_std`, no dependency: the logic shares one implementation between the host
tests, the installer (which writes the configuration block and simulates the loader over the real
chip image) and the device, and the type system holds the hardware writes to one documented enum.
**Size**: about 24 KiB of code with the menu (13 pages with the header; 4a: 9) of the 32-page
budget; no second stage.

What it does at every power-on/RESET, the key mapping and every fallback: `firmware/src/main.rs`.
What it writes: `src/regs.rs` (KPP and its pads and clock gate, put back; two GPMI bits, put back;
SRC GPR9/GPR10/SCR and WDOG1 WCR for the two resets), HP's DCD (CCM, CCM analog, IOMUXC, MMDC,
DRAM only) and HP's image (DRAM only). Never the NAND (READ0/READSTART only, write-protect pin
asserted), the fuses, the PMIC; of the SNVS only `SNVS_LPCR` DP_EN | TOP, for the menu's "Power
off"; no watchdog is armed. The menu adds `regs::MENU_WRITTEN` (display clocks and pads, GPIO2/3/4,
PWM7, LCDIF, `SNVS_LPCR`, `SRC_GPR9`), Pr1sme's DCD (same ranges as HP's) and the framebuffer.

**The boot menu (phase 4b)** opens only with **3 held at RESET**, or, with the installer's
`--menu-on-reset REG:MASK:VALUE` (off by default; needs the hardware fact H2), on a plain RESET.
It then runs Pr1sme's own DRAM set-up (the RAM-boot kit's DCD), draws the menu in a DRAM
framebuffer, sets up the panel (only the kernel driver's allow-listed registers, never the OTP
ones), the LCDIF (8-bit serial RGB, as the kernel patch) and the backlight, and reads the keys:
**1** HP OS (a "HP once" marker in `SRC_GPR9`, a cold reset, HP on a clean chip), **2** Pr1sme
and **3** USB loading mode (the ROM's serial downloader, as 2 at RESET), **4** Power off
(`SNVS_LPCR` DP_EN | TOP); Up/Down/Enter too. The 4a paths (no key, 1, 2, other keys) are
unchanged. The golden picture: [`tests/golden/menu.png`](tests/golden/menu.png).

Tests: `cargo test -p prisme-g2-loader` (with the menu's golden images, `UPDATE_GOLDEN=1` to
redraw); `tools/g2/install/tests/qemu-loader-test.sh` (the firmware
on QEMU mcimx6ul-evk: HP's start across a bad block, every key, every fallback, the production
build's fault handling; the menu: its framebuffer on QEMU equal to the golden image, every entry,
"HP once", `--menu-on-reset`); `tools/g2/check` (`check_loader_source`: the hardware writes, the SNVS and the panel's bus;
`check_loader_display`: the panel's allow-list against the kernel driver's).
