#!/usr/bin/env python3
# Decode the loader's breadcrumb (SRC_GPR3..GPR8, platform/g2-loader/firmware/src/hw.rs `crumb`,
# the words and evidence bits of platform/g2-loader/src/evidence.rs, which this mirrors) from uuu's
# output of `SDP: rdmem` (lines "Value of address 0x020D8028: 0x50310003"), as read-crumbs.sh and
# try-loader.sh read it over USB from the ROM's serial downloader. Only parses text: touches no
# device.
#
#   python3 -I tools/g2/install/crumbs.py UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --gpmi-facts UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --swap-check LOADER_IMG|- UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --self-test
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
}
CHOICES = {0: "(none yet)", 1: "HP (no key, or not exactly one of 1..5)", 2: "HP once 1 is up",
           3: "USB loading mode (2)", 4: "boot menu (3)", 6: "boot menu (--menu-on-reset)",
           7: "the GPMI facts (4)", 8: "dry run of HP's start (5)"}
ERRORS = {0: "none", 0x10: "configuration block refused", 0x11: "no boot menu image installed",
          0x12: "RAM test: no menu image in the NAND",
          0x20: "NAND controller not running (the ROM left it off; the production build has no start-up)",
          0x21: "no reader for this page layout",
          0x22: "GPMI start-up: the controller's SFTRST never cleared",
          0x23: "GPMI start-up: CLKGATE never set on reset (the GPMI's clock does not run)",
          0x24: "GPMI start-up: the controller never came out of reset",
          0x25: "GPMI start-up: the BCH engine's reset failed",
          0x26: "GPMI start-up: PLL2 not locked or its PFD2 gated (the ENFC clock's source); nothing written",
          0x27: "GPMI start-up: done, but the ENFC clock did not read back or the GPMI is not running",
          0x28: "GPMI busy before the first read",
          0x29: "GPMI start-up: the APBH-DMA's block reset failed",
          0x30: "self-test failed (the NAND reader is not trusted)",
          0x40: "DBBT refused", 0xE0: "CPU exception (first stage)", 0xE1: "CPU exception (boot menu)",
          0xEE: "panic (first stage)", 0xEF: "panic (boot menu)"}
# boot::outcome
OUTCOMES = {0: "not tried", 1: "the controller stayed busy at a command/address cycle (its clock or reset)",
            2: "the chip never said ready after READSTART (ready line, or the chip)",
            3: "no data came (the data FIFO stayed empty)", 4: "the controller stayed busy after the data",
            5: "read, but does not decode (wrong bytes or layout)",
            6: "read: all ones (erased, or a bus that reads nothing)",
            7: "decodes, but not the page expected (not the loader's own; no IVT in HP's)",
            8: "outside the chip"}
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
    if 0x31 <= low <= 0x38:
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


