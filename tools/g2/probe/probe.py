#!/usr/bin/env python3
# The SDP register probe: debug the G2's NAND read (the GPMI's programmed I/O, install-design
# §9.5/§9.9, error 0x33 "no data came") from the PC, while the calculator sits in the i.MX ROM's
# USB loading mode (Serial Download, USB 15a2:0080), with no loader involved. Every register
# access is one of the ROM's own Serial Download Protocol commands, READ_REGISTER (0x0101) and
# WRITE_REGISTER (0x0202), sent by NXP's uuu (`SDP: rdmem`, `SDP: wrmem`, as read-crumbs.sh).
#
#   python3 -I tools/g2/probe/probe.py [--dry-run] [-q] regs
#   python3 -I tools/g2/probe/probe.py [--dry-run] readid [--variant NAME]
#   python3 -I tools/g2/probe/probe.py [--dry-run] read-page PAGE [--variant NAME[,NAME..]|all] [--set KEY=VALUE]
#   python3 -I tools/g2/probe/probe.py [--dry-run] script FILE
#   python3 -I tools/g2/probe/probe.py variants          (the recipes, what each changes)
#   python3 -I tools/g2/probe/probe.py allowlist         (every register it may write, every NAND command)
#
# SAFETY (tools/g2/probe/README.md; tools/g2/check holds the two lists below, `check_probe_source`):
# - Every write goes through Guard.write, which refuses any address not in WRITABLE and any value
#   outside the entry's rule (a read-modify-write may change only the entry's bits; a SET/CLR alias
#   only the entry's bits; CTRL0 and CTRL1 by their own rules). No SRC, OCOTP (fuses), SNVS, PMIC
#   (I2C), USB controller, MMDC (DRAM), on-chip RAM: never written.
# - The NAND bus: GPMI_DATA is written only by Guard.cycle, one command or address byte per
#   transfer, the command byte in NAND_COMMANDS (READ0, READSTART, READID, READ STATUS, RESET: none
#   programs, erases or changes a feature), address bytes only where that command takes them.
# - The write-protect pin stays asserted: CTRL1's DEV_RESET is never set (refused) and is read back
#   clear before every NAND command.
# - No access can stall the bus (which would freeze the ROM's serial downloader: then only RESET):
#   a GPMI/BCH/APBH register only with its clock gates read on and, but for the block's CTRL0, the
#   block out of reset; GPMI_DATA read only right after STAT said its FIFO holds data, written only
#   right after STAT said it has room. Every wait is a bounded poll.
# - --dry-run: the same code against a simulated SoC (no USB), printing every planned operation.
# - It never runs as root, and refuses a second 15a2:0080 device.
import argparse
import os
import re
import subprocess
import sys
import tempfile
import time

# --- Addresses (i.MX6ULL; platform/g2-loader/src/regs.rs, Linux clk-imx6ul.c, imx6ul.dtsi,
# gpmi-regs.h, U-Boot regs-gpmi.h / regs-bch.h / regs-apbh.h) --------------------------------------

CCM_CCGR0 = 0x020C4068
CCM_CCGR2 = 0x020C4070
CCM_CCGR4 = 0x020C4078
CCM_CS2CDR = 0x020C402C
ANALOG_PLL_SYS = 0x020C8030
ANALOG_PFD_528 = 0x020C8100
IOMUXC = 0x020E0000
NAND_PAD_MUX = IOMUXC + 0x178
NAND_PAD_CTL = IOMUXC + 0x404
NAND_PADS = 16
NAND_PAD_READY = 12
PAD_NAMES = ["RE_B", "WE_B", "DATA00", "DATA01", "DATA02", "DATA03", "DATA04", "DATA05", "DATA06", "DATA07",
             "ALE", "WP_B", "READY_B", "CE0_B", "CE1_B", "CLE"]
NAND_PAD_VALUE = 0xB0B1
NAND_PAD_VALUE_READY = 0xB000

APBH = 0x01804000
APBH_CTRL0, APBH_CTRL0_SET, APBH_CTRL0_CLR = APBH, APBH + 4, APBH + 8
APBH_CTRL1, APBH_CTRL2, APBH_VERSION = APBH + 0x10, APBH + 0x20, APBH + 0x800
APBH_BURST = (1 << 28) | (1 << 29)

GPMI = 0x01806000
GPMI_CTRL0, GPMI_CTRL0_SET, GPMI_CTRL0_CLR = GPMI, GPMI + 4, GPMI + 8
GPMI_COMPARE = GPMI + 0x10
GPMI_ECCCTRL, GPMI_ECCCTRL_CLR = GPMI + 0x20, GPMI + 0x28
GPMI_ECCCOUNT, GPMI_PAYLOAD, GPMI_AUXILIARY = GPMI + 0x30, GPMI + 0x40, GPMI + 0x50
GPMI_CTRL1, GPMI_CTRL1_SET, GPMI_CTRL1_CLR = GPMI + 0x60, GPMI + 0x64, GPMI + 0x68
GPMI_TIMING0, GPMI_TIMING1, GPMI_TIMING2 = GPMI + 0x70, GPMI + 0x80, GPMI + 0x90
GPMI_DATA = GPMI + 0xA0
GPMI_STAT = GPMI + 0xB0
GPMI_DEBUG = GPMI + 0xC0
GPMI_VERSION = GPMI + 0xD0
GPMI_DEBUG2 = GPMI + 0xE0
GPMI_DEBUG3 = GPMI + 0xF0

BCH = 0x01808000
BCH_CTRL, BCH_CTRL_SET, BCH_CTRL_CLR = BCH, BCH + 4, BCH + 8
BCH_STATUS0, BCH_MODE, BCH_LAYOUTSELECT = BCH + 0x10, BCH + 0x20, BCH + 0x70
BCH_FLASH0LAYOUT0, BCH_FLASH0LAYOUT1, BCH_VERSION = BCH + 0x80, BCH + 0x90, BCH + 0x160

SFTRST = 1 << 31
CLKGATE = 1 << 30
CTRL0_RUN = 1 << 29
CTRL0_DEV_IRQ_EN = 1 << 28
CTRL0_LOCK_CS = 1 << 27
CTRL0_UDMA = 1 << 26
CTRL0_WRITE, CTRL0_READ, CTRL0_READ_COMPARE, CTRL0_WAIT_READY = 0 << 24, 1 << 24, 2 << 24, 3 << 24
CTRL0_WORD8 = 1 << 23
CTRL0_CS_MASK = 7 << 20
CTRL0_DATA, CTRL0_CLE, CTRL0_ALE = 0 << 17, 1 << 17, 2 << 17
CTRL0_ADDR_MASK = 7 << 17
CTRL0_ADDRESS_INCREMENT = 1 << 16
CTRL0_COUNT = 0xFFFF
CTRL1_ATA_IRQRDY_POLARITY = 1 << 2
CTRL1_DEV_RESET = 1 << 3  # 1 = the NAND's write-protect pin RELEASED: never set here.
CTRL1_TIMEOUT_IRQ = 1 << 9
CTRL1_DEV_IRQ = 1 << 10
CTRL1_BCH_MODE = 1 << 18
CTRL1_GANGED_RDYBUSY = 1 << 19
CTRL1_DECOUPLE_CS = 1 << 24
CTRL1_LINUX = CTRL1_ATA_IRQRDY_POLARITY | CTRL1_BCH_MODE | CTRL1_GANGED_RDYBUSY | CTRL1_DECOUPLE_CS
ECCCTRL_ENABLE = 1 << 12
STAT_PRESENT = 1 << 0
STAT_FIFO_FULL = 1 << 1
STAT_FIFO_EMPTY = 1 << 2
STAT_READY_CS0 = 1 << 24

CCGR0_APBHDMA = 3 << 4
# CCGR2 CG7: the IOMUXC's clock (Linux clk-imx6ul.c `iomuxc`, base + 0x70, shift 14). An SDP read of a
# NAND pad register made the ROM's downloader reset (2026-12-30, the owner's G2): the IOMUXC is
# accessed only with this gate read on.
CCGR2_IOMUXC = 3 << 14
CCGR4_GPMI = (0xFF << 24) | (3 << 12)
CCGR4_BCH = (3 << 12) | (3 << 24) | (3 << 26)
CS2CDR_ENFC_MASK = 0xFFF << 15
CS2CDR_ENFC_22MHZ = (3 << 15) | (2 << 18) | (5 << 21)
PLL_LOCK = 1 << 31
PFD2_CLKGATE = 1 << 23
TIMING0_SAFE = (3 << 16) | (2 << 8) | 4
TIMING1_SAFE = 0xFFFF << 16

RAW = 2112
NAND_ID = (0xAD, 0xDC)  # Hynix H27U4G8F2DTR-BC (docs/HARDWARE.md)

