#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""A tiny serial terminal for the G2's USB console, with a log file. Python standard library only.

    console.py --log FILE [--id 0525:a4a7] [--no-input]

Waits for a USB serial port (CDC ACM) with that vendor:product id, opens it, and connects it to
this terminal (a bare line feed is shown as CR LF); everything the calculator prints also goes
to FILE, as received. When the port disappears
(U-Boot hands over to Linux, which brings up its own USB serial port), it waits for the next one
and carries on. Ctrl-] quits. With several ports on the device (the NAND backup kit's Linux has a
second one, its data port) the console is the one on interface 00. --no-input: log only, nothing
is read from this terminal (tools/g2/backup/backup.sh runs it so, in the background, until it is
stopped).

It only reads and writes the serial port: it cannot reach the calculator's storage.
"""

import argparse
import os
import select
import sys
import termios
import time
import tty

QUIT = b"\x1d"  # Ctrl-]


def find_port(ids, iface="00"):
    base = "/sys/class/tty"
    try:
        names = sorted(n for n in os.listdir(base) if n.startswith("ttyACM"))
    except OSError:
        return None
    for name in names:
        dev = os.path.realpath(os.path.join(base, name, "device"))
        # The interface directory's parent is the USB device, which has idVendor/idProduct.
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


def crlf(data, prev):
    """Lone LF -> CR LF for the terminal (the early kernel console sends bare LF, which a raw
    terminal shows as a staircase). `prev` is the last byte of the previous chunk."""
    out = bytearray()
    for b in data:
        if b == 0x0A and prev != 0x0D:
            out.append(0x0D)
        out.append(b)
        prev = b
    return bytes(out), prev


def raw_port(fd):
    attrs = termios.tcgetattr(fd)
    attrs[0] = 0  # iflag
    attrs[1] = 0  # oflag
    attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
    attrs[3] = 0  # lflag
    attrs[4] = attrs[5] = termios.B115200
    attrs[6][termios.VMIN] = 0
    attrs[6][termios.VTIME] = 0
    termios.tcsetattr(fd, termios.TCSANOW, attrs)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--log", required=True)
    ap.add_argument("--id", action="append", default=None, help="vendor:product (repeatable)")
    ap.add_argument("--no-input", action="store_true", help="log only; read nothing from this terminal")
    a = ap.parse_args()
    ids = a.id or ["0525:a4a7"]
    log = open(a.log, "ab", buffering=0)
    stdin = sys.stdin.fileno()
    saved = termios.tcgetattr(stdin) if os.isatty(stdin) and not a.no_input else None
    inputs = [] if a.no_input else [stdin]

    def note(msg):
        line = f"\r\n[console: {msg}]\r\n".encode()
        os.write(sys.stdout.fileno(), line)
        log.write(line)

    try:
        if saved:
            tty.setraw(stdin)
        note(f"waiting for the calculator's USB serial port ({', '.join(ids)}); Ctrl-] quits")
        while True:
            port = find_port(ids)
            if not port:
                r, _, _ = select.select(inputs, [], [], 0.3)
                if r and QUIT in os.read(stdin, 64):
                    return 0
                continue
            try:
                fd = os.open(port, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
                raw_port(fd)
            except OSError as e:
                note(f"cannot open {port}: {e} (permissions? see docs/GUIDE.md)")
                time.sleep(1)
                continue
            note(f"connected to {port}, log: {a.log}")
            prev = 0x0D
            try:
                while True:
                    r, _, _ = select.select(inputs + [fd], [], [], 1.0)
                    if fd in r:
                        data = os.read(fd, 4096)
                        if not data:
                            raise OSError("port closed")
                        shown, prev = crlf(data, prev)
                        os.write(sys.stdout.fileno(), shown)
                        log.write(data)
                    if stdin in r:
                        data = os.read(stdin, 64)
                        if QUIT in data:
                            return 0
                        os.write(fd, data)
            except OSError:
                os.close(fd)
                note(f"{port} went away (normal when U-Boot starts Linux); waiting for the next port")
    finally:
        if saved:
            termios.tcsetattr(stdin, termios.TCSADRAIN, saved)
        log.close()


if __name__ == "__main__":
    sys.exit(main())