def decode(crumbs):
    """Lines describing the six words (words 0..5)."""
    step, choice, err, keys, gpr10, prev = crumbs
    # The full evidence (word 1 the clocks, words 3/4 the GPMI's) only from the RAM-test build,
    # which marks that its start-up ran (word 0 bit 13).
    evidence = reader_failed(err) and step >> 13 & 1
    stalled = evidence and 0x31 <= (err & 0xff) <= 0x34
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
            out.append("            with one byte per data read: %s" % OUTCOMES.get(err >> 8 & 0xf, "?"))
            out.append("stopped:    the first read stopped in the controller after %d bytes of the page's 2112%s" % (
                err >> 12 & 0xfff, " (only 'no data' counts them)" if (err & 0xff) != 0x33 else ""))
            out.append("            GPMI_DEBUG2 0x%08x: main state %s, pin state %s, busy %d, UDMA state %d; BCH "
                       "handshake 0x%02x; RDN tap %d" % (
                           keys, MSM.get(keys >> 16 & 0xf, "?"), PSM.get(keys >> 20 & 7, "?"), keys >> 23 & 1,
                           keys >> 24 & 0xf, keys >> 8 & 0xff, keys & 0x3f))
            out.append("            GPMI_DEBUG3 0x%08x: APB word counter %d, device word counter %d" % (
                prev, prev >> 16, prev & 0xffff))
        elif 0x30 <= (err & 0xff) < 0x40:
            out.append("            with one byte per data read: %s" % OUTCOMES.get(err >> 8 & 0xf, "?"))
            sv = err >> 12 & 0xfff
            out.append("raw page:   BCH blocks %s; bits it would correct: %d" % (
                ", ".join(CHUNK[sv >> 2 * k & 3] for k in range(4)), sv >> 8 & 0xf))
            out.append("            bytes 0xFF: ~%d/8 of the page, bytes 0x00: ~%d/8" % (err >> 24 & 0xf, err >> 28 & 0xf))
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
    else:
        n, scans = choice >> 8 & 0xf, choice >> 12 & 0xf
        out.append("            keys down: %d; scans: %s; rows down in any scan: column 6 0x%02x, column 7 0x%02x" % (
            n, "never settled (taken as no key)" if scans == 15 else str(scans), choice >> 16 & 0xff, choice >> 24))
        out.append("keys:       0x%08x (matrix columns 4..7, a byte each, a bit per row down; 3 = 0x00400000, "
                   "2 = 0x40000000)" % keys)
        out.append("GPR10 then: 0x%08x (bit 28: a boot-mode override, the USB loading mode's; bit 30: the ROM's "
                   "secondary boot had come back)" % gpr10)
    if not stalled and not ((err & 0xff) == 0x10 and (keys == CONFIG_MAGIC or prev)):
        first = record(prev)
        out.append("previous:   " + first[0])
        out += ["            " + x for x in first[1:]]
    return out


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
     ["error:      0x35", "PLL2 PFD2 396 MHz /3 /6", "gates 31..24 0xff", "never said ready", "d1 00 20 41",
      "STAT ready lines 0x01", "itself started HP's firmware 1"]),
    ([0x5031_0003, 0x1, 0x26, 0, 0, 0xa920_0109], ["PLL2 not locked", "keys down: 2", "NEVER SETTLED"]),
    ([0x5031_0003, 0x1001, 0xe0, 0, 0, 0xa00e_010a], ["CPU exception", "previous:   step 10"]),
    # The RAM-test build, a read stopped in the controller (evidence::stall_word): 4 bytes got.
    ([0x5031_2003, (0x3f_f147 << 8) | 1, 0x4133, 0x0023_0000, 0x0501_2100, 0x0000_0001],
     ["after 4 bytes", "main state WAITFR", "pin state ADDR", "device word counter 1", "busy at a command"]),
    ([0x5031_0012, 0x8 | 1 << 8 | 3 << 12, 0x101, 1, 0, 0], ["last step:  18", "jump NOT taken", "dry run of HP's start (5)"]),
    # A refused configuration block (install-design §9.8): intact in memory, then a wrong checksum.
    ([0x5031_0003, 0x1_3104, 0x10, 0x444C_3150, 2, 0], ["config:     magic 0x444c3150 (right), version 2 (right)",
                                                        "the block is intact"]),
    ([0x5031_0003, 0x1_3104, 0x10, 0x444C_3150, 2, 0x40], ["stored checksum WRONG"]),
]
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
    print("crumbs.py self-test: %s" % ("ok" if ok else "FAILED"))
    return 0 if ok else 1


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    args = sys.argv[1:]
    swap = None
    if args[:1] == ["--swap-check"]:
        swap, args = args[1], args[2:]
    want_facts = args[0] == "--gpmi-facts"
    text = open(args[-1], errors="replace").read()
    vals = {}
    for m in re.finditer(r"Value of address 0x([0-9A-Fa-f]{8}): 0x([0-9A-Fa-f]{8})", text):
        vals[int(m.group(1), 16)] = int(m.group(2), 16)
    if not vals:
        print("no register readings in uuu's output (see above)")
        return 1
    for a in sorted(vals):
        print("  %-44s 0x%08x" % (NAMES.get(a, "0x%08x" % a), vals[a]))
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
    for line in decode(crumbs):
        print("  " + line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