# BEGIN PROBE WRITABLE (tools/g2/check `check_probe_source` holds this list: one entry per line)
# address: (name, rule, bits). Rules: "rmw" the new value may differ from the register's current
# value only in `bits` (read first); "alias" a SET/CLR alias: the value only within `bits`; "zero"
# only 0 (the pad's ALT0, the NAND function); "field" the value only within `bits` (a timing);
# "ctrl0" GPMI_CTRL0's own rules (Guard.check_ctrl0); "ctrl1" `bits` and never DEV_RESET; "nand" GPMI_DATA, only
# through Guard.cycle.
WRITABLE = {
    0x020C4068: ("CCM_CCGR0", "rmw", 0x00000030),  # CG2: the APBH-DMA's clock (the GPMI's bus)
    0x020C4078: ("CCM_CCGR4", "rmw", 0xFF003000),  # CG12..15 the GPMI's and BCH's, CG6 per_bch
    0x020C4070: ("CCM_CCGR2", "rmw", 0x0000C000),  # CG7: the IOMUXC's clock (the NAND pads' registers)
    0x020C402C: ("CCM_CS2CDR", "rmw", 0x07FF8000),  # the ENFC (the GPMI's I/O clock): sel, pred, podf
    0x020E0178: ("IOMUXC_MUX_NAND_RE_B", "zero", 0x00000000),
    0x020E017C: ("IOMUXC_MUX_NAND_WE_B", "zero", 0x00000000),
    0x020E0180: ("IOMUXC_MUX_NAND_DATA00", "zero", 0x00000000),
    0x020E0184: ("IOMUXC_MUX_NAND_DATA01", "zero", 0x00000000),
    0x020E0188: ("IOMUXC_MUX_NAND_DATA02", "zero", 0x00000000),
    0x020E018C: ("IOMUXC_MUX_NAND_DATA03", "zero", 0x00000000),
    0x020E0190: ("IOMUXC_MUX_NAND_DATA04", "zero", 0x00000000),
    0x020E0194: ("IOMUXC_MUX_NAND_DATA05", "zero", 0x00000000),
    0x020E0198: ("IOMUXC_MUX_NAND_DATA06", "zero", 0x00000000),
    0x020E019C: ("IOMUXC_MUX_NAND_DATA07", "zero", 0x00000000),
    0x020E01A0: ("IOMUXC_MUX_NAND_ALE", "zero", 0x00000000),
    0x020E01A4: ("IOMUXC_MUX_NAND_WP_B", "zero", 0x00000000),
    0x020E01A8: ("IOMUXC_MUX_NAND_READY_B", "zero", 0x00000000),
    0x020E01AC: ("IOMUXC_MUX_NAND_CE0_B", "zero", 0x00000000),
    0x020E01B0: ("IOMUXC_MUX_NAND_CE1_B", "zero", 0x00000000),
    0x020E01B4: ("IOMUXC_MUX_NAND_CLE", "zero", 0x00000000),
    0x020E0404: ("IOMUXC_PAD_NAND_RE_B", "field", 0x0001FFFF),
    0x020E0408: ("IOMUXC_PAD_NAND_WE_B", "field", 0x0001FFFF),
    0x020E040C: ("IOMUXC_PAD_NAND_DATA00", "field", 0x0001FFFF),
    0x020E0410: ("IOMUXC_PAD_NAND_DATA01", "field", 0x0001FFFF),
    0x020E0414: ("IOMUXC_PAD_NAND_DATA02", "field", 0x0001FFFF),
    0x020E0418: ("IOMUXC_PAD_NAND_DATA03", "field", 0x0001FFFF),
    0x020E041C: ("IOMUXC_PAD_NAND_DATA04", "field", 0x0001FFFF),
    0x020E0420: ("IOMUXC_PAD_NAND_DATA05", "field", 0x0001FFFF),
    0x020E0424: ("IOMUXC_PAD_NAND_DATA06", "field", 0x0001FFFF),
    0x020E0428: ("IOMUXC_PAD_NAND_DATA07", "field", 0x0001FFFF),
    0x020E042C: ("IOMUXC_PAD_NAND_ALE", "field", 0x0001FFFF),
    0x020E0430: ("IOMUXC_PAD_NAND_WP_B", "field", 0x0001FFFF),
    0x020E0434: ("IOMUXC_PAD_NAND_READY_B", "field", 0x0001FFFF),
    0x020E0438: ("IOMUXC_PAD_NAND_CE0_B", "field", 0x0001FFFF),
    0x020E043C: ("IOMUXC_PAD_NAND_CE1_B", "field", 0x0001FFFF),
    0x020E0440: ("IOMUXC_PAD_NAND_CLE", "field", 0x0001FFFF),
    0x01804004: ("APBH_CTRL0_SET", "alias", 0xF0000000),  # SFTRST, CLKGATE, the burst bits
    0x01804008: ("APBH_CTRL0_CLR", "alias", 0xF0000000),
    0x01806000: ("GPMI_CTRL0", "ctrl0", 0x00000000),
    0x01806004: ("GPMI_CTRL0_SET", "alias", 0xC0000000),  # SFTRST, CLKGATE (the block reset)
    0x01806008: ("GPMI_CTRL0_CLR", "alias", 0xE0000000),  # and RUN (to abort a stuck transfer)
    0x01806028: ("GPMI_ECCCTRL_CLR", "alias", 0xFFFFFFFF),  # the BCH path off
    0x01806060: ("GPMI_CTRL1", "ctrl1", 0xFFFFFFF7),
    0x01806064: ("GPMI_CTRL1_SET", "alias", 0xFFFFFFF7),  # never DEV_RESET (bit 3)
    0x01806068: ("GPMI_CTRL1_CLR", "alias", 0xFFFFFFFF),
    0x01806070: ("GPMI_TIMING0", "field", 0x00FFFFFF),
    0x01806080: ("GPMI_TIMING1", "field", 0xFFFF0000),
    0x018060A0: ("GPMI_DATA", "nand", 0x000000FF),
    0x01808004: ("BCH_CTRL_SET", "alias", 0xC0000000),  # the BCH engine held in reset (off)
    0x01808008: ("BCH_CTRL_CLR", "alias", 0xC0000000),
}
# END PROBE WRITABLE

# BEGIN PROBE NAND COMMANDS (tools/g2/check holds this list; the address cycles each takes)
NAND_COMMANDS = {
    0x00: ("READ0", 5),  # column 2 + row 3, then READSTART
    0x30: ("READSTART", 0),  # only right after READ0 and its 5 address cycles
    0x90: ("READID", 1),  # address 0x00 (the ID) or 0x20 (ONFI signature)
    0x70: ("READ STATUS", 0),  # bit 7 = 0: write-protected (the check that WP is asserted)
    0xFF: ("RESET", 0),  # aborts a read in progress; nothing else can be in progress here
}
# END PROBE NAND COMMANDS

# Never, whatever the list above says (the guard refuses them a second time).
NAND_FORBIDDEN = (0x80, 0x10, 0x15, 0x60, 0xD0, 0x85, 0x11, 0xEF, 0xEE, 0xD5, 0xD6, 0x81)

# Registers that may be read: (lo, hi, block) with block None (always readable) or the block whose
# clock and reset rule applies.
READABLE = [
    (0x020C4000, 0x020C408C, None, "CCM"),
    (0x020C8000, 0x020C81FC, None, "CCM_ANALOG"),
    (0x020D8000, 0x020D8048, None, "SRC (read only)"),
    (0x020E0000, 0x020E06FC, "IOMUXC", "IOMUXC"),
    (0x0090F800, 0x0090F9FC, None, "the loader's trail (on-chip RAM)"),
    (APBH, APBH + 0x1FFC, "APBH", "APBH-DMA"),
    (GPMI, GPMI + 0xFC, "GPMI", "GPMI"),
    (BCH, BCH + 0x1FFC, "BCH", "BCH"),
]
BLOCKS = {
    # name: (its control register with the block reset, or None; {clock gate register: its bits}).
    # Every block the probe reads or writes but the CCM, the CCM analog, the SRC (no gate) and the
    # on-chip RAM (the ROM runs from it).
    "APBH": (APBH_CTRL0, {CCM_CCGR0: CCGR0_APBHDMA}),
    "GPMI": (GPMI_CTRL0, {CCM_CCGR0: CCGR0_APBHDMA, CCM_CCGR4: (3 << 24) | (3 << 26) | (3 << 28) | (3 << 30)}),
    "BCH": (BCH_CTRL, {CCM_CCGR4: CCGR4_BCH}),
    "IOMUXC": (None, {CCM_CCGR2: CCGR2_IOMUXC}),
}
GATE_REGS = (CCM_CCGR0, CCM_CCGR2, CCM_CCGR4)


def gates_on(values, gates):
    """Whether every 2-bit gate of `gates` ({register: bits}) is on in `values` ({register: value})."""
    return all((values[r] >> s) & 3 for r, m in gates.items() for s in range(0, 32, 2) if m >> s & 3)
POLLS = 10  # reads of a register before a wait gives up (each a uuu run: ~0.1..1 s, ages for the chip)


class Refused(Exception):
    """An operation the safety rules do not allow: nothing of it was sent."""


class Stall(Exception):
    """(The simulator only.) An access a real controller could hold for ever."""


class DeviceError(Exception):
    """The USB side failed (uuu's error, or no answer: the ROM's downloader may be stalled)."""


def name_of(addr):
    for a, (n, _, _) in WRITABLE.items():
        if a == addr:
            return n
    names = {CCM_CCGR0: "CCM_CCGR0", CCM_CCGR2: "CCM_CCGR2", CCM_CCGR4: "CCM_CCGR4", CCM_CS2CDR: "CCM_CS2CDR",
             ANALOG_PLL_SYS: "ANALOG_PLL_SYS", ANALOG_PFD_528: "ANALOG_PFD_528", APBH_CTRL0: "APBH_CTRL0",
             APBH_CTRL1: "APBH_CTRL1", APBH_CTRL2: "APBH_CTRL2", APBH_VERSION: "APBH_VERSION",
             GPMI_COMPARE: "GPMI_COMPARE", GPMI_ECCCTRL: "GPMI_ECCCTRL", GPMI_ECCCOUNT: "GPMI_ECCCOUNT",
             GPMI_PAYLOAD: "GPMI_PAYLOAD", GPMI_AUXILIARY: "GPMI_AUXILIARY", GPMI_TIMING2: "GPMI_TIMING2",
             GPMI_STAT: "GPMI_STAT", GPMI_DEBUG: "GPMI_DEBUG", GPMI_VERSION: "GPMI_VERSION",
             GPMI_DEBUG2: "GPMI_DEBUG2", GPMI_DEBUG3: "GPMI_DEBUG3", BCH_CTRL: "BCH_CTRL",
             BCH_STATUS0: "BCH_STATUS0", BCH_MODE: "BCH_MODE", BCH_LAYOUTSELECT: "BCH_LAYOUTSELECT",
             BCH_FLASH0LAYOUT0: "BCH_FLASH0LAYOUT0", BCH_FLASH0LAYOUT1: "BCH_FLASH0LAYOUT1",
             BCH_VERSION: "BCH_VERSION", 0x020D801C: "SRC_SBMR2", 0x020D8008: "SRC_SRSR"}
    return names.get(addr, "0x%08X" % addr)


def readable(addr):
    for lo, hi, block, _ in READABLE:
        if lo <= addr <= hi:
            return True, block
    return False, None


