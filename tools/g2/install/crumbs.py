#!/usr/bin/env python3
# Decode the loader's breadcrumb (SRC_GPR3..GPR8, platform/g2-loader/firmware/src/hw.rs `crumb`)
# from uuu's output of `SDP: rdmem` (lines "Value of address 0x020D8028: 0x50310003"), as
# read-crumbs.sh and try-loader.sh read it over USB from the ROM's serial downloader. Only parses
# text: touches no device.
#
#   python3 -I tools/g2/install/crumbs.py UUU_OUTPUT_FILE
#
# Exit status: 0 a breadcrumb was found and decoded; 3 the registers read all zero (the RESET that
# brought up the ROM was a power-on reset, which clears them, or no loader ran); 1 no readings.
import re
import sys

GPR3 = 0x020D8028
NAMES = {
    0x020D8028: "SRC_GPR3 (step)",
    0x020D802C: "SRC_GPR4 (choice)",
    0x020D8030: "SRC_GPR5 (error / self-test)",
    0x020D8034: "SRC_GPR6 (keys, columns 4..7)",
    0x020D8038: "SRC_GPR7 (SRC_GPR10 at the loader's start)",
    0x020D803C: "SRC_GPR8 (SCTLR at the loader's start)",
    0x020D8040: "SRC_GPR9 (now)",
    0x020D8044: "SRC_GPR10 (now)",
    0x020D8008: "SRC_SRSR (reset status now)",
    0x020D801C: "SRC_SBMR2 (boot mode now)",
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
    9: "jumped to HP (cleared at once: not seen after a good start)",
    10: "the ROM's secondary boot asked (HP through the ROM)",
    11: "CPU exception",
    12: "boot menu asked (loading its image)",
    13: "HP once (from the menu, or after its reset)",
    14: "menu: power off asked",
    15: "boot menu image loaded, started",
    16: "boot menu running",
    17: "boot menu shown",
}
CHOICES = {0: "(none yet)", 1: "HP (no key)", 2: "HP once 1 is up", 3: "USB loading mode (2)",
           4: "boot menu (3)", 6: "boot menu (--menu-on-reset)"}
ERRORS = {0: "none", 0x10: "configuration block refused", 0x11: "no boot menu image installed",
          0x12: "RAM test: no menu image in the NAND", 0x20: "NAND controller not usable",
          0x21: "no reader for this page layout", 0x30: "self-test failed (the NAND reader is not trusted)",
          0x40: "DBBT refused", 0xE0: "CPU exception (first stage)", 0xE1: "CPU exception (boot menu)",
          0xEE: "panic (first stage)", 0xEF: "panic (boot menu)"}
KINDS = {1: "read", 2: "uncorrectable page", 3: "DBBT", 4: "out of range", 5: "image headers", 6: "DCD",
         7: "not the menu image the configuration names"}


def error(v):
    if v >= 0x100:
        return "none since the self-test: the loader's pages found in block %d" % (v & 0xff)
    if v in ERRORS:
        return ERRORS[v]
    what = {0x50: "HP's firmware 1", 0x60: "HP's firmware 2", 0x70: "the boot menu's image"}.get(v & 0xf0)
    if what:
        return "%s refused: %s" % (what, KINDS.get(v & 0xf, "?"))
    return "unknown code"


def main():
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
        print("them; hardware fact H1: then RESET cannot keep a breadcrumb), or no loader ran since power-on,")
        print("or the loader jumped to HP (it clears them first).")
        return 3
    step, choice, err, keys, gpr10, sctlr = crumbs
    print("\nThe loader's breadcrumb:")
    if step >> 16 != 0x5031:
        print("  SRC_GPR3 = 0x%08x has no \"P1\" mark: not a breadcrumb of this loader" % step)
        return 1
    print("  last step:  %d, %s" % (step & 0xff, STEPS.get(step & 0xff, "?")))
    print("  choice:     %d, %s" % (choice, CHOICES.get(choice, "?")))
    print("  error:      0x%x, %s" % (err, error(err)))
    print("  keys:       0x%08x (matrix columns 4..7, a bit per row down)" % keys)
    print("  GPR10 then: 0x%08x (bit 30: the ROM's secondary boot had come back)" % gpr10)
    print("  SCTLR then: 0x%08x (the ROM's: MMU %s, data cache %s, instruction cache %s)" % (
        sctlr, "on" if sctlr & 1 else "off", "on" if sctlr & 4 else "off", "on" if sctlr & 0x1000 else "off"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
