# platform/g2-loader — Pr1sme's NAND chain-loader for the HP Prime G2 (phases 4a, 4b)

**Critical path (it is what the boot ROM starts).** Phase 4a works on the owner's G2 (HP through
the loader, 2 at RESET for the USB loading mode). The first 4b loader (13 pages) hung on the G2:
[install-design §9](../../docs/pr1sme/install-design.md); since its fix the part the ROM loads is
4a-sized again and the menu a second stage, **untested on hardware: RAM-test it first**
(`tools/g2/install/try-loader.sh`, which install.sh requires). Installed in blocks 0..3
by [`tools/g2/install`](../../tools/g2/install/README.md) (human procedure:
[`docs/GUIDE.md`](../../docs/GUIDE.md#phase-4a-installing-the-loader); design:
[`docs/pr1sme/install-design.md`](../../docs/pr1sme/install-design.md) §2, §4).

| | |
|---|---|
| `src/` (`prisme-g2-loader`, a workspace crate, `no_std`) | the logic, tested on the host: the configuration block from HP's FCB (`config`), BCH4 over GF(2^13) (`bch`, checked against `tools/g2/layout`'s codec), the page layout with the marker swap (`page`), the IVT/boot data/DCD header rules (`image`), the DCD run as the ROM does under its address rules (`dcd`), HP's start (`boot`: DBBT, first page, DCD, copy across bad blocks, the self-test), the key decision (`keys`), and the list of every register the loader writes (`regs`); phase 4b: the boot menu's entries, keys and picture (`menu`), its text (`font`: Prisme Sans, Pr1sme's own font, ASCII; a test keeps it equal to the UI's), the display as data (`display`: Pr1sme's DRAM set-up, the panel's allow-list and sequences, the LCDIF's 8-bit serial RGB values, the pixel clock, the backlight, the pads), `--menu-on-reset`'s rule (`config::ResetRule`) |
| `firmware/` (`prisme-g2-loader-fw`, armv7a-none-eabi, outside the workspace like the boot probe) | two programs. `p1ld`, the first stage, the image the ROM loads (`link.x`: at `0x00907000`, entry `0x009074c0`, **at most 9 pages = one 18 KiB unit of the ROM's NAND load, all its memory below `0x0090f760`**, as 4a's), the flow (`main.rs`). `p1ld-menu`, the boot menu (`menu.x`: an i.MX image at `0x8E000000` in DRAM, Pr1sme's DRAM set-up as its DCD; `menu_main.rs`), which `p1ld` loads from pages 16.. of blocks 0..3 and checks (hash) when the menu is asked for. One hardware file for both (`hw.rs`: KPP scan, GPMI reads by programmed I/O and its start-up when the ROM left it off, SRC/WDOG resets, the display, the breadcrumb in `SRC_GPR3..8`, all through one register enum), `cpu.rs` (SCTLR, VBAR, cache cleaning); feature `qemu-test` (never installed) replaces GPMI and KPP with RAM stand-ins for QEMU; feature `ramtest` (never installed: the RAM test's build) adds the GPMI start-up and the breadcrumb's full evidence (`src/evidence.rs`); `fake_hp.rs` is the QEMU test's stand-in for HP's image |

**Language**: Rust `no_std`, no dependency: the logic shares one implementation between the host
tests, the installer (which writes the configuration block and simulates the loader over the real
chip image) and the device, and the type system holds the hardware writes to one documented enum.
**Size**: the first stage 9 pages (the budget: one 18 KiB unit; `opt-level = "z"`, code from
`0x4c0`), the menu about 8 KiB (6 pages with its header and DCD, budget 48).

What it does at every power-on/RESET, the key mapping and every fallback: `firmware/src/main.rs`.
What it writes: `src/regs.rs` (KPP and its pads and clock gate, put back; two GPMI bits, put back;
SRC GPR9/GPR10/SCR and WDOG1 WCR for the two resets; the breadcrumb in SRC GPR3..8; the GPMI
start-up's clocks, ENFC clock, NAND pads, block resets (GPMI, BCH, APBH-DMA), CTRL1 and timing
(the ROM's recorded values, `regs::ROM_GPMI_*`, else the defaults) only in the RAM-test build,
when the ROM left the GPMI off), HP's DCD
(CCM, CCM analog, IOMUXC, MMDC, DRAM only) and HP's image (DRAM only). Never the NAND (READ0/READSTART only, write-protect pin
asserted), the fuses, the PMIC; of the SNVS only `SNVS_LPCR` DP_EN | TOP, for the menu's "Power
off"; no watchdog is armed. The menu adds `regs::MENU_WRITTEN` (display clocks and pads, GPIO2/3/4,
PWM7, LCDIF, `SNVS_LPCR`, `SRC_GPR9`), its image's DCD (Pr1sme's DRAM set-up, same ranges as HP's),
its image and the framebuffer (DRAM).