# --- Transports -----------------------------------------------------------------------------------

class Uuu:
    """The ROM's serial downloader through NXP's uuu: writes are queued and sent with the next read
    (one uuu run per read batch, in order), so a decision taken on a read value always sees every
    write before it done. SDP: rdmem = READ_REGISTER 0x0101, SDP: wrmem = WRITE_REGISTER 0x0202."""

    def __init__(self, uuu, out=print):
        self.uuu = uuu
        self.queue = []
        self.out = out
        self.runs = 0

    def write(self, addr, width, value):
        self.queue.append("SDP: wrmem -addr 0x%08X -format %d -value 0x%08X" % (addr, width, value))

    def read_many(self, addrs, width=32):
        reads = ["SDP: rdmem -addr 0x%08X -format %d" % (a, width) for a in addrs]
        lines = self.queue + reads
        self.queue = []
        text = self._run(lines)
        got = [(int(a, 16), int(v, 16)) for a, v in re.findall(r"Value of address 0x([0-9A-Fa-f]+): 0x([0-9A-Fa-f]+)", text)]
        if [a for a, _ in got] != list(addrs):
            raise DeviceError("uuu answered %d of %d reads (the ROM's downloader may be stalled: press RESET):\n%s"
                              % (len(got), len(addrs), text[-2000:]))
        return [v for _, v in got]

    def flush(self):
        if self.queue:
            lines, self.queue = self.queue, []
            self._run(lines)

    def _run(self, lines):
        self.runs += 1
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "probe.uu"), "w") as f:
                # SDP: done ends the script: without it uuu waits for more devices after the last
                # command and never exits (2026-12-30, on the device; ~0.3 s a run with it).
                f.write("uuu_version 1.5.0\n" + "\n".join(lines) + "\nSDP: done\n")
            try:
                p = subprocess.run([self.uuu, "-t", "10", "probe.uu"], cwd=d, capture_output=True, text=True,
                                   timeout=30)
            except subprocess.TimeoutExpired:
                raise DeviceError("uuu did not finish in 30 s (the ROM's downloader may be stalled: press RESET)")
        text = p.stdout + p.stderr
        if p.returncode != 0 or re.search(r"Failure [1-9]|Failed|\bError\b|HID\(", text):
            raise DeviceError("uuu failed (exit %d):\n%s" % (p.returncode, text[-2000:]))
        return text


