#!/usr/bin/env python3
"""Lane V0-DIFF: compare the host's captures with real-game reference screenshots, view by view.

AI-assisted (Claude Code). BL2_MMO fork. Decision:
docs/decisions/2026-12/2026-12-08-09-reference-comparison-of-host-captures-v0-diff.md. How to take the references:
docs/TOOLING.md, "Reference screenshots for the visual comparison (V0-DIFF)".

`ow-host --game <install> --capture <views.toml> --out <dir>` (lane V0-VIEWS, crates/ow-host/src/capture.rs) writes
one PNG per named view, `<dir>/<name>.png`. The maintainer takes a real-game screenshot at each of the same viewpoints
and puts it in the reference folder as `<name>.png` (default `local/visual/reference/<set>/`, where <set> is the
views file's name without `views_` and `.toml`: `views_sanctuary.toml` -> `sanctuary`). This tool pairs the two by
view name and writes `report.md`, `report.json` and, per compared view, `<name>_compare.png` (host, reference, edge
overlay, colour difference) to the output folder. Views without a reference are listed as such: the tool runs, and
says so, with no references at all.

The score, per view (the tool's own measure; it ranks views, it does not say a view "looks like the game"):
- Both images are reduced to a work grid WORK_WIDTH wide (area average in linear light), then turned into CIE L*a*b*
  (public sRGB D65 formulas).
- **Edges:** Sobel gradient of L*; a pixel is an edge when its magnitude is in the image's own top EDGE_FRACTION and
  at least EDGE_FLOOR (each image's own threshold, so a global brightness or contrast change does not move the edges).
  Precision is the share of host edges within EDGE_RADIUS work pixels of a reference edge, recall the share of
  reference edges within EDGE_RADIUS of a host edge. Grown by EDGE_RADIUS, an edge mask covers a good share of the
  image, which unrelated edges would hit by chance, so each share is rescaled to (share - coverage) / (1 - coverage)
  (0 at chance, 1 when every edge matches); the edge score is the F1 of the two rescaled shares, at the best
  whole-pixel shift within SHIFT_RANGE (a hand-placed real-game camera is never exact). The shift is chosen by the
  sum of the F1s with masks grown by 0 to EDGE_RADIUS, which peaks where the edges coincide.
- **Colour:** at that shift, both work images are averaged over CELL x CELL cells and the CIE76 colour difference
  (Delta E) of each cell's mean is taken; the colour score is 1 / (1 + mean Delta E / 10), so a mean Delta E of 10 is
  0.5. Mean L*, a*, b* and chroma differences say which way the host is off (darker, greener, ...).
- **Score** = (edge score + colour score) / 2.
- **Scale hint:** the edge F1 is also searched over SCALES (the host image magnified about its centre). A clearly
  better scale suggests the field of view differs; it is reported with the vertical FOV it would mean, and does not
  change the score.

The reference screenshots and every output are game-derived: they stay under ignored local/ (AGENTS.md rule 1).

PNG is read with the standard library (8- and 16-bit grey, RGB, palette, with or without alpha; not interlaced).
Other formats (a JPEG screenshot) are read only when Pillow, already used by other tools here, is importable;
otherwise the report says to save the screenshot as PNG.

Usage:
  python3 tools/visual/compare.py --views tools/visual/views_sanctuary.toml --captures DIR
         [--reference DIR] [--out DIR] [--view NAME]...
"""

import argparse
import json
import math
import os
import struct
import sys
import tomllib
import zlib

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
WORK_WIDTH = 320          # work grid width, pixels
EDGE_FRACTION = 0.12      # share of an image's pixels that may be edges
EDGE_FLOOR = 8.0          # least Sobel magnitude of L* that is an edge
EDGE_RADIUS = 2           # match tolerance, work pixels (Chebyshev)
SHIFT_RANGE = 4           # alignment search, work pixels each way
CELL = 10                 # colour cell side, work pixels
SCALES = [round(0.80 + 0.025 * i, 3) for i in range(17)]   # 0.80 .. 1.20
HINT_GAIN = 0.05          # edge score a scale must gain over scale 1 to be reported
ASPECT_TOLERANCE = 0.01   # relative aspect difference that still compares
HOST_VFOV = 70.0          # crates/ow-host/src/camera.rs FOV_DEG (vertical)
REFERENCE_EXTENSIONS = (".png", ".jpg", ".jpeg", ".bmp")


