#!/usr/bin/env python3
# Decode the loader's breadcrumb (SRC_GPR3..GPR8, platform/g2-loader/firmware/src/hw.rs `crumb`,
# the words and evidence bits of platform/g2-loader/src/evidence.rs, which this mirrors) from uuu's
# output of `SDP: rdmem` (lines "Value of address 0x020D8028: 0x50310003"), as read-crumbs.sh and
# try-loader.sh read it over USB from the ROM's serial downloader. Only parses text: touches no
# device.
#
#   python3 -I tools/g2/install/crumbs.py [--elf P1LD_RAMTEST_ELF] UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --gpmi-facts UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --swap-check LOADER_IMG|- UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py [--elf ELF] --words W0 W1 W2 W3 W4 W5
#   python3 -I tools/g2/install/crumbs.py --trail-file TRAIL_BIN   (the QEMU test's dump, 0x190 bytes)
#   python3 -I tools/g2/install/crumbs.py --self-test
#
# The trail (platform/g2-loader/src/trail.rs, install-design §9.9): where a start stopped, in the
# on-chip RAM at 0x0090F800 (this start's) and 0x0090F900 (the previous start's, copied at entry).
# When uuu's output holds those words (read-crumbs.sh --trail) both are decoded, oldest event
# first; and a 2 + RESET start puts the previous trail's last two events and its count in words
# 3..5 of the breadcrumb (word 5 = "TR" << 16 | count << 12 | the page's progress), decoded too.
#
# A CPU exception in the RAM-test build (error 0xE0 with the mode above it, install-design §9.7)
# records the exception's mode, fault status, return address and fault address; --elf names the
# function of the faulting instruction from the ELF's symbol table (the RAM-test build try-loader.sh
# sent: build-loader.sh --ramtest-out gives the same bytes from the same commit). --words decodes
# six words given on the command line (the QEMU test).
#
# --gpmi-facts: the six words are the ROM's GPMI set-up that 4 + RESET records instead of the
# breadcrumb (evidence.rs: GPMI CTRL0, CTRL1, TIMING0, TIMING1, APBH CTRL0, CCM_CS2CDR), decoded,
# with the lines to paste into platform/g2-loader/src/regs.rs (ROM_GPMI_*, ROM_CS2CDR) for the
# RAM-test build (docs/GUIDE.md, "The GPMI facts").
#
# Exit status: 0 a breadcrumb was found and decoded; 3 the registers read all zero (the RESET that
# brought up the ROM was a power-on reset, which clears them, or no loader ran); 1 no readings.
# --self-test decodes the examples platform/g2-loader/src/evidence.rs's test packs (exit 0 if all
# read back as packed).
import re
import sys

GPR3 = 0x020D8028
# platform/g2-loader/src/config.rs: MAGIC ("P1LD"), VERSION.
CONFIG_MAGIC = 0x444C3150
CONFIG_VERSION = 2
NAMES = {
    0x020D8028: "SRC_GPR3 (step, flags)",
    0x020D802C: "SRC_GPR4 (choice, keys / clocks)",
    0x020D8030: "SRC_GPR5 (error / self-test)",
    0x020D8034: "SRC_GPR6 (keys / IVT bytes)",
    0x020D8038: "SRC_GPR7 (GPR10 at entry / GPMI)",
    0x020D803C: "SRC_GPR8 (the previous start / DEBUG3)",
    0x020D8040: "SRC_GPR9 (now)",
    0x020D8044: "SRC_GPR10 (now)",
    0x020D8008: "SRC_SRSR (reset status now)",
    0x020D801C: "SRC_SBMR2 (boot mode now)",
    0x020C4068: "CCM_CCGR0 (now)",
    0x020C4078: "CCM_CCGR4 (now)",
    0x020C402C: "CCM_CS2CDR (now)",
    0x020C8030: "CCM_ANALOG_PLL_SYS (now)",
    0x020C8100: "CCM_ANALOG_PFD_528 (now)",
}
STEPS = {
    1: "started (the ROM ran the loader)",
    2: "keys read",
    3: "USB loading mode (the loader asked the ROM for its serial downloader)",
    4: "HP: reading the configuration",
    5: "proving the NAND reader (self-test)",
    6: "HP: reading the DBBT",
    7: "HP: loading HP's firmware 1",
    8: "HP: loading HP's firmware 2",
    9: "jumped to HP (the loader started HP itself)",
    10: "the ROM's secondary boot asked (HP through the ROM)",
    11: "CPU exception",
    12: "boot menu asked (loading its image)",
    13: "HP once (from the menu, or after its reset)",
    14: "menu: power off asked",
    15: "boot menu image loaded, started",
    16: "boot menu running",
    17: "boot menu shown",
    18: "dry run (5 held): HP's image loaded, the jump NOT taken, USB loading mode instead",
    19: "boot menu: loading Pr1sme from the NAND region",
    20: "boot menu: Pr1sme loaded and checked, jumping to U-Boot",
}
CHOICES = {0: "(none yet)", 1: "HP (no key, or not exactly one of 1..5)", 2: "HP once 1 is up",
           3: "USB loading mode (2)", 4: "boot menu (3)", 6: "boot menu (--menu-on-reset)",
           7: "the GPMI facts (4)", 8: "dry run of HP's start (5)"}
