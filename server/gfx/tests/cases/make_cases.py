"""Writes the pictures of this folder, which studioPngDiff converts in every mode with both converters
(README.md there): each tries a mistake, or a limit, the examples' pictures do not reach. Run it from
anywhere with python3; it writes next to itself and needs nothing but Python."""

import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def png(name, width, height, ctype, rows, palette=None, depth=8, interlace=0, idat=None, trns=None):
    """rows: the bytes of each row of pixels, without the filter byte (filter 0 is written)."""
    raw = b"".join(b"\x00" + bytes(r) for r in rows)
    out = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, depth, ctype, 0, 0, interlace))
    if palette is not None:
        out += chunk(b"PLTE", b"".join(bytes(c) for c in palette))
    if trns is not None:
        out += chunk(b"tRNS", trns)
    out += chunk(b"IDAT", zlib.compress(raw) if idat is None else idat) + chunk(b"IEND", b"")
    with open(os.path.join(HERE, name + ".png"), "wb") as f:
        f.write(out)


def grey_palette(n):
    return [(i * 255 // max(1, n - 1),) * 3 for i in range(n)]


# the reader's mistakes
with open(os.path.join(HERE, "not-a-png.png"), "wb") as f:
    f.write(b"GIF89a, not a PNG\n")
png("depth-16", 8, 8, 0, [[0, 0] * 8] * 8, depth=16)
png("interlaced", 8, 8, 0, [[0] * 8] * 8, interlace=1)
png("no-palette", 8, 8, 3, [[0] * 8] * 8)
png("short-data", 8, 8, 0, [[0] * 8] * 8, idat=zlib.compress(b"\x00" + bytes(8) * 3))
good = zlib.compress(b"".join(b"\x00" + bytes(8) for _ in range(8)))
png("data-check", 8, 8, 0, [], idat=good[:-1] + bytes([good[-1] ^ 1]))

# colour types the examples do not have: grey, and grey with alpha (alpha 0 is colour 0)
png("grey", 8, 8, 0, [[(x * 32 + y) & 0xFF for x in range(8)] for y in range(8)])
png("grey-alpha", 8, 8, 4, [[v for x in range(8) for v in (x * 30, 0 if x == 0 else 255)] for y in range(8)])

# colours: 16 and 17 besides the transparent one, 255 and 256 for 8 bits a pixel
png("rgb-15", 16, 8, 2, [[v for x in range(16) for v in (x * 16, 0, 0)] for y in range(8)])
png("rgb-16", 16, 8, 2, [[v for x in range(16) for v in (x * 16 + 8, 0, 0)] for y in range(8)])
png("rgb-255", 128, 16, 2, [[v for x in range(128) for v in (min(254, x + 128 * (y // 8)), 1, 2)] for y in range(16)])
png("rgb-256", 128, 16, 2, [[v for x in range(128) for v in (x + 128 * (y // 8), 1, 2)] for y in range(16)])

# sizes: not a multiple of 8; a palette strip wider than 16 colours
png("width-12", 12, 8, 3, [[1] * 12] * 8, palette=grey_palette(16))
png("strip-20", 20, 1, 3, [list(range(20))], palette=grey_palette(20))
png("strip-20-black", 20, 1, 3, [list(range(16)) + [0] * 4], palette=grey_palette(20))
png("strip-20-again", 20, 1, 3, [[x % 16 for x in range(20)]], palette=grey_palette(16))
png("strip-8", 8, 1, 2, [[v for x in range(8) for v in (x * 30, 255 - x * 30, 7)]])

# indices: 4 for two bits a pixel, past the palette, a transparent colour in tRNS
png("index-4", 8, 8, 3, [[x % 5 for x in range(8)]] * 8, palette=grey_palette(5))
png("past-palette", 1024, 8, 3, [[3] * 1024] * 8, palette=grey_palette(2))
png("trns", 8, 8, 3, [[x % 3 for x in range(8)]] * 8, palette=grey_palette(3), trns=b"\x00\x80")

# mode 7: index 200 (past 255 from colour 129 on), 384 different tiles, 1024 x 1032
png("mode7-200", 1024, 8, 3, [[200] * 1024] * 8, palette=grey_palette(256))
rows = [[1] * 1024 for _ in range(24)]
for k in range(384):
    rows[(k // 128) * 8][(k % 128) * 8] = k // 32 + 1
    rows[(k // 128) * 8][(k % 128) * 8 + 1] = k % 32 + 1
png("mode7-384-tiles", 1024, 24, 3, rows, palette=grey_palette(256))
png("mode7-high", 1024, 1032, 3, [[0] * 1024] * 1032, palette=grey_palette(2))
