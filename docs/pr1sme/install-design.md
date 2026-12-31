# Installing Pr1sme on the G2: chain-load design (phase 4 input)

> Status: **phase 3 (prove a restore, block 3 only) proven on the owner's G2 (2026-12-28)**;
> **phase 4a (the NAND chain-loader and its install/uninstall) implemented, untested on hardware,
> awaiting the owner's review** (`platform/g2-loader`, `tools/g2/install`, `tools/recovery/g2-install`,
> `docs/GUIDE.md` "Phase 4a: installing the loader"; section 4.1 below); **phase 4b (the boot menu)
> next**, after the read-only facts H1..H7 (`tools/g2/facts`, section 8.2). Every fact about the
> stock layout comes from one unit's backup, read with `tools/g2/layout` (`docs/HARDWARE.md`, "NAND
> layout of the stock G2"). The code that writes is in `tools/recovery` and `platform/nand`
> (critical paths, human review, ADR-0007).

Route chosen by the owner (2026-12-28): **chain-load, HP untouched** — a loader of ours, started
by the boot ROM, starts HP's original bootloader unchanged (or Pr1sme, or USB mode); uninstalling
puts the boot area back from the backup.

## 1. What the ROM does today (one unit)

| Blocks | What | Read by |
|---|---|---|
| 0, 1, 2, 3 (page 0 each) | FCB, four identical copies (BCH40 FCB layout) | ROM: the first copy that decodes |
| 4, 5, 6, 7 (pages 0 and 4) | DBBT, four copies; lists bad blocks 2018, 3707 | ROM |
| 8..11 | written, not referenced by the FCB (HP's; not interpreted) | not the ROM |
| 12..73 (to page 13 of 73) | **Firmware 1**: HP's boot image, 3918 pages, IVT at 0x400, loads at 0x80000000 (DRAM), entry 0x80002000, DCD 724 bytes, **no CSF** | ROM, first choice |
| 74..76 (to page 46 of 76) | **Firmware 2**: a *different*, smaller HP image (175 pages), same addresses, no CSF | ROM, only if firmware 1 fails to load |
| 77..150, 384, 392..1178 | used (HP OS and its storage; not interpreted) | HP |
| the rest | erased (every byte 0xFF), but possibly HP OS's free space | HP? |

Everything the ROM reads after the FCB uses the FCB's layout: 36 metadata bytes, 4 × 512 bytes
with BCH4 over GF(2^13), bad-block-marker swap on (byte 1992, bit 4). HAB is open and HP's images
are unsigned, so **the ROM boots an unsigned image of ours** from wherever an FCB points.

**No NAND-resident menu is possible without rewriting the FCB**: the ROM always takes
Firmware 1 from the first FCB copy that decodes, and nothing else in the boot area is consulted
first (a ROM "plugin" image is also located by the FCB). So the install necessarily erases and
rewrites the four FCB blocks. It writes nothing else.

## 2. Proposal (decided: route; to confirm: placement)

**Our loader lives in the four FCB blocks, after the FCB.** Each of blocks 0..3 becomes:

| Page | Content |
|---|---|
| 0 | a new FCB: **HP's FCB with four fields changed** (below), checksum recomputed, written with the ROM's FCB layout like today |
| 1 .. N | our loader's boot image (IVT at 0x400, as the ROM expects), written with the FCB's own layout (BCH4, 36 metadata bytes, swap) |
| N+1 .. 63 | erased |

FCB fields changed in copy *k* (k = 0..3), everything else byte-for-byte HP's:

| Field | HP's | Ours |
|---|---|---|
| `Firmware1_startingPage` | 768 | **64·k + 1** (the loader in the same block as this FCB copy) |
| `PagesInFirmware1` | 3918 | **N** |
| `Firmware2_startingPage` | 4736 | **768** (HP's firmware 1, unchanged on the chip) |
| `PagesInFirmware2` | 175 | **3918** |

So the ROM boots our loader; if our loader cannot be read (ECC, IVT), the ROM itself falls back
to **HP's firmware 1, exactly as it boots it today**. HP's firmware 2 is no longer named by the
FCB, but stays on the chip untouched: our loader falls back to it the way the ROM did (below).
Each FCB copy points at the loader in its own block, so a damaged block 0 (FCB or loader) leaves
blocks 1..3 to boot from.

Size: N ≤ 63 pages (one block, 126 KiB); in practice the loader must fit the i.MX6ULL's 128 KiB
OCRAM next to the ROM's own use, so **N ≈ 32 pages (≤ 64 KiB)**. *Since the 4b incident (§9): the
image the ROM loads is at most 9 pages (18 KiB), its whole memory below `0x0090F760`; anything
bigger is a second stage the loader loads itself.*

Byte 2048 of the new FCB pages (the marker position, outside the FCB layout): HP's writer left
0x00 there, which makes Linux and U-Boot think blocks 0..3 are bad. We would write **0xFF**, as
U-Boot's `nandbcb` does (open question Q5; the ROM ignores it either way).

### Alternatives considered

- *Firmware 1 = our loader in block 0, Firmware 2 = a second copy of it in block 1*: two
  loader copies but no ROM fallback to HP; rejected: "HP always boots" matters more.
- *Our loader in the free pages of the DBBT blocks (4..7)*: still needs the FCB rewrite (blocks
  0..3 erased anyway), and touches four more blocks. Rejected.
- *A ROM plugin image* (the ROM runs it, it returns, the ROM loads the next image with its own
  DCD handling; U-Boot `mx6_plugin.S`): would let the ROM keep doing HP's DCD, but the ROM's
  plugin return path for NAND is not documented in what we have. Kept as a later option.

## 3. What exactly is written, and what is not

**Phase 4 (install)** writes, in this order: block 3, block 2, block 1, then block 0; for each:
erase the block, program page 0 (the new FCB) and pages 1..N (the loader), read the whole block
back raw and through ECC, compare. While blocks 3..1 are done, the ROM still reads block 0's
untouched HP FCB: HP boots as today. If power fails while block 0 is erased, the ROM takes block
1's copy (ours, verified). In total: **4 block erases and 4 × (1 + N) page programs, all inside
blocks 0..3**.

**Never written**: the DBBT (blocks 4..7), blocks 8..11, HP's firmware 1 (12..73) and
firmware 2 (74..76), everything from block 77 on, every spare area outside blocks 0..3, the fuses.
No bad-block table is written (the writer's kernel keeps Linux's in RAM, as the backup kit), and
no generic bad-block scan decides anything about blocks 0..3 (Linux calls them bad because of
the 0x00 above).

**Phase 3 (prove a restore)** writes **one block**: block 3, the fourth FCB copy (the ROM reads it
only if copies 0, 1 and 2 all fail). **Implemented** (owner's go, 2026-12-28; awaiting the hardware
run): `tools/g2/restore/restore.sh --backup DIR --block 3` checks the backup (`SHA256SUMS`, block 3
against both passes of `blocks.tsv`), RAM-boots the **restore kit** (`tools/image/build.sh
g2-restore`), compares blocks 0..3 on the calculator with the backup (refuses if any differs), asks
the owner to type `WRITE BLOCK 3`, then `pr1sme-nandrestore` (`tools/recovery/g2-restore`) erases
block 3, checks it reads erased, programs every page that is not all 0xFF in the backup (on this
unit page 0 only) raw — data and spare exactly as stored, no ECC computed, no swap — leaves the
erased pages erased, reads block 3 back raw and compares it with the backup byte for byte, and
re-hashes blocks 0..2 before and after; the computer then reads blocks 0..3 again and compares
them itself. Block 3 already holds the backup's bytes, so the visible effect is none.

The restore kit is the backup kit with one change, held to it by `tools/g2/check`: the device tree
adds **one** writeable partition, block 3 alone (`platform/nand/g2-write-window`), the whole chip
staying a read-only partition; the kernel has `CONFIG_PR1SME_NAND_WRITE_WINDOW` (blocks 3..3:
Kconfig `range 3 3` and a `static_assert`) **instead of** the read-only patch: every erase and
program outside block 3 refused in the MTD core, the raw NAND core (the command filter lets
SEQIN/ERASE1 reach the chip only with a row address in block 3, PAGEPROG/ERASE2/data only right
after one, never SET_FEATURES) and the GPMI driver, which keeps the write-protect pin asserted
except during such an operation; markbad, OTP, lock and BBT writes refused everywhere. The window
erases block 3 although Linux's in-RAM table calls it bad (HP's 0x00 marker byte; Q5). Before the
device: the restore logic against synthetic images (`cargo test -p prisme-g2-restore`, with a bit
that does not program and a failing erase) and on a running kernel with `nandsim` in QEMU
(`tools/g2/restore/tests/qemu-restore-test.sh`: 16 writes, erases, marks and locks outside the
window refused, the raw erase and program of block 3 allowed, the whole pipeline over a UART).
Not testable before the device: the GPMI part (write-protect pin, the real controller's raw
layout).

## 4. The loader

- **Loaded by the ROM into OCRAM** (boot data start in OCRAM, no DCD of its own or one touching
  only clocks), runs with DRAM not initialised. Reads the keypad (KPP) at power-on.
- **Default: HP, at once** (no delay added to HP's boot). A held key chooses Pr1sme (which key:
  Q2). On screen menu: only once DRAM is up, i.e. in Pr1sme's U-Boot (HP / Pr1sme / USB mode);
  choosing HP there sets a flag in an SNVS general-purpose register and resets, and the loader
  sees the flag and starts HP from a clean state.
- **Starting HP like the ROM would**, unchanged:
  1. read the first page of HP's firmware 1 (page 768) with the FCB's layout (the loader programs
     the GPMI and the BCH engine for it itself, not relying on what the ROM left); find the IVT at 0x400 and check it (tag, length,
     version, `self`, boot data inside the image);
  2. **run HP's DCD the way the ROM does**: the DCD is a documented list of commands (write
     data, check data, NOP, unlock); the loader executes it as an opaque list, applying the ROM's
     own rules (only the address ranges the ROM's DCD accepts), never storing or interpreting
     HP's values (ADR-0003: acting as the ROM is not analysing HP's code; Q3). Without it HP's
     image could not even be copied: it loads into DRAM (0x80000000);
  3. copy `boot data length` bytes (read from the IVT, never hard-coded: an HP update may change
     it) from page 768 on, skipping the DBBT's bad blocks, to `boot data start`;
  4. hand over in the ROM's state: MMU and caches off, interrupts masked, SVC mode, then jump to
     the IVT's `entry`;
  5. if any step fails (ECC, IVT, DCD check), do the same with HP's firmware 2 (page 4736), as
     the ROM would have.
- **Pr1sme**: run Pr1sme's own DRAM set-up (the RAM-boot kit's DCD, proven on this unit), load
  Pr1sme's U-Boot, which loads Linux (where from: section 6).
- **USB mode**: the ROM's Serial Download without opening the case (`SRC_GPR9`/`GPR10`, already
  in `pr1sme-reboot-usb`, to be confirmed: HARDWARE.md open question 12).
- **A loader that hangs**: the ROM cannot notice it. The loader keeps a boot-attempt counter in an
  SNVS general-purpose register and starts HP directly after two unfinished attempts; a watchdog
  armed by the loader turns a hang into such an attempt.

### 4.1 Phase 4a as implemented (untested on hardware)

The loader is `platform/g2-loader` (Rust `no_std`: the logic is a host-tested library, the firmware
adds start-up, hardware access and the hand-over). Its image: IVT at `0x400`, boot data start
`0x00907000` in OCRAM, entry `0x00907800` (`0x009074c0` since the §9 fix), no DCD, no CSF, a
configuration block at `0x440` (HP's FCB geometry and HP's two images, written by the installer),
9 pages (since §9 also the budget: 9 pages). What
it does at every power-on/RESET:

1. If `SRC_GPR10` bit 30 (the ROM's persistent secondary boot) is set, the ROM came back to the
   loader after a secondary boot: remember it, clear it (never a reset loop).
2. Keys (KPP, debounced, KPP/pads/clock put back): **exactly one key down**: `2` → USB loading mode,
   `3` → USB loading mode (menu in 4b), `1` → HP once released; anything else (no key, several keys,
   HP's own power-on keys) → HP at once.
3. HP, as the ROM would (section 4), with two additions: the NAND reader **proves itself first**
   (page 1 of one of blocks 0..3 must decode to the loader's own first page as the ROM loaded it;
   the GPMI is read by programmed I/O and software BCH, with the write-protect pin asserted and
   the BCH engine off, both put back); HP's DCD is **validated in full before any of it runs**
   (write data, check data, NOP; addresses only in CCM, CCM analog, IOMUXC, MMDC, DRAM: the ROM's
   documented ranges minus the on-chip RAM and the EIM). Then the copy, bad blocks skipped, and the
   jump: IRQ/FIQ masked, SVC, MMU and data cache as the ROM left them (off), instruction cache and
   branch predictor invalidated, VBAR/SCTLR put back, r0..r3 = 0.
4. If anything fails (configuration, self-test, DBBT, both of HP's images, or any CPU exception: the
   loader installs its own vectors): the **ROM's own secondary boot** (`SRC_GPR10` bit 30 and a
   warm reset by WDOG1's software reset; the ROM then boots the new FCB's Firmware 2, HP's firmware
   1, with its own driver and DCD handling; U-Boot `bmode secondary`). If that already came back
   (step 1), the **USB loading mode**, so that the computer can always uninstall.

**Not done in 4a, by choice:** no watchdog (WDOG's enable bit is write-once and HP's firmware would
not feed a watchdog it did not start; every loop of the loader is bounded instead); no SNVS
boot-attempt counter (H7 first); no menu. `--hp-start rom` (an installer option) makes step 3 the
ROM's secondary boot directly, a one-line change of the configuration block, for the case the
loader's own start of HP misbehaves on hardware.

**Checked against the owner's backup on the computer** (`prisme-g2-install images`, nothing
written; hashes only in the report): re-encoding HP's FCB with the installer's BCH40 encoder gives
HP's stored bytes; the new FCB differs from HP's in the four words and the checksum only; the whole
chip after the install decodes with `tools/g2/layout` as intended (four FCB copies, Firmware 1 = the
loader, Firmware 2 = HP's firmware 1 exactly as before, DBBT unchanged, blocks 0..3 no longer
"bad" to Linux); HP's DCD (60 write-data commands, all with the SET flag and no MASK flag, which the
reference manual's table defines as a plain write) lies entirely inside the loader's ranges; and
the loader's own logic over that chip reads HP's firmware 1 (8 022 918 bytes) **byte for byte** as
the layout crate does.

Not known until tried on hardware: whether HP's bootloader relies on state the ROM leaves beyond
the IVT/DCD contract (ROM API tables, boot-device information in OCRAM). It is only learned by
running it (with the backup ready), never by reading HP's code.

### 4.2 Phase 4b as implemented: the boot menu (untested on hardware)

Phase 4a works on the owner's G2 (2026-12-28: HP through the loader, 2 at RESET for the USB
loading mode). Phase 4b adds the boot menu of section 8.2 to the same loader, **opt-in and
separable**: the 4a paths (no key, 1, 2, any other key, several keys) are unchanged, byte for
byte in what they do; the menu runs only when

- **3 is held at RESET** (always; in 4a, 3 gave the USB loading mode), or
- **no key is held and `--menu-on-reset REG:MASK:VALUE` says RESET was pressed** (an installer
  option, **off by default**, written in the configuration block's words 19..21; the loader reads
  `SRC_SRSR`, `SNVS_HPSR` or `SNVS_LPSR`, never writes them, and opens the menu when
  `(REG & MASK) == VALUE`). Turned on only with the H2 facts (below).

**What the menu does.** Pr1sme's own DRAM set-up (the RAM-boot kit's U-Boot DCD, the 60 `DATA 4`
lines the ROM runs at every RAM boot on this unit; a test holds the loader's table equal to the
patch), each write through the same refusing path as a DCD (CCM, CCM analog, IOMUXC, MMDC, DRAM
only). Then the picture in a 320×240 XRGB8888 framebuffer at `0x8F000000` in DRAM (option 2 of
section 8.2: DRAM, any depth, the same format as Linux's; the OCRAM/LUT route, H5, is not needed),
then the display as Pr1sme's Linux drives it:

- pads as the device tree (LCD data/control 0x79; panel reset GPIO3_IO04; the panel's SPI on
  GPIO4_IO21..23; backlight enable GPIO2_IO21; PWM7 on CSI_VSYNC);
- the pixel clock: PLL5 = 24 MHz × 36 = 864 MHz, /4, /1, LCDIF pre-divider /3, post-divider /4 =
  **18 MHz** exactly (the device tree's PLL5 parent);
- the panel (ILI9322, bit-banged write-only 3-wire SPI, mode 3, ≤ 50 kHz): the kernel driver's
  prepare (reset 10 ms + 120 ms; VCOM 0x14/0x3a; gamma V1..V8; contrast 128, brightness 128),
  then the LCDIF, then its enable (0x05 = 0xef, 120 ms, 0x30 = 0x0d). **Only the registers of the
  kernel driver's allow-list** (0x01, 0x02, 0x03, 0x05, 0x0e, 0x0f, 0x10..0x17, 0x30; never the OTP
  registers 0x42..0x44): `display::panel::write` refuses any other, the sequences are tested
  against the list, the list against the driver's patch (`tools/g2/check`, `check_loader_display`);
- the LCDIF exactly as the kernel's serial-RGB patch programs it: 8-bit bus and words, input
  swizzle 1, byte packing 0x7, 960 dot clocks per line of 1236, first pixel 241 dot clocks after
  hsync, 264 lines with the first 18 after vsync, syncs active low, data enable high (55 Hz);
- the backlight: PWM7 at 200 Hz from the 32 kHz clock, 50 % (the device tree's level 128), enable
  GPIO2_IO21 high.

Entries (the digit chooses at once; Up/Down and Enter; keys are ignored until the keypad was all
up once, so the 3 held at RESET chooses nothing; the loader waits for the keys to be released
before acting; no timeout):

| Entry | What the loader does |
|---|---|
| 1 HP OS | display off (backlight, panel standby), `SRC_GPR9 = "P1HP"` with `SRC_GPR10` bits 28/30 clear (the ROM reads GPR9 only with bit 28), then a **cold** watchdog reset (`SRC_SCR` warm_rst_enable cleared): the DRAM controller Pr1sme's DCD set up goes back to its reset state. The loader then sees the marker first, clears it (`GPR9 = 0`) and starts HP as in 4a, keys and the menu-on-reset rule not consulted: **HP's DCD never runs over Pr1sme's set-up** (ADR-0003) |
| 2 Pr1sme | the USB loading mode as 2 at RESET (Pr1sme lives on the computer until section 8.1's evidence: option 1 of section 6) |
| 3 USB loading mode | the same, named for the computer's tools (backup, install, uninstall) |
| 4 Power off | `SNVS_LPCR \|= DP_EN \| TOP`, the only SNVS write of the loader (Pr1sme's Linux `syscon-poweroff`); if the calculator is still on after 3 s (USB power keeps the PMIC on), the menu comes back with a note |

**Persistence: none.** "Last chosen" is not kept: On (and a plain RESET without
`--menu-on-reset`) always starts HP. An SNVS LPGPR register would be the place, but only once H7
shows HP leaves it alone; `SRC_GPR9` is not suitable (it is cleared by a power-on reset, so it
cannot remember a choice across Off/On). The "HP once" marker lives in `SRC_GPR9` only between
the menu's reset and the loader's next start.

**Size** (as first installed): 13 pages of the 32 (about 24 KiB of code; 4a: 9 pages), no second
stage. **It hung on the calculator: §9.** Since the fix, the menu is a second stage (§9.3).
**Registers**:
`regs::MENU_WRITTEN` (CCM_CBCMR, CCM_CSCDR2, CCM_ANALOG_PLL_VIDEO (+CLR, NUM, DENOM),
CCM_ANALOG_MISC2_CLR, the display pads in IOMUXC, GPIO2/3/4 DR and GDIR, PWM7, LCDIF, SNVS_LPCR,
SRC_GPR9), plus Pr1sme's DCD, the framebuffer and the panel's allow-listed registers.

**Not known until tried on hardware (4b)**: (a) whether Pr1sme's DCD, proven after the ROM's serial
downloader, also works after the ROM's NAND boot (same ROM clock set-up expected); (b) whether
`SRC_GPR9` survives a cold watchdog reset on the G2 as on other i.MX6 boards (U-Boot's `bmode`
relies on it; if not, the marker is lost and the loader simply starts HP: no key, no menu-on-reset
match after a watchdog reset); (c) whether the ROM's serial downloader, after the menu's warm
reset to the USB loading mode, accepts the RAM-boot kit's DCD over a DRAM controller already set up
by the same values (2 at RESET, without the menu, stays the proven route); (d) whether the panel's
3.3 V (PF1550 LDO1) is on after RESET without Linux (it was at power-on with Linux); (e) whether the
power-off works on battery.

**`--menu-on-reset` and the facts that turn it on (H1, H2).** The rule must hold after a press of
RESET and fail after On from off **and** after a watchdog reset (Pr1sme's "Restart to HP OS",
`reboot -h`, comes back through the loader; it must start HP, not the menu). The owner's
`tools/g2/facts` logs `reset`, `on` and `watchdog` give `SRC_SRSR` (sticky reset sources: POR_B,
user reset, WDOG1...), `SNVS_HPSR` and `SNVS_LPSR`; a bit that is set in every `reset` log and clear
in every `on` and `watchdog` log (e.g. `srsr:0x18:0x08` if SRSR's user-reset bit 3 is set and its
WDOG1 bit 4 clear only after RESET) becomes the rule. `SRC_SRSR` is sticky and the loader does not
clear it: a rule on it must also hold after a RESET that follows a watchdog reset (one more facts
run, `reset` after `watchdog`). If no register tells them apart (RESET wired to POR_B or to the
PMIC, H1), `--menu-on-reset` stays off and the menu is 3 at RESET.

## 5. Uninstall, HP updates, recovery

**Uninstall** = the phase 3 restore on all four blocks: for blocks 3, 2, 1, then 0: erase,
program page 0 raw from the backup (pages 1..63 are erased in the backup: left erased), read back
raw, compare with the backup's per-block SHA-256 (`blocks.tsv`; the four FCB blocks have the same
hash). Interrupted at any point, at least one of blocks 0..3 holds a whole, verified FCB (HP's or
ours), and both name a bootable HP image. Afterwards blocks 0..3 are bit-for-bit the backup's, so
the whole chip is again exactly as backed up (nothing else was ever written).

**HP OS updates** (HARDWARE.md open question 4, unknown): if HP's updater rewrites the FCB
blocks, our loader disappears and HP boots as stock: no brick, Pr1sme simply has to be
reinstalled (the installer must then take a **new** backup first). If it rewrites HP's firmware
in place but keeps our FCB, the loader still works because it reads HP's IVT lengths at every
boot; the ROM fallback (Firmware 2 = page 768, 3918 pages in our FCB) would be stale if the new
HP image is longer: the installer could set `PagesInFirmware2` to the whole extent up to block
73 (3968 pages). To learn on hardware, with a backup: install, run an HP OS update, take a second
backup, compare blocks 0..76.

**Brick recovery** (always available, ROM in mask ROM): short BOOT_MODE1 and press RESET →
the ROM's Serial Download → the RAM-boot kit (works on this unit; HAB open, unsigned accepted) →
restore blocks 0..3 from the backup with the phase 3 tool. No NAND content can stop the ROM's
Serial Download. Keep the backup in two places (the backup kit does).

## 6. Where Pr1sme's Linux and root filesystem would live

Pr1sme needs about 4 MiB (kernel and device tree) plus 13 MiB (root filesystem, today's RAM
image) — 136 blocks, more with spare blocks.

**No block can be proven unused by HP from one static image.** "Erased" (blocks 151..383,
385..391, 1179..4095, about 3100 blocks) only says nothing is there *now*: HP OS's storage may
own those blocks as free space, write there when files are saved, wear-level into them, or
format them on a reset. The boot area itself has no room: besides blocks 0..3 (our loader), the
free pages of blocks 0..7 total under 1 MiB.

Options (Q1; **decided 2026-12-28: option 2, after the evidence of section 8.1**):

1. **Nothing of Pr1sme in NAND beyond the loader.** The menu's "Pr1sme" entry starts the USB
   mode and the computer sends Pr1sme as today (RAM boot, `tools/g2/ramboot`), without opening
   the case. Off is suspend-to-RAM, so a cold boot (and the computer) is needed only after a full
   power loss. Zero risk to HP OS's data; first step either way.
2. **Claim a region of the erased blocks, with evidence first.** Evidence that would justify it,
   to be gathered and reviewed, not assumed: (a) a second and third backup after heavy HP OS use
   (storage nearly filled, then emptied; an HP OS update; an HP storage reset) showing a region
   never touched; (b) HP OS's own report of its total storage (HP's "About"/memory screen) clearly
   smaller than the used span; (c) the region's placement against those facts (e.g. the top of the
   chip). Even then it is a risk the owner accepts knowingly, and the installer must check the
   region is still erased before every write.
3. **Ask HP OS for space** (a file in HP's own storage holding Pr1sme, read by our loader): would
   need HP's file system format, which ADR-0003 rules out reverse engineering. Only possible if
   HP documents it.

## 7. Decided and open

Decided (owner, 2026-12-28): chain-load, HP's bytes untouched; uninstall from the backup; phases
gated one by one; phase 3 on block 3 alone (implemented); Pr1sme fully on the calculator once the
evidence of section 8.1 is in; RESET opens the boot menu, keys held while pressing RESET switch
directly (section 8.2).

Derived from the layout (proposed here, for review): rewrite only blocks 0..3; our loader in
pages 1..N of each FCB block; FCB Firmware 1 → our loader, Firmware 2 → HP's firmware 1; install
and uninstall in the order 3, 2, 1, 0; phase 3 proves the restore on block 3 alone.

Open questions for the owner:

- **Q1** Where Pr1sme's kernel and root filesystem live (section 6): start with option 1 (USB,
  nothing in NAND), and gather evidence for option 2? HP OS's memory screen figures (total/free
  storage) would help.