ERRORS = {0: "none", 0x10: "configuration block refused", 0x11: "no boot menu image installed",
          0x12: "RAM test: no menu image in the NAND",
          0x13: "--hp-start rom: the ROM's secondary boot came back (it could not start HP); the loader's own "
                "NAND reader is never used with --hp-start rom",
          0x20: "NAND controller not running (the ROM left it off; the production build has no start-up)",
          0x21: "no reader for this page layout",
          0x22: "GPMI start-up: the controller's SFTRST never cleared",
          0x23: "GPMI start-up: CLKGATE never set on reset (the GPMI's clock does not run)",
          0x24: "GPMI start-up: the controller never came out of reset",
          0x25: "GPMI start-up: the BCH engine's reset failed",
          0x26: "GPMI start-up: PLL2 not locked or its PFD2 gated (the ENFC clock's source); nothing written",
          0x27: "GPMI start-up: done, but the ENFC clock did not read back",
          0x28: "GPMI busy before the first read",
          0x29: "GPMI start-up: the APBH-DMA's block reset failed",
          0x2A: "GPMI start-up: the clock gates of the APBH-DMA, GPMI or BCH did not read back on; none of "
                "them touched",
          0x30: "self-test failed (the NAND reader is not trusted)",
          0x40: "DBBT refused",
          0x80: "boot menu: no Pr1sme header in the NAND region", 0x81: "boot menu: Pr1sme's header refused",
          0x82: "boot menu: a region page not read (bits 8..: the page)",
          0x83: "boot menu: a region page uncorrectable (bits 8..: the page)",
          0x84: "boot menu: a region page not Pr1sme's (bits 8..: the page)",
          0x89: "boot menu: U-Boot's SHA-256 wrong", 0x8A: "boot menu: the kernel's SHA-256 wrong",
          0x8B: "boot menu: the device tree's SHA-256 wrong", 0x8C: "boot menu: the root filesystem's SHA-256 wrong",
          0x90: "boot menu: not started by the first stage (a RAM test over USB), or no configuration from it: "
                "the NAND not touched",
          0x91: "boot menu: the first stage's page layout unusable",
          0x9F: "boot menu: HP OS refused (Pr1sme owns the NAND)",
          0xE0: "CPU exception (first stage)", 0xE1: "CPU exception (boot menu)",
          0xEE: "panic (first stage)", 0xEF: "panic (boot menu)"}
# boot::outcome
OUTCOMES = {0: "not tried", 1: "the controller stayed busy at a command/address cycle (its clock or reset)",
            2: "the chip never said ready after READSTART (ready line, or the chip)",
            3: "no data came (the data FIFO stayed empty)", 4: "the controller stayed busy after the data",
            5: "read, but does not decode (wrong bytes or layout)",
            6: "read: all ones (erased, or a bus that reads nothing)",
            7: "decodes, but not the page expected (not the loader's own; no IVT in HP's)",
            8: "outside the chip",
            9: "the APBH-DMA reported an ERROR on the page's chain"}
KINDS = {1: "read", 2: "uncorrectable page", 3: "DBBT", 4: "out of range", 5: "image headers", 6: "DCD",
         7: "not the menu image the configuration names"}
CHUNK = {0: "clean", 1: "corrected", 2: "erased", 3: "UNCORRECTABLE"}
ENFC_SRC = {0: "PLL2 PFD0 352 MHz", 1: "PLL2 528 MHz", 2: "PLL3 480 MHz", 3: "PLL2 PFD2 396 MHz",
            4: "PLL3 PFD3 454 MHz"}


def reader_failed(err):
    return 0x20 <= (err & 0xff) < 0x40


def error(v):
    low = v & 0xff
    if v & 0x100 and low < 4:
        return "none since the self-test: the NAND reader proven (block %d)" % low
    if low in ERRORS:
        return ERRORS[low]
    if 0x31 <= low <= 0x39:
        return "self-test failed: " + OUTCOMES[low - 0x30]
    what = {0x50: "HP's firmware 1", 0x60: "HP's firmware 2", 0x70: "the boot menu's image"}.get(low & 0xf0)
    if what:
        return "%s refused: %s" % (what, KINDS.get(low & 0xf, "?"))
    return "unknown code"


def flags(w0):
    f = ["SCTLR at entry: MMU %s, D-cache %s, I-cache %s" % tuple("on" if w0 >> b & 1 else "off" for b in (8, 9, 10))]
    if w0 >> 11 & 1:
        f.append("GPR10 bit 30 at entry (the ROM's secondary boot came back)")
    if w0 >> 12 & 1:
        f.append("GPR10 bit 28 at entry (a boot-mode override: the USB loading mode's)")
    if w0 >> 13 & 1:
        f.append("the GPMI start-up ran (the ROM had left the NAND controller off)")
    if w0 >> 14 & 1:
        f.append("at entry the GPMI's clocks were on")
    if w0 >> 15 & 1:
        f.append("at entry the GPMI was in reset")
    return f


def record(v):
    if v == 0:
        return ["none (a power-on reset since, or no loader ran before)"]
    if v >> 28 != 0xA:
        return ["0x%08x: not a record" % v]
    step, choice, err, keys, fw = v & 0xff, v >> 8 & 0xf, v >> 12 & 0xff, v >> 20 & 0xf, v >> 24 & 3
    out = ["step %d, %s" % (step, STEPS.get(step, "?"))]
    if fw:
        out.append("the loader itself started HP's firmware %d" % fw)
    elif step == 10:
        out.append("HP was left to the ROM's secondary boot")
    what = "HP once: chosen in the boot menu before a reset (keys not read)" if choice == 0 and fw else CHOICES.get(choice, "?")
    out.append("choice %d, %s; keys down: %d%s" % (
        choice, what, keys, "; the key scan NEVER SETTLED (taken as no key)" if v >> 27 & 1 else ""))
    if step != 9:
        out.append("error 0x%02x, %s" % (err, error(err)))
    return out


# Short-descriptor fault status (DFSR/IFSR FS bits 10, 3..0; ARMv7-A ARM B4.1.52, Cortex-A7 TRM).
FAULT_STATUS = {0x01: "alignment fault", 0x02: "debug event", 0x03: "access flag fault (section)",
                0x04: "instruction cache maintenance fault", 0x05: "translation fault (section)",
                0x06: "access flag fault (page)", 0x07: "translation fault (page)",
                0x08: "synchronous external abort (the bus answered with an error)",
                0x09: "domain fault (section)", 0x0B: "domain fault (page)",
                0x0C: "external abort on a table walk (level 1)", 0x0D: "permission fault (section)",
                0x0E: "external abort on a table walk (level 2)", 0x0F: "permission fault (page)",
                0x16: "ASYNCHRONOUS external abort (imprecise: the address and return address are not the fault's)",
                0x18: "asynchronous parity error", 0x19: "synchronous parity error"}
