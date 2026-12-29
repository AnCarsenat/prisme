#!/usr/bin/env python3
# Decode the loader's breadcrumb (SRC_GPR3..GPR8, platform/g2-loader/firmware/src/hw.rs `crumb`,
# the words and evidence bits of platform/g2-loader/src/evidence.rs, which this mirrors) from uuu's
# output of `SDP: rdmem` (lines "Value of address 0x020D8028: 0x50310003"), as read-crumbs.sh and
# try-loader.sh read it over USB from the ROM's serial downloader. Only parses text: touches no
# device.
#
#   python3 -I tools/g2/install/crumbs.py UUU_OUTPUT_FILE
#   python3 -I tools/g2/install/crumbs.py --self-test
#
# Exit status: 0 a breadcrumb was found and decoded; 3 the registers read all zero (the RESET that
# brought up the ROM was a power-on reset, which clears them, or no loader ran); 1 no readings.
# --self-test decodes the examples platform/g2-loader/src/evidence.rs's test packs (exit 0 if all
# read back as packed).
import re
import sys

GPR3 = 0x020D8028
NAMES = {
    0x020D8028: "SRC_GPR3 (step, flags)",
    0x020D802C: "SRC_GPR4 (choice, keys / clocks)",
    0x020D8030: "SRC_GPR5 (error / self-test)",
    0x020D8034: "SRC_GPR6 (keys / IVT bytes)",
    0x020D8038: "SRC_GPR7 (GPR10 at entry / GPMI)",
    0x020D803C: "SRC_GPR8 (the previous start)",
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
}
CHOICES = {0: "(none yet)", 1: "HP (no key, or not exactly one of 1/2/3)", 2: "HP once 1 is up",
           3: "USB loading mode (2)", 4: "boot menu (3)", 6: "boot menu (--menu-on-reset)"}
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
    out = ["last step:  %d, %s" % (step & 0xff, STEPS.get(step & 0xff, "?"))]
    out += ["            " + f for f in flags(step)]
    out.append("choice:     %d, %s" % (choice & 0xff, CHOICES.get(choice & 0xff, "?")))
    out.append("error:      0x%x, %s" % (err & 0xff, error(err)))
    if reader_failed(err):
        c = choice >> 8
        out.append("clocks:     ENFC (the GPMI's I/O clock): %s /%d /%d (wanted: PLL2 PFD2 396 MHz /3 /6 = 22 MHz); "
                   "CCGR4 gates 31..24 0x%02x (0xff: all on), per_bch %d; PLL2 PFD2 %s" % (
                       ENFC_SRC.get(c & 7, "?"), (c >> 3 & 7) + 1, (c >> 6 & 0x3f) + 1, c >> 12 & 0xff,
                       c >> 20 & 3, "GATED" if c >> 22 & 1 else "on"))
        if 0x30 <= (err & 0xff) < 0x40:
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
    else:
        n, scans = choice >> 8 & 0xf, choice >> 12 & 0xf
        out.append("            keys down: %d; scans: %s; rows down in any scan: column 6 0x%02x, column 7 0x%02x" % (
            n, "never settled (taken as no key)" if scans == 15 else str(scans), choice >> 16 & 0xff, choice >> 24))
        out.append("keys:       0x%08x (matrix columns 4..7, a byte each, a bit per row down; 3 = 0x00400000, "
                   "2 = 0x40000000)" % keys)
        out.append("GPR10 then: 0x%08x (bit 28: a boot-mode override, the USB loading mode's; bit 30: the ROM's "
                   "secondary boot had come back)" % gpr10)
    first = record(prev)
    out.append("previous:   " + first[0])
    out += ["            " + x for x in first[1:]]
    return out


# (words, expected substrings): the values platform/g2-loader/src/evidence.rs's test packs.
EXAMPLES = [
    ([0x5031_1003, 0x3_1103, 0x100, 0x0040_0000, 0x1000_0000, 0xa010_0303],
     ["last step:  3,", "GPR10 bit 28 at entry", "choice:     3,", "keys down: 1", "proven (block 0)", "previous:   step 3"]),
    ([0x5031_0005, (0x3f_f147 << 8) | 1, 0x31 | 2 << 8, 0x4120_00D1, 0x0501_0c00, 0xa100_0109],
     ["error:      0x31", "PLL2 PFD2 396 MHz /3 /6", "gates 31..24 0xff", "never said ready", "d1 00 20 41",
      "STAT ready lines 0x01", "itself started HP's firmware 1"]),
    ([0x5031_0003, 0x1, 0x26, 0, 0, 0xa920_0109], ["PLL2 not locked", "keys down: 2", "NEVER SETTLED"]),
    ([0x5031_0003, 0x1001, 0xe0, 0, 0, 0xa00e_010a], ["CPU exception", "previous:   step 10"]),
]


def self_test():
    ok = True
    for words, want in EXAMPLES:
        text = "\n".join(decode(words))
        for w in want:
            if w not in text:
                print("crumbs.py self-test: %r not in:\n%s" % (w, text))
                ok = False
    print("crumbs.py self-test: %s" % ("ok" if ok else "FAILED"))
    return 0 if ok else 1


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    text = open(sys.argv[1], errors="replace").read()
    vals = {}
    for m in re.finditer(r"Value of address 0x([0-9A-Fa-f]{8}): 0x([0-9A-Fa-f]{8})", text):
        vals[int(m.group(1), 16)] = int(m.group(2), 16)
    if not vals:
        print("no register readings in uuu's output (see above)")
        return 1
    for a in sorted(vals):
        print("  %-44s 0x%08x" % (NAMES.get(a, "0x%08x" % a), vals[a]))
    crumbs = [vals.get(GPR3 + 4 * i, 0) for i in range(6)]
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