# ---------------------------------------------------------------------------------------------------------------
# Images


class ImageError(ValueError):
    pass


def _unfilter(raw, width, height, bpp_bytes, stride):
    """The PNG row filters undone (PNG specification, section 9); a list of bytearray rows."""
    rows, prev = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind = raw[start]
        line = bytearray(raw[start + 1:start + 1 + stride])
        if kind == 0:
            pass
        elif kind == 1:
            for i in range(bpp_bytes, stride):
                line[i] = (line[i] + line[i - bpp_bytes]) & 255
        elif kind == 2:
            line = bytearray((a + b) & 255 for a, b in zip(line, prev))
        elif kind == 3:
            for i in range(stride):
                a = line[i - bpp_bytes] if i >= bpp_bytes else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 255
        elif kind == 4:
            for i in range(stride):
                if i >= bpp_bytes:
                    a, c = line[i - bpp_bytes], prev[i - bpp_bytes]
                else:
                    a = c = 0
                b = prev[i]
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        else:
            raise ImageError(f"unknown PNG filter {kind} on row {y}")
        rows.append(line)
        prev = line
    return rows


def read_png(data):
    """(width, height, rgb) of a PNG's bytes: rgb is a bytearray of 8-bit R, G, B, row by row (alpha dropped)."""
    if data[:8] != PNG_SIGNATURE:
        raise ImageError("not a PNG")
    pos, header, idat, palette, kinds = 8, None, [], None, []
    while pos < len(data):
        if pos + 8 > len(data):
            raise ImageError("truncated chunk header")
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        if pos + 12 + length > len(data):
            raise ImageError(f"truncated {kind.decode('ascii', 'replace')} chunk")
        body = data[pos + 8:pos + 8 + length]
        if zlib.crc32(kind + body) != struct.unpack(">I", data[pos + 8 + length:pos + 12 + length])[0]:
            raise ImageError(f"CRC fails in {kind.decode('ascii', 'replace')}")
        kinds.append(kind)
        if kind == b"IHDR" and length == 13:
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"PLTE":
            palette = body
        elif kind == b"IDAT":
            idat.append(body)
        pos += 12 + length
        if kind == b"IEND":
            break
    if not kinds or kinds[0] != b"IHDR" or kinds[-1] != b"IEND" or header is None or not idat:
        raise ImageError("chunks out of order or missing")
    width, height, depth, colour, _, _, interlace = header
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(colour)
    if channels is None or depth not in ((1, 2, 4, 8, 16) if colour in (0, 3) else (8, 16)):
        raise ImageError(f"unsupported PNG colour type {colour} at depth {depth}")
    if colour == 3 and depth != 8:
        raise ImageError("palette PNG below 8 bits per pixel is not read; save as 24-bit PNG")
    if colour == 0 and depth < 8:
        raise ImageError("grey PNG below 8 bits per pixel is not read; save as 24-bit PNG")
    if interlace:
        raise ImageError("interlaced PNG is not read; save without interlacing")
    if width == 0 or height == 0:
        raise ImageError("empty image")
    sample = depth // 8
    bpp_bytes = channels * sample
    stride = width * bpp_bytes
    try:
        raw = zlib.decompress(b"".join(idat))
    except zlib.error as e:
        raise ImageError(f"IDAT does not inflate ({e})")
    if len(raw) < height * (1 + stride):
        raise ImageError("IDAT inflates to too few bytes")
    rows = _unfilter(raw, width, height, bpp_bytes, stride)
    out = bytearray()
    for line in rows:
        if sample == 2:
            line = line[0::2]          # high byte of each 16-bit sample
        if colour == 2:
            out += line
        elif colour == 6:
            out += bytes(b for i, b in enumerate(line) if i % 4 != 3)
        elif colour == 0:
            out += bytes(v for g in line for v in (g, g, g))
        elif colour == 4:
            out += bytes(v for g in line[0::2] for v in (g, g, g))
        else:   # palette
            if palette is None:
                raise ImageError("palette PNG without PLTE")
            for idx in line:
                if 3 * idx + 3 > len(palette):
                    raise ImageError("palette index out of range")
                out += palette[3 * idx:3 * idx + 3]
    return width, height, out