**Diagnostics** (install-design §9.5, §9.6): **4 held at RESET** records the ROM's GPMI set-up
(GPMI CTRL0/CTRL1/TIMING0/TIMING1, APBH CTRL0, CCM_CS2CDR; reads only) in SRC GPR3..8 and gives the
USB loading mode (`tools/g2/install/read-crumbs.sh --gpmi-facts`); **5 held** runs HP's start up
to the jump and gives the USB loading mode instead (the dry run). Every failure of HP's start ends
in the USB loading mode with the breadcrumb; before the jump SRC GPR3..8 are all cleared. A CPU
exception in the RAM-test build records its mode, fault status, return address and fault address
(`evidence::exception_word`, install-design §9.7; `read-crumbs.sh --elf` names the function).

**The boot menu (phase 4b)** opens only with **3 held at RESET**, or, with the installer's
`--menu-on-reset REG:MASK:VALUE` (off by default; needs the hardware fact H2), on a plain RESET.
The first stage then loads the menu image (its DCD: Pr1sme's own DRAM set-up, the RAM-boot kit's
DCD), checks it and starts it; the menu draws itself in a DRAM
framebuffer, sets up the panel (only the kernel driver's allow-listed registers, never the OTP
ones), the LCDIF (8-bit serial RGB, as the kernel patch) and the backlight, and reads the keys:
**1** HP OS (a "HP once" marker in `SRC_GPR9`, a cold reset, HP on a clean chip), **2** Pr1sme
and **3** USB loading mode (the ROM's serial downloader, as 2 at RESET), **4** Power off
(`SNVS_LPCR` DP_EN | TOP); Up/Down/Enter too. The 4a paths (no key, 1, 2, other keys) are
unchanged. The golden picture: [`tests/golden/menu.png`](tests/golden/menu.png).

**The menu's hand-over and speed** (2026-12-31, the first NAND boot of Pr1sme: a white screen,
2 min 40 s to Linux). Every way out of the menu (U-Boot, "HP once", the USB loading mode, a CPU
exception, a panic) hands the display back first (`display::handover`, `hw::display_release`):
backlight off, the panel to standby with the kernel driver's disable sequence, the LCDIF stopped
and in its soft reset, the pixel clock's dividers, VIDEO_DIV and PLL5, PWM7, the pads and the GPIO
directions as `hw::display_save` found them at the menu's start: Linux then starts from the state
a RAM boot leaves. The menu runs with the MMU (a flat map: DRAM write-back, the framebuffer's
section non-cacheable, the on-chip RAM non-cacheable, the rest device memory, `firmware/src/mmu.rs`)
and the caches on; the NAND reader's DMA buffers are cleaned/invalidated around each page
(`gpmi::Regs::dma_reads`/`dma_writes`, `hw::CachedHw`); before U-Boot the MMU and the data
cache go off and the whole cache is cleaned by set/way with no memory access in between. The
first stage is unchanged (the same image bytes). The load's timing goes to the trail
(`trail::time`: the ARM clock, the load and its SHA-256 in ms, the menu's run; `read-crumbs.sh
--trail` names them).

**The USB loading mode, the white screen, the load's speed** (2026-12-31, after #113). The menu's
"USB loading mode" first detaches the USB port if the ROM's serial downloader left it running
(the menu came over USB): RS cleared for 500 ms, then the controller's and the PHY's resets
(`src/usb.rs`, `hw::usb_detach`; a port that never ran is not touched). The hand-over leaves the
panel **held in its hardware reset** (`display::panel::HOLD_RESET`, the reset pad and line kept
as GPIO3_IO04, output, low) instead of a standby with its line floating; Linux's driver releases
it at probe and pulses it in prepare. The load: the menu is built with its own profile
(`[profile.menu]`, opt-level 3; the first stage stays "z"), SHA-256's rounds unrolled, a clean
page decoded 32 bits at a time (`page::Fast`; any other page by `page::decode`), and the next
page read by the DMA while the CPU works on the current one (`gpmi::Ahead`, `osimage::load_with`).
QEMU (instruction counts, `-icount`): the load's CPU work 9 605 vs 17 594 units before, the
hashing 5 246 vs 8 890.

Tests: `cargo test -p prisme-g2-loader` (with the menu's golden images, `UPDATE_GOLDEN=1` to
redraw); `tools/g2/install/tests/qemu-loader-test.sh` (the firmware
on QEMU mcimx6ul-evk: HP's start across a bad block, every key, every fallback, the production
build's fault handling and size; the menu loaded from the chip and checked, its framebuffer equal to
the golden image, every entry, "HP once", `--menu-on-reset`, a foreign menu image refused, the menu
on its own; the RAM test's image; the RAM-test build's exception record; the first stage's stack
high-water mark inside its range);
`tools/g2/check` (`check_loader_source`: the hardware writes, the breadcrumb, the GPMI start-up
with its blocks at the 6ULL's addresses and their clock gates read back first,
the SNVS and the panel's bus; `check_loader_layout`: the 9-page / `0x0090f760` limits;
`check_loader_display`: the panel's allow-list against the kernel driver's).
