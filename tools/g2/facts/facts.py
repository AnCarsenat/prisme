#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only hardware facts for phase 4b, from U-Boot's prompt (Python standard library only).

    facts.py --log FILE [--id 0525:a4a7] [--timeout 120]

Waits for the calculator's U-Boot console (USB CDC ACM 0525:a4a7, interface 00: the RAM-boot
kit's U-Boot, started by ramboot.sh --no-console), stops its autoboot (it sends Enter until the
prompt shows), then sends only U-Boot's memory DISPLAY commands (md.l / md.w: reads) listed in
COMMANDS, and logs everything to FILE. It leaves U-Boot at its prompt: press RESET afterwards.
Nothing is written anywhere: md only reads, and no other command is sent.
"""

import argparse
import os
import select
import sys
import termios
import time
import tty

# (what, command). Only md.l / md.w: U-Boot's read-only memory display.
COMMANDS = [
    ("SRC_SCR SRC_SBMR1 SRC_SRSR (reset status: bit 0 POR_B, 3 user reset, 4 WDOG1, 7 WDOG3)", "md.l 0x020d8000 3"),
    ("SRC_SBMR2", "md.l 0x020d801c 1"),
    ("SRC_GPR1..GPR10 (GPR3..GPR8: the loader's breadcrumb, read-crumbs.sh decodes it; GPR9/GPR10: boot-mode override, bit 30 persistent secondary boot)", "md.l 0x020d8020 10"),
    ("SNVS 0x00..0xbf (HPSR at 0x14: BTN bit 6; LPCR 0x38; LPSR 0x4c; LPGPR 0x68, 0x90..0x9c)", "md.l 0x020cc000 0x30"),
    ("WDOG1 WCR WSR WRSR WICR WMCR (16-bit; WRSR: reset reason)", "md.w 0x020bc000 5"),
    ("KPP KPCR KPSR KDDR KPDR (16-bit)", "md.w 0x020b8000 4"),
    ("CCM_CCGR4 CCGR5 (GPMI and KPP clock gates)", "md.l 0x020c4078 2"),
    ("OCRAM 0x00900000..0x009000ff (the ROM's area)", "md.l 0x00900000 0x40"),
    ("OCRAM 0x00907000..0x009070ff (the loader image's first bytes, if still there)", "md.l 0x00907000 0x40"),
    ("OCRAM 0x00907400..0x009074cf (the loader's IVT and configuration, if still there)", "md.l 0x00907400 0x34"),
    ("OCRAM 0x00918000 (where loaders before the 4b fix kept their breadcrumb; the ROM's MMU table area)", "md.l 0x00918000 8"),
    ("OCRAM 0x0091f000..0x0091ffff (the top: U-Boot's early stack)", "md.l 0x0091f000 0x40"),
]


def find_port(ids, iface="00"):
    base = "/sys/class/tty"
    try:
        names = sorted(n for n in os.listdir(base) if n.startswith("ttyACM"))
    except OSError:
        return None
    for name in names:
        dev = os.path.realpath(os.path.join(base, name, "device"))
        for d in (dev, os.path.dirname(dev), os.path.dirname(os.path.dirname(dev))):
            try:
                with open(os.path.join(d, "idVendor")) as f:
                    vid = f.read().strip()
                with open(os.path.join(d, "idProduct")) as f:
                    pid = f.read().strip()
            except OSError:
                continue
            if f"{vid}:{pid}" in ids:
                try:
                    with open(os.path.join(dev, "bInterfaceNumber")) as f:
                        if f.read().strip() != iface:
                            break
                except OSError:
                    pass
                return "/dev/" + name
            break
    return None


def read_until(fd, log, needle, timeout):
    buf = b""
    end = time.time() + timeout
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.2)
        if r:
            try:
                chunk = os.read(fd, 4096)
            except OSError:
                return buf, False
            if not chunk:
                return buf, False
            buf += chunk
            log.write(chunk)
            log.flush()
            sys.stdout.write(chunk.decode(errors="replace"))
            sys.stdout.flush()
            if needle in buf:
                return buf, True
    return buf, False


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--log", required=True)
    ap.add_argument("--id", default="0525:a4a7")
    ap.add_argument("--timeout", type=int, default=120)
    a = ap.parse_args()
    print(f"waiting for the U-Boot console ({a.id}), up to {a.timeout} s ...")
    end = time.time() + a.timeout
    port = None
    while time.time() < end and port is None:
        port = find_port({a.id})
        time.sleep(0.3)
    if port is None:
        print("facts: no U-Boot console appeared", file=sys.stderr)
        return 1
    time.sleep(1)
    fd = os.open(port, os.O_RDWR | os.O_NOCTTY)
    tty.setraw(fd)
    attrs = termios.tcgetattr(fd)
    attrs[3] &= ~termios.ECHO
    termios.tcsetattr(fd, termios.TCSANOW, attrs)
    with open(a.log, "ab") as log:
        log.write(f"\n== facts {time.strftime('%Y-%m-%d %H:%M:%S')} on {port}\n".encode())
        # Stop the autoboot: Enter until the prompt.
        ok = False
        for _ in range(60):
            os.write(fd, b"\r")
            _, ok = read_until(fd, log, b"=> ", 0.5)
            if ok:
                break
        if not ok:
            print("\nfacts: no U-Boot prompt (autoboot not stopped?)", file=sys.stderr)
            return 1
        for what, cmd in COMMANDS:
            assert cmd.startswith(("md.l ", "md.w ")), cmd
            log.write(f"\n-- {what}\n".encode())
            print(f"\n-- {what}")
            os.write(fd, cmd.encode() + b"\r")
            read_until(fd, log, b"=> ", 10)
        log.write(b"\n== end of facts (U-Boot left at its prompt)\n")
    os.close(fd)
    print(f"\nfacts: logged to {a.log}. U-Boot is at its prompt: press RESET to leave.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
