#!/usr/bin/env python3
"""Generate the Tauri host icons from scratch (pure Python stdlib, no PIL).

Why this exists: the repo is sometimes pushed through a text-only channel
that cannot carry binary files, so the icon binaries may be missing after a
clone. Running this script regenerates every file referenced by
``examples/host-tauri/src-tauri/tauri.conf.json``:

    python3 scripts/gen-icon.py            # write into src-tauri/icons/
    python3 scripts/gen-icon.py --out DIR  # write somewhere else (testing)

Outputs: icon.png (512), 32x32.png, 128x128.png, 128x128@2x.png (256),
icon.ico (16..256 PNG entries, Windows) and icon.icns (16..1024 PNG
entries, macOS). The artwork is a cream double-eighth-note inside a ring on
a deep-teal rounded square, drawn analytically at 1024x1024 and box
downscaled, so output is deterministic byte-for-byte on any platform.
"""

import argparse
import math
import struct
import sys
import zlib
from pathlib import Path

MASTER = 1024  # render resolution; every output is a box downscale of this

# Colours (RGBA)
BG_TOP = (13, 79, 66)       # deep teal
BG_BOTTOM = (21, 154, 124)  # green-teal
CREAM = (255, 247, 230)
RING = (255, 247, 230)


def _inside_rounded_rect(x, y, half, radius):
    qx = abs(x) - (half - radius)
    qy = abs(y) - (half - radius)
    if qx <= 0 and qy <= 0:
        return True
    if qx > radius or qy > radius:
        return False
    return (max(qx, 0.0) ** 2 + max(qy, 0.0) ** 2) <= radius * radius


def _inside_ellipse(x, y, cx, cy, rx, ry, cos_a, sin_a):
    dx, dy = x - cx, y - cy
    u = dx * cos_a + dy * sin_a
    v = -dx * sin_a + dy * cos_a
    return (u / rx) ** 2 + (v / ry) ** 2 <= 1.0


def _inside_polygon(x, y, pts):
    inside = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def render_master(size=MASTER):
    """Return RGBA bytes for the icon at ``size`` x ``size``.

    Coordinates are normalised to [-1, 1]; y grows downwards (image space),
    so the note heads sit at positive y and stems rise to negative y.
    A 2x2 supersample per pixel keeps edges smooth before downscaling.
    """
    # Double eighth note geometry
    head_a = (-0.30, 0.34)   # left note head centre
    head_b = (0.24, 0.22)    # right note head centre
    head_rx, head_ry = 0.20, 0.145
    tilt = math.radians(-18)
    cos_a, sin_a = math.cos(tilt), math.sin(tilt)
    stem_w = 0.075
    stem_a_x = head_a[0] + 0.145          # left stem, right side of head A
    stem_b_x = head_b[0] + 0.145          # right stem
    beam = [                              # slanted beam joining the stems
        (stem_a_x, -0.34),
        (stem_b_x + stem_w, -0.46),
        (stem_b_x + stem_w, -0.27),
        (stem_a_x, -0.15),
    ]
    ring_r, ring_w = 0.80, 0.032

    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            r_acc = g_acc = b_acc = a_acc = 0
            for sy in (-0.25, 0.25):
                y = ((py + 0.5 + sy) / size) * 2.0 - 1.0
                for sx in (-0.25, 0.25):
                    x = ((px + 0.5 + sx) / size) * 2.0 - 1.0
                    if not _inside_rounded_rect(x, y, 0.96, 0.24):
                        continue  # transparent corner
                    # Diagonal gradient background
                    t = (x + y + 2.0) / 4.0
                    r = BG_TOP[0] + (BG_BOTTOM[0] - BG_TOP[0]) * t
                    g = BG_TOP[1] + (BG_BOTTOM[1] - BG_TOP[1]) * t
                    b = BG_TOP[2] + (BG_BOTTOM[2] - BG_TOP[2]) * t
                    # Ring
                    d = math.hypot(x, y)
                    if abs(d - ring_r) <= ring_w:
                        r, g, b = RING
                    # Note: heads, stems, beam
                    note = (
                        _inside_ellipse(x, y, *head_a, head_rx, head_ry, cos_a, sin_a)
                        or _inside_ellipse(x, y, *head_b, head_rx, head_ry, cos_a, sin_a)
                        or (stem_a_x <= x <= stem_a_x + stem_w and -0.34 <= y <= head_a[1])
                        or (stem_b_x <= x <= stem_b_x + stem_w and -0.46 <= y <= head_b[1])
                        or _inside_polygon(x, y, beam)
                    )
                    if note:
                        r, g, b = CREAM
                    r_acc += r
                    g_acc += g
                    b_acc += b
                    a_acc += 255
            if a_acc == 0:
                row += b"\x00\x00\x00\x00"
            else:
                # Un-premultiply-ish: average colour over covered samples,
                # alpha = coverage. Good enough for icon edges.
                n = a_acc / 255.0
                row += bytes((
                    min(255, round(r_acc / n)),
                    min(255, round(g_acc / n)),
                    min(255, round(b_acc / n)),
                    round(a_acc / 4),
                ))
        rows.append(bytes(row))
    return rows  # list of RGBA scanlines, no filter bytes