MODES = {0x11: "FIQ", 0x12: "IRQ", 0x13: "SVC", 0x16: "monitor", 0x17: "abort", 0x1B: "undefined instruction",
         0x1F: "system"}
# Address ranges a fault address may fall in (the i.MX6ULL's; imx6ul.dtsi, U-Boot imx-regs.h).
REGIONS = [(0x0000_0000, 0x0001_7FFF, "the boot ROM"),
           (0x0090_0000, 0x0091_FFFF, "the on-chip RAM (the loader, its stack, the ROM's data)"),
           (0x0180_0000, 0x0180_3FFF, "NOTHING on the i.MX6ULL (U-Boot's GPU_ARB_BASE_ADDR of the 6SX: #96's wrong "
                                      "APBH-DMA address)"),
           (0x0180_4000, 0x0180_5FFF, "the APBH-DMA"), (0x0180_6000, 0x0180_7FFF, "the GPMI"),
           (0x0180_8000, 0x0180_9FFF, "the BCH engine"), (0x020B_8000, 0x020B_BFFF, "the KPP (keypad)"),
           (0x020C_4000, 0x020C_7FFF, "the CCM"), (0x020C_8000, 0x020C_8FFF, "the CCM analog (PLLs)"),
           (0x020D_8000, 0x020D_BFFF, "the SRC"), (0x020E_0000, 0x020E_3FFF, "the IOMUXC"),
           (0x8000_0000, 0x9FFF_FFFF, "DRAM")]


def region(a):
    return next((n for lo, hi, n in REGIONS if lo <= a <= hi), "no region known to this decoder")


