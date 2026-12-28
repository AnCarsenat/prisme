# Installing Pr1sme on the G2: chain-load design (phase 4 input)

> Status: **design, nothing implemented, nothing written to any calculator.** Input for phases 3
> (prove a restore) and 4 (install) of "Writing Pr1sme to the calculator" (`docs/ROADMAP.md`).
> Every fact about the stock layout comes from one unit's backup, read with `tools/g2/layout`
> (`docs/HARDWARE.md`, "NAND layout of the stock G2"). The code that would write belongs in
> `tools/flash` / `tools/recovery` and `platform/nand` (critical paths, human review, ADR-0007).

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
OCRAM next to the ROM's own use, so **N ≈ 32 pages (≤ 64 KiB)**.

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
only if copies 0, 1 and 2 all fail). Erase it, program its page 0 with the backup's 2112 raw bytes
(data and spare exactly as stored, in raw mode: no ECC computed, no swap), leave pages 1..63
erased, read block 3 back raw and compare its SHA-256 with the backup's (`blocks.tsv`), and check
that blocks 0..2 still match theirs. Before the device: the same restore code against an image on
the computer and against Linux's `nandsim` in QEMU (`tools/g2/backup/tests/qemu`). The kit that
does it is the backup kit with one change: a writable partition of exactly blocks 0..3 (in phase 3:
block 3), every other block still refused by the read-only patch, and `tools/g2/check` holding it
to that.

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

Not known until tried on hardware: whether HP's bootloader relies on state the ROM leaves beyond
the IVT/DCD contract (ROM API tables, boot-device information in OCRAM). It is only learned by
running it (with the backup ready), never by reading HP's code.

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

Options, none decided (Q1):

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
gated one by one.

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
  address rules): acceptable under ADR-0003? (The alternative is the ROM plugin route, to be
  researched.)
- **Q4** Accept losing the ROM's own fallback to HP's firmware 2 (our loader still falls back to
  it), in exchange for the ROM falling back to HP's firmware 1 when our loader is unreadable?
- **Q5** Write 0xFF at byte 2048 of the new FCB pages (so generic tools stop calling blocks 0..3
  bad), or keep HP's 0x00?
- **Q6** Phase 3 on the device: restore block 3 only (proposed), with a kit whose only writable
  region is block 3?
