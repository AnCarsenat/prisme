#!/usr/bin/env python3
"""Compares a framebuffer dumped from QEMU (XRGB8888, little-endian words: B, G, R, X bytes) with
a golden PNG (8-bit RGB, as platform/g2-loader's host test writes it). Prints the number of
pixels that differ; exit status 0 only when the sizes match and no pixel differs. Standard
library only (zlib), so the QEMU test needs nothing installed.

    python3 -I fb-vs-png.py FRAMEBUFFER.fb GOLDEN.png
"""
import struct
import sys
import zlib


def png_rgb(data):
    assert data[:8] == b'\x89PNG\r\n\x1a\n', 'not a PNG'
    i, idat, w, h = 8, b'', 0, 0
    while i < len(data):
        n, t = struct.unpack('>I4s', data[i:i + 8])
        body = data[i + 8:i + 8 + n]
        if t == b'IHDR':
            w, h, depth, ctype, _, _, interlace = struct.unpack('>IIBBBBB', body)
            assert (depth, ctype, interlace) == (8, 2, 0), 'only 8-bit RGB, not interlaced'
        elif t == b'IDAT':
            idat += body
        i += 12 + n
    raw, stride, prev, rows = zlib.decompress(idat), w * 3, bytearray(w * 3), []
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - 3] if x >= 3 else 0
            b = prev[x]
            c = prev[x - 3] if x >= 3 else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line))
        prev = line
    return w, h, rows


def main():
    fb = open(sys.argv[1], 'rb').read()
    w, h, rows = png_rgb(open(sys.argv[2], 'rb').read())
    if len(fb) != w * h * 4:
        print('size %d, want %d' % (len(fb), w * h * 4))
        return 1
    diff = 0
    for y, r in enumerate(rows):
        for x in range(w):
            k = (y * w + x) * 4
            if (fb[k + 2], fb[k + 1], fb[k]) != (r[3 * x], r[3 * x + 1], r[3 * x + 2]):
                diff += 1
    print(diff)
    return 0 if diff == 0 else 1


if __name__ == '__main__':
    sys.exit(main())
