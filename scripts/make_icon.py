#!/usr/bin/env python3
"""Generate ikon default KursorAI (PNG + ICO) hanya dengan stdlib.

Palet sama dengan UI: latar #0F172A, panel #1E293B, aksen #38BDF8,
putih #FFFFFF. Gambar: panah kursor aksen di atas kotak panel membulat.
Dipakai lokal dan di GitHub Actions (runner belum tentu punya Pillow).
"""
import struct
import zlib
from pathlib import Path

SIZE = 512
BG = (0x0F, 0x17, 0x2A, 255)
PANEL = (0x1E, 0x29, 0x3B, 255)
ACCENT = (0x38, 0xBD, 0xF8, 255)
WHITE = (0xFF, 0xFF, 0xFF, 255)


def in_rounded_rect(x, y, x0, y0, x1, y1, r):
    if x < x0 or x >= x1 or y < y0 or y >= y1:
        return False
    cx = min(max(x, x0 + r), x1 - r - 1)
    cy = min(max(y, y0 + r), y1 - r - 1)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def in_polygon(x, y, points):
    inside = False
    j = len(points) - 1
    for i, (xi, yi) in enumerate(points):
        xj, yj = points[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def render(size=SIZE):
    s = size / 512.0
    # Panah kursor klasik (koordinat ruang 512).
    arrow = [(176, 96), (176, 400), (256, 328), (304, 432), (368, 400),
             (320, 300), (416, 300)]
    arrow = [(x * s, y * s) for x, y in arrow]
    # Garis tepi putih: panah yang sedikit diperbesar dari titik beratnya.
    cx = sum(p[0] for p in arrow) / len(arrow)
    cy = sum(p[1] for p in arrow) / len(arrow)
    outline = [(cx + (x - cx) * 1.09, cy + (y - cy) * 1.09) for x, y in arrow]
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            color = BG
            if in_rounded_rect(x, y, 36 * s, 36 * s, 476 * s, 476 * s, 92 * s):
                color = PANEL
            if in_polygon(x, y, outline):
                color = WHITE
            if in_polygon(x, y, arrow):
                color = ACCENT
            pixels += bytes(color)
    return pixels


def png_bytes(size, pixels):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF))
    raw = b"".join(
        b"\x00" + bytes(pixels[y * size * 4:(y + 1) * size * 4])
        for y in range(size)
    )
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9))
            + chunk(b"IEND", b""))


def ico_bytes(png256):
    # ICO modern: satu entri PNG 256x256 tertanam.
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32,
                        len(png256), len(header) + 16)
    return header + entry + png256


def main():
    icons = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
    icons.mkdir(parents=True, exist_ok=True)
    (icons / "icon.png").write_bytes(png_bytes(SIZE, render(SIZE)))
    (icons / "icon.ico").write_bytes(ico_bytes(png_bytes(256, render(256))))
    print(f"ikon ditulis ke {icons}")


if __name__ == "__main__":
    main()
