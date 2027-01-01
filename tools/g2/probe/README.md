# SDP register probe: the NAND read, debugged from the PC

`probe.py` drives the G2's NAND controller (the GPMI) **register by register from the PC**,
while the calculator sits in the i.MX ROM's USB loading mode (Serial Download, USB `15a2:0080`).
No loader is involved: every access is one of the ROM's own serial-downloader commands, and every
value is printed. It exists to find out why the loader's programmed-I/O read gets no data
(error 0x33, `docs/pr1sme/install-design.md` §9.5, §9.9).

Needs only `python3` (standard library) and the uuu that `tools/g2/ramboot/build-uuu.sh`
builds (the same as `read-crumbs.sh`). Never run it as root.

## Run it

The calculator in the USB loading mode (`lsusb` shows `15a2:0080`; 2 + RESET, or after a
failed start). Every command first works on a simulated SoC with `--dry-run` (no USB at all).

```sh
P="python3 -I tools/g2/probe/probe.py"
$P --dry-run readid           # what it will do, against the simulator
$P regs                       # 1. the state as the ROM left it (reads only; nothing read while its gate is off)
$P readid                     # 2. READID: the simplest end-to-end PIO test; PASS = AD DC ...
$P read-page 1                # 3. the loader's own page with the loader's recipe
$P read-page 1 --variant no-bch
$P read-page 1 --variant all  # every recipe in turn, then a summary (slow: see below)
$P variants                   # the recipes
$P allowlist                  # every register it may write, every NAND command
$P script my.probe            # your own sequence (below)
```

`--no-iomuxc` keeps the probe away from the IOMUXC altogether (the NAND pads as the ROM left
them; after the ROM's NAND boot, or the loader's USB loading mode, they are the NAND's).

Save the output: `$P readid 2>&1 | tee /tmp/probe-readid.txt`. `-q` drops the per-access
trace (the phase snapshots stay).

### What it prints

For each phase (before, after the set-up, after the command, after ready, after the read):
`GPMI_CTRL0`, `CTRL1`, `ECCCTRL`, `STAT`, `DEBUG`, `DEBUG2` (main and pin state machines) and
`DEBUG3` (word counters), decoded; with the trace, every read and write. Then the bytes received,
the first 64 in hex, and one line `PASS: …` or `FAIL at <phase>: <why>`:

- `readid`: PASS when the first two bytes are `AD DC` (Hynix H27U4G8F2DTR-BC,
  docs/HARDWARE.md); then READ STATUS, whose bit 7 must be clear (the chip sees its
  write-protect pin asserted).
- `read-page`: PASS when the bytes came; for page 1 it says whether the loader's `P1LD`
  configuration and its IVT (`D1 00 20 4x`) were seen in the raw page.

Compare with the raw page as installed (a raw NAND dump with 2112-byte pages; a one-block
`blockN.bin` of 64 pages gives page PAGE % 64; `FILE:OFFSET` for any offset). It reads the
whole page, counts the bytes (each 32-bit GPMI_DATA read carries four, low byte first) and says
PASS when they are equal (or differ by a few bits, what BCH4 corrects); it also tries the other
byte order and says if that matched better. `--dump` prints every byte:

```sh
$P read-page 1 --compare ~/.local/share/pr1sme/backups/G2-20261228-1509-loader-images/block0.bin
$P read-page 1 --dump
```

By default `read-page` asks the controller for the whole page (2112 bytes, as the loader) but
reads only the first 64 (`--set read_bytes=0` for all: each 4 bytes cost two uuu runs).

### Recipes (`--variant`, combinable: `--variant no-bch,lock-cs`; `--set key=value` for any field)

| Variant | Hypothesis |
|---|---|
| `loader` | the loader's recipe today (RAM-test start-up: ENFC 22 MHz, gates, pads, APBH-DMA, GPMI and BCH block resets, Linux's CTRL1, safe timing; 32-bit command words; WAIT_FOR_READY; 32-bit data reads) |
| `no-bch` | ECCCTRL cleared whole and the BCH held in reset: data cannot be routed to the BCH |
| `ctrl1-uboot`, `ctrl1-min`, `ctrl1-reset` | CTRL1 as U-Boot sets it, only the ready polarity, or as the block reset leaves it |
| `lock-cs`, `addr-incr`, `linux-read` | the read transfer's CTRL0 with LOCK_CS, ADDRESS_INCREMENT, or as Linux's DMA descriptor loads it |
| `one-word`, `byte-reads`, `word16` | XFER_COUNT 4; 16 bytes by 8-bit reads; WORD_LENGTH 16 |
| `cmd-bytes` | 8-bit writes of GPMI_DATA for the command/address bytes |
| `no-apbh-reset` | the APBH-DMA left as the ROM left it (candidate 1 of §9.5) |
| `irq-clear`, `poll-ready`, `chip-reset` | CTRL1's IRQ flags cleared; no WAIT_FOR_READY transfer; NAND RESET first |
| `gpmi-reset-only` | only the GPMI's block reset (+ clocks, CTRL1, timing) |
| `again` | nothing set up: the state the last run left |