def read_image(path):
    """(width, height, rgb) of an image file; PNG by the standard library, anything else through Pillow if present."""
    with open(path, "rb") as f:
        data = f.read()
    if data[:8] == PNG_SIGNATURE:
        return read_png(data)
    try:
        from PIL import Image  # optional: already used by other repository tools
    except ImportError:
        raise ImageError("not a PNG, and Pillow is not installed to read it: save the screenshot as PNG")
    try:
        with Image.open(path) as im:
            im = im.convert("RGB")
            return im.width, im.height, bytearray(im.tobytes())
    except Exception as e:   # Pillow raises many kinds
        raise ImageError(f"Pillow could not read it ({e})")


def write_png(path, width, height, rgb):
    """An 8-bit RGB PNG of `rgb` (bytes, row by row), filter 0."""
    stride = width * 3
    raw = b"".join(b"\x00" + bytes(rgb[y * stride:(y + 1) * stride]) for y in range(height))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    data = (PNG_SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))
    with open(path, "wb") as f:
        f.write(data)


# ---------------------------------------------------------------------------------------------------------------
# Colour


SRGB_TO_LINEAR = [(v / 12.92) if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in (i / 255.0 for i in range(256))]


def linear_to_srgb8(v):
    v = min(max(v, 0.0), 1.0)
    s = v * 12.92 if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
    return int(round(s * 255))


def _lab_f(t):
    return t ** (1 / 3) if t > 216 / 24389 else (24389 / 27 * t + 16) / 116


def linear_to_lab(r, g, b):
    """CIE L*a*b* (D65) of linear sRGB (public sRGB and CIE formulas)."""
    x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047
    y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b
    z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883
    fx, fy, fz = _lab_f(x), _lab_f(y), _lab_f(z)
    return 116 * fy - 16, 500 * (fx - fy), 200 * (fy - fz)


class Work:
    """An image reduced to the work grid: linear R, G, B and L*, a*, b* per pixel, flat lists of w * h."""

    def __init__(self, w, h, lin):
        self.w, self.h, self.lin = w, h, lin
        self.lab = [linear_to_lab(*p) for p in lin]


def work_size(width, height):
    w = min(WORK_WIDTH, width)
    return w, max(1, round(w * height / width))