def elf_symbol(path, addr):
    """The function (ELF32 little-endian symbol table) containing addr, or None."""
    import struct
    try:
        b = open(path, "rb").read()
    except OSError:
        return None
    if b[:4] != b"\x7fELF" or b[4] != 1:
        return None
    shoff, = struct.unpack_from("<I", b, 0x20)
    shentsize, shnum = struct.unpack_from("<HH", b, 0x2E)
    secs = [struct.unpack_from("<IIIIIIIIII", b, shoff + i * shentsize) for i in range(shnum)]
    best = None
    for sh in secs:
        if sh[1] != 2:  # SHT_SYMTAB
            continue
        strtab = secs[sh[6]]
        for k in range(sh[5] // 16):
            name, value, size, info = struct.unpack_from("<IIIB", b, sh[4] + 16 * k)
            if info & 0xF not in (0, 2) or not value <= addr < value + max(size, 1):
                continue
            o = strtab[4] + name
            best = (demangle(b[o:b.index(b"\0", o)].decode(errors="replace")), addr - value)
    return best


def demangle(n):
    """Rust's legacy symbols (_ZN4p1ld2hw10gpmi_start17h...E -> p1ld::hw::gpmi_start); others as they are."""
    m, parts, i = re.match(r"_ZN(.*)E$", n), [], 0
    while m and i < len(m.group(1)):
        k = re.match(r"\d+", m.group(1)[i:])
        if not k:
            return n
        i += len(k.group())
        parts.append(m.group(1)[i:i + int(k.group())])
        i += int(k.group())
    if parts and re.match(r"h[0-9a-f]{16}$", parts[-1]):
        parts.pop()
    return "::".join(parts) if parts else n


def exception(err, lr, far, elf=None):
    """Lines describing the RAM-test build's exception record (evidence::exception_word)."""
    mode, fsr, pabt = err >> 8 & 0x1F, err >> 16 & 0x1FFF, err >> 29 & 1
    out = []
    if mode == 0x17:
        fs = (fsr & 0xF) | (fsr >> 6 & 0x10)
        what = "prefetch abort (an instruction fetch)" if pabt else "data abort (a load or store)"
        out.append("exception:  %s, in abort mode (0x17)" % what)
        out.append("            %s 0x%03x: %s%s; ExT %d (%s)" % (
            "IFSR" if pabt else "DFSR", fsr, FAULT_STATUS.get(fs, "status 0x%02x" % fs),
            "" if pabt else (", on a WRITE" if fsr >> 11 & 1 else ", on a READ"), fsr >> 12 & 1,
            "AXI SLVERR: a device answered with an error" if fsr >> 12 & 1 else
            "AXI DECERR: no device at that address, or no AXI error type"))
        pc = lr - (4 if pabt else 8)
        if pabt:
            far = pc  # the fetch's address (IFAR is not recorded: the return address - 4)
        out.append("            fault address: 0x%08x (%s)" % (far, region(far)))
    else:
        out.append("exception:  %s (mode 0x%02x)" % (MODES.get(mode, "?"), mode))
        pc = lr - 4
    sym = elf_symbol(elf, pc) if elf else None
    out.append("            faulting instruction: 0x%08x (return address 0x%08x)%s" % (
        pc, lr, " = %s + 0x%x" % sym if sym else
        "; name it with --elf, the RAM-test ELF of the same commit (build-loader.sh --ramtest-out)"))
    return out


def decode(crumbs, elf=None):
    """Lines describing the six words (words 0..5)."""
    step, choice, err, keys, gpr10, prev = crumbs
    # The full evidence (word 1 the clocks, words 3/4 the GPMI's) only from the RAM-test build,
    # which marks that its start-up ran (word 0 bit 13).
    evidence = reader_failed(err) and step >> 13 & 1
    stalled = evidence and (0x31 <= (err & 0xff) <= 0x34 or (err & 0xff) == 0x39)
    out = ["last step:  %d, %s" % (step & 0xff, STEPS.get(step & 0xff, "?"))]
    out += ["            " + f for f in flags(step)]
    out.append("choice:     %d, %s" % (choice & 0xff, CHOICES.get(choice & 0xff, "?")))
    out.append("error:      0x%x, %s" % (err & 0xff, error(err)))
    if evidence:
        c = choice >> 8
        out.append("clocks:     ENFC (the GPMI's I/O clock): %s /%d /%d (wanted: PLL2 PFD2 396 MHz /3 /6 = 22 MHz); "
                   "CCGR4 gates 31..24 0x%02x (0xff: all on), per_bch %d; PLL2 PFD2 %s" % (
                       ENFC_SRC.get(c & 7, "?"), (c >> 3 & 7) + 1, (c >> 6 & 0x3f) + 1, c >> 12 & 0xff,
                       c >> 20 & 3, "GATED" if c >> 22 & 1 else "on"))
        if stalled:
            out.append("stopped:    the first read's DMA chain stopped at descriptor %d (%s)" % (
                err >> 12 & 0xfff, DESCS.get(err >> 12 & 0xfff, "?")))
            out.append("            GPMI_DEBUG2 0x%08x: main state %s, pin state %s, busy %d, UDMA state %d; BCH "
                       "handshake 0x%02x; RDN tap %d" % (
                           keys, MSM.get(keys >> 16 & 0xf, "?"), PSM.get(keys >> 20 & 7, "?"), keys >> 23 & 1,
                           keys >> 24 & 0xf, keys >> 8 & 0xff, keys & 0x3f))
            out.append("            GPMI_DEBUG3 0x%08x: APB word counter %d, device word counter %d" % (
                prev, prev >> 16, prev & 0xffff))
        elif 0x30 <= (err & 0xff) < 0x40:
            out.append("raw page:   bytes 0xFF: ~%d/8 of the page, bytes 0x00: ~%d/8" % (err >> 24 & 0xf, err >> 28 & 0xf))
            ivt = keys.to_bytes(4, "little")
            out.append("            where the IVT is: %s (an IVT header reads d1 00 20 41)" % " ".join("%02x" % b for b in ivt))
        out.append("GPMI:       CTRL0 31..24 0x%02x (SFTRST %d, CLKGATE %d, RUN %d), CTRL1 7..0 0x%02x; at the failure "
                   "STAT ready lines 0x%02x (chip 0: bit 0), STAT 7..0 0x%02x (PRESENT %d, FIFO_EMPTY %d)" % (
                       gpr10 & 0xff, gpr10 >> 7 & 1, gpr10 >> 6 & 1, gpr10 >> 5 & 1, gpr10 >> 8 & 0xff,
                       gpr10 >> 16 & 0xff, gpr10 >> 24, gpr10 >> 24 & 1, gpr10 >> 26 & 1))
    elif (err & 0xff) == 0x10 and (keys == CONFIG_MAGIC or prev):
        # The configuration block as found in memory (install-design §9.8; loaders from the swap
        # fix on: earlier ones leave the keys here).
        out.append("            keys down: %d" % (choice >> 8 & 0xf))
        out.append("config:     magic 0x%08x (%s), version %d (%s), stored checksum %s" % (
            keys, "right" if keys == CONFIG_MAGIC else "WRONG: not \"P1LD\"", gpr10,
            "right" if gpr10 == CONFIG_VERSION else "WRONG: this loader reads %d" % CONFIG_VERSION,
            "right" if prev == 0 else "WRONG (stored XOR computed 0x%08x)" % prev))
        if keys == CONFIG_MAGIC and gpr10 == CONFIG_VERSION and prev == 0:
            out.append("            the block is intact: a field check refused it, or the decoding code is not as built "
                       "(the marker swap, install-design §9.8)")
    elif prev >> 16 == TRAIL_SUMMARY:
        # A 2 + RESET start after a stall: the previous start's trail (trail::summary).
        out.append("            keys down: %d" % (choice >> 8 & 0xf))
        n = prev >> 12 & 0xf
        out.append("the previous start's trail (it never ended: a stall, then RESET): %s events recorded; "
                   "the page being read had given %d bytes" % ("15 or more" if n == 15 else n, prev & 0xfff))
        if n >= 1:
            out.append("            its LAST event: " + event(keys))
        if n >= 2:
            out.append("            the one before: " + event(gpr10))
        out.append("            (read-crumbs.sh --trail reads the whole trail, if the on-chip RAM kept it)")
    elif (err & 0xff) == 0xE0 and err >> 8 & 0x1f:
        out.append("            keys down: %d" % (choice >> 8 & 0xf))
        out += exception(err, keys, gpr10, elf)
    else:
        n, scans = choice >> 8 & 0xf, choice >> 12 & 0xf
        out.append("            keys down: %d; scans: %s; rows down in any scan: column 6 0x%02x, column 7 0x%02x" % (
            n, "never settled (taken as no key)" if scans == 15 else str(scans), choice >> 16 & 0xff, choice >> 24))
        out.append("keys:       0x%08x (matrix columns 4..7, a byte each, a bit per row down; 3 = 0x00400000, "
                   "2 = 0x40000000)" % keys)
        out.append("GPR10 then: 0x%08x (bit 28: a boot-mode override, the USB loading mode's; bit 30: the ROM's "
                   "secondary boot had come back)" % gpr10)
    if not stalled and not ((err & 0xff) == 0x10 and (keys == CONFIG_MAGIC or prev)) and prev >> 16 != TRAIL_SUMMARY:
        first = record(prev)
        out.append("previous:   " + first[0])
        out += ["            " + x for x in first[1:]]
    return out


# The trail (platform/g2-loader/src/trail.rs).
TRAIL = 0x0090F800
TRAIL_PREV = 0x0090F900
TRAIL_WORDS = 36
TRAIL_RING = 32
TRAIL_MAGIC = 0x52543150  # "P1TR"
TRAIL_SHOWN = 0x53543150  # "P1TS"
TRAIL_SUMMARY = 0x5452
PAGE_TAG = 0xA0000000
REG_NAMES = {0x01806000: "GPMI_CTRL0", 0x01806004: "GPMI_CTRL0_SET", 0x01806008: "GPMI_CTRL0_CLR",
             0x01806020: "GPMI_ECCCTRL", 0x01806024: "GPMI_ECCCTRL_SET", 0x01806028: "GPMI_ECCCTRL_CLR",
             0x01806060: "GPMI_CTRL1", 0x01806064: "GPMI_CTRL1_SET", 0x01806068: "GPMI_CTRL1_CLR",
             0x01806070: "GPMI_TIMING0", 0x01806080: "GPMI_TIMING1", 0x018060A0: "GPMI_DATA",
             0x018060B0: "GPMI_STAT", 0x018060E0: "GPMI_DEBUG2", 0x01804000: "APBH_CTRL0", 0x01804008: "APBH_CTRL0_CLR (channel 0's clock gate opened)",
             0x01804010: "APBH_CTRL1", 0x01804018: "APBH_CTRL1_CLR", 0x01804020: "APBH_CTRL2",
             0x01804028: "APBH_CTRL2_CLR", 0x01804030: "APBH_CHANNEL_CTRL", 0x01804034: "APBH_CHANNEL_CTRL_SET",
             0x01804100: "APBH_CH0_CURCMDAR", 0x01804110: "APBH_CH0_NXTCMDAR", 0x01804140: "APBH_CH0_SEMA",
             0x021B0000: "MMDC_MDCTL",
             0x020C402C: "CCM_CS2CDR", 0x020C4068: "CCM_CCGR0", 0x020C4078: "CCM_CCGR4"}
WHAT = {"GPMI_CTRL0": "a command started, or a wait for it to end",
        "GPMI_STAT": "a wait on the controller's status (FIFO room or data, the chip's ready line)",
        "GPMI_DATA": "the data register (a command/address byte written, or the page's data read)",
        "GPMI_CTRL1": "the controller's CTRL1 read (opening the reader)",
        "APBH_CTRL1": "waiting for the DMA chain of a page to complete",
        "APBH_CH0_SEMA": "starting the DMA chain of a page",
        "APBH_CHANNEL_CTRL": "waiting for DMA channel 0's reset to end"}


def event(v):
    """One trail event, named."""
    if v >> 16 == 0x5031:
        return "0x%08x step %d, %s" % (v, v & 0xff, STEPS.get(v & 0xff, "?"))
    if v >> 28 == 0xB:
        srsr = v & 0xffff
        why = ", ".join(n for b, n in ((0, "power-on/ipp"), (2, "CSU"), (3, "user (debug)"), (4, "WATCHDOG"),
                                       (5, "JTAG"), (6, "JTAG software"), (7, "watchdog 3"), (8, "tempsense"))
                        if srsr >> b & 1) or "none set"
        return ("0x%08x ENTRY: the ROM started the loader; SRC_SRSR 0x%04x (%s)%s%s%s" % (
            v, srsr, why, "; GPR10 bit 28 (boot-mode override) at entry" if v >> 16 & 1 else "",
            "; GPR10 bit 30 (persistent secondary boot) at entry" if v >> 17 & 1 else "",
            "; the DRAM controller already SET UP (a warm reset after Linux/HP)" if v >> 18 & 1 else ""))
    if v >> 28 == 0xC:
        # The boot menu's timing of a Pr1sme start (trail.rs: TIME_TAG, trail::time).
        kind, val = v >> 24 & 0xf, v & 0xFFFFFF
        what = {0: "the ARM clock: %d MHz" % val,
                1: "Pr1sme's load (every page read, decoded, copied, hashed): %d ms" % val,
                2: "  of which SHA-256: %d ms" % val,
                3: "the menu's start to the jump: %d ms" % val}.get(kind, "timing kind %d: %d" % (kind, val))
        return "0x%08x TIME %s" % (v, what)
    if v >> 28 == PAGE_TAG >> 28:
        p = v & 0x0FFFFFFF
        return "0x%08x reading NAND page %d (block %d, page %d of it)" % (v, p, p >> 6, p & 63)
    if v in REG_NAMES:
        n = REG_NAMES[v]
        return "0x%08x about to access %s%s" % (v, n, ": " + WHAT[n] if n in WHAT else "")
    if 0x021B0000 <= v <= 0x021B3FFF:
        return "0x%08x about to access the DRAM controller (MMDC: HP's DCD)" % v
    if 0x80000000 <= v <= 0x9FFFFFFF:
        return "0x%08x about to access DRAM (HP's DCD, or a page copied there, or the entry jumped to)" % v
    return "0x%08x about to access %s" % (v, region(v))


def trail_lines(words, at):
    """Lines describing one trail's 36 words found at `at`."""
    if any(w is None for w in words):
        return ["trail at 0x%08x: not all %d words read" % (at, TRAIL_WORDS)]
    magic, n, progress, seen = words[:4]
    if magic not in (TRAIL_MAGIC, TRAIL_SHOWN):
        return ["trail at 0x%08x: no trail (0x%08x: the on-chip RAM did not keep it, or no loader with a trail "
                "ran)" % (at, magic)]
    out = ["trail at 0x%08x%s: %d events, the page being read had given %d bytes of 2112%s" % (
        at, " (already shown once in the breadcrumb)" if magic == TRAIL_SHOWN else "", n, progress,
        "; the last %d:" % TRAIL_RING if n > TRAIL_RING else ":")]
    if seen:
        out.append("  (the last value a wait of the reader gave up on, or the DMA's CURCMDAR at a stop: 0x%08x)" % seen)
    for k in range(max(0, n - TRAIL_RING), n):
        out.append("  %s%s" % (event(words[4 + k % TRAIL_RING]), "   <- the LAST" if k == n - 1 else ""))
    return out


def trails(vals):
    out = []
    for at, what in ((TRAIL, "this start's"), (TRAIL_PREV, "the previous start's (copied at this start's entry)")):
        words = [vals.get(at + 4 * k) for k in range(TRAIL_WORDS)]
        if all(w is None for w in words):
            continue
        out.append("%s trail:" % what)
        out += ["  " + x for x in trail_lines(words, at)]
    return out


# The NAND reader's DMA chain (platform/g2-loader/src/gpmi.rs).
DESCS = {0: "READ0 and the five address bytes", 1: "READSTART", 2: "waiting for the chip's ready line",
         3: "the page's data", 4: "none of the chain's: it never started"}

# GPMI_DEBUG2's state machines (U-Boot arch/arm/include/asm/mach-imx/regs-gpmi.h).
MSM = {0: "IDLE", 1: "BYTCNT", 2: "WAITFE", 3: "WAITFR", 4: "DMAREQ", 5: "DMAACK", 6: "WAITFF", 7: "LDFIFO",
       8: "LDDMAR", 9: "RDCMP", 10: "DONE"}
PSM = {0: "IDLE", 1: "BYTCNT", 2: "ADDR", 3: "STALL", 4: "STROBE", 5: "ATARDY", 6: "DHOLD", 7: "DONE"}

# GPMI_CTRL1's bits (Linux gpmi-regs.h, U-Boot regs-gpmi.h; 25..31 from the i.MX6 reference
# manual's register description).
CTRL1_BITS = [(0, "GPMI_MODE (1: ATA)"), (1, "CAMERA_MODE"), (2, "ATA_IRQRDY_POLARITY (ready high)"),
              (3, "DEV_RESET (write-protect released)"), (7, "ABORT_WAIT_REQUEST"), (8, "BURST_EN"),
              (9, "TIMEOUT_IRQ"), (10, "DEV_IRQ"), (11, "DMA2ECC_MODE"), (16, "HALF_PERIOD"), (17, "DLL_ENABLE"),
              (18, "BCH_MODE"), (19, "GANGED_RDYBUSY"), (20, "TIMEOUT_IRQ_EN"), (21, "TEST_TRIGGER"),
              (24, "DECOUPLE_CS"), (25, "SSYNCMODE"), (26, "UPDATE_CS"), (27, "GPMI_CLK_DIV2_EN"),
              (28, "TOGGLE_MODE"), (29, "WRITE_CLK_STOP"), (30, "SSYNC_CLK_STOP"), (31, "DEV_CLK_STOP")]
ENFC_MHZ = {0: 352.0, 1: 528.0, 2: 480.0, 3: 396.0, 4: 454.7}
GATED = 0xDEADDEAD


def enfc(cs2cdr):
    sel, pred, podf = cs2cdr >> 15 & 7, (cs2cdr >> 18 & 7) + 1, (cs2cdr >> 21 & 0x3f) + 1
    src = ENFC_SRC.get(sel, "no source (%d: 'dummy' in Linux clk-imx6ul.c)" % sel)
    mhz = ENFC_MHZ[sel] / pred / podf if sel in ENFC_MHZ else None
    return src, pred, podf, mhz


def facts(words):
    """Lines describing 4 + RESET's six words (evidence.rs, regs::GPMI_FACTS)."""
    ctrl0, ctrl1, t0, t1, apbh, cs2cdr = words
    src, pred, podf, mhz = enfc(cs2cdr)
    out = ["CCM_CS2CDR 0x%08x: ENFC (the GPMI's I/O clock) = %s /%d /%d%s" % (
        cs2cdr, src, pred, podf, " = %.1f MHz (nominal source frequency)" % mhz if mhz else "")]
    if words[:5] == [GATED] * 5:
        out.append("GPMI and APBH: NOT READ: their clocks were off (CCGR4 CG12..15 or CCGR0 CG2): the ROM did not "
                   "leave the NAND controller running")
        return out
    out.append("GPMI_CTRL0 0x%08x: SFTRST %d, CLKGATE %d, RUN %d, LOCK_CS %d, command mode %d (%s), %s-bit, CS %d, "
               "address %d (%s), address increment %d, XFER_COUNT %d" % (
                   ctrl0, ctrl0 >> 31, ctrl0 >> 30 & 1, ctrl0 >> 29 & 1, ctrl0 >> 27 & 1, ctrl0 >> 24 & 3,
                   ("write", "read", "read and compare", "wait for ready")[ctrl0 >> 24 & 3],
                   "8" if ctrl0 >> 23 & 1 else "16", ctrl0 >> 20 & 7, ctrl0 >> 17 & 7,
                   {0: "data", 1: "CLE", 2: "ALE"}.get(ctrl0 >> 17 & 7, "?"), ctrl0 >> 16 & 1, ctrl0 & 0xffff))
    on = [n for b, n in CTRL1_BITS if ctrl1 >> b & 1]
    out.append("GPMI_CTRL1 0x%08x: %s; RDN_DELAY %d, WRN_DLY_SEL %d, ABORT_WAIT_FOR_READY_CHANNEL %d" % (
        ctrl1, ", ".join(on) or "no flag set", ctrl1 >> 12 & 0xf, ctrl1 >> 22 & 3, ctrl1 >> 4 & 7))
    ns = (lambda c: " (%d ns)" % round(c * 1000 / mhz)) if mhz else (lambda c: "")
    out.append("GPMI_TIMING0 0x%08x: address setup %d%s, data hold %d%s, data setup %d%s cycles" % (
        t0, t0 >> 16 & 0xff, ns(t0 >> 16 & 0xff), t0 >> 8 & 0xff, ns(t0 >> 8 & 0xff), t0 & 0xff, ns(t0 & 0xff)))
    out.append("GPMI_TIMING1 0x%08x: busy timeout %d x 4096 cycles" % (t1, t1 >> 16))
    out.append("APBH_CTRL0 0x%08x: SFTRST %d, CLKGATE %d, APB_BURST8_EN %d, APB_BURST_EN %d, channel resets 0x%02x, "
               "channel clock gates 0x%04x" % (apbh, apbh >> 31, apbh >> 30 & 1, apbh >> 29 & 1, apbh >> 28 & 1,
                                               apbh >> 16 & 0xff, apbh & 0xffff))
    out.append("")
    out.append("To use them in the RAM-test build, set in platform/g2-loader/src/regs.rs:")
    out.append("  pub const ROM_GPMI_CTRL1: Option<u32> = Some(0x%08x);" % ctrl1)
    out.append("  pub const ROM_GPMI_TIMING0: Option<u32> = Some(0x%08x);" % t0)
    out.append("  pub const ROM_GPMI_TIMING1: Option<u32> = Some(0x%08x);" % t1)
    out.append("  pub const ROM_CS2CDR: Option<u32> = Some(0x%08x);" % cs2cdr)
    out.append("then rebuild and RAM-test (try-loader.sh); see docs/GUIDE.md, \"The GPMI facts\".")
    return out


# (words, expected substrings): the values platform/g2-loader/src/evidence.rs's test packs.
EXAMPLES = [
    ([0x5031_1003, 0x3_1103, 0x100, 0x0040_0000, 0x1000_0000, 0xa010_0303],
     ["last step:  3,", "GPR10 bit 28 at entry", "choice:     3,", "keys down: 1", "proven (block 0)", "previous:   step 3"]),
    ([0x5031_2005, (0x3f_f147 << 8) | 1, 0x35 | 2 << 8, 0x4120_00D1, 0x0501_0c00, 0xa100_0109],
     ["error:      0x35", "PLL2 PFD2 396 MHz /3 /6", "gates 31..24 0xff", "d1 00 20 41",
      "STAT ready lines 0x01", "itself started HP's firmware 1"]),
    ([0x5031_0003, 0x1, 0x26, 0, 0, 0xa920_0109], ["PLL2 not locked", "keys down: 2", "NEVER SETTLED"]),
    ([0x5031_0003, 0x1001, 0xe0, 0, 0, 0xa00e_010a], ["CPU exception", "previous:   step 10"]),
    # The RAM-test build, a read stopped in the controller (evidence::stall_word): 4 bytes got.
    ([0x5031_2003, (0x3f_f147 << 8) | 1, 0x4133, 0x0023_0000, 0x0501_2100, 0x0000_0001],
     ["descriptor 4 (none of the chain's", "main state WAITFR", "pin state ADDR", "device word counter 1"]),
    ([0x5031_0012, 0x8 | 1 << 8 | 3 << 12, 0x101, 1, 0, 0], ["last step:  18", "jump NOT taken", "dry run of HP's start (5)"]),
    # A refused configuration block (install-design §9.8): intact in memory, then a wrong checksum.
    ([0x5031_0003, 0x1_3104, 0x10, 0x444C_3150, 2, 0], ["config:     magic 0x444c3150 (right), version 2 (right)",
                                                        "the block is intact"]),
    ([0x5031_0003, 0x1_3104, 0x10, 0x444C_3150, 2, 0x40], ["stored checksum WRONG"]),
    # The RAM-test build's exception record (evidence::exception_word): RAM test 3's kind of fault,
    # a write to #96's APBH-DMA address; a prefetch abort; an undefined instruction.
    ([0x5031_3003, 0x3001, 0x0808_17e0, 0x0090_8248, 0x0180_0008, 0],
     ["CPU exception", "data abort", "synchronous external abort", "on a WRITE", "AXI DECERR",
      "fault address: 0x01800008 (NOTHING on the i.MX6ULL", "faulting instruction: 0x00908240"]),
    ([0x5031_0003, 0x1, 0x200d_17e0, 0x0091_0004, 0x0091_0000, 0],
     ["prefetch abort", "IFSR 0x00d: permission fault (section)", "faulting instruction: 0x00910000"]),
    ([0x5031_0003, 0x1, 0x1be0, 0x0090_7604, 0, 0], ["undefined instruction (mode 0x1b)", "0x00907600"]),
    # 2 + RESET after a stall (trail.rs's test: trail::summary): the last two events, 6, 528 bytes.
    ([0x5031_0003, 0x1103, 0, 0x0180_60a0, 0x0180_60b0, 0x5452_6210],
     ["the previous start's trail", "6 events", "given 528 bytes", "LAST event: 0x018060a0 about to access GPMI_DATA",
      "the one before: 0x018060b0 about to access GPMI_STAT"]),
    # The reader's new outcome and --hp-start rom's came-back code.
    ([0x5031_0003, 0x1, 0x39, 0, 0, 0], ["APBH-DMA reported an ERROR"]),
    ([0x5031_0003, 0x1, 0x13, 0, 0, 0], ["secondary boot came back"]),
]
# A trail (trail.rs's test): decoded as.
TRAIL_EXAMPLE = ([TRAIL_MAGIC, 7, 528, 0x0180_6000] + [0xB004_0011, 0x5031_0001, 0x5031_0002, 0xA000_0301, 0x0180_6000, 0x0180_60b0,
                                                         0x0180_60a0] + [0] * 25,
                 ["ENTRY: the ROM started the loader; SRC_SRSR 0x0011 (power-on/ipp, WATCHDOG); the DRAM controller "
                  "already SET UP", "gave up on, or the DMA's CURCMDAR at a stop: 0x01806000", "7 events", "528 bytes", "step 1, started", "reading NAND page 769 (block 12, page 1",
                  "0x018060a0 about to access GPMI_DATA: the data register", "<- the LAST"])
DEMANGLED = [("_ZN4p1ld2hw10gpmi_start17h57eedd607d090076E", "p1ld::hw::gpmi_start"), ("loader_main", "loader_main")]
# 4 + RESET (evidence.rs's test and QEMU's): decoded as.
FACT_EXAMPLES = [
    ([0x2080_0840, 0x010c_0004, 0x0001_0203, 0x0500_0000, 0x3000_0001, 0x00a9_b6c1],
     ["PLL2 PFD2 396 MHz /3 /6 = 22.0 MHz", "RUN 1", "8-bit", "XFER_COUNT 2112", "BCH_MODE", "DECOUPLE_CS",
      "data setup 3 (136 ns)", "busy timeout 1280", "APB_BURST_EN 1", "ROM_GPMI_CTRL1: Option<u32> = Some(0x010c0004)"]),
    ([GATED] * 5 + [0x0007_36c1], ["NOT READ", "no source (6"]),
]


SWAP_ADDRS = [0x009077C8 + 2048 * k for k in range(9)]


def swap_check(vals, image=None):
    """Lines on the 9 words at the marker swap's position (install-design §9.8)."""
    words = [vals.get(a) for a in SWAP_ADDRS]
    if None in words:
        return ["swap check: not all 9 words read"]
    out = ["swap position (0x009077C8 + 2048*k), as the ROM's NAND boot left the on-chip RAM:"]
    want = None
    if image:
        img = open(image, "rb").read()
        want = [int.from_bytes(img[a - 0x00907000:a - 0x00907000 + 4], "little") for a in SWAP_ADDRS]
    sig = 0
    same = 0
    for k, w in enumerate(words):
        no_swap = (w & 0xF0) == 0xF0 and (w & 0x0F00) == 0x0F00
        sig += no_swap
        line = "  page %d: 0x%08x" % (k, w)
        if want:
            m = 0x0FF0
            line += "  image 0x%08x%s" % (want[k], ", the same" if w == want[k] else
                                         (", differs only in bits 4..11 (the swap position), all set"
                                          if (w & ~m) == (want[k] & ~m) and (w & m) == m else ", differs ELSEWHERE"))
            same += w == want[k]
        out.append(line)
    if want and same == 9:
        out.append("verdict: the bytes are the image's: the ROM swapped the marker byte back (or a loader with the "
                   "write-back ran: then this says nothing)")
    elif want and all((w & ~0x0FF0) == (x & ~0x0FF0) and (w & 0x0FF0) == 0x0FF0 for w, x in zip(words, want)):
        out.append("verdict: the ROM does NOT swap the marker byte back: at every page the 8 bits are the spare "
                   "area's 0xFF (install-design §9.8, confirmed)")
    elif sig == 9 and not want:
        out.append("verdict: at every page bits 4..11 are all set: the ROM most likely does NOT swap the marker byte "
                   "back (give --image loader.img to compare)")
    else:
        out.append("verdict: inconclusive (the on-chip RAM may not have kept the image across the reset)")
    return out


def self_test():
    ok = True
    for (words, want), fn in [(e, decode) for e in EXAMPLES] + [(e, facts) for e in FACT_EXAMPLES]:
        text = "\n".join(fn(words))
        for w in want:
            if w not in text:
                print("crumbs.py self-test: %r not in:\n%s" % (w, text))
                ok = False
    text = "\n".join(trail_lines(TRAIL_EXAMPLE[0], TRAIL))
    for w in TRAIL_EXAMPLE[1]:
        if w not in text:
            print("crumbs.py self-test: %r not in:\n%s" % (w, text))
            ok = False
    for v, want in [(0xC100_09C4, "load (every page read, decoded, copied, hashed): 2500 ms"),
                    (0xC000_018C, "the ARM clock: 396 MHz"), (0xC200_0064, "of which SHA-256: 100 ms")]:
        if want not in event(v):
            print("crumbs.py self-test: event(0x%08x) = %r" % (v, event(v)))
            ok = False
    for n, want in DEMANGLED:
        if demangle(n) != want:
            print("crumbs.py self-test: demangle(%r) = %r" % (n, demangle(n)))
            ok = False
    print("crumbs.py self-test: %s" % ("ok" if ok else "FAILED"))
    return 0 if ok else 1


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    args = sys.argv[1:]
    elf = None
    swap = None
    while args[:1] in (["--elf"], ["--swap-check"]):
        if args[0] == "--elf":
            elf = args[1]
        else:
            swap = args[1]
        args = args[2:]
    if args[:1] == ["--trail-file"]:
        import struct
        b = open(args[1], "rb").read()
        vals = {}
        for k in range(len(b) // 4):
            vals[TRAIL + 4 * k] = struct.unpack_from("<I", b, 4 * k)[0]
        for line in trails(vals):
            print(line)
        return 0
    if args[:1] == ["--words"]:
        words = [int(w, 0) for w in args[1:7]]
        for line in decode(words, elf):
            print(line)
        return 0
    want_facts = args[0] == "--gpmi-facts"
    text = open(args[-1], errors="replace").read()
    vals = {}
    for m in re.finditer(r"Value of address 0x([0-9A-Fa-f]{8}): 0x([0-9A-Fa-f]{8})", text):
        vals[int(m.group(1), 16)] = int(m.group(2), 16)
    if not vals:
        print("no register readings in uuu's output (see above)")
        return 1
    for a in sorted(vals):
        if not TRAIL <= a < TRAIL_PREV + 4 * TRAIL_WORDS:
            print("  %-44s 0x%08x" % (NAMES.get(a, "0x%08x" % a), vals[a]))
    tl = trails(vals)
    if tl:
        print()
        for line in tl:
            print("  " + line)
    if swap:
        print()
        for line in swap_check(vals, None if swap == "-" else swap):
            print("  " + line)
    crumbs = [vals.get(GPR3 + 4 * i, 0) for i in range(6)]
    if want_facts:
        if crumbs[0] >> 16 == 0x5031:
            print("\nSRC_GPR3 has the breadcrumb's \"P1\" mark: these are not the GPMI facts (4 was not seen at")
            print("RESET?). Decoded as a breadcrumb instead (without --gpmi-facts).")
            return 1
        if not any(crumbs):
            print("\nSRC_GPR3..8 are all zero: no facts (a power-on reset since, or the loader did not run).")
            return 3
        print("\nThe ROM's GPMI set-up, as the loader found it (4 + RESET):")
        for line in facts(crumbs):
            print("  " + line)
        return 0
    if not any(crumbs):
        print("\nSRC_GPR3..8 are all zero: the RESET that brought the ROM up was a power-on reset (it clears")
        print("them; hardware fact H1: then RESET cannot keep a breadcrumb), or no loader ran since power-on.")
        return 3
    print("\nThe loader's breadcrumb:")
    if crumbs[0] >> 16 != 0x5031:
        print("  SRC_GPR3 = 0x%08x has no \"P1\" mark: not a breadcrumb of this loader" % crumbs[0])
        print("  previous:   " + "; ".join(record(crumbs[5])))
        return 1
    for line in decode(crumbs, elf):
        print("  " + line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
