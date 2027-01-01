#!/usr/bin/env python3
# Host tests of the SDP register probe (probe.py), against its simulated SoC and a fake uuu: no
# USB. Run: python3 -I tools/g2/probe/test_probe.py (tools/g2/check's tests run it too).
import importlib.util
import os
import stat
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True  # (no __pycache__ in the tree)

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("probe", os.path.join(HERE, "probe.py"))
P = importlib.util.module_from_spec(spec)
spec.loader.exec_module(P)


def guard(fault=None, ready=True):
    """A guard over a fresh simulated SoC; with `ready`, the GPMI started (the loader's start-up)."""
    lines = []
    g = P.Guard(P.Sim(P.SimSoC(fault)), out=lines.append)
    if ready:
        assert P.Probe(g, lines.append).prepare(P.recipe(["loader"])) is None
    return g, lines


def run(argv):
    lines = []
    rc = P.main(argv, out=lines.append)
    return rc, "\n".join(lines)


class Allowlist(unittest.TestCase):
    FORBIDDEN_WRITES = {
        0x020D8000: "SRC_SCR", 0x020D8040: "SRC_GPR9", 0x021BC000: "OCOTP", 0x021BC400: "OCOTP fuse",
        0x020CC038: "SNVS_LPCR", 0x02184000: "USB OTG1", 0x02184140: "USB USBCMD", 0x021B0000: "MMDC",
        0x00907000: "OCRAM (the ROM's / an image)", 0x00910000: "OCRAM (the ROM's data)", 0x021A0000: "I2C1",
        0x020BC000: "WDOG1", 0x01806090: "GPMI_TIMING2", 0x01806024: "GPMI_ECCCTRL_SET", 0x01808000: "BCH_CTRL",
        0x01804000: "APBH_CTRL0 (direct)", 0x01804100: "APBH channel", 0x020C8030: "ANALOG_PLL_SYS",
        0x020C4060: "CCM_CCOSR", 0x020E0000: "IOMUXC_GPR0", 0x020E01B8: "past the NAND pads",
        0x020C407C: "CCM_CCGR5", 0x80000000: "DRAM",
    }

    def test_forbidden_addresses_are_refused_before_anything_is_sent(self):
        g, _ = guard()
        sent = len(g.dev.soc.cycles), g.dev.soc.ops
        for a, n in self.FORBIDDEN_WRITES.items():
            with self.assertRaises(P.Refused, msg=n):
                g.write(a, 0)
            self.assertNotIn(a, P.WRITABLE, n)
        self.assertEqual(len(g.dev.soc.cycles), sent[0])

    def test_the_writable_list_is_only_ccm_iomuxc_nand_pads_and_the_three_nand_blocks(self):
        for a, (n, rule, bits) in P.WRITABLE.items():
            ok = a in (P.CCM_CCGR0, P.CCM_CCGR2, P.CCM_CCGR4, P.CCM_CS2CDR) or \
                P.NAND_PAD_MUX <= a < P.NAND_PAD_MUX + 64 or P.NAND_PAD_CTL <= a < P.NAND_PAD_CTL + 64 or \
                0x01804000 <= a < 0x0180A000
            self.assertTrue(ok, n)
        self.assertEqual(len(P.WRITABLE), 4 + 32 + 2 + 3 + 1 + 3 + 2 + 1 + 2)

    def test_bits_outside_an_entry_are_refused(self):
        g, _ = guard()
        with self.assertRaises(P.Refused):
            g.write(P.CCM_CCGR0, g.read(P.CCM_CCGR0) ^ 0x3)  # another clock gate
        with self.assertRaises(P.Refused):
            g.write(P.CCM_CCGR4, g.read(P.CCM_CCGR4) ^ 0x3)
        with self.assertRaises(P.Refused):
            g.write(P.CCM_CCGR2, g.read(P.CCM_CCGR2) ^ (3 << 12))  # OCOTP's gate, next to the IOMUXC's
        with self.assertRaises(P.Refused):
            g.write(P.NAND_PAD_MUX, 5)  # a GPIO
        with self.assertRaises(P.Refused):
            g.write(P.APBH_CTRL0_SET, 1)  # a channel's clock gate
        with self.assertRaises(P.Refused):
            g.write(P.BCH_CTRL_SET, 1)
        with self.assertRaises(P.Refused):
            g.write(P.GPMI_TIMING1, 0x1234)

    def test_the_write_protect_pin_can_never_be_released(self):
        g, _ = guard()
        for a, v in ((P.GPMI_CTRL1, P.CTRL1_DEV_RESET), (P.GPMI_CTRL1, P.CTRL1_LINUX | P.CTRL1_DEV_RESET),
                     (P.GPMI_CTRL1_SET, P.CTRL1_DEV_RESET), (P.GPMI_CTRL1_SET, 0xFFFFFFFF)):
            with self.assertRaises(P.Refused):
                g.write(a, v)
        self.assertFalse(g.read(P.GPMI_CTRL1) & P.CTRL1_DEV_RESET)
        with self.assertRaises(P.Refused):
            P.recipe(["loader"], ["ctrl1=0x8"])
        # Found set (as if something else had set it): cleared before any command.
        g.dev.soc.ctrl1 |= P.CTRL1_DEV_RESET
        g.known.clear()
        self.assertIsNone(g.cycle(False, 0x70))
        self.assertFalse(g.dev.soc.ctrl1 & P.CTRL1_DEV_RESET)

    def test_ctrl0_rules(self):
        g, _ = guard()
        for v in (P.CTRL0_RUN | P.CTRL0_WRITE | P.CTRL0_CLE | 1,  # a write transfer outside cycle
                  P.CTRL0_RUN | P.CTRL0_WRITE | P.CTRL0_DATA | 4,  # data out on the bus
                  P.CTRL0_RUN | P.CTRL0_UDMA, P.SFTRST, P.CTRL0_RUN | P.CTRL0_READ | (1 << 20),
                  P.CTRL0_RUN | P.CTRL0_READ | P.CTRL0_ALE | 4, P.CTRL0_RUN | P.CTRL0_READ_COMPARE):
            with self.assertRaises(P.Refused, msg=hex(v)):
                g.write(P.GPMI_CTRL0, v)
        with self.assertRaises(P.Refused):  # GPMI_DATA only through cycle
            g.write(P.GPMI_DATA, 0x00)