- **Q2** Which key, held at power-on, chooses Pr1sme (and is there a key HP OS already uses at
  power-on that must be avoided, e.g. the recovery keys HARDWARE.md lists)?
- **Q3** Running HP's DCD in our loader as the ROM would (opaque, documented commands, ROM's
  address rules): implemented so in 4a (section 4.1), the values never stored or reported; the
  alternative that never touches HP's DCD is the ROM's secondary boot (`--hp-start rom`), kept as
  the fallback. For the owner's review.
- ~~**Q4**~~ Accepted (2026-12-28): the new FCB's Firmware 2 is HP's firmware 1; the loader falls
  back to HP's firmware 2 itself.
- ~~**Q5**~~ Decided (2026-12-28): 0xFF at byte 2048 (and everything after the FCB layout).
- ~~**Q6**~~ Decided (2026-12-28): phase 3 restores block 3 only, with a kit whose only writable
  region is block 3. Implemented (section 3).
- ~~**Q1**~~ Decided (2026-12-28): Pr1sme **fully on the calculator, after evidence** (option 2 of
  section 6). The evidence procedure: section 8.1.
- ~~**Q2**~~ Decided (2026-12-28) in principle: **RESET** brings up our boot menu; **keys held while
  pressing RESET** switch directly. The exact mapping and the research: section 8.2.

## 8. Phase 4: open design work from the owner's decisions (2026-12-28)

Design, but for the read-only diff mode of 8.1, phase 4a's subset of 8.2 (1 = HP, 2 = USB loading
mode; section 4.1, works on the owner's G2), phase 4b's boot menu (3 at RESET, `--menu-on-reset`
once H2 is known; section 4.2, untested on hardware) and the read-only facts script
(`tools/g2/facts`, for H1..H3, H6, H7). Each item names what needs a hardware fact.

### 8.1 Pr1sme fully on the calculator: the evidence first

Decided: Pr1sme (kernel, device tree, root filesystem: about 17 MB, 136 blocks plus spares) lives
in the NAND, **in a region chosen from evidence**, never assumed free (section 6). The evidence,
gathered by the owner, each step optional and stopping wherever the owner prefers:

1. **A backup now** — done: `G2-20261228-1509` (the reference: used 0..150, 384, 392..1178;
   erased 151..383, 385..391, 1179..4095 but the bad blocks 2018, 3707).
2. **Heavy use, then a backup.** In HP OS, fill the storage: many or large programs, notes,
   lists, apps (or files sent from the Connectivity Kit) until HP's memory screen shows it nearly
   full; note HP's figures (Memory Manager / About: total and free storage); delete them all; take a
   backup (`tools/g2/backup/backup.sh`). Compare: `prisme-g2-layout --diff <backup 1> <backup 2>`.
3. **An HP OS storage reset, then a backup** — only if the owner agrees: it erases the owner's HP
   data, and Pr1sme has no tool to put user data back (the restore tool writes block 3 only; a full
   restore would be a new, reviewed phase). Export what matters with HP's Connectivity Kit first.
   Then a backup and `--diff` against 1 and 2.
4. **HP OS's own figures** at each step (total, free): if HP's total storage is clearly smaller
   than the used span (blocks 77..1178 is about 138 MB), HP's file system is probably bounded below
   the erased top of the chip.
5. Optional, if the owner agrees: an **HP OS update**, then a backup (also answers HARDWARE.md open
   question 4: does the updater rewrite the boot area?).