class SimSoC:
    """A simulated i.MX6ULL with a GPMI and a NAND chip, for --dry-run and the tests. It raises Stall
    on any access a real controller could hold for ever, and NandBreach on any command outside the
    read-only set or any cycle with the write-protect pin released, independently of the guard.
    As the calculator is after the loader's USB loading mode: GPMI clocks gated (CCGR4 0x0000f3ff),
    the three blocks in reset. `fault`: None, "nodata" (a read puts nothing in the FIFO),
    "keepbytes" (a 32-bit command word leaves 3 bytes in the FIFO), "never_ready"."""

    PAGE1_MARK = 36  # where the sim's page 1 has "P1LD" (after the 36 metadata bytes)

    def __init__(self, fault=None):
        self.fault = fault
        self.mem = {CCM_CCGR0: 0xFFC00F0F, CCM_CCGR2: 0xFC0F3FFF, CCM_CCGR4: 0x0000F3FF, CCM_CS2CDR: 0x07348000,
                    ANALOG_PLL_SYS: 0x80002001, ANALOG_PFD_528: 0x1018101B, 0x020D801C: 0x01000000,
                    0x020D8008: 0x00000001}
        self.ctrl = {"APBH": SFTRST | CLKGATE, "GPMI": SFTRST | CLKGATE, "BCH": SFTRST | CLKGATE}
        self.ctrl1 = CTRL1_ATA_IRQRDY_POLARITY
        self.ecc = 0
        self.timing = {GPMI_TIMING0: 0x00010203, GPMI_TIMING1: 0x00000000}
        self.run = False
        self.mode = 0
        self.last_ctrl0 = 0
        self.count = 0
        self.addr = 0
        self.fifo = []
        self.cycles = []
        self.chip_out = []
        self.cmd = None
        self.addrs = []
        self.ops = 0

    # The NAND chip.
    def _bus(self, ale, byte):
        if self.ctrl1 & CTRL1_DEV_RESET:
            raise NandBreach("a NAND cycle with the write-protect pin released")
        self.cycles.append(("ALE" if ale else "CLE", byte))
        if ale:
            self.addrs.append(byte)
            if self.cmd == 0x90 and len(self.addrs) == 1:
                self.chip_out = [0xAD, 0xDC, 0x90, 0x95, 0x56] if byte == 0 else list(b"ONFI")
            return
        if byte not in (0x00, 0x30, 0x90, 0x70, 0xFF):
            raise NandBreach("NAND command 0x%02x on the bus" % byte)
        if byte == 0x30:
            if self.cmd != 0x00 or len(self.addrs) != 5:
                raise NandBreach("READSTART without READ0 and 5 address cycles")
            row = self.addrs[2] | self.addrs[3] << 8 | self.addrs[4] << 16
            self.chip_out = self.page(row)
        elif byte == 0x70:
            self.chip_out = [0x60]  # ready, write-protected
        self.cmd = byte
        self.addrs = []

    @staticmethod
    def page(row):
        p = [(i * 7 + row) & 0xFF for i in range(RAW)]
        if row == 1:
            p[36:40] = list(b"P1LD")
            p[1073:1077] = [0xD1, 0x00, 0x20, 0x41]
        return p

    def _block(self, addr):
        ok, block = readable(addr)
        return block

    def _check(self, addr):
        self.ops += 1
        block = self._block(addr)
        if block:
            ctrl, gates = BLOCKS[block]
            if not gates_on(self.mem, gates):
                raise Stall("%s accessed with its clocks gated" % name_of(addr))
            if ctrl and addr not in (ctrl, ctrl + 4, ctrl + 8) and self.ctrl[block] & (SFTRST | CLKGATE):
                raise Stall("%s accessed with %s in reset" % (name_of(addr), block))

    def _step(self):
        if not self.run:
            return
        if self.mode == 0:
            while self.count and self.fifo:
                self._bus(self.addr == 2, self.fifo.pop(0))
                self.count -= 1
            if self.count == 0:
                self.run = False
                if self.fault != "keepbytes":
                    self.fifo = []
        elif self.mode == 3:
            self.run = self.fault == "never_ready"
        elif self.mode == 1:
            if self.fault == "nodata":
                return
            while self.count and len(self.fifo) < 64:
                self.fifo.append(self.chip_out.pop(0) if self.chip_out else 0xFF)
                self.count -= 1
            if self.count == 0:
                self.run = False

    def read(self, addr, width):
        self._check(addr)
        self._step()
        for b, (ctrl, _) in BLOCKS.items():
            if ctrl and addr == ctrl:
                return self.ctrl[b] | ((CTRL0_RUN if self.run else 0) | self.last_ctrl0 if b == "GPMI" else 0)
        if addr == GPMI_DATA:
            n = width // 8
            if len(self.fifo) < n:
                raise Stall("GPMI_DATA read with %d byte(s) in the FIFO" % len(self.fifo))
            v = 0
            for k in range(n):
                v |= self.fifo.pop(0) << (8 * k)
            return v
        if addr == GPMI_STAT:
            return STAT_PRESENT | (STAT_FIFO_FULL if len(self.fifo) >= 64 else 0) | \
                (STAT_FIFO_EMPTY if not self.fifo else 0) | (0 if self.fault == "never_ready" else STAT_READY_CS0)
        if addr == GPMI_CTRL1:
            return self.ctrl1
        if addr == GPMI_ECCCTRL:
            return self.ecc
        if addr in self.timing:
            return self.timing[addr]
        return self.mem.get(addr, 0)

    def write(self, addr, width, v):
        self._check(addr)
        if addr == GPMI_DATA:
            if len(self.fifo) + width // 8 > 64:
                raise Stall("GPMI_DATA write with the FIFO full")
            if not (self.run and self.mode == 0):
                raise NandBreach("a GPMI_DATA write outside a write transfer")
            for k in range(width // 8):
                self.fifo.append(v >> (8 * k) & 0xFF)
        else:
            for b, (ctrl, _) in BLOCKS.items():
                if ctrl and addr in (ctrl + 4, ctrl + 8):
                    if addr == ctrl + 4:
                        self.ctrl[b] |= v & (SFTRST | CLKGATE | APBH_BURST)
                        if v & SFTRST:
                            self.ctrl[b] |= CLKGATE
                            if b == "GPMI":
                                self.run, self.fifo, self.ctrl1, self.ecc = False, [], CTRL1_ATA_IRQRDY_POLARITY, 0
                    else:
                        self.ctrl[b] &= ~v
                        if b == "GPMI" and v & CTRL0_RUN:
                            self.run = False
                    break
            else:
                if addr == GPMI_CTRL0:
                    if self.run:
                        raise Stall("GPMI_CTRL0 written during a transfer")
                    self.mode, self.count, self.addr = v >> 24 & 3, v & 0xFFFF, v >> 17 & 7
                    self.last_ctrl0 = v & ~CTRL0_RUN
                    self.run = bool(v & CTRL0_RUN)
                elif addr == GPMI_CTRL1:
                    self.ctrl1 = v
                elif addr == GPMI_CTRL1_SET:
                    self.ctrl1 |= v
                elif addr == GPMI_CTRL1_CLR:
                    self.ctrl1 &= ~v
                elif addr == GPMI_ECCCTRL_CLR:
                    self.ecc &= ~v
                elif addr in self.timing:
                    self.timing[addr] = v
                else:
                    self.mem[addr] = v
        self._step()


class NandBreach(Exception):
    """(The simulator only.) A NAND cycle the read-only rules forbid."""


class Sim:
    """--dry-run's transport: the simulated SoC, every access printed by the guard."""

    def __init__(self, soc=None):
        self.soc = soc or SimSoC()
        self.runs = 0

    def write(self, addr, width, value):
        self.soc.write(addr, width, value)

    def read_many(self, addrs, width=32):
        self.runs += 1  # (one uuu run each on the device)
        return [self.soc.read(a, width) for a in addrs]

    def flush(self):
        pass


# --- The guard: every access goes through it -------------------------------------------------------

class Guard:
    def __init__(self, dev, out=print, trace=True, no_iomuxc=False):
        self.dev = dev
        self.no_iomuxc = no_iomuxc
        self.out = out
        self.trace = trace
        self.known = {}  # cached CCGR0/CCGR4 and block CTRL values; dropped on a write that changes them
        self.cmd = None  # the NAND command whose address cycles are pending
        self.pending = 0
        self.addr_done = 0
        self.stat_ok = None  # what the last STAT read allows next ("read" / "write")

    def log(self, s):
        if self.trace:
            self.out("    " + s)

    # Clock and reset state, read when not known.
    def _value(self, addr):
        if addr not in self.known:
            self.known[addr] = self.dev.read_many([addr])[0]
            self.log("rd %-22s = 0x%08X" % (name_of(addr), self.known[addr]))
        return self.known[addr]

    def clocked(self, block):
        gates = BLOCKS[block][1]
        return gates_on({r: self._value(r) for r in gates}, gates)

    def out_of_reset(self, block):
        ctrl = BLOCKS[block][0]
        return ctrl is None or self._value(ctrl) & (SFTRST | CLKGATE) == 0

    def _access_ok(self, addr, write):
        ok, block = readable(addr)
        if not ok:
            raise Refused("%s of 0x%08X: not in the probe's ranges" % ("write" if write else "read", addr))
        if block == "IOMUXC" and self.no_iomuxc:
            raise Refused("%s: the IOMUXC is not accessed (--no-iomuxc)" % name_of(addr))
        if block:
            if not self.clocked(block):
                raise Refused("%s: %s's clock gates are off (ungate first: an access now could stall the bus)"
                              % (name_of(addr), block))
            ctrl = BLOCKS[block][0]
            if ctrl and addr not in (ctrl, ctrl + 4, ctrl + 8) and not self.out_of_reset(block):
                raise Refused("%s: %s is in reset or its CTRL0 clock gate is set" % (name_of(addr), block))

    # Reads.
    def read_many(self, addrs, width=32):
        for a in addrs:
            if a == GPMI_DATA:
                raise Refused("GPMI_DATA is read only by Guard.data_read (after STAT says data)")
            self._access_ok(a, False)
        vals = self.dev.read_many(list(addrs), width)
        for a, v in zip(addrs, vals):
            self.log("rd %-22s = 0x%08X" % (name_of(a), v))
            if a in GATE_REGS or any(a == c for c, _ in BLOCKS.values()):
                self.known[a] = v
            if a == GPMI_STAT:
                self.stat_ok = ("read" if not v & STAT_FIFO_EMPTY else None, "write" if not v & STAT_FIFO_FULL else None)
            else:
                self.stat_ok = None
        return vals

    def read(self, addr, width=32):
        return self.read_many([addr], width)[0]

    # Writes.
    @staticmethod
    def check_ctrl0(v, cycle=False):
        if v & (SFTRST | CLKGATE | CTRL0_UDMA | CTRL0_DEV_IRQ_EN | CTRL0_CS_MASK):
            raise Refused("GPMI_CTRL0 0x%08X: SFTRST/CLKGATE (use the SET/CLR alias), UDMA, DEV_IRQ_EN or a "
                          "chip select but 0" % v)
        mode, where = v & (3 << 24), v & CTRL0_ADDR_MASK
        if mode == CTRL0_READ_COMPARE:
            raise Refused("GPMI_CTRL0: READ_AND_COMPARE not used")
        if mode == CTRL0_WRITE and v & CTRL0_RUN and not (cycle and where in (CTRL0_CLE, CTRL0_ALE)
                                                         and v & CTRL0_COUNT == 1 and not v & CTRL0_ADDRESS_INCREMENT):
            raise Refused("GPMI_CTRL0: a write transfer is started only by Guard.cycle (CLE/ALE, one byte)")
        if mode == CTRL0_READ and (where != CTRL0_DATA or (v & CTRL0_COUNT) > 4 * RAW):
            raise Refused("GPMI_CTRL0: a read only of data, at most %d bytes" % (4 * RAW))

    def write(self, addr, value, width=32, _cycle=False):
        if addr not in WRITABLE:
            raise Refused("write of 0x%08X (%s): not in the probe's WRITABLE list" % (addr, name_of(addr)))
        if width != 32 and not (addr == GPMI_DATA and width == 8):
            raise Refused("write of %s: 32-bit only" % name_of(addr))
        name, rule, bits = WRITABLE[addr]
        if rule == "nand" and not _cycle:
            raise Refused("GPMI_DATA is written only by Guard.cycle (one checked NAND command/address byte)")
        if rule == "alias" and value & ~bits:
            raise Refused("%s 0x%08X: only bits 0x%08X" % (name, value, bits))
        if rule == "zero" and value != 0:
            raise Refused("%s 0x%08X: only 0 (ALT0, the NAND function)" % (name, value))
        if rule == "field" and value & ~bits:
            raise Refused("%s 0x%08X: only bits 0x%08X" % (name, value, bits))
        if rule == "ctrl1" and value & CTRL1_DEV_RESET:
            raise Refused("GPMI_CTRL1 0x%08X: DEV_RESET would release the NAND's write-protect pin" % value)
        if rule == "nand" and value & ~bits:
            raise Refused("GPMI_DATA 0x%08X: one byte" % value)
        if rule == "ctrl0":
            self.check_ctrl0(value, _cycle)
            if not _cycle and self._ctrl0_running():
                raise Refused("GPMI_CTRL0 written while a transfer runs (RUN set): abort it with CTRL0_CLR RUN")
        if rule == "rmw":
            cur = self.read(addr)
            if (cur ^ value) & ~bits:
                raise Refused("%s: 0x%08X -> 0x%08X changes bits outside 0x%08X" % (name, cur, value, bits))
        self._access_ok(addr, True)
        self.dev.write(addr, width, value)
        self.stat_ok = None
        self.log("wr %-22s : 0x%08X" % (name, value))
        # What it may have changed.
        for k in list(self.known):
            if addr != GPMI_CTRL0 and (k == addr or k + 4 == addr or k + 8 == addr):
                del self.known[k]
        if addr in (GPMI_CTRL0_SET, GPMI_CTRL0_CLR):
            self.cmd, self.pending = None, 0

    def _ctrl0_running(self):
        return bool(self.read(GPMI_CTRL0) & CTRL0_RUN)

    # The NAND bus.
    def write_protected(self):
        """Reads CTRL1; DEV_RESET set (WP released) is cleared and read back; True if WP asserted."""
        v = self.read(GPMI_CTRL1)
        if v & CTRL1_DEV_RESET:
            self.out("    (CTRL1 DEV_RESET found set: clearing it, the write-protect pin asserted)")
            self.write(GPMI_CTRL1_CLR, CTRL1_DEV_RESET)
            v = self.read(GPMI_CTRL1)
        return not v & CTRL1_DEV_RESET

    def check_cycle(self, ale, byte):
        """Whether this command/address byte may go on the bus now (raises Refused)."""
        if not 0 <= byte <= 0xFF:
            raise Refused("a NAND cycle carries one byte")
        if ale:
            if self.pending == 0:
                raise Refused("address cycle 0x%02X: no command waits for an address" % byte)
            if self.cmd == 0x90 and byte not in (0x00, 0x20):
                raise Refused("READID takes address 0x00 or 0x20")
            return
        if byte in NAND_FORBIDDEN or byte not in NAND_COMMANDS:
            raise Refused("NAND command 0x%02X: not one of the read-only commands %s" % (
                byte, ", ".join("0x%02X %s" % (c, n) for c, (n, _) in NAND_COMMANDS.items())))
        if self.pending:
            raise Refused("NAND command 0x%02X while %s still waits for %d address cycle(s)" % (
                byte, NAND_COMMANDS[self.cmd][0], self.pending))
        if byte == 0x30 and not (self.cmd == 0x00 and self.addr_done == 5):
            raise Refused("READSTART only right after READ0 and its five address cycles")

    def cycle(self, ale, byte, width=32, polls=POLLS):
        """One command (CLE) or address (ALE) byte: the only writes of GPMI_DATA. Returns None, or why
        it stopped ("busy", "fifo full", "fifo kept bytes")."""
        self.check_cycle(ale, byte)
        if not ale and not self.write_protected():
            raise Refused("GPMI_CTRL1 DEV_RESET still reads set: the write-protect pin is not asserted")
        if self._ctrl0_running():
            return "busy before the cycle (RUN set)"
        self.write(GPMI_CTRL0, CTRL0_RUN | CTRL0_LOCK_CS | CTRL0_WORD8 | (CTRL0_ALE if ale else CTRL0_CLE) | 1,
                   _cycle=True)
        self.out("    %s 0x%02X%s" % ("addr" if ale else "cmd ", byte, "" if ale else " " + NAND_COMMANDS[byte][0]))
        if not self.wait(GPMI_STAT, STAT_FIFO_FULL, 0, polls):
            return "fifo full"
        if self.stat_ok is None or self.stat_ok[1] != "write":
            raise Refused("internal: GPMI_DATA write without a STAT read saying room just before")
        self.write(GPMI_DATA, byte, width, _cycle=True)
        if ale:
            self.pending -= 1
            self.addr_done += 1
        else:
            self.cmd, self.pending, self.addr_done = byte, NAND_COMMANDS[byte][1], 0
        if not self.wait(GPMI_CTRL0, CTRL0_RUN, 0, polls):
            return "busy (RUN never cleared)"
        if not self.read(GPMI_STAT) & STAT_FIFO_EMPTY:
            return "fifo kept bytes"
        return None

    def wait(self, addr, mask, want, polls=POLLS):
        for _ in range(polls):
            if self.read(addr) & mask == want:
                return True
        return False

    def data_read(self, width=32):
        """One read of GPMI_DATA, only right after a STAT read that said the FIFO holds data."""
        if self.stat_ok is None or self.stat_ok[0] != "read":
            raise Refused("GPMI_DATA read without a STAT read saying data just before")
        self._access_ok(GPMI_DATA, False)
        v = self.dev.read_many([GPMI_DATA], width)[0]
        self.stat_ok = None
        self.log("rd %-22s = 0x%0*X" % ("GPMI_DATA", width // 4, v))
        return v


# --- Recipes ---------------------------------------------------------------------------------------

BASE = {
    "startup": True,  # the loader's RAM-test start-up (platform/g2-loader/firmware/src/hw.rs gpmi_start)
    "apbh_reset": True,  # APBH-DMA block reset + burst bits (Linux mxs_dma_init)
    "bch": "reset",  # reset (out of reset after a block reset), hold (left in reset: off), keep
    "gpmi_reset": True,  # the GPMI block reset
    "ctrl1": CTRL1_LINUX,  # CTRL1 after the reset (DEV_RESET always clear); -1: as the reset leaves it
    "timing0": TIMING0_SAFE,
    "timing1": TIMING1_SAFE,
    "enfc": CS2CDR_ENFC_22MHZ,
    "pads": True,
    "ecc_clear": ECCCTRL_ENABLE,  # ECCCTRL bits cleared before the read (0xffffffff: all)
    "irq_clear": False,  # CTRL1 TIMEOUT_IRQ / DEV_IRQ cleared before the read
    "chip_reset": False,  # NAND RESET (0xFF) before the command
    "cmd_width": 32,  # the width of a command/address byte's write of GPMI_DATA (32 as the loader; 8)
    "wait_ready": "command",  # command (WAIT_FOR_READY, as the loader), poll (STAT's ready bit only)
    "lock_cs": False,  # read transfer: LOCK_CS
    "addr_incr": False,  # read transfer: ADDRESS_INCREMENT
    "word8": True,  # read transfer: WORD_LENGTH 8-bit
    "count": 0,  # read transfer: XFER_COUNT (0: the whole page / 8 for READID)
    "data_width": 32,  # the width of each GPMI_DATA read (32 as the loader; 8)
    "polls": POLLS,  # STAT reads before "no data" (per word)
    "read_bytes": 64,  # GPMI_DATA read for the first N bytes only (0: all; each word costs 2 uuu runs)
    "dump": False,  # the bytes received printed whole (hex dump)
}
VARIANTS = {
    "loader": ({}, "(a) the loader's recipe today: RAM-test start-up (Linux's CTRL1, APBH reset), "
                   "32-bit command words, WAIT_FOR_READY, 2112-byte read, 32-bit data reads"),
    "no-bch": ({"bch": "hold", "ecc_clear": 0xFFFFFFFF},
               "(b) ECCCTRL cleared whole and the BCH engine held in reset: no path for data to the BCH"),
    "ctrl1-uboot": ({"ctrl1": CTRL1_ATA_IRQRDY_POLARITY | CTRL1_BCH_MODE},
                    "(c) CTRL1 as U-Boot's mxs_nand_init sets it (polarity, BCH_MODE; no DECOUPLE_CS/GANGED)"),
    "ctrl1-min": ({"ctrl1": CTRL1_ATA_IRQRDY_POLARITY}, "(c) CTRL1: only ATA_IRQRDY_POLARITY (no BCH_MODE)"),
    "ctrl1-reset": ({"ctrl1": -1}, "(c) CTRL1 as the GPMI's block reset leaves it"),
    "lock-cs": ({"lock_cs": True}, "(d) the read transfer with LOCK_CS (as Linux's data read)"),
    "addr-incr": ({"addr_incr": True}, "(d) the read transfer with ADDRESS_INCREMENT"),
    "linux-read": ({"lock_cs": True, "ctrl1": CTRL1_LINUX},
                   "(d) the read transfer as Linux's gpmi_chain_data_read loads CTRL0 (READ, 8-bit, LOCK_CS)"),
    "one-word": ({"count": 4}, "(d) XFER_COUNT 4: one 32-bit word"),
    "byte-reads": ({"count": 16, "data_width": 8}, "(d) XFER_COUNT 16, 8-bit reads of GPMI_DATA"),
    "word16": ({"word8": False, "count": 8}, "(d) WORD_LENGTH 16-bit (the chip is 8-bit: shows if the bit matters)"),
    "cmd-bytes": ({"cmd_width": 8}, "8-bit writes of GPMI_DATA for the command/address bytes"),
    "no-apbh-reset": ({"apbh_reset": False}, "the APBH-DMA left as the serial downloader left it (candidate 1)"),
    "irq-clear": ({"irq_clear": True}, "CTRL1's TIMEOUT_IRQ and DEV_IRQ cleared before the read"),
    "poll-ready": ({"wait_ready": "poll"}, "no WAIT_FOR_READY transfer: only STAT's ready bit polled"),
    "chip-reset": ({"chip_reset": True}, "NAND RESET (0xFF) first (a chip left mid-read by an earlier start)"),
    "gpmi-reset-only": ({"apbh_reset": False, "bch": "keep", "pads": False},
                        "(e) only the GPMI's block reset (+ clocks, CTRL1, timing): nothing else touched"),
    "again": ({"startup": False}, "(e) no set-up at all: the read in the state the last run left"),
}
ORDER = ["loader", "no-bch", "ctrl1-uboot", "ctrl1-min", "ctrl1-reset", "lock-cs", "addr-incr", "linux-read",
         "one-word", "byte-reads", "word16", "cmd-bytes", "no-apbh-reset", "irq-clear", "poll-ready",
         "chip-reset", "gpmi-reset-only"]


def recipe(names, sets=()):
    r = dict(BASE)
    for n in names:
        if n not in VARIANTS:
            raise Refused("no variant %r (see: probe.py variants)" % n)
        r.update(VARIANTS[n][0])
    for s in sets:
        k, _, v = s.partition("=")
        if k not in BASE:
            raise Refused("--set %s: no such key (%s)" % (k, ", ".join(BASE)))
        if isinstance(BASE[k], bool):
            r[k] = v.lower() in ("1", "true", "yes", "on")
        elif isinstance(BASE[k], int):
            r[k] = int(v, 0)
        else:
            r[k] = v
    if r["bch"] not in ("reset", "hold", "keep") or r["wait_ready"] not in ("command", "poll"):
        raise Refused("bch: reset|hold|keep; wait_ready: command|poll")
    if r["cmd_width"] not in (8, 32) or r["data_width"] not in (8, 32):
        raise Refused("cmd_width / data_width: 8 or 32")
    if r["ctrl1"] != -1 and r["ctrl1"] & CTRL1_DEV_RESET:
        raise Refused("ctrl1 with DEV_RESET: the write-protect pin stays asserted")
    return r


# --- The probe --------------------------------------------------------------------------------------

def decode_ctrl0(v):
    mode = ["write", "read", "read+compare", "wait-ready"][v >> 24 & 3]
    where = {0: "data", 1: "CLE", 2: "ALE"}.get(v >> 17 & 7, "?")
    f = [n for b, n in ((31, "SFTRST"), (30, "CLKGATE"), (29, "RUN"), (27, "LOCK_CS"), (26, "UDMA"),
                        (16, "ADDR_INCR")) if v >> b & 1]
    return "%s %s %s cs%d count %d %s" % (mode, where, "8-bit" if v & CTRL0_WORD8 else "16-bit", v >> 20 & 7,
                                          v & 0xFFFF, " ".join(f))


def decode_stat(v):
    f = [n for b, n in ((0, "PRESENT"), (1, "FIFO_FULL"), (2, "FIFO_EMPTY"), (3, "INVALID_BUFFER_MASK"),
                        (4, "ATA_IRQ")) if v >> b & 1]
    return "%s ready(cs0)=%d dev-errors 0x%02X timeout 0x%02X" % (" ".join(f), v >> 24 & 1, v >> 8 & 0xFF,
                                                                 v >> 16 & 0xFF)


MSM = {0: "IDLE", 1: "BYTCNT", 2: "WAITFE", 3: "WAITFR", 4: "DMAREQ", 5: "DMAACK", 6: "WAITFF", 7: "LDFIFO",
       8: "LDDMAR", 9: "RDCMP", 10: "DONE"}
PSM = {0: "IDLE", 1: "BYTCNT", 2: "ADDR", 3: "STALL", 4: "STROBE", 5: "ATARDY", 6: "DHOLD", 7: "DONE"}
CTRL1_BITS = [(0, "GPMI_MODE"), (1, "CAMERA_MODE"), (2, "ATA_IRQRDY_POLARITY"), (3, "DEV_RESET(WP released!)"),
              (7, "ABORT_WAIT_REQUEST"), (8, "BURST_EN"), (9, "TIMEOUT_IRQ"), (10, "DEV_IRQ"), (11, "DMA2ECC_MODE"),
              (16, "HALF_PERIOD"), (17, "DLL_ENABLE"), (18, "BCH_MODE"), (19, "GANGED_RDYBUSY"),
              (20, "TIMEOUT_IRQ_EN"), (24, "DECOUPLE_CS"), (25, "SSYNCMODE"), (26, "UPDATE_CS"),
              (27, "GPMI_CLK_DIV2_EN"), (28, "TOGGLE_MODE"), (29, "WRITE_CLK_STOP"), (30, "SSYNC_CLK_STOP"),
              (31, "DEV_CLK_STOP")]


def decode(addr, v):
    if addr == GPMI_CTRL0:
        return decode_ctrl0(v)
    if addr == GPMI_STAT:
        return decode_stat(v)
    if addr == GPMI_CTRL1:
        return " ".join(n for b, n in CTRL1_BITS if v >> b & 1) + " RDN_DELAY %d" % (v >> 12 & 0xF)
    if addr == GPMI_ECCCTRL:
        return "ENABLE_ECC=%d ECC_CMD %d BUFFER_MASK 0x%03X" % (v >> 12 & 1, v >> 13 & 3, v & 0x1FF)
    if addr == GPMI_DEBUG2:
        return "main %s, pin %s, busy %d, UDMA %d, BCH handshake 0x%02X, RDN tap %d" % (
            MSM.get(v >> 16 & 0xF, "?"), PSM.get(v >> 20 & 7, "?"), v >> 23 & 1, v >> 24 & 0xF, v >> 8 & 0xFF, v & 0x3F)
    if addr == GPMI_DEBUG3:
        return "APB words %d, device words %d" % (v >> 16, v & 0xFFFF)
    if addr in (APBH_CTRL0, BCH_CTRL):
        return " ".join(n for b, n in ((31, "SFTRST"), (30, "CLKGATE"), (29, "BURST8"), (28, "BURST")) if v >> b & 1)
    if addr == CCM_CCGR4:
        return "GPMI/BCH gates 31..24 0x%02X (0xFF on), per_bch %d" % (v >> 24, v >> 12 & 3)
    if addr == CCM_CCGR0:
        return "APBH-DMA %d" % (v >> 4 & 3)
    if addr == CCM_CCGR2:
        return "IOMUXC (CG7) %d" % (v >> 14 & 3)
    if addr == CCM_CS2CDR:
        sel, pred, podf = v >> 15 & 7, (v >> 18 & 7) + 1, (v >> 21 & 0x3F) + 1
        mhz = {0: 352.0, 1: 528.0, 2: 480.0, 3: 396.0, 4: 454.7}.get(sel)
        return "ENFC sel %d /%d /%d%s" % (sel, pred, podf, " = %.1f MHz" % (mhz / pred / podf) if mhz else "")
    return ""


SNAP = [GPMI_CTRL0, GPMI_CTRL1, GPMI_ECCCTRL, GPMI_STAT, GPMI_DEBUG, GPMI_DEBUG2, GPMI_DEBUG3]


class Probe:
    def __init__(self, guard, out=print):
        self.g = guard
        self.out = out
        self.reads = 0  # GPMI_DATA reads of the last read_data

    def snapshot(self, phase):
        self.out("  [%s]" % phase)
        if not self.g.clocked("GPMI"):
            self.out("    GPMI: clocks gated: not read")
            return {}
        if not self.g.out_of_reset("GPMI"):
            v = self.g.read(GPMI_CTRL0)
            self.out("    GPMI_CTRL0 0x%08X (in reset: nothing else read)" % v)
            return {GPMI_CTRL0: v}
        tr, self.g.trace = self.g.trace, False
        vals = dict(zip(SNAP, self.g.read_many(SNAP)))
        self.g.trace = tr
        for a in SNAP:
            self.out("    %-13s 0x%08X  %s" % (name_of(a), vals[a], decode(a, vals[a])))
        return vals

    def stmp_reset(self, block):
        ctrl = BLOCKS[block][0]
        g = self.g
        g.write(ctrl + 8, SFTRST)
        if not g.wait(ctrl, SFTRST, 0):
            return "%s: SFTRST never cleared" % block
        g.write(ctrl + 8, CLKGATE)
        g.write(ctrl + 4, SFTRST)
        if not g.wait(ctrl, CLKGATE, CLKGATE):
            return "%s: CLKGATE never set on reset" % block
        g.write(ctrl + 8, SFTRST)
        g.write(ctrl + 8, CLKGATE)
        if not g.wait(ctrl, SFTRST | CLKGATE, 0):
            return "%s: never came out of reset" % block
        return None

    def startup(self, r):
        """The loader's RAM-test start-up (hw.rs gpmi_start), its steps chosen by the recipe."""
        g, out = self.g, self.out
        out("  start-up: clocks%s%s, %s, %s, BCH %s, CTRL1 %s" % (
            ", pads" if r["pads"] else "", ", APBH-DMA reset" if r["apbh_reset"] else "",
            "GPMI reset" if r["gpmi_reset"] else "no GPMI reset", "timing", r["bch"],
            "as reset" if r["ctrl1"] == -1 else "0x%08X" % r["ctrl1"]))
        pll, pfd = g.read_many([ANALOG_PLL_SYS, ANALOG_PFD_528])
        if not pll & PLL_LOCK or pfd & PFD2_CLKGATE:
            return "PLL2 not locked or its PFD2 gated (the ENFC's source): nothing written"
        c4 = g.read(CCM_CCGR4)
        if c4 & CCGR4_GPMI != CCGR4_GPMI or g.read(CCM_CS2CDR) & CS2CDR_ENFC_MASK != r["enfc"]:
            # The ENFC divider changed only with the GPMI's clocks gated (i.MX6 erratum ERR007177).
            g.write(CCM_CCGR4, c4 & ~CCGR4_GPMI)
            cs = g.read(CCM_CS2CDR)
            g.write(CCM_CS2CDR, (cs & ~CS2CDR_ENFC_MASK) | (r["enfc"] & CS2CDR_ENFC_MASK))
        g.write(CCM_CCGR0, g.read(CCM_CCGR0) | CCGR0_APBHDMA)
        g.write(CCM_CCGR4, g.read(CCM_CCGR4) | CCGR4_GPMI)
        c0, c4 = g.read_many([CCM_CCGR0, CCM_CCGR4])
        if ~c0 & CCGR0_APBHDMA or ~c4 & CCGR4_GPMI:
            return "the clock gates did not read back on: nothing of the GPMI touched"
        if r["pads"] and g.no_iomuxc:
            out("  (pads not set: --no-iomuxc; the NAND pads as the ROM left them)")
        elif r["pads"]:
            if not g.clocked("IOMUXC"):
                g.write(CCM_CCGR2, g.read(CCM_CCGR2) | CCGR2_IOMUXC)
                if g.read(CCM_CCGR2) & CCGR2_IOMUXC != CCGR2_IOMUXC:
                    return "the IOMUXC's clock gate (CCGR2 CG7) did not read back on: pads not touched"
            for i in range(NAND_PADS):
                g.write(NAND_PAD_CTL + 4 * i, NAND_PAD_VALUE_READY if i == NAND_PAD_READY else NAND_PAD_VALUE)
                g.write(NAND_PAD_MUX + 4 * i, 0)
        if r["apbh_reset"]:
            e = self.stmp_reset("APBH")
            if e:
                return e
            g.write(APBH_CTRL0_SET, APBH_BURST)
        if r["gpmi_reset"]:
            e = self.stmp_reset("GPMI")
            if e:
                return e
        elif not g.out_of_reset("GPMI"):
            g.write(GPMI_CTRL0_CLR, SFTRST)
            g.write(GPMI_CTRL0_CLR, CLKGATE)
            if not g.wait(GPMI_CTRL0, SFTRST | CLKGATE, 0):
                return "GPMI never came out of reset"
        if r["bch"] == "reset":
            e = self.stmp_reset("BCH")
            if e:
                return e
        elif r["bch"] == "hold":
            g.write(BCH_CTRL_SET, SFTRST)
        if r["ctrl1"] != -1:
            g.write(GPMI_CTRL1_CLR, 0xFFFFFFFF)
            g.write(GPMI_CTRL1_SET, r["ctrl1"] & ~CTRL1_DEV_RESET)
        g.write(GPMI_TIMING0, r["timing0"])
        g.write(GPMI_TIMING1, r["timing1"])
        if g.read(CCM_CS2CDR) & CS2CDR_ENFC_MASK != r["enfc"] & CS2CDR_ENFC_MASK:
            return "the ENFC clock did not read back"
        return None

    def prepare(self, r):
        """Start-up as the recipe says, then the GPMI idle with an empty FIFO and WP asserted."""
        g = self.g
        if r["startup"]:
            e = self.startup(r)
            if e:
                return e
        if not g.clocked("GPMI") or not g.out_of_reset("GPMI"):
            return "the GPMI is not clocked and running (no start-up asked: run without --variant again)"
        if not g.wait(GPMI_CTRL0, CTRL0_RUN, 0):
            return "a transfer is still running (RUN set): try a variant with the start-up"
        if not g.read(GPMI_STAT) & STAT_FIFO_EMPTY:
            return "the FIFO holds bytes before the command (a GPMI reset clears it)"
        if r["ecc_clear"]:
            g.write(GPMI_ECCCTRL_CLR, r["ecc_clear"])
        if r["irq_clear"]:
            g.write(GPMI_CTRL1_CLR, CTRL1_TIMEOUT_IRQ | CTRL1_DEV_IRQ)
        if not g.write_protected():
            return "the write-protect pin could not be asserted (CTRL1 DEV_RESET reads set)"
        return None

    def command(self, r, cmd, addrs, end=None):
        g = self.g
        seq = [(False, cmd)] + [(True, a & 0xFF) for a in addrs] + ([(False, end)] if end is not None else [])
        for ale, b in seq:
            e = g.cycle(ale, b, r["cmd_width"], r["polls"])
            if e:
                return "%s at %s 0x%02X" % (e, "address" if ale else "command", b)
        return None

    def wait_ready(self, r):
        g = self.g
        if r["wait_ready"] == "command":
            g.write(GPMI_CTRL0, CTRL0_RUN | CTRL0_WORD8 | CTRL0_WAIT_READY)
            if not g.wait(GPMI_CTRL0, CTRL0_RUN, 0, r["polls"]):
                return "the WAIT_FOR_READY transfer never ended"
        if not g.wait(GPMI_STAT, STAT_READY_CS0, STAT_READY_CS0, r["polls"]):
            return "the chip never said ready (STAT ready cs0)"
        return None

    def read_data(self, r, count, upto=None):
        """The read transfer of `count` bytes, then GPMI_DATA (only after STAT says data) for the
        first `upto` of them (default all). (bytes, why it stopped)."""
        g = self.g
        v = CTRL0_RUN | CTRL0_READ | CTRL0_DATA | count
        v |= (CTRL0_WORD8 if r["word8"] else 0) | (CTRL0_LOCK_CS if r["lock_cs"] else 0)
        v |= CTRL0_ADDRESS_INCREMENT if r["addr_incr"] else 0
        g.write(GPMI_CTRL0, v)
        got = []
        self.reads = 0
        step = r["data_width"] // 8
        tr = g.trace
        upto = count if upto is None else min(upto, count)
        while len(got) < upto:
            g.trace = tr and len(got) < 16
            if not g.wait(GPMI_STAT, STAT_FIFO_EMPTY, 0, r["polls"]):
                g.trace = tr
                return got, "no data came (STAT FIFO_EMPTY for %d reads) after %d bytes" % (r["polls"], len(got))
            w = g.data_read(r["data_width"])
            self.reads += 1
            # Low byte first: the first byte on the bus is bits 7..0 (checked against the installed
            # image's raw page with --compare, which also tries the other order).
            got += [w >> (8 * k) & 0xFF for k in range(step)]
        g.trace = tr
        if upto < count:
            self.out("  (read %d of the transfer's %d bytes, as asked (read_bytes); the transfer is left running: "
                     "the next start-up's GPMI reset ends it)" % (upto, count))
            return got, None
        if not g.wait(GPMI_CTRL0, CTRL0_RUN, 0, r["polls"]):
            return got, "all bytes came but RUN stayed set"
        return got, None

    def run(self, r, cmd, addrs, count, judge):
        """prepare, the command, ready, the read; a snapshot before and after each phase."""
        self.snapshot("before")
        for phase, fn in (("set-up", lambda: self.prepare(r)),
                          ("chip reset", lambda: self.chip_reset(r) if r["chip_reset"] else None),
                          ("command", lambda: self.command(r, cmd, addrs, 0x30 if cmd == 0x00 else None)),
                          ("ready", lambda: self.wait_ready(r) if cmd == 0x00 else None)):
            e = fn()
            self.snapshot("after " + phase)
            if e:
                self.out("FAIL at %s: %s" % (phase, e))
                return False, []
        upto = min(count, r["read_bytes"]) if r["read_bytes"] else count
        got, e = self.read_data(r, count, upto)
        self.snapshot("after the read")
        self.out("  bytes received: %d of %d asked (the transfer: %d), in %d GPMI_DATA reads of %d bits" % (
            len(got), upto, count, self.reads, r["data_width"]))
        if got:
            self.out("  first 64: " + " ".join("%02X" % b for b in got[:64]))
        if r["dump"] and got:
            hexdump(got, self.out)
        if e:
            self.out("FAIL at the read: %s" % e)
            return False, got
        ok, why = judge(got)
        self.out(("PASS: " if ok else "FAIL: ") + why)
        return ok, got

    def chip_reset(self, r):
        e = self.command(r, 0xFF, [])
        return e or self.wait_ready(dict(r, wait_ready="command"))

    def status(self, r):
        """READ STATUS: bit 7 clear = write-protected (the pin is seen by the chip)."""
        e = self.command(r, 0x70, [])
        if e:
            return None, e
        got, e = self.read_data(dict(r, count=4, data_width=32 if r["data_width"] == 32 else 8), 4)
        return (got[0] if got else None), e


def judge_id(got):
    if tuple(got[:2]) == NAND_ID:
        return True, "READID %s: Hynix 0xAD, device 0xDC as docs/HARDWARE.md (the PIO read works end to end)" % (
            " ".join("%02X" % b for b in got[:5]))
    if all(b == 0xFF for b in got):
        return False, "all 0xFF: nothing drove the bus (pads, chip select, or the chip not answering)"
    return False, "READID %s: not 0xAD 0xDC" % " ".join("%02X" % b for b in got[:5])


def judge_page(page):
    def j(got):
        raw = bytes(got)
        if all(b == 0xFF for b in raw):
            return True, "bytes arrived, all 0xFF (an erased page, or a bus reading nothing)"
        marks = []
        for what, pat in (("the loader's \"P1LD\" configuration", b"P1LD"), ("an IVT header (D1 00 20 4x)", b"\xd1\x00\x20")):
            at = raw.find(pat)
            if at >= 0:
                marks.append("%s at raw offset %d" % (what, at))
        if marks:
            return True, "bytes arrived: " + "; ".join(marks)
        if page == 1:
            return True, "bytes arrived (but no \"P1LD\" or IVT seen in page 1: wrong bytes, or not the loader's page)"
        return True, "bytes arrived"
    return j


# --- Commands ---------------------------------------------------------------------------------------

def cmd_regs(g, out):
    rows = [CCM_CCGR0, CCM_CCGR2, CCM_CCGR4, CCM_CS2CDR, ANALOG_PLL_SYS, ANALOG_PFD_528, 0x020D801C, 0x020D8008]
    tr, g.trace = g.trace, False
    vals = g.read_many(rows)
    for a, v in zip(rows, vals):
        out("%-20s 0x%08X  %s" % (name_of(a), v, decode(a, v)))
    if g.no_iomuxc:
        out("NAND pads: not read (--no-iomuxc)")
    elif not g.clocked("IOMUXC"):
        out("NAND pads: not read: the IOMUXC's clock gate (CCGR2 CG7) is off (`readid` ungates it)")
    else:
        mux = g.read_many([NAND_PAD_MUX + 4 * i for i in range(NAND_PADS)])
        ctl = g.read_many([NAND_PAD_CTL + 4 * i for i in range(NAND_PADS)])
        out("NAND pads (mux, pad control): " + ", ".join("%s %X/%05X" % (n, m, c)
                                                          for n, m, c in zip(PAD_NAMES, mux, ctl)))
    for block, regs in (("APBH", [APBH_CTRL0, APBH_CTRL1, APBH_CTRL2, APBH_VERSION]),
                        ("GPMI", [GPMI_CTRL0, GPMI_COMPARE, GPMI_ECCCTRL, GPMI_ECCCOUNT, GPMI_PAYLOAD, GPMI_AUXILIARY,
                                  GPMI_CTRL1, GPMI_TIMING0, GPMI_TIMING1, GPMI_TIMING2, GPMI_STAT, GPMI_DEBUG,
                                  GPMI_VERSION, GPMI_DEBUG2, GPMI_DEBUG3]),
                        ("BCH", [BCH_CTRL, BCH_STATUS0, BCH_MODE, BCH_LAYOUTSELECT, BCH_FLASH0LAYOUT0,
                                 BCH_FLASH0LAYOUT1, BCH_VERSION])):
        if not g.clocked(block):
            out("%s: clock gates off: not read (an access could stall; `readid` ungates them)" % block)
            continue
        c = g.read(regs[0])
        out("%-20s 0x%08X  %s" % (name_of(regs[0]), c, decode(regs[0], c)))
        if c & (SFTRST | CLKGATE):
            out("%s: in reset: its other registers not read" % block)
            continue
        for a, v in zip(regs[1:], g.read_many(regs[1:])):
            out("%-20s 0x%08X  %s" % (name_of(a), v, decode(a, v)))
    g.trace = tr
    return 0


def cmd_readid(g, out, r):
    p = Probe(g, out)
    out("== READID (0x90, address 0x00, 8 bytes read by PIO): expected AD DC ...")
    ok, _ = p.run(r, 0x90, [0x00], r["count"] or 8, judge_id)
    if ok:
        st, e = p.status(r)
        if st is not None:
            out("READ STATUS 0x%02X: %s" % (st, "write-protected (bit 7 clear): WP asserted, as wanted"
                                            if not st & 0x80 else "NOT write-protected (bit 7 set): the WP pin is not "
                                            "seen asserted; nothing writes, but report it"))
        else:
            out("READ STATUS: %s" % e)
    return 0 if ok else 1


def hexdump(data, out):
    for o in range(0, len(data), 32):
        out("  %04X: %s" % (o, " ".join("%02X" % b for b in data[o:o + 32])))


def reference_page(spec, page):
    """The raw page to compare with, from `FILE` or `FILE:OFFSET`: a raw NAND dump with 2112-byte
    pages (a one-block file, 64 pages, as the install kit's blockN.bin: page PAGE % 64; else page
    PAGE), or the bytes at OFFSET."""
    path, _, off = spec.rpartition(":") if re.search(r":(0x[0-9a-fA-F]+|\d+)$", spec) else (spec, "", "")
    with open(path, "rb") as f:
        data = f.read()
    if off:
        at = int(off, 0)
    elif len(data) == 64 * RAW:
        at = (page % 64) * RAW
    else:
        at = page * RAW
    ref = data[at:at + RAW]
    if len(ref) != RAW:
        raise Refused("%s: no 2112-byte page at offset %d (%d bytes)" % (path, at, len(data)))
    return ref, "%s at offset %d" % (path, at)


def compare(got, ref, where, out):
    """PASS when the bytes read equal the reference (a few flipped bits: what BCH corrects)."""
    n = min(len(got), len(ref))
    diff = [i for i in range(n) if got[i] != ref[i]]
    bits = sum(bin(got[i] ^ ref[i]).count("1") for i in diff)
    swapped = [got[i ^ 3] for i in range(n & ~3)]  # each 32-bit word's bytes in the other order
    same_swapped = sum(1 for i in range(n & ~3) if swapped[i] == ref[i])
    out("  compared with %s: %d of %d bytes equal, %d differ (%d bits)%s" % (
        where, n - len(diff), n, len(diff), bits,
        "; with each word's bytes the other way round: %d equal" % same_swapped))
    for i in diff[:16]:
        out("    offset %4d (0x%03X): read %02X, expected %02X" % (i, i, got[i], ref[i]))
    if n < len(ref):
        out("FAIL: only %d of the page's %d bytes read (--set read_bytes=0 reads all)" % (n, len(ref)))
        return False
    if not diff:
        out("PASS: the page is byte for byte the reference (low byte of each GPMI_DATA word first)")
        return True
    if bits <= 16:
        out("PASS (nearly): %d bit(s) differ, what BCH4 corrects (at most 4 a 512-byte chunk)" % bits)
        return True
    if same_swapped > n - len(diff):
        out("FAIL: the other byte order matches better: the bytes of a GPMI_DATA word are high byte first")
    else:
        out("FAIL: the bytes differ from the reference")
    return False


def cmd_read_page(g, out, page, names, sets, ref_spec=None):
    if not 0 <= page < 4096 * 64:
        raise Refused("page %d: outside the chip (4096 blocks x 64 pages)" % page)
    if names == ["all"]:
        names = ORDER
    ref = reference_page(ref_spec, page) if ref_spec else None
    if ref:
        # The whole page, unless --set read_bytes says otherwise.
        sets = ["read_bytes=0"] + [x for x in sets]
    results = []
    for n in names:
        r = recipe([n], sets)
        out("== read-page %d, variant %s: %s" % (page, n, VARIANTS[n][1]))
        p = Probe(g, out)
        try:
            ok, got = p.run(r, 0x00, [0, 0, page, page >> 8, page >> 16], r["count"] or RAW, judge_page(page))
        except DeviceError:
            results.append((n, "NO ANSWER (the downloader stalled?)"))
            raise
        if ok and ref:
            ok = compare(got, ref[0], ref[1], out)
        results.append((n, "PASS" if ok else "FAIL"))
    if len(results) > 1:
        out("== summary: " + ", ".join("%s %s" % x for x in results))
    return 0 if all(s == "PASS" for _, s in results) else 1


# Scripts: one op per line, '#' comments. Parsed and checked whole before anything is sent.
#   read ADDR [8|16|32]      write ADDR VALUE          cmd BYTE        addr BYTE
#   wait-ready               data N [8|32]             snapshot        startup [VARIANT]
#   sleep MS                 regs
def parse_script(text):
    ops = []
    probe = Guard(None, out=lambda s: None)
    for n, line in enumerate(text.splitlines(), 1):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        w = line.split()
        op, args = w[0], w[1:]
        try:
            if op == "read":
                a = int(args[0], 0)
                if not readable(a)[0] or a == GPMI_DATA:
                    raise Refused("read of 0x%08X: not readable (GPMI_DATA: use `data`)" % a)
                ops.append((n, op, a, int(args[1]) if len(args) > 1 else 32))
            elif op == "write":
                a, v = int(args[0], 0), int(args[1], 0)
                if a not in WRITABLE:
                    raise Refused("write of 0x%08X: not in WRITABLE" % a)
                if WRITABLE[a][1] == "nand":
                    raise Refused("GPMI_DATA: use `cmd` / `addr`")
                if a == GPMI_CTRL0:
                    Guard.check_ctrl0(v)
                name, rule, bits = WRITABLE[a]
                if rule in ("alias", "field", "ctrl1") and v & ~bits:
                    raise Refused("%s 0x%08X: only bits 0x%08X" % (name, v, bits))
                if rule == "zero" and v:
                    raise Refused("%s: only 0" % name)
                ops.append((n, op, a, v))
            elif op in ("cmd", "addr"):
                b = int(args[0], 0)
                probe.check_cycle(op == "addr", b)
                if op == "addr":
                    probe.pending -= 1
                    probe.addr_done += 1
                else:
                    probe.cmd, probe.pending, probe.addr_done = b, NAND_COMMANDS[b][1], 0
                ops.append((n, op, b))
            elif op == "data":
                cnt = int(args[0], 0)
                if not 0 < cnt <= 4 * RAW:
                    raise Refused("data: 1..%d bytes" % (4 * RAW))
                ops.append((n, op, cnt, int(args[1]) if len(args) > 1 else 32))
            elif op == "startup":
                ops.append((n, op, recipe(args[:1] or ["loader"])))
            elif op == "sleep":
                ops.append((n, op, min(int(args[0], 0), 10000)))
            elif op in ("wait-ready", "snapshot", "regs"):
                ops.append((n, op))
            else:
                raise Refused("unknown op %r" % op)
        except (IndexError, ValueError):
            raise Refused("line %d: %r: bad arguments" % (n, line))
        except Refused as e:
            raise Refused("line %d: %s" % (n, e))
    return ops


def cmd_script(g, out, text):
    ops = parse_script(text)
    out("== script: %d ops, all checked" % len(ops))
    p = Probe(g, out)
    r = dict(BASE)
    for op in ops:
        n, kind = op[0], op[1]
        out("  [line %d] %s" % (n, " ".join("0x%X" % x if isinstance(x, int) else str(x)
                                              for x in op[1:] if not isinstance(x, dict))))
        if kind == "read":
            v = g.read(op[2], op[3])
            out("    = 0x%08X  %s" % (v, decode(op[2], v)))
        elif kind == "write":
            g.write(op[2], op[3])
        elif kind in ("cmd", "addr"):
            e = g.cycle(kind == "addr", op[2], r["cmd_width"])
            if e:
                out("STOP: %s" % e)
                return 1
        elif kind == "data":
            got, e = p.read_data(dict(r, data_width=op[3]), op[2])
            out("    %d bytes: %s" % (len(got), " ".join("%02X" % b for b in got[:64])))
            if e:
                out("STOP: %s" % e)
                return 1
        elif kind == "wait-ready":
            e = p.wait_ready(r)
            if e:
                out("STOP: %s" % e)
                return 1
        elif kind == "snapshot":
            p.snapshot("line %d" % n)
        elif kind == "startup":
            r = op[2]
            e = p.prepare(r)
            if e:
                out("STOP: %s" % e)
                return 1
        elif kind == "sleep":
            g.dev.flush()
            time.sleep(op[2] / 1000)
        elif kind == "regs":
            cmd_regs(g, out)
    return 0


def find_device():
    found = []
    base = "/sys/bus/usb/devices"
    for d in sorted(os.listdir(base)) if os.path.isdir(base) else []:
        p = os.path.join(base, d)
        try:
            with open(os.path.join(p, "idVendor")) as f:
                v = f.read().strip()
            with open(os.path.join(p, "idProduct")) as f:
                pr = f.read().strip()
        except OSError:
            continue
        if (v, pr) == ("15a2", "0080"):
            found.append(p)
    if not found:
        raise DeviceError("no USB device 15a2:0080: the calculator is not in the USB loading mode (docs/GUIDE.md)")
    if len(found) > 1:
        raise DeviceError("%d devices 15a2:0080 connected: connect only the calculator" % len(found))
    with open(os.path.join(found[0], "busnum")) as f:
        bus = int(f.read())
    with open(os.path.join(found[0], "devnum")) as f:
        dev = int(f.read())
    node = "/dev/bus/usb/%03d/%03d" % (bus, dev)
    if not os.access(node, os.R_OK | os.W_OK):
        raise DeviceError("no permission on %s: the udev rule of docs/GUIDE.md, then replug" % node)
    return node


def find_uuu(root):
    p = subprocess.run([os.path.join(root, "tools/g2/ramboot/build-uuu.sh")], capture_output=True, text=True)
    if p.returncode != 0:
        raise DeviceError("uuu not built: tools/g2/ramboot/build-uuu.sh failed:\n" + p.stderr[-1000:])
    return p.stdout.strip().splitlines()[-1]


def main(argv=None, out=print):
    ap = argparse.ArgumentParser(prog="probe.py", description="SDP register probe of the G2's NAND read "
                                 "(tools/g2/probe/README.md)")
    ap.add_argument("--dry-run", action="store_true", help="a simulated SoC, no USB: prints the planned ops")
    ap.add_argument("--sim-fault", choices=["nodata", "keepbytes", "never_ready"], help="(dry run) a fault to simulate")
    ap.add_argument("--no-iomuxc", action="store_true", help="never access the IOMUXC (the NAND pads left as "
                    "the ROM left them)")
    ap.add_argument("-q", "--quiet", action="store_true", help="no per-access trace")
    ap.add_argument("--uuu", help="the uuu binary (default: tools/g2/ramboot/build-uuu.sh's)")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("regs")
    s = sub.add_parser("readid")
    s.add_argument("--variant", default="loader")
    s.add_argument("--set", action="append", default=[])
    s = sub.add_parser("read-page")
    s.add_argument("page", type=lambda x: int(x, 0))
    s.add_argument("--variant", default="loader")
    s.add_argument("--set", action="append", default=[])
    s.add_argument("--compare", metavar="FILE[:OFFSET]", help="a raw NAND dump to compare the page with (a "
                   "64-page blockN.bin: page PAGE %% 64); reads the whole page")
    s.add_argument("--dump", action="store_true", help="print every byte received")
    s = sub.add_parser("script")
    s.add_argument("file")
    sub.add_parser("variants")
    sub.add_parser("allowlist")
    a = ap.parse_args(argv)

    if a.cmd == "variants":
        for n in ORDER + ["again"]:
            out("%-16s %s" % (n, VARIANTS[n][1]))
        return 0
    if a.cmd == "allowlist":
        for addr, (n, rule, bits) in WRITABLE.items():
            out("0x%08X %-26s %-6s 0x%08X" % (addr, n, rule, bits))
        for c, (n, k) in NAND_COMMANDS.items():
            out("NAND 0x%02X %-12s %d address cycle(s)" % (c, n, k))
        return 0
    try:
        script = None
        if a.cmd == "script":
            with open(a.file) as f:
                script = f.read()
            parse_script(script)  # refused whole before any USB
        if a.cmd in ("readid", "read-page"):
            names = a.variant.split(",")
            if names != ["all"]:
                recipe(names, a.set)
        if a.dry_run:
            dev = Sim(SimSoC(a.sim_fault))
            out("[dry run: a simulated SoC (as after the loader's USB mode: GPMI clocks off); no USB device touched]")
        else:
            if hasattr(os, "geteuid") and os.geteuid() == 0:
                raise DeviceError("do not run this as root (the udev rule of docs/GUIDE.md gives your user access)")
            root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
            find_device()
            dev = Uuu(a.uuu or find_uuu(root), out)
        g = Guard(dev, out, trace=not a.quiet, no_iomuxc=a.no_iomuxc)
        if a.cmd == "regs":
            rc = cmd_regs(g, out)
        elif a.cmd == "readid":
            rc = cmd_readid(g, out, recipe(a.variant.split(","), a.set))
        elif a.cmd == "read-page":
            rc = cmd_read_page(g, out, a.page, a.variant.split(","), a.set + (["dump=1"] if a.dump else []),
                               a.compare)
        else:
            rc = cmd_script(g, out, script)
        dev.flush()
        out("[%d %s]" % (dev.runs, "uuu runs" if isinstance(dev, Uuu) else "read batches: a uuu run each on the device"))
        return rc
    except Refused as e:
        out("REFUSED: %s (nothing of it was sent)" % e)
        return 2
    except DeviceError as e:
        out("DEVICE: %s" % e)
        return 3


if __name__ == "__main__":
    sys.exit(main())