class NandCommands(unittest.TestCase):
    def test_only_read_commands_exist(self):
        self.assertEqual(sorted(P.NAND_COMMANDS), [0x00, 0x30, 0x70, 0x90, 0xFF])
        for c in (0x80, 0x10, 0x60, 0xD0, 0x85, 0xEF, 0x15, 0x11):
            self.assertIn(c, P.NAND_FORBIDDEN)
            self.assertNotIn(c, P.NAND_COMMANDS)

    def test_every_other_byte_is_refused_as_a_command(self):
        g, _ = guard(ready=False)
        for b in range(256):
            g.cmd, g.pending, g.addr_done = None, 0, 0
            if b in (0x00, 0x90, 0x70, 0xFF):
                g.check_cycle(False, b)
            else:
                with self.assertRaises(P.Refused, msg=hex(b)):
                    g.check_cycle(False, b)

    def test_sequencing(self):
        g, _ = guard(ready=False)
        with self.assertRaises(P.Refused):
            g.check_cycle(True, 0)  # an address with no command
        g.cmd, g.pending, g.addr_done = 0x00, 2, 3
        with self.assertRaises(P.Refused):
            g.check_cycle(False, 0x30)  # READSTART before the 5 addresses
        with self.assertRaises(P.Refused):
            g.check_cycle(False, 0x70)  # another command mid-address
        g.cmd, g.pending, g.addr_done = 0x90, 1, 0
        with self.assertRaises(P.Refused):
            g.check_cycle(True, 0x40)  # READID: 0x00 or 0x20 only