`prisme-g2-layout --diff A B [--above N]` (implemented, read-only; A and B are backup folders —
their `blocks.tsv` — or images) prints the blocks that changed (erased → written, written → erased,
rewritten), as ranges, the highest written block of each (Linux's bad blocks not counted), every
change above block N (default **1178**, the reference's highest written block), and any change in
the boot area (blocks 0..76).

**What would justify a region** (to be reviewed with the results, not decided now): no backup
ever shows a write in it or above the highest written block so far; HP's reported total storage
fits well inside the span HP has used; the region at the top of the chip (proposal: 3840..4095,
256 blocks = 32 MiB, clear of the bad block 3707, room for Pr1sme twice for updates and spares).
Even then it is a risk the owner accepts knowingly; the installer checks the region is still
erased before writing, and Pr1sme's own boot never writes outside it.

### 8.2 Boot selection: RESET, key combinations, power-on

Decided in principle by the owner: pressing **RESET** brings up our menu on the screen to choose
the OS; **keys held while pressing RESET** switch directly; the On key starts the calculator as
usual. Proposal:

| Event | Proposed behaviour |
|---|---|
| **On** (power-up from off) | the **last chosen OS**, remembered in an SNVS low-power general-purpose register (kept while the battery is in); **HP OS** when nothing is remembered (battery removed, first boot) or when the last choice failed to boot twice (the boot-attempt counter of section 4). No delay added to HP |
| **RESET alone** | **the menu**: HP OS / Pr1sme / USB loading mode (the ROM's Serial Download, for the computer, without opening the case) / power off; Up/Down and Enter, or the digit; the last choice highlighted; after 10 s without a key, the highlighted one |
| **1 held + RESET** | HP OS at once (and remembered) |
| **2 held + RESET** | Pr1sme at once (and remembered) |
| **3 held + RESET** | the menu, explicitly (also the fallback if RESET alone cannot be told from On, below) |
| choosing **HP OS** from the menu | write "HP once" in the SNVS register, reset the chip (watchdog); the loader sees the flag at the next start and starts HP from a clean state (section 4), never after our own DRAM set-up |

**As implemented in 4b (section 4.2):** the menu with 3 + RESET, and with RESET alone only behind
`--menu-on-reset` (off until H2); no timeout (the owner pressed RESET to choose); nothing
remembered yet (On always starts HP until H7); "HP once" in `SRC_GPR9` and a cold watchdog reset
instead of the SNVS register; 2 + RESET is Pr1sme = the USB loading mode until Pr1sme lives in the
NAND.

Before starting HP after a key combination the loader waits until the key is released, so HP's
bootloader never sees a held key (HP reads keys at power-on: Symb for recovery, C+F+O for its test
menu; HARDWARE.md §1.1). To check on the calculator: that the digit keys 1, 2, 3 are none of HP's
power-on keys (their matrix positions: the keypad map; HP's own combinations: HP's documentation
only, never HP's code).

**Telling RESET from On (research, needs hardware facts).**

- **SRC_SRSR** (System Reset Controller reset status, `0x020d8008`, sticky, write-1-to-clear)
  records the reset source: bit 0 `ipp_reset_b` (the POR_B pin), bit 3 `ipp_user_reset_b`, bit 4
  WDOG1, bit 7 WDOG3, bit 5/6 JTAG, bit 8 the temperature sensor (i.MX6ULL reference manual, SRC
  chapter; to confirm). A power-up also comes through POR_B, so if the G2's RESET button (SW501)
  drives POR_B, SRSR alone shows the same for both. If SW501 drives the PF1550 (a full power cycle),
  RESET and On look alike to the SoC altogether. **Hardware fact needed (H1):** how SW501 is wired
  (HARDWARE.md open question 11).
- **SNVS** (`0x020cc000`, its low-power domain stays powered from the battery while the calculator is
  off): `SNVS_HPSR` holds the On button's current state (BTN), `SNVS_LPSR` latched events (power
  glitch, set-power-off, …) — whether one of them tells "powered up by the On button" from "reset
  while on" is not known. **H2:** read SRSR, SNVS_HPSR and SNVS_LPSR (read-only, `md.l` in the RAM-boot
  kit's U-Boot) after (a) On from off with the BOOT_MODE1 short held, (b) RESET with the short, (c) a
  watchdog restart (`reboot -h`); compare.
- **What survives a reset**: OCRAM and DRAM are not cleared by a reset that keeps the power on, and
  lose their contents when the PMIC turns the rails off; a marker left by the loader in an OCRAM area
  the ROM does not use would then tell RESET (marker still there) from On (gone). A heuristic, not a
  documented guarantee. **H3:** does an OCRAM marker survive RESET on the G2, and is it gone after
  Off/On?
- Fallback if nothing tells them apart: RESET alone starts the last chosen OS like On, and the menu
  is **3 held + RESET** (or any digit other than 1 and 2).

**A menu from a loader that runs in on-chip RAM (research).** The ROM loads our loader into the
128 KiB OCRAM (`0x00900000..0x0091ffff`), part of which the ROM itself uses (which part, and how
much is free for a loaded image: the reference manual's boot ROM memory map; **H4**). Options:

1. **A framebuffer in OCRAM**: 320 × 240 at 8 bits per pixel is 76 800 bytes (75 KiB): with a
   loader of about 32 KiB it barely fits, if the ROM leaves that much free, and only if the i.MX6ULL's
   eLCDIF can read 8-bit pixels through a colour look-up table (its LUT registers; to confirm in the
   reference manual, **H5**); 16-bit (150 KiB) does not fit. Also needs the panel set-up (the ILI9322
   sequence over bit-banged SPI, as Pr1sme's Linux driver), the backlight, and the panel supply
   (PF1550 LDO1, on at power-up on this unit without a PMIC driver).
2. **DRAM first, then the menu** (recommended): the loader runs **Pr1sme's own DRAM set-up** (the
   RAM-boot kit's DCD values, proven on this unit) only on the menu path, draws the menu in DRAM
   (any depth), and for **HP OS** sets the "HP once" flag and resets the chip, so HP's bootloader
   always starts after a clean reset and the ROM-like start of section 4 (HP's own DCD on an
   untouched DRAM controller). Never re-running HP's DCD over our initialised controller avoids its
   risks (a controller that is not in its reset state: mode registers, ZQ calibration, a DRAM HP's
   values may not expect). Cost: one extra reset (well under a second) when HP is chosen from the
   menu; nothing on the On path.
3. **The menu in Pr1sme's U-Boot** (section 4's first idea): only once U-Boot itself is in the NAND
   (8.1); until then the loader's menu (option 2) is the only one.

Reading keys in the loader: the KPP (`0x020b8000`) after setting its pins (ENET pads, HARDWARE.md
§1.1) and its clock; a key held while RESET is pressed is still held a few hundred milliseconds
later when the loader runs (**H6**: check). Where the loader keeps "last chosen" and "HP once":
an SNVS low-power general-purpose register **not used by HP OS** — found by reading them
(read-only) after HP OS ran, never by reading HP's code (**H7**).

Open hardware facts for 8.2: **H1** RESET wiring, **H2** SRSR/SNVS after On, RESET, watchdog, **H3**
OCRAM retention over RESET, **H4** free OCRAM after the ROM, **H5** eLCDIF 8-bit LUT, **H6** keys
still held when the loader runs, **H7** SNVS general-purpose registers free of HP's use. H2, H3,
H6 and H7 are read-only experiments with the RAM-boot kit; H4 and H5 are reference-manual reading.

## 9. The 4b incident (2026-12-28/29): the hang, its cause, the fix

### 9.1 What happened

Phase 4a's loader (commit 278d97a, 9 pages, image SHA-256 `e9dccfc9…`) was installed and worked:
no key → HP OS; 2 + RESET → the ROM's USB loading mode (`15a2:0080`). Phase 4b's (#87, commit
44aad44: 13 pages, 26 624 bytes loaded at `0x00907000`, entry `0x00907800`, stack top
`0x009117e0`, breadcrumb at `0x00918000`) was installed by the same procedure; the install wrote
and read back blocks 0..3 correctly. On RESET: **a white screen and nothing on USB**, with no key
and also with 2 held; not even a USB connect event. Recovered with the BOOT_MODE1 pads and
`uninstall.sh`. The breadcrumb at `0x00918000` could not be read (U-Boot, started by the RAM boot,
uses that area; and it is the ROM's own MMU table area, below). Every QEMU test had passed.

### 9.2 The cause (evidence and confidence)

**What the binaries prove.** The two release images were rebuilt from their commits and
disassembled (`llvm-objdump`). The code that runs before the key decision and on the 2-held path —
`_start`, the vectors, `loader_main` up to the key scan, `platform::keys` (the KPP scan, identical
instruction for instruction but the address of its pad table), `usb_mode`, `wdog_reset` — is the
same in both but for: the "HP once" check (two reads of `SRC_GPR9`/`GPR10`, a write only when GPR9
holds the marker, never after a power-on) and the larger `Reg` jump table. No relocations (a
statically linked image at a fixed address, as 4a's), no `.data` to copy (none in either image:
`.rodata` and `.text` only, `.bss` 12 bytes zeroed by `_start`), the vectors 32-byte aligned. If
the ROM had started 4b's code, 2 held would have given the USB loading mode exactly as 4a's did.
**So 4b's code was, with high confidence, never running correctly: what changed is what the ROM
had to do to start it, and where it lived.** Two differences, both outside what QEMU models:

1. **The image size.** 4a's image is 9 pages = **18 432 bytes = exactly 18 KiB**; 4b's 13 pages =
   26 624 bytes. NXP documents (community note "Maximum size that SD/EMMC and NAND can load on
   certain i.MX chip revisions") that on some silicon revisions the boot ROM, before loading an
   image into OCRAM, rounds its size **up to 18 KiB units for NAND** and checks the result against
   its free OCRAM, and lists the **i.MX6ULL tape-out 1.1** among the affected parts. The G2 is an
   i.MX6ULL **silicon rev 1.1** (the RAM-boot kit's Linux: "CPU identified as i.MX6ULL, silicon rev
   1.1"). 4a fits one unit exactly; 4b needed two (36 KiB, `0x00907000..0x00910000`).
2. **The memory above `0x00910000`.** 4a's stack ended at `0x0090f760`; 4b's at `0x009117e0`. The
   ROM keeps data of its own there: the HAB event log of every RAM boot on this calculator names
   `0x00910000`, length `0x1e8` = the size of the DCD the ROM just ran, i.e. the ROM's copy of a DCD
   (`HAB_INV_ASSERTION` at `0x00910000`); and U-Boot's documentation of the i.MX6 boot ROM places
   its MMU table at `0x00918000` (where 4a and 4b kept the breadcrumb) and its stack at
   `0x0091ffb8`.

**Root cause, as far as it can be proven without the calculator**: the 4b image left the region
the i.MX6ULL 1.1 ROM proved safe for 4a — one 18 KiB NAND load unit and memory below
`0x00910000` — and the ROM did not hand over to a working loader (a ROM fault during the larger
load, or the loader's stack and image over the ROM's own data, which it uses before or at the
hand-over). Which of the two exactly is **not provable** from here (the ROM's code is not read,
ADR-0003, and the hang left no readable trace). **Confidence: high** that the cause is the size and
placement (the code paths that 2 held exercises are identical to 4a's, and both NXP's note and the
HAB log point at exactly these two limits); **unknown** which of the two. A third candidate was
ruled out: SRC_GPR9 on a cold boot (the only new access before the key scan) is 0 after a power-on
(as the RAM boot's diagnostics read it) and is then only read.

Also examined and not the cause: the configuration block (128 bytes at `0x440` in both; words
19..21 zero without `--menu-on-reset`, no overflow); the FCB (`PagesInFirmware1` 13 = the boot
data's length, both verified by decoding); the IVT `self`/boot data `start` (same rule as 4a);
the instruction cache (enabled identically); long branches and literal pools (all within the image).

### 9.3 The fix

Both limits are kept, by construction and by checks:

- **The first stage** (`p1ld`, `link.x`): the image the ROM loads is **at most 9 NAND pages
  (18 KiB, one unit)** — `ASSERT` in `link.x`, `MAX_PAGES = 9` in the installer, a
  `tools/g2/check` rule on both — and **all its memory (image, `.bss`, stack) below
  `0x0090f760`**, where 4a's ended. To fit, the code starts right after the configuration block
  (entry `0x009074c0`), the release build is size-optimised, generic code is shared rather than
  duplicated, and division routines are gone: code and data end at byte 17 968 of the 9 pages'
  18 432; the stack (`0x0090b640..0x0090f760`, 16.3 KiB) reaches at most 11.6 KiB (QEMU test,
  painted stack). The 4a paths are
  unchanged in what they do.
- **The boot menu is a second stage** (`p1ld-menu`, `menu.x`): an i.MX boot image like HP's, in
  pages 16.. of each of blocks 0..3 (the ROM never reads it), at `0x8E000000` in DRAM, with
  Pr1sme's DRAM set-up as its DCD. With 3 held (or `--menu-on-reset`), the first stage proves its
  NAND reader (self-test), loads the menu image as it loads HP's (headers, the DCD under the same
  rules, the copy), checks it is the image the configuration block names (its page, size and
  FNV-1a hash, words 22..23), and starts it; any failure gives the USB loading mode. The menu sets
  its own vectors (an exception: USB loading mode).
- **The breadcrumb** moved to **`SRC_GPR3..GPR8`** (six words: step, choice, error/self-test, keys,
  `SRC_GPR10` at entry, the ROM's SCTLR), which a warm reset keeps and neither the ROM nor U-Boot
  uses on the i.MX6ULL (on the multi-core i.MX6 they hold cores 1..3's entry and argument; the ROM
  reads GPR1/GPR2 as core 0's resume entry, GPR9/GPR10 as its boot-mode override). Read over USB
  by `tools/g2/install/read-crumbs.sh` (uuu `SDP: rdmem`, the serial downloader's READ_REGISTER;
  reads only). They are cleared before the jump to HP (HP sees them as at power-on). Whether RESET
  keeps them (a warm reset) or clears them (a power-on reset) is H1; SNVS LPGPR is not used (H7).
- **The RAM test before every install** (the owner's rule): `tools/g2/install/try-loader.sh` runs
  the exact install images from RAM over USB (`SDP: boot`), four steps (2, 3, HP, then the menu on
  its own, last so that HP's DCD never runs over Pr1sme's DRAM set-up), and records their SHA-256s once the owner confirms; `install.sh` refuses images without that
  record (`--untested-loader` overrides, with a warning). Differences from a NAND boot: the ROM
  loads over USB (its NAND load — the very thing that failed — is not exercised, hence the size
  limits above); the image sent carries the configuration's RAM-test flag (word 24: its NAND reader
  is proven on HP's firmware 1, since the loader is not in the NAND; every fallback is the USB
  loading mode, so the breadcrumb can be read); the ROM did not start the GPMI, so the loader does
  (clocks, the backup kit's NAND pads, out of reset, slow timing: only when the ROM left it off, so
  never on the NAND-boot path); the menu is sent on its own (the ROM runs its DCD).

**Still to learn on the calculator**: whether the fixed loader runs (the RAM test, then the
install); H1 (does RESET keep `SRC_GPR3..8`); whether the GPMI start-up reads this NAND after a
power-on without a NAND RESET command (the loader sends none: only READ0/READSTART).


### 9.4 RAM test 1 (2026-12-29), the #90 loader installed, and what changed

**RAM test 1** of the #90 loader (`try-loader.sh`, nothing written): step 1 (2 held → USB loading
mode) ok; step 2 (3 held → USB loading mode, error 0x12) ok; **step 3 (no key → HP) failed**:
breadcrumb step 3 (USB loading mode), choice 1, **error 0x30, the self-test failed**: the NAND
reader, proved on HP's firmware 1 at page 768 after the loader's own GPMI start-up (the ROM's serial
downloader leaves the controller off), did not read a decodable page with either byte packing.
The breadcrumb could not say why: 0x30 covered every failure.

**Then the owner installed the #90 images** (`--untested-loader`; verified byte for byte): RESET with
no key → HP OS; 2 + RESET → USB loading mode. So on a real NAND boot (the ROM leaves the GPMI
running) the first stage, its reader and its self-test work, as 4a's did: the RAM test's failure is
in the RAM-only GPMI start-up. **But 3 + RESET → HP OS at once**, no menu (3 held throughout).

**The GPMI start-up compared with Linux and U-Boot** (Linux 6.12 `clk-imx6ul.c`, `gpmi-nand.c`,
`imx6ul.dtsi`; U-Boot 2024.10 `mxs_nand.c`, `arch/arm/mach-imx/misc.c` `mxs_reset_block`,
`mx6/clock.c` `setup_gpmi_io_clk`), discrepancies of #90's start-up, each fixed:

1. **The GPMI's I/O clock was never set.** It is the ENFC clock root (`CCM_CS2CDR` bits 15..26:
   `enfc_sel`/`enfc_pred`/`enfc_podf`, parent of `gpmi_io` = CCGR4 CG14); #90 only opened the gates
   and relied on whatever the ROM's serial downloader left. Linux sets `enfc_sel` = PLL2 PFD2
   (396 MHz) and asks 22 MHz for ONFI modes 0..3. Now: PLL2 locked and PFD2 ungated checked (else
   0x26, nothing written), the GPMI's gates closed while CS2CDR's 12 bits are set to PFD2 /3 /6 =
   22 MHz (ERR007177, as U-Boot), then the gates (GPMI, BCH, per_bch, APBH-DMA) on; read back (0x27).
   (U-Boot's `setup_gpmi_io_clk` also gates CCGR2 CG7 around it: on the 6UL/6ULL Linux names that
   gate `iomuxc`; not touched.)
2. **No block reset.** #90 only cleared SFTRST then CLKGATE. The mxs procedure (U-Boot
   `mxs_reset_block`, Linux `gpmi_reset_block`) also sets SFTRST and waits for CLKGATE to set,
   which proves the block's clock runs, then clears both. Now done (0x22/0x23/0x24).
3. **The BCH engine left in reset.** Linux's `gpmi_init` resets it too on the i.MX6 ("we got
   failures otherwise"). Now done (0x25); it stays disabled (raw reads).
4. **CTRL1.** Linux sets ATA_IRQRDY_POLARITY, BCH_MODE, DECOUPLE_CS, GANGED_RDYBUSY; #90 only the
   first. Now all four. DEV_RESET stays clear (the write-protect pin asserted): deliberately unlike
   Linux.
5. **Timing.** #90's 32/24/24 cycles were meant for an unknown clock. At 22 MHz: data setup 4
   (182 ns), hold 2 (91 ns), address setup 3 (136 ns), every ONFI mode 0 minimum with margin.

The pads (16 `MX6UL_PAD_NAND_*__RAWNAND_*`, mode 0, 0xb0b1 / READY_B 0xb000, as the backup kit's
device tree) were right, and these pads have no input select (daisy) register. The APBH-DMA is not
used by the PIO path; its gate is opened as before (the GPMI's registers sit behind the APBH bridge).
The reader's own code is unchanged since 4a (the same `read_page`, `cmd`, `addr`); the library's
decode changed only by a division-free `mod_n` (equal to `% 8191`, host-tested): there is no
second "4a reader" to try, so the RAM-test build does not carry one.

**Where the start-up lives now.** Only in the **RAM-test build** (feature `ramtest`, marked
`P1LD-RAMTEST!!!!`; the installer refuses it, even for tests; `tools/g2/check` holds both): the
production build runs only after the ROM's NAND boot and, as 4a, answers "controller not running"
(0x20) otherwise. Both fit the 9 pages (production 18 372 bytes, RAM-test 18 308) with memory below
0x0090f760. try-loader.sh sends the RAM-test build; it records the install images as before.

**The breadcrumb's sub-codes** (`prisme_g2_loader::evidence`, decoded by `crumbs.py`): 0x22..0x28
(the start-up, above; 0x28 busy before the first read), 0x31..0x38 = 0x30 | how far the reader's
proof got (`boot::outcome`: 1 the controller busy at a command, 2 the chip never ready, 3 no data,
4 busy after the data, 5 read but not decodable, 6 all ones, 7 decodes but not the expected page,
8 out of the chip), with the second packing's outcome in bits 8..11. The RAM-test build adds the
evidence: the BCH's view of each block of the raw page, counts of 0xFF/0x00 bytes, the four raw
bytes where the IVT header should be (`d1 00 20 41`), the GPMI's CTRL0/CTRL1/STAT, CS2CDR, the gates,
PFD2, and flags (start-up ran, clocks on/in reset at entry). read-crumbs.sh also reads the CCM's
GPMI clocks as the serial downloader leaves them (never the GPMI itself, which may be gated).

**Keys, 3 + RESET.** The KPP scan's waits were loop counts (discharge 1 000 turns, sample 2 000,
settle 20 000): if the ROM's NAND boot leaves the core faster than its serial downloader, or the
loop runs at one cycle a turn, they shrink to a few µs, and a matrix that never gives three
identical scans is "no key" → HP at once. Now 10 000 / 20 000 / 400 000 turns (≥ 10 µs, 20 µs,
0.4 ms at 1 GHz) and 60 scans. Unproven as the cause: the breadcrumb now records the keys down, the
scans needed (15: never settled), the rows seen in columns 6 (key 3) and 7 (key 2) in any scan. The
decision rule is unchanged (exactly one of 1/2/3, else HP).

**The previous start's record** (`SRC_GPR8`): each start keeps the record of the one before (its
step, choice, error, keys, the scan's state) before clearing the breadcrumb, and before the jump to
HP the loader clears GPR3..7 and leaves its own record in GPR8 (step 9, the firmware it started).
After 3 + RESET → HP, **2 + RESET and read-crumbs.sh** then say whether the loader started HP itself
(and why: choice 1 with its keys count, or "never settled"), or the ROM's secondary boot did (step
10: e.g. a CPU exception on the menu's path), or the menu chose HP (record with choice 0), or the
RESET was a power-on reset (all zero: H1). Leaving GPR8 non-zero for HP: these registers are the
other cores' entry/argument on the multi-core i.MX6 and unused on the single-core i.MX6ULL; HP
starting normally after it is part of the next test.

**Next** (the owner, nothing written): (1) 3 + RESET with the current #90 loader, then at once
2 + RESET and `read-crumbs.sh` (the #90 loader clears GPR3..8 before HP, so this shows only the ROM's
or a power-on's trace; after installing this PR's loader, the same again shows the record);
(2) `try-loader.sh --step 3` with this PR: HP starting, or the exact sub-code and evidence. Still
open: whether a NAND that was never sent RESET (0xFF) since power-on answers READ0 (if the evidence
says "never ready" or all ones after a power-on, that is the next question; the loader still sends
only READ0/READSTART, and adding RESET is the owner's decision).

### 9.5 RAM test 2 (#92): the controller stuck in a read; the GPMI facts

**The reading** (`try-loader.sh --step 3`, #92's RAM-test build; nothing written): the start-up ran
(the serial downloader had left the GPMI off), every clock as wanted (ENFC = PLL2 PFD2 396 MHz /3 /6
= 22 MHz, CCGR4 31..24 0xff, per_bch on, PFD2 ungated); **error 0x33**: READ0, the five address
cycles and READSTART went through (each PIO write ended: RUN cleared), the wait for ready ended with
the ready line high, then the 2112-byte read (CTRL0 31..24 = 0x21: RUN, COMMAND_MODE read) **never
put a byte into the data FIFO** (STAT 0x05: PRESENT, FIFO_EMPTY) and RUN stayed set. Two things in
that report were not evidence: "with one byte per data read: busy at a command" (the second way
started with RUN still set from the first: it never ran), and the `raw page:` line (the page could
not be read again; the decoder printed zero fields).

**Analysis** (sources: Linux 6.18 `drivers/mtd/nand/raw/gpmi-nand/gpmi-nand.c` and `gpmi-regs.h`,
`drivers/dma/mxs-dma.c`; U-Boot 2026.10 `drivers/mtd/nand/raw/mxs_nand.c` and
`arch/arm/include/asm/mach-imx/regs-gpmi.h`; the i.MX6ULL reference manual's register map as those
headers give it). Neither Linux nor U-Boot use PIO data transfers: every command and data phase is
an APBH-DMA descriptor whose PIO words load CTRL0 (`gpmi_chain_command`: WRITE, 8-bit, CS, LOCK_CS,
CLE, ADDRESS_INCREMENT, XFER_COUNT = address bytes + 1; `gpmi_chain_data_read`: READ, 8-bit, CS,
LOCK_CS, data, XFER_COUNT = the bytes). NXP documents the GPMI in terms of DMA only (an NXP community
thread asking for PIO documentation got none). The loader's PIO path is known to work only in the
state the ROM's NAND boot leaves. Candidates for "a PIO read that never fills the FIFO", by what the
documents allow:

| Candidate | Verdict |
|---|---|
| The GPMI's I/O clock (ENFC) | excluded (high): the PIO writes and the wait for ready completed, which needs it |
| The NAND pads (mux, pad control) | excluded as the cause of an empty FIFO (high): the controller samples the data lines whatever drives them (wrong pads give wrong bytes, not none); these pads have no daisy register |
| TIMING1 busy timeout, TIMING2 | excluded (high): the busy timeout bounds only the wait for ready, which ended; TIMING2 times the ONFI synchronous/Toggle modes only |
| CTRL1 RDN_DELAY / DLL / HALF_PERIOD | unlikely (medium-high): after the block reset the DLL is off, as Linux leaves it for ONFI mode 0 at 22 MHz (`gpmi_nfc_compute_timings`: sample delay (tREA 40 ns + 4 − tRP 45 ns) × 8 < 0 → no DLL) |
| The data register's width (four bytes vs one per 32-bit read), XFER_COUNT | unlikely for *no* data (medium): a mismatch would stop the read part-way ("busy after", or no data after some bytes), not leave the FIFO empty from the start; whether it stopped at byte 0 is now recorded |
| **The APBH-DMA held in reset** | **candidate 1 (medium-low)**: after a power-on its CTRL0 has SFTRST and CLKGATE set; the ROM's NAND boot (DMA) leaves it out of reset; Linux resets it (`mxs_dma_init`: `stmp_reset_block`, then APB_BURST_EN, APB_BURST8_EN) before any GPMI transfer; the GPMI's main state machine has DMA request/acknowledge states (`GPMI_DEBUG2` MSM_DMAREQ, MSM_DMAACK, MSM_WAITFF, MSM_LDFIFO), so a read may wait on a handshake the held APBH never gives. Not documented either way |
| **CTRL1 bits the ROM sets otherwise** | **candidate 2 (low-medium)**: #92 set Linux's BCH_MODE, DECOUPLE_CS, GANGED_RDYBUSY (U-Boot sets BCH_MODE only); what the ROM leaves is unknown |

**Root cause: not identified from documents.** What is certain: the start-up does not reproduce the
state the ROM's NAND boot leaves, in which the same reader works. So the loader now **records that
state** and the RAM-test build **uses it**:

- **4 + RESET** (production loader, reads only): `GPMI_CTRL0`, `CTRL1`, `TIMING0`, `TIMING1`,
  `APBH_CTRL0`, `CCM_CS2CDR` into `SRC_GPR3..8` before anything touches the GPMI (the GPMI's and
  APBH's only if their clock gates are on, else `0xDEADDEAD`), then the USB loading mode
  (`evidence.rs`, `regs::GPMI_FACTS`; `read-crumbs.sh --gpmi-facts` decodes them and prints the
  `regs.rs` lines). Cost: 152 bytes of the 9 pages.
- **The RAM-test start-up** now resets the APBH-DMA as Linux does (candidate 1), and takes CTRL1,
  TIMING0, TIMING1 and the ENFC bits from `regs::ROM_GPMI_*` / `ROM_CS2CDR` once recorded
  (`RAMTEST_*`: the ROM's fields, else the reasoned defaults); `tools/g2/check` holds the values to
  those fields and DEV_RESET (the write-protect pin) to clear.
- **A stuck first read**: the start-up runs again before the second way, so it is a real test; the
  breadcrumb records the bytes got before the stop and `GPMI_DEBUG2`/`DEBUG3` (main and pin state
  machines, the BCH data handshake, the APB/device word counters), decoded by `crumbs.py`
  (`stopped:` lines).

### 9.6 #92 installed: white screen with no key (2026-12-29)

**What happened**: the #92 images installed (`--untested-loader`; verified byte for byte). RESET with
no key: **white screen, HP OS did not start** (once the computer saw `15a2:0080` for ~12 s, unclear
after which press). 2 + RESET: the USB loading mode; `read-crumbs.sh` then: step 3, choice 3, one key
down, 3 scans, column 7 0x40 (the key scan works); **previous: none, GPR8 0**: the white-screen
start's breadcrumb did not survive the RESET. With #90's loader, installed the same day, no key
started HP.

**H1 answered**: on the owner's G2, RESET is (most likely) a **power-on reset**: it clears
`SRC_GPR3..8`. (The other reading, that HP's own code cleared them, is possible but changes nothing
below.) The loader's own resets (USB loading mode) and Pr1sme's `reboot -s` are warm resets and keep
them.

**#90 and #92 compared on the no-key path of a NAND boot** (sources of dc12b17 and f9c9631; the
production ELFs' symbols):

| | #90 (started HP) | #92 (white screen) |
|---|---|---|
| What HP finds in `SRC_GPR3..8` | all zero | GPR3..7 zero, **GPR8 = the start's record (0xA1…109)** |
| Key scan | 1 000/2 000 turns per column, 20 000 settle, 30 scans | 10 000/20 000, 400 000 settle, 60 scans (a few ms more before HP) |
| Self-test, DBBT, HP's image, DCD, copy, jump | `boot::self_test` (Option) | the same reads and decisions (`Result` with the outcome; host-tested) |
| Image | 17 968 bytes, 9 pages | 18 372 bytes, 9 pages; same entry, stack top; no RAM-test code (checked: no `gpmi_start`/`stmp_reset` symbol) |
| A failure before the jump | the ROM's secondary boot | the same |

**Cause, as far as it can be shown without the calculator**: the only difference HP can observe is
`SRC_GPR8` non-zero at its entry. On the multi-core i.MX6 these registers are cores 1..3's entry and
argument; what HP's boot code does with them is not known (its code is not read, ADR-0003). A
failure of the loader before the jump would have gone to the ROM's secondary boot, which starts HP's
firmware 1 with the ROM's own driver: a white screen then means the jump was taken (or the ROM's
secondary boot failed too). **Confidence: medium** that GPR8 is the cause; **low** for the key-scan
timing; **none of the HP-loading code changed in behaviour**. Not provable without the dry run below.

**What changed** (this PR):

1. Before the jump the loader clears **all six** registers: HP finds them as #90 left them (QEMU
   test: `HP finds SRC_GPR3..8 all zero`). The previous-start record is gone (useless when RESET
   clears it; it also saved the bytes the GPMI facts need).
2. **Every failure of HP's start ends in the USB loading mode** with the breadcrumb (no longer the
   ROM's secondary boot, whose HP start hid the breadcrumb; `--hp-start rom` still uses it).
3. **5 + RESET, the dry run**: the whole HP start (configuration, self-test, DBBT, HP's firmware 1
   or 2 loaded: headers, DCD, copy) and then the USB loading mode instead of the jump (step 18, the
   firmware in word 3). Reached: the loader's part works on the calculator, and a remaining white
   screen is after the jump.
4. `install.sh --loader-commit COMMIT`: a loader of `tools/g2/install/known-good-loaders.tsv`
   (278d97a: 4a; dc12b17: #90), built from its own commit with its own tools, its images accepted
   without a RAM-test record when byte for byte the ones that ran here. With `uninstall.sh` and
   `--no-ramboot`, from Pr1sme's USB loading mode: back to a working loader with no pads.

The owner's steps: docs/GUIDE.md, "The #92 white screen: back to a known-good loader, then the next
tests".

### 9.7 RAM test 3 (#96): a CPU exception in the start-up; the APBH-DMA's address

**The reading** (`try-loader.sh --step 3`, #96's RAM-test build, started from the ROM's USB mode;
nothing written): step 3, `GPR10 bit 28 at entry`, **the GPMI start-up ran** (word 0 bit 13), choice
1, no key, 3 scans; **error 0xE0, CPU exception (first stage)**; GPR8 (`GPMI_DEBUG3`) 0: no read was
reached. Read afterwards by the ROM's serial downloader (after the loader's warm reset): CCGR0
0xffc00f0f, CCGR4 0x0000f3ff, CS2CDR 0x000736c1, PLL_SYS 0x80002001, PFD_528 0x5058505b, SRSR 0x11,
SBMR2 0x1, GPR9 0x20, GPR10 0x10000000. RAM test 2 (#92) ran the same start-up without the APBH-DMA
reset and took no exception.

**Every access of the RAM-test start-up, in order** (`hw::gpmi_start`, `stmp_reset`), against the
i.MX6ULL's address map as Linux 6.18 (`imx6ul.dtsi`) and U-Boot 2026.10 (`imx-regs.h`) give it, and
the clock gates against Linux's `clk-imx6ul.c`:

| # | Access | Address | Verdict |
|---|---|---|---|
| 1 | read `CCM_ANALOG_PLL_SYS`, `PFD_528` | 0x020C8030, 0x020C8100 | right (CCM analog) |
| 2 | `CCM_CCGR4` &= !GPMI gates | 0x020C4078 | right |
| 3 | `CCM_CS2CDR` ENFC bits | 0x020C402C | right |
| 4 | `CCM_CCGR0` \|= 3 << 4 | 0x020C4068 | right: CG2 is `apbh_dma` (`clk-imx6ul.c`: `base + 0x68, 4`) |
| 5 | `CCM_CCGR4` \|= CG6, CG12..15 | 0x020C4078 | right: `per_bch` 12, `gpmi_bch_apb` 24, `gpmi_bch` 26, `gpmi_io` 28, `gpmi_apb` 30 |
| 6 | the 16 NAND pads' control and mux | 0x020E0404.., 0x020E0178.. | right (`imx6ul-pinfunc.h`); RAM test 2 ran them |
| 7 | **`APBH_CTRL0_CLR` (first write of the APBH-DMA's reset)** | **0x01800008** | **WRONG**: the APBH-DMA is at **0x01804000** on the 6UL/6ULL (`dma-controller@1804000`; U-Boot `APBH_DMA_ARB_BASE_ADDR` 0x01804000 for MX6UL/ULL, the GPMI at +0x2000, the BCH at +0x4000). 0x01800000..0x01803FFF is U-Boot's `GPU_ARB_BASE_ADDR` (the i.MX6SX's GPU): nothing on the 6ULL |
| 8 | the GPMI's and the BCH's block resets, CTRL1, TIMING0/1 | 0x01806000.., 0x01808000.. | right; RAM test 2 ran them (no exception) |
| (9) | after a stopped read: `GPMI_DEBUG2/3` | 0x018060E0, 0x018060F0 | inside the GPMI's 8 KiB window, clocked; not reached in RAM test 3 |

**The cause** (confidence: **high**): #96 introduced `APBH_CTRL0 = 0x0180_0000` (its comment
said "0x0180_0000 on the i.MX6ULL"; it is 0x0180_4000), and its RAM-test start-up wrote it first:
an access to an address nothing answers, an external abort, the loader's vectors, 0xE0. The clock
gates were right and set before that access: the CCGR0 read afterwards (CG2 and CG3 0) is the ROM's
serial downloader's setting after the warm reset, not the loader's. What the breadcrumb could not
say (the loader's 0xE0 had no fault address) the order of the accesses and RAM test 2 do: the only
new access between the start-up's flag and the first GPMI access is the APBH-DMA's. **#96's 4 +
RESET** (production) reads `APBH_CTRL0` too, whenever the ROM left the GPMI clocked (a NAND boot):
it would have faulted the same way (0xE0, USB loading mode); it was not run on the calculator.

**What changed** (this PR):

1. `regs::APBH_CTRL0` = 0x0180_4000 (with `regs::GPMI_BLOCKS`: the three blocks' windows and the
   gates each needs, from `imx6ul.dtsi` and `clk-imx6ul.c`; a host test puts every register of the
   start-up, the facts and the evidence inside its block's window, never 0x0180_0000). The
   production image changes in that one literal (4 + RESET's read), byte for byte otherwise.
2. The RAM-test start-up reads the gates back (CCGR0 CG2, CCGR4 CG6 and CG12..15 all on) before it
   touches any of the three blocks: **error 0x2A** if not, nothing of the blocks touched. The
   APBH-DMA's reset stays (§9.5, candidate 1), now at its address and with its clock on. The final
   check no longer re-reads the gates (read back above; the GPMI's reset already ended out of reset,
   0x24): the bytes for the exception record.
3. **The RAM-test build's exception record**: its vectors pass the exception's mode, its return
   address and DFSR/DFAR (IFSR for a prefetch abort, whose address is the return address − 4); word 2 = `evidence::exception_word`
   (0xE0, the mode in bits 12..8, the fault status in 28..16, bit 29 a prefetch abort), word 3 the
   return address, word 4 the fault address. `crumbs.py` decodes them (`exception:`, the status, read
   or write, AXI DECERR/SLVERR, `fault address: ... (the region)`, `faulting instruction`) and, with
   `--elf` (try-loader.sh passes the RAM-test ELF it sent), names the function. The production build
   keeps the bare 0xE0: its 9 pages had 16 bytes left. After the rebase on #98 both images are 18 424 of 18 432 bytes (`p1ld_jump` now emitted before the vectors, so their 32-byte alignment needs no padding).
4. `tools/g2/check`: `regs.rs` must hold the three blocks' addresses and their gates
   (`LOADER_NAND_BLOCKS`), and `gpmi_start` must turn the gates on and read them back before its
   first access to any of them (`LOADER_GATES_ON`); refused otherwise (tests: 0x0180_0000, a wrong
   CCGR0 bit, the read-back removed, a block reset moved before the gates).
5. QEMU (`qemu-loader-test.sh`): QEMU models no GPMI, APBH-DMA, BCH or clock gating, so the start-up
   itself cannot run there; the real RAM-test build runs instead until its first unmodelled access
   (the KPP): the record must say data abort, the KPP's address, a return address in the loader;
   the same vectors with the QEMU stand-ins must record an undefined instruction at its address.
   The access order is the host test and the check rule above.

**Next** (the owner): `try-loader.sh --backup … --step 3`, from the ROM's USB loading mode. Error
0x33 again would bring back §9.5's question with the APBH-DMA now really reset; 0x2A that a gate
does not stay on; 0xE0 now says where (`exception:` and `fault address:` lines).
### 9.8 #96 installed: every RESET ends in the USB loading mode, error 0x10 (2026-12-29)

**The reading**: the #96 images installed (verified byte for byte). Every RESET (no key, 1, 3, 4,
5) gives the USB loading mode (2 does so by design). The breadcrumb of 3 + RESET: step 3, choice 4
(the menu; key 3 seen), **error 0x10, configuration block refused**; SCTLR off, GPR10 0 at entry.
The same image's configuration decodes on the computer, and the RAM tests, whose image comes over
USB, got past it (self-test, 0x33, 0xE0).

**The config format did not change since 4a** (the same 128 bytes at 0x440, the same checks;
`git diff dc12b17 baf19e3 -- config.rs` adds one `#[inline(never)]`), and no data shows a NAND boot
ever accepted it. #90 on the calculator: "3 + RESET → HP (no menu)", which is what a refused
configuration did then (any failure went to the ROM's secondary boot, which starts HP). #96 sends
failures to the USB loading mode, so the refusal became visible.

**The cause** (confidence: **medium-high**, from the chip images; the reading below settles it):
the **bad-block-marker swap**. HP's FCB has `DISBBM` = 0 and the swap at payload byte 1992, bit 4
(where raw byte 2048, the spare area's first byte, falls in this BCH layout). The installer writes
the loader's pages as Linux's `gpmi-nand` does: the 8 payload bits there exchanged with metadata
byte 0, so the raw byte 2048 stays 0xFF (the marker). That is right only if the ROM swaps them back
when it loads the image. Nothing shows it does:

- **HP's own pages hold 0xFF at both places** (raw byte 0, metadata byte 0, and raw byte 2048, in
  every page of HP's firmware sampled), while the bytes around vary: HP's image is laid out so
  that it reads the same with or without the swap. Ours is not.
- Decoding the installed block 0 (`…-loader-images/block0.bin`) **without the swap** gives the
  image except 18 bytes, bytes 1992..1993 of each of the 9 pages: bits 4..11 all set (the 0xFF of
  raw byte 2048). In #96's production image page 3's pair falls in `p1ld::config`
  (0x908FC8: `mov r0, #1` becomes `mov r0, #0x3c4`, on the path where a word equals 1, as the
  version does): the configuration decode itself is corrupted — **error 0x10**. The other pages'
  pairs fall in the self-test's `first_page`, the reader, `from_nand`, the BCH decoder.
- An image sent over USB is not read from NAND: no swap question, the RAM tests passed this point.

**The reading that settles it** (reads only; the calculator is in the USB loading mode after a
failed start, the on-chip RAM still holds the image the ROM loaded, the loader never writes those
words): `tools/g2/install/read-crumbs.sh --image ~/.local/share/pr1sme/backups/…-loader-images/loader.img`
(`--image` implies `--swap-check`) also reads the 9 words at 0x009077C8 + 2048·k and prints a
verdict: **"the ROM does NOT swap the marker byte back … confirmed"** (each differs from the image only in those 8 bits, all set)
or "the bytes are the image's" (then the cause is elsewhere).

**The fix** (whatever the ROM does there): the installer records the image's two bytes at the swap
position of each of the 9 pages in configuration words 25..29 (`config::swap_fix`, tag `"SWFX"` in
word 30, format version 2), and the first stage's `_start` calls `p1ld_swap_fix` before anything
else: it writes them back over what the ROM loaded (assembly, 76 bytes, r0..r3, no stack; in
`.text._start`, which `link.x` holds below image offset 0x700, under the first swap position;
the installer refuses a swap position below it). With a swapping ROM it writes the same bytes; with
a non-swapping one (or a byte-wise one) it repairs them. The pages on the chip do not change, the
markers stay 0xFF. The RAM-test build (USB, no swap) returns at once. The room: `load_menu` passed a
reference to `BadBlocks::NONE`, which put a 132-byte table in the image; a local now (180 bytes
saved).

**The record of a refusal** (production and QEMU test builds; the RAM-test build has no room and
comes over USB): with error 0x10, word 3 = the block's magic as found in memory, word 4 its
version, word 5 its stored checksum XOR the one computed then (0: it holds). `crumbs.py` prints
`config: magic … (right), version 2 (right), stored checksum right` and, when all three hold, "the
block is intact: a field check refused it, or the decoding code is not as built" — the swap's
signature. 32 bytes; the production image was 18 412 of 18 432 bytes (18 424 with §9.7's changes).

Checks: the installer's verification decodes the loader from every copy on the chip **with and
without the swap**, applies `config::start_write_back` (the assembly's mirror) and requires the
image both ways (`ok the loader as the ROM loads it, with or without the marker swap …`; on the
owner's backup: ok). Host tests: the write-back against no swap, a byte-wise swap and the right
swap; the tag required; the constants the assembly hard-codes. QEMU: the image with the 9 pairs as
a non-swapping ROM loads them still proves its reader and starts HP. `tools/g2/check`: the
assembly exactly as listed (`LOADER_SWAP_FIX`), no other store in `main.rs`'s assembly, the
`link.x` assert, the installer's `swap_fix` call.

**On the calculator, fewest risky steps** (each from Pr1sme's or the loader's USB loading mode):
1. Now, before anything: `read-crumbs.sh --image …/loader.img` (the #96 one installed) — reads
   only; the verdict line.
2. Back to a known-good loader if wanted: `install.sh --backup … --loader-commit 278d97a` (no pads).
3. This loader: `uninstall.sh`, then `install.sh --backup … --no-ramboot --untested-loader` (the RAM
   test cannot show a NAND-load effect; its step 3 is the 0xE0 work, separate). Then **5 + RESET**
   (the dry run: config, self-test, DBBT, HP's image loaded, no jump; USB loading mode, then
   `read-crumbs.sh`: step 18 expected), then 3 + RESET (the menu), then RESET with no key (HP).
   Any failure ends in the USB loading mode with its breadcrumb (no hang path changed).

### 9.9 #97/#98 installed: a black screen on every path that touches the GPMI; no stall, the trail

**The reading** (the owner's G2, the #97/#98 images installed, loader `daf86b14…`): `read-crumbs.sh
--image` confirmed §9.8: **the ROM does not swap the marker byte back** (the on-chip RAM held the
image with the 9 swap positions all ones). So in every earlier version (4a, #90, #92, #96) the
configuration was refused on a NAND boot and HP was started by the ROM's secondary boot: **the
loader's own NAND reader had never run on a NAND boot before #98**. With #98's write-back it runs,
and: **no key** (also after `reboot -h`), **4 + RESET** and **5 + RESET** give a **black screen and
nothing on USB**, not even the USB loading mode every failure ends in, so no exception was taken:
the CPU waits on a bus access that is never answered. **2 + RESET works** (key scan, USB loading
mode, breadcrumb). RESET is a power-on reset here (§9.6): the stalled start's breadcrumb is lost.

**What can stall the bus on this path** (an AXI/APBH access with no answer: no abort, no vector;
the i.MX23/28/6 GPMI's PIO interface as Linux's `gpmi-nand` and U-Boot's `mxs_nand` headers
describe its registers; neither driver uses PIO, both use the APBH-DMA, §9.5):

| Access | Stalls when | #97's reader | Now |
|---|---|---|---|
| any GPMI/APBH register | its clock is gated (CCGR4 CG12..15, CCGR0 CG2) | checked once, before the reader opened | checked before the first access, **before every page** (HP's DCD, run between two pages, writes the CCM) and before `end` |
| GPMI registers but CTRL0 | the block in reset or its CTRL0 clock gate set | CTRL1/TIMING read by 4 + RESET whatever CTRL0 said | CTRL0 read first (`gpmi::running`); 4 + RESET reads the rest only when it is out of reset |
| `GPMI_DATA` write | the FIFO full | **written with no check**, a 32-bit word per command/address byte with a count of one | only after `STAT` says the FIFO has room (bounded), and after each cycle the FIFO must be empty again |
| `GPMI_DATA` read | the FIFO empty | after a bounded wait for data | the same |

The likeliest stall in #97 (not provable without the calculator: medium confidence): the
command/address writes. Each pushed a 32-bit word for a one-byte transfer; if the controller keeps
the word's other three bytes, they go out as the next cycles and the FIFO fills, and the next write
waits for room for ever. A RAM test never saw it (§9.5: the RAM test's reads stopped earlier, at
"no data", and the GPMI start-up there differs). Other candidates the trail tells apart: a stall in
HP's DCD or copy (after the reader worked), and keys 4 and 5 not read as 4 and 5 (their matrix
positions are from the device tree, unconfirmed on the calculator: then 4 + RESET and 5 + RESET took
the no-key path).

**What changed**:

1. **The reader** (`prisme_g2_loader::gpmi`, moved from the firmware into the library, generic over
   its registers: the firmware's `hw::Hw` maps them to the documented list): no access it makes can
   stall, by the table above; a command that never ends, data that never comes, a chip never
   ready, a FIFO that keeps bytes (new outcome `FIFO_KEPT`, error **0x39**): a failed read, then the
   USB loading mode with the breadcrumb. The host tests run it against a **simulated GPMI** that
   panics on any access a real one could hold (a DATA read with the FIFO empty, a write with it
   full, any access with the clocks gated or the block in reset) and give it every fault (clocks
   off, in reset, a command that never ends, FIFO always full, bytes kept, never ready, no data,
   half a page, the clocks gone after the first page): each gives its outcome, bounded, never a
   stall; a mutation of either FIFO guard makes the test fail with "STALL". The second way of
   reading (one byte per data read) is gone: after a read that stopped in the controller it could
   not run (RUN still set), so it never tested anything.
2. **The trail** (`prisme_g2_loader::trail`): 36 words of on-chip RAM at **`0x0090F800`** (above the
   stack's end 0x0090F760, below the ROM's data at 0x00910000, clear of the image at
   0x00907000..0x0090B800), a ring of the last 32 events: each step, and **the address of the
   register or memory the loader is about to access** (every GPMI write, every wait, the data
   reads with the bytes come so far, each DCD write and poll, each page copied to DRAM, the entry
   jumped to, the facts' reads), each page read's start. Written only by `hw::trail_w`, only inside
   0x0090F800..0x0090F990 (`tools/g2/check`). At entry a start copies a trail that holds the magic
   `"P1TR"` to **`0x0090F900`** (the previous start's) and begins its own; **2 + RESET** then puts
   the previous trail's last two events, its count and the page's progress into `SRC_GPR6..8`
   (word 5 `"TR"` << 16) and marks the copy shown. `read-crumbs.sh` decodes it ("the previous
   start's trail: its LAST event: 0x018060a0 about to access GPMI_DATA ..."); `read-crumbs.sh
   --trail` also reads both trails whole over USB. Whether the on-chip RAM keeps them across this
   G2's power-on RESET and the ROM's NAND boot is not documented (H3): the magic says.
3. **`--hp-start rom`** (HP through the ROM's secondary boot, as #90 effectively did): the no-key
   path never touches the GPMI; if the ROM's secondary boot comes back to the loader, the USB
   loading mode (error **0x13**) instead of the loader's own reader. 3 (menu), 4 and 5 still use
   the reader (with item 1, a failure is the USB loading mode).
4. **`reboot -h` from Linux** (Pr1sme's "Restart to HP OS", the install kit's restart): with
   `--hp-start rom` installed, RESET with no key started HP, but `reboot -h` gave a **white screen**
   and nothing on USB. Pr1sme's kernel makes its restart a **warm** reset (`SRC_SCR`
   warm_rst_enable, kept so that `reboot -s` reaches the USB loading mode), and a warm reset does
   not reset the DRAM controller (MMDC): after it the ROM's secondary boot (and the loader's own
   start) runs **HP's DCD over the DRAM set-up Linux left**, which a power-on RESET never does.
   (The boot menu's "HP OS" already does a cold reset for exactly this reason, §8.) Confidence:
   medium-high (the difference between the two cases is the reset kind; the trail shows it on the
   calculator). Now, before any of HP's starts (the loader's or the ROM's) but the dry run, the
   loader reads `MMDC_MDCTL` (read only, its clock gate checked first): with chip select 0 enabled
   (the DRAM set up since the last cold reset) it does a **cold** watchdog reset first with the
   "HP once" marker (`hw::hp_once_reset`, as the menu's), and the start after it takes HP at once
   and never resets again (no loop even if the controller still reads set up). The ROM's
   secondary boot also gets `SRC_GPR9` cleared (an earlier USB loading mode's 0x20). QEMU: a
   stand-in flag for "MMDC set up" gives the cold reset with the marker and no NAND read, then HP
   (also with `--hp-start rom`, GPR9 cleared). If GPR9 did not survive the cold reset and the MMDC
   still read set up, the loader would reset again and again: then 2 + RESET still works (the key
   is read first) and a power-on RESET clears the MMDC.
5. **Room** (the production image was 18 424 of 18 432 bytes): the BCH register kept left-aligned
   in its `u64` (every shift constant: no 64-bit shift routine in the image), no `RangeInclusive`
   in the first stage's code, the Chien search's indices reversed instead of sorted (no sort
   routine), the second way of reading gone, one bounds check per 32-bit field read, one watchdog
   reset routine for the warm and the cold reset. 4 + RESET (the facts) and `--menu-on-reset` are
   kept.

**Checks** (`tools/g2/check`, `check_loader_reader`): the reader's NAND commands READ0/READSTART
only; the data register written once, in `cycle`, after the wait for room and with the FIFO checked
empty after, read once, in `read_page`, right after the wait for data; every wait bounded by
`TIMEOUT`, no `loop`; `running` reads the clocks then CTRL0 first, `open` starts with it,
`read_page` and `end` check the clocks; CTRL1_SET only to put DEV_RESET back as found; the trail's
addresses and their asserts; `trail_w` starts by refusing anything outside the trail. QEMU
(`qemu-loader-test.sh`): the trail of a start that ended; a stall at the data register (the test
build's stand-in never returns: QEMU models no GPMI) leaves the trail with GPMI_DATA last and the
page's progress; 2 + RESET with the on-chip RAM as the stall left it puts them in `SRC_GPR6..8`
and marks the copy shown; `--hp-start rom` reads no page, also when the secondary boot comes back.

**On the calculator** (docs/GUIDE.md, "The black screen (#97/#98): the trail"): install this loader;
RESET with no key; if the screen stays black, 2 + RESET and `read-crumbs.sh --trail`: the last
event names the register (or DCD address, or DRAM page) where the start stopped. Meanwhile the safe
mode is `install.sh --hp-start rom`: HP through the ROM's secondary boot, the reader never used on
the no-key path.

### 9.10 #99 installed: no hang, but no data (0x33); "Restart to HP OS" never reaches the loader

**The readings** (#99 installed, `--hp-start rom`, loader `d8aab574…`):

- **3 + RESET** (the menu path, the loader's reader on a real NAND boot, the ROM's GPMI state,
  clocks on): **no hang**, the USB loading mode by itself; error **0x33**, no data came. The trail
  (1096 events): the command and address bytes all accepted (STAT waits, data-register writes),
  then the data phase never got a byte; the next pages only reached "command started" (the GPMI
  still running the first read). The same as RAM test 2 (§9.5) with the loader's own start-up:
  **the GPMI does not hand the data of a programmed-I/O read to the CPU**, in the ROM's state as in
  ours. ECCCTRL was not the cause: the reader cleared ENABLE_ECC before the read (and the trail
  shows the write). Neither Linux nor U-Boot ever read NAND data by PIO; NXP documents the GPMI's
  data path through the APBH-DMA only.
- **RESET with no key**: HP OS. **Pr1sme's "Restart to HP OS"** (`reboot`, the console logged up to
  `pr1sme-reboot-usb: boot-mode override cleared`): the screen stayed as it was, nothing on USB;
  2 + RESET then showed that the previous trail was the key-2 start from **before** Linux ran: after
  the kernel's restart **the loader never started**. Earlier, `reboot -h` from the install kit:
  white screen (that kit does not drive the display), nothing on USB.

**Restart to HP OS: the cause** (confidence: medium-high). Linux's `imx_src_init()` clears
`SRC_SCR` warm_rst_enable ("force warm reset sources to generate cold reset for a more reliable
restart"), so every restart but `reboot -s` (whose driver sets the bit again) is a **cold**
watchdog reset (imx2_wdt: WCR WDE|WDA, three writes, ERR004346). Every warm reset ever made on this
G2 restarted it (the loader's USB loading mode, `reboot -s`); every cold one did not (Restart to HP
OS; `reboot -h` from the install kit), and the picture left on the screen says the chip was not
reset at all (a reset stops the LCDIF). Why the cold reset does not complete on this board is not
documented (its PMIC and reset wiring are HP's); the warm one is what HP's own restarts use (the
SCR's reset value is warm). #99's own fix for `reboot -h` (a cold reset by the loader when the DRAM
controller was still set up) would have hung the same way; it never ran (the loader did not start).

**What changed** (this PR):

1. **The reader is the APBH-DMA's** (`prisme_g2_loader::gpmi`), as U-Boot's `mxs_nand`: one chain
   of four descriptors on channel 0 per page (READ0 + 5 address bytes with ECCCTRL 0, READSTART,
   wait for ready, the 2112 raw bytes into the reader's buffer), started by NXTCMDAR and SEMA, done
   on CTRL1's completion bit (bounded), an error on CTRL2's; a chain that does not end is stopped by
   the channel's reset and is a failed read by the descriptor it stopped on (CURCMDAR: 0x31 at the
   command, 0x32 waiting for ready, 0x33 at the data, **0x39** a DMA error). The CPU never touches
   the data register. Channel 0 is reset when the reader opens. The same code runs in the RAM test
   (its start-up already resets the APBH-DMA and sets its burst bits as Linux does). Host tests: a
   simulated GPMI and APBH-DMA runs the chain from memory (the command bytes sent, the page
   written), checks every PIO word (no RUN, ECCCTRL 0, the DMA count equal to XFER_COUNT), and
   every fault (no clock, in reset, a dead DMA, never ready, no data, a DMA error, the clocks gone
   after a page) gives its outcome, never a stall. A wait that gives up leaves the last value it
   read in the trail's word 3 (for a stopped chain, CURCMDAR).
2. **Every restart warm** (kernel, `pr1sme-reboot-usb`, critical path: for the owner's review):
   on a restart other than "usb" it clears GPR10 bit 28 as before **and** sets `SRC_SCR`
   warm_rst_enable, the same write as `reboot -s`'s (no new register write). `warm_reset=0` (module
   parameter) keeps Linux's cold reset, for a test.
3. **The loader makes only warm resets**: the menu's "HP OS" (`hw::hp_once_reset`) and #99's
   cold reset before HP's start are gone. After a warm restart HP's DCD runs over the DRAM
   controller as Linux left it, which is what happens whenever HP restarts itself.
4. **The trail's first event is written by `_start`**, right after the swap fix and before
   anything else (`hw::p1ld_trail_start`, which uses no static, so before `.bss` is zeroed): the
   **entry event** `0xB…` with `SRC_SRSR` (the reset's causes), `SRC_GPR10` bits 28 and 30 at entry,
   and whether the DRAM controller was already set up (`MMDC_MDCTL` SDE_0, read only, its clock
   gate checked first). A trail without it means the ROM never ran the loader.
5. **4 + RESET** no longer reads the GPMI (the USB loading mode, choice 7 in the breadcrumb): its
   room went to the DMA reader; `tools/g2/probe` reads registers from the computer. The RAM-test
   build's BCH survey of a page that does not decode is gone too (its room).

Sizes: production 18 356 of 18 432 bytes, RAM-test 18 160.

## 10. Pr1sme only on the NAND, and the fast way back to HP OS (owner's decision, 2026-12-30)

**The facts.** HP's own memory screen on the owner's G2: **459.28 MB of storage** (and 246.22 MB
of memory) on a 512 MiB chip. HP's flash translation layer therefore manages nearly the whole chip:
the "erased" blocks of the backups are its free space, not a region it never uses. The region plan
(blocks 3840..4095 after evidence; kept on branch `wip/g2-nand-os-region`) is dropped: coexistence
is not safe. **Decided: Pr1sme alone on the NAND, with a quick way back to HP OS over USB**, both
directions from the loader's USB loading mode (2 + RESET or the menu), no pads.

### 10.1 Stage 1: the fast HP restore (implemented; this section's PR)

`tools/g2/restore/restore-hp.sh` with the **HP restore kit** (`tools/image/build.sh g2-hprestore`):

- **What is written**: blocks 4..4095 only, from the owner's backup. Blocks 0..3 stay as they are.
  **Choice: keep the loader** (blocks 0..3 not restored): HP OS has started through it on the
  owner's G2 since phase 4a (RESET with no key; the menu's 1), the menu and the USB loading mode
  stay, and switching back to Pr1sme later needs no loader re-install. The stock calculator is one
  more step, the existing `tools/g2/install/uninstall.sh` (blocks 0..3 from the backup).
- **Fast**: the calculator hashes every block of the window and sends only the hashes; the computer
  compares them with the backup's `blocks.tsv` and sends only what differs: `ERASE` (the backup's
  block is erased: no data on the cable) or `WRITE` (the raw block). Then it reads all the hashes
  again and compares every good block itself.
- **Never a bad block**: a block Linux's table calls bad in the backup or on the calculator now is
  never written (the tool refuses, and the kernel's patch `linux/hprestore` makes `nand_erase_nand`
  honour the table for this window: the first window patch's bypass exists only for HP's FCB
  blocks, which carry 0x00 at the marker byte); no bad-block mark ever (refused everywhere).
- **Defence in depth** as phases 3 and 4a: the device tree's only writeable partition is 4..4095;
  `CONFIG_PR1SME_NAND_WRITE_WINDOW` = 4..4095 (Kconfig range and `static_assert`; MTD core, the raw
  NAND command filter, the GPMI write-protect pin); `pr1sme-hprestore` the only writer in the root
  filesystem, its MTD code held to its ioctls and window tests; a declared plan, ascending, each block
  erased, checked erased, programmed raw, read back and compared, its neighbours hashed before and
  after; the DBBT blocks 4..7 as the calculator's identity; typed confirmations (`RESTORE HP OS`,
  `PROVE RESTORE`); logs next to the backup. `tools/g2/check` (`Kind::HpRestore`) holds the kit to
  it; the QEMU test proves the window and the pipeline on a running kernel (`nandsim`, a bad block).
- **The proof** (`--prove FIRST..LAST`) rewrites only blocks that already hold the backup's bytes
  (refused otherwise), so it can run now with HP OS in place (docs/GUIDE.md).

### 10.2 Stage 2 (implemented, untested on hardware): the Pr1sme-only install

`tools/g2/osinstall/install-pr1sme.sh` with the **Pr1sme install kit** (`tools/image/build.sh
g2-osinstall`): the HP restore kit's writer (#104, proven on the owner's G2) with the window
**12..4095** (kernel patch `linux/osinstall`, its own tree, `tools/g2/check` `Kind::OsInstall`).

- **What is written** (owner's decision, 2026-12-30): Pr1sme's image from block 77; **every other
  block of 12..4095 erased: HP's firmware 1 (12..73), firmware 2 (74..76) and HP OS's storage**, so
  that nothing can start HP while Pr1sme owns the chip. Blocks 0..3 (the loader) and 4..7 (the DBBT,
  the ROM's bad-block table and `restore-hp.sh`'s identity check) are never written; nor 8..11, HP's
  blocks that no FCB names (the ROM reads an image only where an FCB points: the loader's FCB names
  the loader and HP's firmware 1 at page 768; 8..11 cannot start anything, so they are kept).
  `restore-hp.sh` (4..4095) writes HP's firmware back with the rest (host test: a Pr1sme-only chip
  restored, 12..76 written back, Pr1sme's blocks erased).
- **If the loader ever became unreadable**: the ROM tries the FCB's Firmware 1 (the loader), then its
  Firmware 2 (HP's firmware 1 at page 768: erased, no IVT). With no valid image on the boot device
  the i.MX boot ROM gives up on it and enters the **serial downloader** (the USB loading mode,
  `15a2:0080`; i.MX6ULL reference manual, System Boot chapter: a failed boot from the selected device
  falls back to serial download). Recoverable from the computer as always. Not testable before the
  device; documented from the reference manual's boot flow.
- **No path starts HP's firmware now**: no key (with or without `--menu-on-reset`), 1 at RESET, the
  menu's HP OS (refused anyway) all reach the loader's HP start, which finds no valid image in
  either firmware and gives the USB loading mode with its breadcrumb (§9.6); the ROM's own fallback
  finds nothing either. The `--menu-on-reset` rule is no longer needed for safety (it routes a start
  with no key to the menu image, which applies the default: §10.3).
- **The image** (`platform/g2-loader/src/osimage.rs`): the first two good blocks of 77.. hold the
  header (magic `P1OS`, the four parts' address, size, first page and SHA-256, the bad-block skip map,
  **the default with no key**, the image's name `pr1sme` and slot 1, its own SHA-256); then the parts
  one after another (U-Boot, zImage, the device tree, `rootfs.cpio.uboot`), each from a fresh page,
  bad blocks skipped. Every page with HP's FCB layout (BCH4, 36 metadata bytes, the marker swap); the
  metadata are ours: byte 0 (raw byte 2048, the factory marker) 0xFF, `P1OS`, the page's own number
  (a page read from the wrong place is refused). The computer encodes with the layout crate, decodes
  back with it and with the loader, then runs the menu's own `find_header` and `load` over the image.
- **The install**: every block of 12..4095 hashed on the calculator; each block's target is its image
  block or erased; the plan (write / erase / erase-hp-firmware / same / bad) printed, and listed per
  block with both hashes in the log; `INSTALL PR1SME`; ascending, each erased, checked, programmed
  raw, read back, its neighbours hashed; everything hashed again here. Bad blocks: Linux's flags in
  the backup and on the calculator (a new one not in the image: refused).
- **Pr1sme's own storage**: blocks 512..4095, a UBI/UBIFS partition owned by Pr1sme after its image
  (section 10.5). The install keeps it or erases it (`--storage`); the image must end before it.

### 10.3 Stage 3 (implemented, untested on hardware): booting Pr1sme from the NAND, the default

**The default with no key** (owner's decision: Pr1sme directly, switchable to the menu or, later, to
another image): the first stage stays byte for byte main's (9 pages, memory below `0x0090f760`); it
hands a start with no key to the menu image through the existing `--menu-on-reset` rule (installed
with `srsr:0x80000000:0`, `osimage::MENU_ALWAYS`: always). The menu image (in DRAM, no size limit)
tells why it was started from the breadcrumb's choice word (6: no key, the rule; 4: 3 held) and, for
no key, reads the header: **default = slot 1 (Pr1sme): Pr1sme at once**; default = 0: the menu (Pr1sme
highlighted). 3 + RESET always shows the menu; 2 + RESET is the first stage's USB loading mode.

- **Setting it now**: `install-pr1sme.sh --default pr1sme|menu` (only the two header blocks differ, so
  changing it is a re-run that rewrites two blocks).
- **Multiboot later**: the header names its image (`pr1sme`) and slot (1); the default is a slot
  number, 0 the menu. Several images would get a table of slots (each its region, name and parts);
  the menu would list them and the default name one by slot. Format version 2 then.
- **Pr1sme changing it itself (proposal, not done)**: a settings record in the region that Pr1sme can
  rewrite without a kit that writes blocks 0..3 or its image: one reserved block after the header
  blocks (a page holding the default and a sequence number and a hash, written to a fresh page each
  time, the newest valid one wins, the block erased when full), read by the menu image before the
  header's default. Writing it from Pr1sme needs a write path in Pr1sme's runtime kernel bounded to
  that one block (the window patch with that block's bounds, in the G2 kit itself), and a check rule
  for it. The first stage needs no change (it never reads the default).

**The boot** (path (a)): the menu image opens the NAND reader (the APBH-DMA reader the first stage
proved; the first stage's configuration block still in the on-chip RAM), finds the header, reads
every part into DRAM at the RAM boot's addresses with a progress bar, checks each SHA-256, leaves
`"P1NB"` and its complement in `SRC_GPR7/GPR8`, turns the display off and jumps to U-Boot in the
ROM's CPU state. U-Boot's `board_late_init` (`board/g2/uboot`, only reads the two registers) then
skips the USB console and the diagnostics and runs `bootz` at once with `PRISME_BOOT=nand`; a RAM boot
never finds the words. Any failure: the reason on the screen, then the USB loading mode with the
error in the breadcrumb (0x80 no image, 0x81 header, 0x82/0x83/0x84 a page, 0x88|part a hash; never a
jump). The menu's "HP OS" is refused while Pr1sme owns the NAND. Exam mode: Pr1sme started from the
NAND is the same kernel and root filesystem as from RAM; its exam rules are unchanged.

### 10.4 Running HP OS without restoring: not safe

Could HP's firmware 1 be RAM-booted over the serial downloader while Pr1sme owns the NAND? HP's
code would run with HP's NAND driver and flash translation layer on a chip that holds Pr1sme's
blocks instead of its own storage. What it does then is not known and cannot be learned by reading
HP's code (ADR-0003); a storage layer that finds a foreign or missing structure typically formats it,
which would erase Pr1sme (and possibly write bad-block markers or its own tables anywhere on the
chip). Nothing in Pr1sme can bound HP's writes once HP runs. **Not implemented; the quick path to
compare HP and Pr1sme is the restore (minutes) and the Pr1sme install (minutes).**

### 10.5 Stage 4 (implemented, untested on hardware): Pr1sme's files survive power-off

**The aim** (owner's decision, 2026-12-31): after a NAND boot, the apps' files (`/var/lib/pr1sme`: the
home folder `/home/user`, the exam store, custom apps) stay through Off, RESET and power cuts. A RAM
boot keeps today's behaviour: files in RAM only, the NAND never touched.

**The region**: blocks **512..4095** (448 MiB, `STORAGE_FIRST` in `tools/recovery/g2-osinstall/src/
window.rs`; the same number in the tree, the kernel window and its patch, held together by
`tools/g2/check`). Pr1sme's image starts at block 77 and is 220 blocks today (about 300 with Doom):
blocks 77..511 leave it twice that room; the installer refuses an image that would reach block 512.
Blocks 0..511 never get an MTD device after a NAND boot.

**Why UBI + UBIFS**: wear levelling over the whole region, bad-block handling (a block that fails is
tortured and marked bad, inside the region only), power-cut safety (UBI's headers, UBIFS's journal).
No fastmap (a full scan at attach: ~3600 blocks, about a second, the simplest on-flash state), no UBI
block device, no gluebi.

**One kit, two device trees.** The G2 kit (`tools/image/build.sh g2`, `tools/g2/check` `Kind::Storage`)
keeps `imx6ull-hp-prime-g2.dtb` for the RAM boot (the NAND controller **disabled**: no driver binds,
no MTD device exists; `ramboot.uu` must load this tree and never the other) and adds
`imx6ull-hp-prime-g2-nand.dtb` (`platform/nand/g2-write-window/linux/imx6ull-hp-prime-g2-nand.dts`),
which `install-pr1sme.sh` puts into the NAND image instead: the NAND controller enabled with **one**
partition, `pr1sme-data`, blocks 512..4095, writeable. The kernel is the same for both boots and has
`CONFIG_PR1SME_NAND_WRITE_WINDOW` with the window at 512..4095 (the window patch, then
`platform/nand/g2-write-window/linux/storage`): every erase, program and bad-block mark outside it
refused at the MTD core, the raw NAND core (row addresses) and the GPMI driver (write-protect pin);
inside it, instead of the NAND kits' raw writes, **ECC page writes of data only** (raw, OOB-only and
spare-area writes refused) and **bad-block marks**; a bad block never erased; no bad-block table
written; `OF_OVERLAY` off (nothing can enable the RAM boot's NAND controller at run time).

**First boot and every boot** (`/etc/init.d/S10pr1sme-storage`, before pr1sme starts): only with
`PRISME_BOOT=nand` (U-Boot's `pr1sme_nand`, which only a NAND boot through the menu runs); finds
the partition by label and checks it starts at block 512; refuses (never attaches, never erases) a
region whose first four blocks are neither erased nor UBI blocks; `ubiattach` (an erased region:
UBI formats it itself, lazily); `ubimkvol -N pr1sme -m` if the device has no volume (the first
boot); `mount -t ubifs ubi0:pr1sme /var/lib/pr1sme`. pr1sme seeds the home folder on its first start
there, as on a RAM boot. Any failure: the files stay in RAM, said in `dmesg` and `/run/pr1sme-storage`.
`pr1sme-session` sets `PRISME_FILES=nand` when `/var/lib/pr1sme` is that UBIFS: Off's question then
says "Your files are kept". Off, the restarts and the idle power-off sync first (`pr1sme-poweroff`,
pr1sme). BusyBox has `ubiattach` and `ubimkvol` and no other MTD or UBI writing applet.

**RAM boots: decided RAM only.** A RAM boot's tree has no NAND at all, whatever the NAND holds (HP
OS with its own storage over these blocks, or Pr1sme): mounting Pr1sme's storage from a RAM boot
could only be offered after proving the NAND holds Pr1sme, and HP OS's flash layer owns those blocks
otherwise (section 10). Not offered; a later opt-in would need its own tree and rules.

**Exam mode**: unchanged guarantees. Hidden files go to `/var/exam-hidden` (outside the home folder,
out of Python's Landlock reach) on the same volume, by one rename; the exam state itself is never
stored, so a power-off ends the exam (ADR-0016, as before) and the next start puts the hidden files
back (`exam_files::recover`), where they used to be lost with the RAM.

**Install, reinstall, HP restore.** `install-pr1sme.sh --storage auto|keep|wipe` (default `auto`):
the calculator's tool reads up to 8 used blocks of 512..4095 raw (`RAW`): all UBI blocks
(`UBI#` at the start of the page): **kept** (a reinstall or update keeps the files); none: **erased**
(HP OS's data after `restore-hp.sh`); a mix: refused, the owner chooses `keep` or `wipe`. The plan
lists kept blocks as `keep-storage`. `restore-hp.sh` is unchanged: it writes blocks 4..4095 from the
backup, so it overwrites Pr1sme's storage (the files are lost; copy them first over the console). A
block UBI marked bad is bad in Linux's table: both tools skip it (the installer's image skips it,
the HP restore names it).

**Tests**: `tools/g2/storage/tests/qemu-storage-test.sh` (`tools/image/build.sh qemu-nandstorage`:
nandsim, four boots, the storage dumped and replayed between them): the window's refusals and
allowances on a running kernel, nothing attached without `PRISME_BOOT=nand`, the first boot's format
and volume, every file (3 MiB of random bytes byte for byte) after a "power cut" and the next boot,
a foreign region refused and untouched; `tools/g2/check` (`check_storage_nand`,
`check_nand_storage_patch`, `check_storage_kernel_config`, `check_storage_busybox_config`,
`check_storage_rootfs`, the kit's parts); the installer's storage decision in its pipeline test.
Not testable before the device: the GPMI driver's ECC page write and write-protect pin in the window.