def reduce(width, height, rgb, w, h):
    """Area average (in linear light) of an 8-bit RGB image onto a w x h grid."""
    lut = SRGB_TO_LINEAR
    xb = [x * width // w for x in range(w + 1)]
    yb = [y * height // h for y in range(h + 1)]
    out = []
    stride = width * 3
    for ty in range(h):
        acc = [[0.0] * w for _ in range(3)]
        y0, y1 = yb[ty], max(yb[ty + 1], yb[ty] + 1)
        for y in range(y0, y1):
            row = rgb[y * stride:(y + 1) * stride]
            for c in range(3):
                ch = [lut[v] for v in row[c::3]]
                a = acc[c]
                for tx in range(w):
                    x0, x1 = xb[tx], max(xb[tx + 1], xb[tx] + 1)
                    a[tx] += sum(ch[x0:x1])
        for tx in range(w):
            n = (max(xb[tx + 1], xb[tx] + 1) - xb[tx]) * (y1 - y0)
            out.append((acc[0][tx] / n, acc[1][tx] / n, acc[2][tx] / n))
    return Work(w, h, out)


# ---------------------------------------------------------------------------------------------------------------
# Edges


def edges(work):
    """(points, mask): the edge pixels of a work image (module documentation) as a list of (x, y) and a w*h bytearray."""
    w, h = work.w, work.h
    L = [p[0] for p in work.lab]
    mag = [0.0] * (w * h)
    for y in range(1, h - 1):
        for x in range(1, w - 1):
            i = y * w + x
            a, b, c = L[i - w - 1], L[i - w], L[i - w + 1]
            d, f = L[i - 1], L[i + 1]
            g, hh, k = L[i + w - 1], L[i + w], L[i + w + 1]
            gx = (c + 2 * f + k) - (a + 2 * d + g)
            gy = (g + 2 * hh + k) - (a + 2 * b + c)
            mag[i] = math.hypot(gx, gy)
    ranked = sorted(mag, reverse=True)
    cut = ranked[max(0, int(EDGE_FRACTION * len(ranked)) - 1)] if ranked else 0.0
    threshold = max(cut, EDGE_FLOOR)
    mask = bytearray(w * h)
    points = []
    for i, m in enumerate(mag):
        if m >= threshold and m > 0:
            mask[i] = 1
            points.append((i % w, i // w))
    return points, mask


def dilate(mask, w, h, r):
    """A binary w*h mask grown by r pixels (square neighbourhood)."""
    rows = bytearray(w * h)
    for y in range(h):
        base = y * w
        for x in range(w):
            if mask[base + x]:
                lo, hi = max(0, x - r), min(w, x + r + 1)
                rows[base + lo:base + hi] = b"\x01" * (hi - lo)
    out = bytearray(w * h)
    for y in range(h):
        base = y * w
        for x in range(w):
            if rows[base + x]:
                for yy in range(max(0, y - r), min(h, y + r + 1)):
                    out[yy * w + x] = 1
    return out


def edge_match(host_pts, ref_pts, host_dil, ref_dil, w, h, scale=1.0, dx=0, dy=0):
    """(precision, recall, f1) with the host image magnified by `scale` about the centre, then moved by (dx, dy).
    Precision and recall are the raw shares; f1 is taken over their above-chance forms ([`above_chance`])."""
    cx, cy = (w - 1) / 2, (h - 1) / 2

    def share(points, other, fwd):
        hit = total = 0
        for x, y in points:
            if fwd:
                u, v = cx + (x - cx) * scale + dx, cy + (y - cy) * scale + dy
            else:
                u, v = cx + (x - dx - cx) / scale, cy + (y - dy - cy) / scale
            u, v = int(round(u)), int(round(v))
            if 0 <= u < w and 0 <= v < h:
                total += 1
                hit += other[v * w + u]
        return hit / total if total else 0.0

    p = share(host_pts, ref_dil, True)
    r = share(ref_pts, host_dil, False)
    pc, rc = above_chance(p, ref_dil), above_chance(r, host_dil)
    f = 2 * pc * rc / (pc + rc) if pc + rc else 0.0
    return p, r, f


def coverage(dil):
    """The share of the image a grown edge mask covers: the precision (or recall) unrelated edges would get."""
    return sum(dil) / len(dil) if dil else 0.0


def above_chance(share, dil):
    """A match share with the chance level of the other image's grown mask taken out: 0 at chance, 1 when all match."""
    c = coverage(dil)
    return max(0.0, (share - c) / (1.0 - c)) if c < 1.0 else 0.0


def best_shift(host_pts, ref_pts, masks, w, h, scale=1.0, step=1):
    """((dx, dy), (p, r, f1)) of the best shift within SHIFT_RANGE. `masks` is a list of (host, reference) edge masks
    grown by 0, 1, ... EDGE_RADIUS: the shift with the highest sum of their F1s wins (the tight masks place it within
    the tolerance, where the EDGE_RADIUS F1 alone is flat), ties to the smaller shift. The match returned is the last
    (EDGE_RADIUS) pair's."""
    best = None
    for dy in range(-SHIFT_RANGE, SHIFT_RANGE + 1, step):
        for dx in range(-SHIFT_RANGE, SHIFT_RANGE + 1, step):
            ms = [edge_match(host_pts, ref_pts, hd, rd, w, h, scale, dx, dy) for hd, rd in masks]
            key = (round(sum(m[2] for m in ms), 9), -(abs(dx) + abs(dy)))
            if best is None or key > best[0]:
                best = (key, (dx, dy), ms[-1])
    return best[1], best[2]


# ---------------------------------------------------------------------------------------------------------------
# Comparison


def delta_e(a, b):
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


def colour_stats(host, ref, dx, dy):
    """Cell colour differences of host against reference with the host moved by (dx, dy) (module documentation)."""
    w, h = host.w, host.h
    cells = {}
    for y in range(h):
        v = y + dy
        if not 0 <= v < h:
            continue
        for x in range(w):
            u = x + dx
            if not 0 <= u < w:
                continue
            key = (u // CELL, v // CELL)
            c = cells.setdefault(key, [0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])
            c[0] += 1
            hp, rp = host.lin[y * w + x], ref.lin[v * w + u]
            for k in range(3):
                c[1][k] += hp[k]
                c[2][k] += rp[k]
    diffs, dl, da, db, dc = [], [], [], [], []
    regions = [[[] for _ in range(3)] for _ in range(3)]
    ncx, ncy = max(1, -(-w // CELL)), max(1, -(-h // CELL))
    for (cx, cy), (n, hs, rs) in sorted(cells.items()):
        hl = linear_to_lab(*(s / n for s in hs))
        rl = linear_to_lab(*(s / n for s in rs))
        e = delta_e(hl, rl)
        diffs.append(e)
        dl.append(hl[0] - rl[0])
        da.append(hl[1] - rl[1])
        db.append(hl[2] - rl[2])
        dc.append(math.hypot(hl[1], hl[2]) - math.hypot(rl[1], rl[2]))
        regions[min(2, cy * 3 // ncy)][min(2, cx * 3 // ncx)].append(e)
    if not diffs:
        return None
    s = sorted(diffs)
    mean = sum(diffs) / len(diffs)
    return {
        "cells": len(diffs),
        "mean_delta_e": mean,
        "median_delta_e": s[len(s) // 2],
        "p90_delta_e": s[min(len(s) - 1, int(0.9 * len(s)))],
        "mean_dL": sum(dl) / len(dl),
        "mean_da": sum(da) / len(da),
        "mean_db": sum(db) / len(db),
        "mean_dchroma": sum(dc) / len(dc),
        "regions": [[(sum(r) / len(r)) if r else None for r in row] for row in regions],
        "score": 1.0 / (1.0 + mean / 10.0),
    }


def vfov_for_scale(scale):
    """The vertical FOV of a view whose content is `scale` times the host's (host vertical HOST_VFOV)."""
    return math.degrees(2 * math.atan(math.tan(math.radians(HOST_VFOV / 2)) / scale))


def compare_images(host_img, ref_img):
    """The comparison of two decoded images (width, height, rgb); a dict with the numbers, or 'refused' with why."""
    hw, hh, hrgb = host_img
    rw, rh, rrgb = ref_img
    ha, ra = hw / hh, rw / rh
    if abs(ha - ra) / ha > ASPECT_TOLERANCE:
        return {"refused": f"aspect differs: host {hw}x{hh}, reference {rw}x{rh}; take the screenshot at {hw}x{hh}"}
    w, h = work_size(hw, hh)
    host = reduce(hw, hh, hrgb, w, h)
    ref = reduce(rw, rh, rrgb, w, h)
    hp, hm = edges(host)
    rp, rm = edges(ref)
    masks = [(hm, rm)] + [(dilate(hm, w, h, k), dilate(rm, w, h, k)) for k in range(1, EDGE_RADIUS + 1)]
    hd, rd = masks[-1]
    (dx, dy), (p, r, f) = best_shift(hp, rp, masks, w, h)
    colour = colour_stats(host, ref, dx, dy)
    # Scale hint: a coarse shift grid at each scale (EDGE_RADIUS masks only), then the best scale's fine shift.
    best_scale = (1.0, f)
    for s in SCALES:
        if s == 1.0:
            continue
        _, m = best_shift(hp, rp, masks[-1:], w, h, s, step=2)
        if m[2] > best_scale[1] + 1e-9:
            best_scale = (s, m[2])
    hint = None
    if best_scale[0] != 1.0:
        (sx, sy), m = best_shift(hp, rp, masks, w, h, best_scale[0])
        if m[2] >= f + HINT_GAIN:
            hint = {"scale": best_scale[0], "edge_f1": m[2], "shift": [sx, sy],
                    "reference_vfov_deg": vfov_for_scale(best_scale[0])}
    edge_score = f
    colour_score = colour["score"] if colour else 0.0
    full = hw / w
    return {
        "work_size": [w, h],
        "shift_work_px": [dx, dy],
        "shift_capture_px": [round(dx * full), round(dy * full)],
        "edges": {"host": len(hp), "reference": len(rp), "precision": p, "recall": r, "f1": f,
                  "chance_precision": coverage(rd), "chance_recall": coverage(hd)},
        "colour": colour,
        "edge_score": edge_score,
        "colour_score": colour_score,
        "score": (edge_score + colour_score) / 2,
        "scale_hint": hint,
        "_work": (host, ref, hm, rm, dx, dy),
    }


def heat(e):
    """Black -> red -> yellow -> white over Delta E 0 -> 30."""
    t = min(max(e / 30.0, 0.0), 1.0) * 3
    return (int(255 * min(t, 1)), int(255 * min(max(t - 1, 0), 1)), int(255 * min(max(t - 2, 0), 1)))


def compare_sheet(result):
    """(width, height, rgb) of a 2 x 2 sheet: host, reference, edge overlay (host red, reference green, both
    yellow; at the chosen shift), per-pixel Delta E heat map."""
    host, ref, hm, rm, dx, dy = result["_work"]
    w, h = host.w, host.h
    W, H = 2 * w, 2 * h
    out = bytearray(W * H * 3)

    def put(x, y, c):
        i = (y * W + x) * 3
        out[i:i + 3] = bytes(c)

    for y in range(h):
        for x in range(w):
            i = y * w + x
            put(x, y, [linear_to_srgb8(v) for v in host.lin[i]])
            put(w + x, y, [linear_to_srgb8(v) for v in ref.lin[i]])
            u, v = x + dx, y + dy
            inside = 0 <= u < w and 0 <= v < h
            he = hm[i]
            re = rm[v * w + u] if inside else 0
            put(x, h + y, (255 if he else 0, 255 if re else 0, 0) if inside else (40, 40, 80))
            put(w + x, h + y, heat(delta_e(host.lab[i], ref.lab[v * w + u])) if inside else (40, 40, 80))
    return W, H, out


# ---------------------------------------------------------------------------------------------------------------
# Views, folders and the report


def read_views(path):
    """(map, (width, height), [view dicts]) from a V0-VIEWS views file (crates/ow-host/src/capture.rs format)."""
    with open(path, "rb") as f:
        data = tomllib.load(f)
    views = data.get("view", [])
    if not views:
        raise ValueError(f"{path}: no [[view]] tables")
    size = (int(data.get("width", 1280)), int(data.get("height", 720)))
    return data.get("map"), size, views


def pose(view):
    """(position, yaw, pitch) in degrees of a view, from yaw/pitch or look_at (yaw 0 faces +X, 90 faces +Y)."""
    pos = [float(v) for v in view["position"]]
    if "look_at" in view:
        t = [float(v) for v in view["look_at"]]
        d = [t[i] - pos[i] for i in range(3)]
        yaw = math.degrees(math.atan2(d[1], d[0]))
        pitch = math.degrees(math.atan2(d[2], math.hypot(d[0], d[1])))
    else:
        yaw, pitch = float(view.get("yaw", 0.0)), float(view.get("pitch", 0.0))
    return pos, yaw, pitch


def rotator_units(deg):
    """The unsigned 16-bit rotator value of an angle (65536 to the turn), as the game stores it."""
    return int(round(deg * 65536 / 360)) % 65536


def set_name(views_path):
    stem = os.path.splitext(os.path.basename(views_path))[0]
    return stem[len("views_"):] if stem.startswith("views_") else stem


def find_reference(folder, name):
    for ext in REFERENCE_EXTENSIONS:
        for cand in (name + ext, name + ext.upper()):
            p = os.path.join(folder, cand)
            if os.path.isfile(p):
                return p
    return None


def fmt(v, nd=3):
    return "-" if v is None else f"{v:.{nd}f}"


def run(views_path, captures, reference, out, only=()):
    """Compare every view (or those in `only`); write the report; return the report dict."""
    map_name, size, views = read_views(views_path)
    names = [v["name"] for v in views]
    missing = [n for n in only if n not in names]
    if missing:
        raise ValueError(f"no view named {', '.join(missing)} in {views_path}")
    os.makedirs(out, exist_ok=True)
    ref_present = os.path.isdir(reference)
    known = set(names)
    stray = []
    if ref_present:
        for f in sorted(os.listdir(reference)):
            stem, ext = os.path.splitext(f)
            if ext.lower() in REFERENCE_EXTENSIONS and stem not in known:
                stray.append(f)
    rows = []
    for view in views:
        name = view["name"]
        if only and name not in only:
            continue
        pos, yaw, pitch = pose(view)
        row = {"view": name, "position": pos, "yaw_deg": yaw, "pitch_deg": pitch,
               "yaw_units": rotator_units(yaw), "pitch_units": rotator_units(pitch)}
        cap = os.path.join(captures, name + ".png")
        ref = find_reference(reference, name) if ref_present else None
        row["capture"] = cap if os.path.isfile(cap) else None
        row["reference"] = ref
        if ref is None:
            row["status"] = "no reference"
        elif row["capture"] is None:
            row["status"] = "no capture"
        else:
            try:
                host_img = read_image(cap)
            except (ImageError, OSError) as e:
                row["status"] = f"capture unreadable: {e}"
                host_img = None
            try:
                ref_img = read_image(ref) if host_img else None
            except (ImageError, OSError) as e:
                row["status"] = f"reference unreadable: {e}"
                ref_img = None
            if host_img and ref_img:
                row["capture_size"] = list(host_img[:2])
                row["reference_size"] = list(ref_img[:2])
                if list(host_img[:2]) != list(size):
                    row["note"] = f"capture is {host_img[0]}x{host_img[1]}, the views file asks {size[0]}x{size[1]}"
                res = compare_images(host_img, ref_img)
                if "refused" in res:
                    row["status"] = "refused: " + res["refused"]
                else:
                    row["status"] = "compared"
                    sheet = os.path.join(out, name + "_compare.png")
                    write_png(sheet, *compare_sheet(res))
                    res.pop("_work")
                    res["sheet"] = sheet
                    row.update(res)
        rows.append(row)
    compared = [r for r in rows if r["status"] == "compared"]
    report = {
        "views_file": views_path, "map": map_name, "size": list(size), "captures": captures,
        "reference": reference, "reference_folder_exists": ref_present, "views": len(rows),
        "compared": len(compared), "stray_references": stray, "rows": rows,
        "settings": {"work_width": WORK_WIDTH, "edge_fraction": EDGE_FRACTION, "edge_floor": EDGE_FLOOR,
                     "edge_radius": EDGE_RADIUS, "shift_range": SHIFT_RANGE, "cell": CELL,
                     "scales": [SCALES[0], SCALES[-1]], "host_vfov_deg": HOST_VFOV},
    }
    with open(os.path.join(out, "report.json"), "w", encoding="utf-8") as f:
        json.dump(report, f, indent=1)
    with open(os.path.join(out, "report.md"), "w", encoding="utf-8") as f:
        f.write(render_markdown(report))
    return report


def summary_line(report):
    if not report["reference_folder_exists"]:
        return (f"No references: the folder {report['reference']} does not exist. 0 of {report['views']} views "
                f"compared (docs/TOOLING.md, \"Reference screenshots for the visual comparison (V0-DIFF)\").")
    if report["compared"] == 0:
        return (f"No references compared: {report['reference']} holds no readable screenshot named after a view. "
                f"0 of {report['views']} views compared.")
    return f"{report['compared']} of {report['views']} views compared against {report['reference']}."


def render_markdown(report):
    L = ["# Host captures against real-game references (V0-DIFF)", "",
         "Generated by tools/visual/compare.py (AI-assisted, Claude Code). Game-derived output: keep under local/.", "",
         f"- Views file: `{report['views_file']}` (map {report['map']}, {report['size'][0]}x{report['size'][1]})",
         f"- Captures: `{report['captures']}`",
         f"- References: `{report['reference']}`", "",
         f"**{summary_line(report)}**", ""]
    if report["stray_references"]:
        L += ["Reference files named after no view (ignored): " + ", ".join(report["stray_references"]), ""]
    compared = sorted((r for r in report["rows"] if r["status"] == "compared"), key=lambda r: r["score"])
    if compared:
        L += ["## Scores (worst first)", "",
              "The tool's own measure: it ranks views; it does not say a view looks like the game.", "",
              "| View | Score | Edge F1 | Edge P / R (chance) | Colour | Mean dE | dL* | da* | db* | Shift (px) | Scale hint |",
              "|---|---|---|---|---|---|---|---|---|---|---|"]
        for r in compared:
            c = r["colour"] or {}
            e = r["edges"]
            hint = r["scale_hint"]
            hs = (f"x{hint['scale']} (F1 {hint['edge_f1']:.3f}; ref vFOV ~{hint['reference_vfov_deg']:.1f})"
                  if hint else "none")
            L.append(f"| {r['view']} | {r['score']:.3f} | {e['f1']:.3f} | {e['precision']:.2f} / {e['recall']:.2f} "
                     f"({e['chance_precision']:.2f} / {e['chance_recall']:.2f}) "
                     f"| {r['colour_score']:.3f} | {fmt(c.get('mean_delta_e'), 1)} | {fmt(c.get('mean_dL'), 1)} "
                     f"| {fmt(c.get('mean_da'), 1)} | {fmt(c.get('mean_db'), 1)} "
                     f"| {r['shift_capture_px'][0]}, {r['shift_capture_px'][1]} | {hs} |")
        L += ["", "Edge F1 is over the above-chance shares; P / R are the raw shares, with in brackets the share "
              "unrelated edges would match by chance.",
              "dL*, da*, db*: host minus reference, means over cells (negative dL* = host darker; da* > 0 redder, "
              "< 0 greener; db* > 0 yellower, < 0 bluer).", ""]
        L += ["## Mean Delta E by screen third", ""]
        for r in compared:
            reg = (r["colour"] or {}).get("regions")
            if not reg:
                continue
            L += [f"{r['view']} (top row first): " + " / ".join(", ".join(fmt(v, 1) for v in row) for row in reg)]
        L += ["", "Each compared view has a sheet `<view>_compare.png`: host, reference; edge overlay (host red, "
              "reference green, both yellow); Delta E heat map (black 0, red 10, yellow 20, white 30+).", ""]
    L += ["## Every view", "", "| View | Status | Capture | Reference |", "|---|---|---|---|"]
    for r in report["rows"]:
        L.append(f"| {r['view']} | {r['status']}{(' (' + r['note'] + ')') if r.get('note') else ''} "
                 f"| {'yes' if r['capture'] else 'missing'} | {os.path.basename(r['reference']) if r['reference'] else '-'} |")
    L += ["", "## Viewpoints to match in the real game", "",
          f"Resolution {report['size'][0]}x{report['size'][1]}; the host's vertical field of view is "
          f"{HOST_VFOV:g} degrees. Position in uu (camera, not feet); yaw and pitch in degrees and in rotator units "
          "(65536 to the turn).", "",
          "| View | Position (x, y, z) | Yaw | Pitch | Yaw units | Pitch units |", "|---|---|---|---|---|---|"]
    for r in report["rows"]:
        p = r["position"]
        L.append(f"| {r['view']} | {p[0]:g}, {p[1]:g}, {p[2]:g} | {r['yaw_deg']:.2f} | {r['pitch_deg']:.2f} "
                 f"| {r['yaw_units']} | {r['pitch_units']} |")
    s = report["settings"]
    L += ["", f"Settings: work width {s['work_width']}, edges top {s['edge_fraction']} at least {s['edge_floor']}, "
          f"radius {s['edge_radius']}, shift +-{s['shift_range']}, cell {s['cell']}, scales {s['scales'][0]} to "
          f"{s['scales'][1]}.", ""]
    return "\n".join(L)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--views", default="tools/visual/views_sanctuary.toml", help="V0-VIEWS views file")
    ap.add_argument("--captures", default="local/visual/capture", help="the folder ow-host --capture wrote")
    ap.add_argument("--reference", help="reference screenshots (default local/visual/reference/<set>)")
    ap.add_argument("--out", help="report folder (default local/visual/compare/<set>)")
    ap.add_argument("--view", action="append", default=[], help="compare only this view (repeatable)")
    a = ap.parse_args(argv)
    if not os.path.isfile(a.views):
        print(f"compare: no views file {a.views}", file=sys.stderr)
        return 2
    name = set_name(a.views)
    reference = a.reference or os.path.join("local", "visual", "reference", name)
    out = a.out or os.path.join("local", "visual", "compare", name)
    try:
        report = run(a.views, a.captures, reference, out, a.view)
    except (ValueError, tomllib.TOMLDecodeError) as e:
        print(f"compare: {e}", file=sys.stderr)
        return 2
    print(f"compare: {summary_line(report)}")
    for r in report["rows"]:
        if r["status"] == "compared":
            c = r["colour"] or {}
            print(f"compare view {r['view']}: score {r['score']:.3f} edge F1 {r['edges']['f1']:.3f} "
                  f"colour {r['colour_score']:.3f} mean dE {fmt(c.get('mean_delta_e'), 1)} "
                  f"shift {r['shift_capture_px']}"
                  + (f" scale hint x{r['scale_hint']['scale']}" if r["scale_hint"] else ""))
        else:
            print(f"compare view {r['view']}: {r['status']}")
    print(f"compare: report {os.path.join(out, 'report.md')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