class Stalls(unittest.TestCase):
    def test_no_gpmi_access_while_its_clocks_are_off(self):
        g, _ = guard(ready=False)
        for a in (P.GPMI_STAT, P.GPMI_CTRL0, P.APBH_CTRL0, P.BCH_CTRL):
            with self.assertRaises(P.Refused):
                g.read(a)
        with self.assertRaises(P.Refused):
            g.write(P.GPMI_CTRL1_CLR, 1)
        self.assertEqual(g.dev.soc.ops, 2)  # only CCGR0 and CCGR4 were read

    def test_no_iomuxc_access_while_its_clock_is_off(self):
        # 2026-12-30: an SDP read of a NAND pad register reset the ROM's downloader.
        g, _ = guard(ready=False)
        for a in (P.NAND_PAD_MUX + 4, P.NAND_PAD_CTL):
            with self.assertRaises(P.Refused):
                g.read(a)
            with self.assertRaises(P.Refused):
                g.write(a, 0)
        self.assertEqual(g.dev.soc.ops, 1)  # only CCGR2 was read

    def test_readid_ungates_the_iomuxc_before_the_first_pad_access(self):
        rc, out = run(["--dry-run", "readid"])
        self.assertEqual(rc, 0, out)
        self.assertLess(out.index("wr CCM_CCGR2              : 0xFC0FFFFF"), out.index("IOMUXC_"))

    def test_no_iomuxc_touches_no_pad(self):
        for argv in (["readid"], ["regs"], ["read-page", "1"]):
            rc, out = run(["--dry-run", "--no-iomuxc"] + argv)
            self.assertEqual(rc, 0, out)
            self.assertNotIn("IOMUXC_", out)
            self.assertNotIn("CCM_CCGR2              :", out)

    def test_gpmi_data_needs_a_stat_saying_data_just_before(self):
        g, _ = guard()
        with self.assertRaises(P.Refused):
            g.data_read()
        with self.assertRaises(P.Refused):
            g.read(P.GPMI_DATA)
        g.read(P.GPMI_STAT)  # FIFO empty
        with self.assertRaises(P.Refused):
            g.data_read()

    def test_faults_give_a_fail_never_a_stall(self):
        for fault, want in (("nodata", "no data came"), ("keepbytes", "fifo kept bytes"),
                            ("never_ready", "")):
            rc, out = run(["--dry-run", "--sim-fault", fault, "-q", "read-page", "1"])
            self.assertEqual(rc, 1, out)
            self.assertIn("FAIL", out)
            self.assertIn(want, out)


class EndToEnd(unittest.TestCase):
    def test_readid_dry_run(self):
        rc, out = run(["--dry-run", "readid"])
        self.assertEqual(rc, 0, out)
        self.assertIn("no USB device touched", out)
        self.assertIn("PASS: READID AD DC 90 95 56", out)
        self.assertIn("write-protected (bit 7 clear)", out)
        self.assertIn("wr CCM_CCGR4", out)  # ungated first
        # The clocks come before the first GPMI access.
        self.assertLess(out.index("wr CCM_CCGR4              : 0xFF"), out.index("GPMI_CTRL"))

    def test_every_variant_reads_page_1_on_the_simulator_and_only_read_commands_reach_the_bus(self):
        lines = []
        soc = P.SimSoC()
        g = P.Guard(P.Sim(soc), out=lines.append)
        self.assertEqual(P.cmd_read_page(g, lines.append, 1, ["all"], []), 0, "\n".join(lines))
        self.assertTrue(all(b in P.NAND_COMMANDS for k, b in soc.cycles if k == "CLE"))
        self.assertIn(("CLE", 0x30), soc.cycles)

    def test_regs_on_a_gated_controller_reads_nothing_of_it(self):
        rc, out = run(["--dry-run", "regs"])
        self.assertEqual(rc, 0, out)
        self.assertIn("GPMI: clock gates off: not read", out)

    def test_variants_and_allowlist_list(self):
        rc, out = run(["variants"])
        self.assertEqual(rc, 0)
        for n in P.ORDER:
            self.assertIn(n, out)
        rc, out = run(["allowlist"])
        self.assertEqual(rc, 0)
        self.assertIn("NAND 0x30 READSTART", out)


class Compare(unittest.TestCase):
    def block(self, page1):
        """A one-block raw dump (64 pages of 2112 bytes) with `page1` as page 1."""
        f = tempfile.NamedTemporaryFile("wb", suffix=".bin", delete=False)
        f.write(bytes(P.RAW) + bytes(page1) + bytes(62 * P.RAW))
        f.close()
        self.addCleanup(os.unlink, f.name)
        return f.name

    def test_the_whole_page_is_read_low_byte_first_and_compared(self):
        page = P.SimSoC.page(1)
        rc, out = run(["--dry-run", "-q", "read-page", "1", "--compare", self.block(page)])
        self.assertEqual(rc, 0, out)
        self.assertIn("2112 of 2112 asked (the transfer: 2112), in 528 GPMI_DATA reads of 32 bits", out)
        self.assertIn("at offset 2112: 2112 of 2112 bytes equal", out)
        self.assertIn("PASS: the page is byte for byte the reference", out)

    def test_a_few_flipped_bits_pass_a_wrong_byte_order_is_named(self):
        page = P.SimSoC.page(1)
        page[100] ^= 1
        page[900] ^= 4
        rc, out = run(["--dry-run", "-q", "read-page", "1", "--compare", self.block(page)])
        self.assertEqual(rc, 0, out)
        self.assertIn("PASS (nearly): 2 bit(s) differ", out)
        sw = P.SimSoC.page(1)
        sw = [sw[i ^ 3] for i in range(P.RAW)]
        rc, out = run(["--dry-run", "-q", "read-page", "1", "--compare", self.block(sw)])
        self.assertEqual(rc, 1, out)
        self.assertIn("the other byte order matches better", out)

    def test_an_explicit_offset_and_a_dump(self):
        f = self.block(P.SimSoC.page(1))
        rc, out = run(["--dry-run", "-q", "read-page", "1", "--dump", "--compare", f + ":2112"])
        self.assertEqual(rc, 0, out)
        self.assertIn("  0820: ", out)  # the last line of the dump (offset 2080)
        rc, out = run(["--dry-run", "-q", "read-page", "1", "--compare", f + ":%d" % (63 * P.RAW + 1)])
        self.assertEqual(rc, 2, out)