def downscale(rows, src, dst):
    """Box-downscale RGBA scanlines from src x src to dst x dst."""
    assert src % dst == 0, f"{src} not a multiple of {dst}"
    step = src // dst
    out = []
    for oy in range(dst):
        row = bytearray()
        for ox in range(dst):
            acc = [0, 0, 0, 0]
            for dy in range(step):
                src_row = rows[oy * step + dy]
                base = ox * step * 4
                for dx in range(step):
                    i = base + dx * 4
                    acc[0] += src_row[i]
                    acc[1] += src_row[i + 1]
                    acc[2] += src_row[i + 2]
                    acc[3] += src_row[i + 3]
            n = step * step
            row += bytes(round(v / n) for v in acc)
        out.append(bytes(row))
    return out


def encode_png(rows, size):
    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)  # RGBA
    raw = b"".join(b"\x00" + row for row in rows)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def encode_ico(png_by_size):
    """ICO container with PNG-compressed entries (Windows Vista+)."""
    sizes = sorted(png_by_size)
    header = struct.pack("<HHH", 0, 1, len(sizes))
    offset = len(header) + 16 * len(sizes)
    entries = b""
    blobs = b""
    for s in sizes:
        png = png_by_size[s]
        entries += struct.pack(
            "<BBBBHHII",
            0 if s >= 256 else s,  # width byte, 0 means 256
            0 if s >= 256 else s,  # height byte
            0, 0,                  # palette colours, reserved
            1, 32,                 # planes, bits per pixel
            len(png), offset,
        )
        blobs += png
        offset += len(png)
    return header + entries + blobs


def encode_icns(png_by_size):
    """ICNS container with PNG entries (macOS 10.7+ types)."""
    type_by_size = {16: b"icp4", 32: b"icp5", 64: b"icp6", 128: b"ic07",
                    256: b"ic08", 512: b"ic09", 1024: b"ic10"}
    body = b""
    for s in sorted(png_by_size):
        png = png_by_size[s]
        body += type_by_size[s] + struct.pack(">I", len(png) + 8) + png
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def main(argv=None):
    repo_root = Path(__file__).resolve().parent.parent
    default_out = repo_root / "examples/host-tauri/src-tauri/icons"
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", type=Path, default=default_out,
                    help=f"output directory (default: {default_out})")
    args = ap.parse_args(argv)

    print(f"rendering {MASTER}x{MASTER} master ...")
    master = render_master()
    png_by_size = {}
    for size in (16, 32, 64, 128, 256, 512, 1024):
        rows = master if size == MASTER else downscale(master, MASTER, size)
        png_by_size[size] = encode_png(rows, size)

    args.out.mkdir(parents=True, exist_ok=True)
    files = {
        "icon.png": png_by_size[512],
        "32x32.png": png_by_size[32],
        "128x128.png": png_by_size[128],
        "128x128@2x.png": png_by_size[256],
        "icon.ico": encode_ico({s: png_by_size[s]
                                 for s in (16, 32, 64, 128, 256)}),
        "icon.icns": encode_icns({s: png_by_size[s]
                                   for s in (16, 32, 64, 128, 256, 512, 1024)}),
    }
    for name, data in files.items():
        path = args.out / name
        path.write_bytes(data)
        print(f"  {path}  ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