### Speed

uuu opens the device once per run (about 0.3 s; every script ends with `SDP: done`, without
which uuu waits for more devices and never exits). Writes are queued and sent with the next
read, so a run is one batch up to a value the probe must look at (the clocks, STAT before every
GPMI_DATA access). `readid` is about 55 runs (~20 s); `read-page` about 100; `--variant all`
about 1500 (~8 min).

### Scripts

One op per line, `#` comments; the whole file is parsed and checked before anything is sent:

```
startup [VARIANT]      the recipe's set-up (default: loader)
read ADDR [8|16|32]    write ADDR VALUE (an allow-listed register; its rule checked)
cmd BYTE               addr BYTE         (a NAND cycle: READ0/READSTART/READID/READ STATUS/RESET)
wait-ready             data N [8|32]     (N bytes read, each word after STAT says data)
snapshot               regs              sleep MS
```

## Safety

Enforced in `probe.py`'s `Guard` (every access goes through it) and held by
`tools/g2/check` (`check_probe_source`: the lists below are exactly the reviewed ones, one path
to the device; a mutation test for each rule) and `test_probe.py` (run by `cargo test`).

- **Writable registers, nothing else** (`WRITABLE`, `probe.py allowlist`): CCM_CCGR0 (the
  APBH-DMA gate only), CCM_CCGR2 (the IOMUXC gate CG7 only), CCM_CCGR4 (the GPMI/BCH gates only), CCM_CS2CDR (the ENFC bits only,
  with the GPMI gated meanwhile: ERR007177); the 16 NAND pads' mux (only ALT0) and pad control;
  GPMI CTRL0 (its rules below), CTRL0 SET/CLR (reset bits; RUN to abort), ECCCTRL CLR, CTRL1 and
  CTRL1 SET/CLR (never DEV_RESET), TIMING0/1, DATA (only NAND cycles); BCH CTRL SET/CLR (the reset
  bits: off); APBH CTRL0 SET/CLR (reset and burst bits). Never SRC, OCOTP (fuses), SNVS, the
  PMIC (no I2C), the USB controller, the MMDC, the on-chip RAM.
- **NAND commands**: only READ0 0x00, READSTART 0x30, READID 0x90, READ STATUS 0x70, RESET 0xFF
  (none programs, erases or sets a feature; RESET only aborts a read in progress, the only thing
  that can be in progress). 0x80, 0x10, 0x15, 0x60, 0xD0, 0x85, 0x11, 0xEF, 0xEE, 0xD5, 0xD6, 0x81
  are refused by a second list as well. Address bytes only where the command takes them;
  READSTART only right after READ0 and its five addresses. One byte per transfer (XFER_COUNT 1):
  a 32-bit word's upper bytes are zero, so even a controller that sent them would send only
  0x00 (READ0 or address 0); after each cycle the FIFO must be empty, else it stops.
- **Write-protect asserted**: CTRL1 DEV_RESET is never set (refused in every form) and is read
  back clear before every NAND command (cleared if found set). READ STATUS shows it from the
  chip's side.
- **Gate first, for every block** (a stall freezes the ROM's downloader, then RESET; a bus fault
  resets it: on 2026-12-30 an SDP read of a NAND pad register made it re-enumerate): the IOMUXC
  only with CCGR2 CG7 read on (Linux `clk-imx6ul.c` `iomuxc`; the set-up ungates it, `regs`
  skips the pads while it is off), GPMI/BCH/APBH registers only with their clock gates read on, and but for the block's CTRL0 only
  out of reset; GPMI_DATA read only right after a STAT read saying the FIFO holds data, written
  only right after one saying it has room; never written by `write`. Every wait is bounded.
- `--dry-run`: the same code against a simulated SoC that fails on any stalling access and on
  any forbidden NAND cycle, independently of the guard.

## The transport: SDP READ_REGISTER / WRITE_REGISTER

uuu 1.5.243's `SDP: rdmem -addr A -format 32` and `SDP: wrmem -addr A -format 32 -value V`
(`libuuu/sdp.cpp` `SDPReadMemCmd`/`SDPWriteMemCmd`) send the ROM's READ_REGISTER (0x0101) and
WRITE_REGISTER (0x0202) over HID (`libuuu/sdp.h`, `hidreport.cpp`, `trans.cpp`): report 1 (by
SET_REPORT on the control endpoint, wValue 0x0201, as the ROM has no interrupt OUT endpoint) of
1 + 16 bytes: the report ID 0x01, then the command packed big-endian: `u16 cmd, u32 addr,
u8 format (0x08/0x10/0x20), u32 count (1/2/4 bytes), u32 data (the value written), u8 0`.
The answer on interrupt IN 0x81: report 3, four bytes, the HAB state (`0x56787856` open,
`0x12343412` closed), then report 4: the value read (little-endian), or for a write
`0x128A8A12` (ROM_WRITE_ACK). uuu does not report a missing write acknowledge, so the probe reads
back what it relies on (the clocks, the resets, CTRL1).