class Scripts(unittest.TestCase):
    GOOD = """# READ STATUS by hand
startup loader
snapshot
cmd 0x70
data 4
read 0x018060B0
write 0x01806068 0x200   # CTRL1_CLR TIMEOUT_IRQ
cmd 0x00
addr 0
addr 0
addr 1
addr 0
addr 0
cmd 0x30
wait-ready
data 16 8
sleep 1
regs
"""

    def write(self, text):
        f = tempfile.NamedTemporaryFile("w", suffix=".probe", delete=False)
        f.write(text)
        f.close()
        self.addCleanup(os.unlink, f.name)
        return f.name

    def test_a_good_script_parses_and_runs_on_the_simulator(self):
        self.assertEqual(len(P.parse_script(self.GOOD)), 17)
        rc, out = run(["--dry-run", "script", self.write(self.GOOD)])
        self.assertEqual(rc, 0, out)
        self.assertIn("16 bytes: 01 08 0F", out)

    def test_bad_scripts_are_refused_whole(self):
        for bad in ("cmd 0x80", "cmd 0x60", "cmd 0xD0", "cmd 0x10", "cmd 0xEF", "cmd 0x85",
                    "write 0x020D8000 1", "write 0x021BC000 1", "write 0x018060A0 0x80", "write 0x01806064 8",
                    "write 0x01806060 0x8", "read 0x02184000", "read 0x018060A0", "addr 0", "cmd 0x30",
                    "cmd 0\naddr 0\ncmd 0x30", "jump 0x907000", "write 0x01806000 0x20820001",
                    "write 0x020E0178 5"):
            with self.assertRaises(P.Refused, msg=bad):
                P.parse_script("startup\n" + bad)
            rc, out = run(["--dry-run", "script", self.write("startup\ncmd 0x70\n" + bad)])
            self.assertEqual(rc, 2, bad)
            self.assertNotIn("wr ", out, bad)  # nothing ran


class UuuTransport(unittest.TestCase):
    def test_writes_are_queued_with_the_next_read_in_order_in_uuus_syntax(self):
        d = tempfile.mkdtemp()
        log = os.path.join(d, "scripts")
        fake = os.path.join(d, "uuu")
        with open(fake, "w") as f:
            f.write("#!%s\nimport re,sys\nt=open(sys.argv[-1]).read()\nopen(%r,'a').write(t+'--\\n')\n"
                    "[print('Value of address 0x%%s: 0x00000042' %% a) for a in "
                    "re.findall(r'rdmem -addr 0x([0-9A-F]+)', t)]\n" % (sys.executable, log))
        os.chmod(fake, stat.S_IRWXU)
        u = P.Uuu(fake)
        u.write(P.CCM_CCGR0, 32, 0x30)
        self.assertEqual(u.read_many([P.CCM_CCGR4, P.CCM_CS2CDR]), [0x42, 0x42])
        with open(log) as f:
            t = f.read()
        self.assertEqual(t, "uuu_version 1.5.0\nSDP: wrmem -addr 0x020C4068 -format 32 -value 0x00000030\n"
                            "SDP: rdmem -addr 0x020C4078 -format 32\nSDP: rdmem -addr 0x020C402C -format 32\n"
                            "SDP: done\n--\n")  # (without SDP: done uuu waits for more devices for ever)
        self.assertEqual(u.runs, 1)


class Source(unittest.TestCase):
    def test_one_path_to_the_device_for_writes_and_for_gpmi_data(self):
        with open(os.path.join(HERE, "probe.py")) as f:
            src = f.read()
        self.assertEqual(src.count("self.dev.write("), 1)
        self.assertEqual(src.count("self.dev.read_many([GPMI_DATA]"), 1)


if __name__ == "__main__":
    unittest.main(verbosity=1)
