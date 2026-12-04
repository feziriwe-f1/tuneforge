#!/usr/bin/env python3
"""Generate TuneForge icon assets (pure stdlib): assets/icon.ico, icon_256.png, icon_64.rgba."""
import math
import os
import struct
import zlib

BASE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(BASE, "assets")
S = 1024
R = 0.225  # corner radius, fraction of size

TOP = (255, 158, 84)
BOT = (240, 94, 24)
BOLT = (255, 249, 240)

# lightning bolt in normalized coordinates
BOLT_PTS = [
    (0.590, 0.070),
    (0.245, 0.555),
    (0.452, 0.555),
    (0.370, 0.930),
    (0.760, 0.400),
    (0.525, 0.400),
]


def in_poly(x, y, poly):
    inside = False
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y):
            xcross = (xj - xi) * (y - yi) / (yj - yi) + xi
            if x < xcross:
                inside = not inside
        j = i
    return inside


def inside_round_rect(x, y):
    r = R
    if r <= x <= 1 - r or r <= y <= 1 - r:
        return 0 <= x <= 1 and 0 <= y <= 1
    cx = r if x < r else 1 - r
    cy = r if y < r else 1 - r
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def render(size):
    px = []
    for j in range(size):
        y = (j + 0.5) / size
        row = []
        for i in range(size):
            x = (i + 0.5) / size
            if not inside_round_rect(x, y):
                row.append((0, 0, 0, 0))
                continue
            t = y
            col = tuple(int(TOP[k] + (BOT[k] - TOP[k]) * t) for k in range(3))
            if in_poly(x, y, BOLT_PTS):
                col = BOLT
            row.append((col[0], col[1], col[2], 255))
        px.append(row)
    return px


def downsample(px):
    h = len(px)
    w = len(px[0])
    nh, nw = h // 2, w // 2
    out = []
    for j in range(nh):
        row = []
        for i in range(nw):
            acc = [0, 0, 0, 0]
            for dj in (0, 1):
                for di in (0, 1):
                    p = px[2 * j + dj][2 * i + di]
                    for k in range(4):
                        acc[k] += p[k]
            row.append(tuple(v // 4 for v in acc))
        out.append(row)
    return out


def png_bytes(px):
    h = len(px)
    w = len(px[0])
    raw = b"".join(
        b"\x00" + b"".join(bytes(px[j][i]) for i in range(w)) for j in range(h)
    )

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def bmp_entry(px):
    h = len(px)
    w = len(px[0])
    rows = []
    for j in range(h - 1, -1, -1):
        row = b"".join(
            bytes((px[j][i][2], px[j][i][1], px[j][i][0], px[j][i][3]))
            for i in range(w)
        )
        rows.append(row)
    pixels = b"".join(rows)
    mask_row = ((w + 31) // 32) * 4
    mask = b"\x00" * (mask_row * h)
    info = struct.pack(
        "<IiiHHIIiiII",
        40, w, h * 2, 1, 32, 0, len(pixels), 0, 0, 0, 0
    )
    return info + pixels + mask


def main():
    os.makedirs(OUT, exist_ok=True)
    base = render(S)
    levels = {S: base}
    cur = base
    size = S
    while size > 16:
        nxt = downsample(cur)
        size //= 2
        levels[size] = nxt
        cur = nxt
    # 24 px for ico (render directly from 32 via averaging would be 16/32 only; render separate)
    levels[24] = render(24)
    # icon_64 rgba
    px64 = levels[64]
    with open(os.path.join(OUT, "icon_64.rgba"), "wb") as f:
        f.write(bytes(c for row in px64 for p in row for c in p))
    # png 256
    with open(os.path.join(OUT, "icon_256.png"), "wb") as f:
        f.write(png_bytes(levels[256]))
    # ico (BMP entries)
    sizes = [256, 128, 64, 48, 32, 24, 16]
    blobs = []
    for s in sizes:
        pxs = levels.get(s)
        if pxs is None:
            pxs = render(s)
        data = bmp_entry(pxs)
        w = 0 if s == 256 else s
        blobs.append((w, w, data))
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    entries = b""
    body = b""
    for w, h, data in blobs:
        entries += struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(data), offset)
        body += data
        offset += len(data)
    with open(os.path.join(OUT, "icon.ico"), "wb") as f:
        f.write(header + entries + body)
    print("icon.ico", os.path.getsize(os.path.join(OUT, "icon.ico")), "bytes")
    print("icon_64.rgba", os.path.getsize(os.path.join(OUT, "icon_64.rgba")), "bytes")
    print("icon_256.png", os.path.getsize(os.path.join(OUT, "icon_256.png")), "bytes")


if __name__ == "__main__":
    main()
