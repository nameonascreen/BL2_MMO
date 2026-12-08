#!/usr/bin/env python3
"""Lane V0-DIFF: tests for tools/visual/compare.py on invented images only (rule 9).

AI-assisted (Claude Code). BL2_MMO fork. Every image here is drawn by `scene()` below from invented shapes and colours.
"""

import io
import os
import struct
import sys
import tempfile
import unittest
import zlib
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compare  # noqa: E402

W, H = 640, 360


def scene(w=W, h=H, shift=(0, 0), scale=1.0, tint=(1.0, 1.0, 1.0), boxes=None):
    """An invented picture: a vertical sky-to-ground gradient and a few flat boxes. `scale` magnifies the content about
    the centre, `shift` moves it (pixels), `tint` multiplies each channel."""
    boxes = boxes if boxes is not None else [
        (0.10, 0.45, 0.30, 0.90, (180, 60, 40)),
        (0.40, 0.30, 0.55, 0.85, (40, 140, 70)),
        (0.62, 0.55, 0.92, 0.80, (60, 70, 190)),
        (0.70, 0.10, 0.78, 0.40, (230, 220, 90)),
    ]
    cx, cy = (w - 1) / 2, (h - 1) / 2
    out = bytearray(w * h * 3)
    for y in range(h):
        for x in range(w):
            # The point of the unscaled, unshifted picture this pixel shows.
            u = (cx + (x - shift[0] - cx) / scale) / w
            v = (cy + (y - shift[1] - cy) / scale) / h
            col = (int(90 + 100 * v), int(130 + 60 * v), int(210 - 120 * v))
            for x0, y0, x1, y1, c in boxes:
                if x0 <= u < x1 and y0 <= v < y1:
                    col = c
            i = (y * w + x) * 3
            out[i:i + 3] = bytes(min(255, int(col[k] * tint[k])) for k in range(3))
    return w, h, out


def encode_png(w, h, pixels, colour=2, depth=8, filters=(0,), palette=None):
    """A PNG of raw samples `pixels` (bytes per row = w * channels * depth / 8), cycling the given row filters."""
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[colour]
    bpp = channels * depth // 8
    stride = w * bpp
    raw, prev = bytearray(), bytearray(stride)
    for y in range(h):
        line = pixels[y * stride:(y + 1) * stride]
        kind = filters[y % len(filters)]
        enc = bytearray(stride)
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if kind == 0:
                p = 0
            elif kind == 1:
                p = a
            elif kind == 2:
                p = b
            elif kind == 3:
                p = (a + b) >> 1
            else:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                p = a if pa <= pb and pa <= pc else b if pb <= pc else c
            enc[i] = (line[i] - p) & 255
        raw += bytes([kind]) + enc
        prev = bytearray(line)

    def chunk(k, body):
        return struct.pack(">I", len(body)) + k + body + struct.pack(">I", zlib.crc32(k + body))

    data = compare.PNG_SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, depth, colour, 0, 0, 0))
    if palette is not None:
        data += chunk(b"PLTE", palette)
    return data + chunk(b"IDAT", zlib.compress(bytes(raw))) + chunk(b"IEND", b"")


class PngTest(unittest.TestCase):
    def test_round_trip_and_every_filter(self):
        w, h = 7, 5
        rgb = bytes((x * 37 + y * 11 + c * 5) & 255 for y in range(h) for x in range(w) for c in range(3))
        for f in range(5):
            self.assertEqual(compare.read_png(encode_png(w, h, rgb, filters=(f,))), (w, h, bytearray(rgb)))
        self.assertEqual(compare.read_png(encode_png(w, h, rgb, filters=(4, 3, 1, 2, 0)))[2], bytearray(rgb))
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "a.png")
            compare.write_png(p, w, h, rgb)
            self.assertEqual(compare.read_image(p), (w, h, bytearray(rgb)))

    def test_other_colour_types(self):
        w, h = 4, 3
        rgb = bytes((x * 50 + y * 20 + c) & 255 for y in range(h) for x in range(w) for c in range(3))
        rgba = bytes(v for i in range(w * h) for v in (*rgb[3 * i:3 * i + 3], 99))
        self.assertEqual(compare.read_png(encode_png(w, h, rgba, colour=6, filters=(1, 4)))[2], bytearray(rgb))
        grey = bytes(range(10, 10 + w * h))
        self.assertEqual(compare.read_png(encode_png(w, h, grey, colour=0))[2],
                         bytearray(v for g in grey for v in (g, g, g)))
        grey_alpha = bytes(v for g in grey for v in (g, 7))
        self.assertEqual(compare.read_png(encode_png(w, h, grey_alpha, colour=4, filters=(4,)))[2],
                         bytearray(v for g in grey for v in (g, g, g)))
        rgb16 = bytes(v for b in rgb for v in (b, 0x5A))
        self.assertEqual(compare.read_png(encode_png(w, h, rgb16, depth=16, filters=(3,)))[2], bytearray(rgb))
        pal = bytes([1, 2, 3, 200, 100, 50])
        idx = bytes((x + y) % 2 for y in range(h) for x in range(w))
        got = compare.read_png(encode_png(w, h, idx, colour=3, palette=pal))[2]
        self.assertEqual(got[:6], bytearray([1, 2, 3, 200, 100, 50]))

    def test_refusals(self):
        with self.assertRaises(compare.ImageError):
            compare.read_png(b"not a png at all")
        good = bytearray(encode_png(2, 2, bytes(12)))
        good[30] ^= 0xFF   # inside IHDR: its CRC no longer holds
        with self.assertRaisesRegex(compare.ImageError, "CRC"):
            compare.read_png(bytes(good))


class ScoreTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.base = scene()

    def test_identical_images_score_one(self):
        r = compare.compare_images(self.base, self.base)
        self.assertEqual(r["shift_work_px"], [0, 0])
        self.assertAlmostEqual(r["edges"]["f1"], 1.0)
        self.assertAlmostEqual(r["colour"]["mean_delta_e"], 0.0, places=6)
        self.assertAlmostEqual(r["score"], 1.0)
        self.assertIsNone(r["scale_hint"])

    def test_shift_is_found(self):
        # Content of the reference is 6 px right and 4 px down: at 640 -> 320 that is 3 and 2 work pixels.
        r = compare.compare_images(self.base, scene(shift=(6, 4)))
        self.assertEqual(r["shift_work_px"], [3, 2])
        self.assertEqual(r["shift_capture_px"], [6, 4])
        self.assertGreater(r["edges"]["f1"], 0.95)

    def test_darker_reference_moves_colour_not_edges(self):
        r = compare.compare_images(self.base, scene(tint=(0.6, 0.6, 0.6)))
        self.assertGreater(r["edges"]["f1"], 0.95)
        self.assertGreater(r["colour"]["mean_dL"], 5.0)        # host brighter than the reference
        self.assertLess(r["colour_score"], 0.9)

    def test_bluer_reference_signs(self):
        r = compare.compare_images(self.base, scene(tint=(0.8, 0.8, 1.0)))
        self.assertGreater(r["colour"]["mean_db"], 0.0)        # host yellower = reference bluer

    def test_different_scene_scores_lower(self):
        other = scene(boxes=[(0.05, 0.05, 0.25, 0.25, (250, 250, 250)), (0.5, 0.6, 0.95, 0.95, (10, 10, 10))])
        same = compare.compare_images(self.base, self.base)["score"]
        diff = compare.compare_images(self.base, other)
        self.assertLess(diff["score"], same - 0.3)
        self.assertLess(diff["edges"]["f1"], 0.5)

    def test_scale_hint_for_another_fov(self):
        r = compare.compare_images(self.base, scene(scale=1.1))
        self.assertIsNotNone(r["scale_hint"])
        self.assertAlmostEqual(r["scale_hint"]["scale"], 1.1, delta=0.03)
        self.assertLess(r["scale_hint"]["reference_vfov_deg"], compare.HOST_VFOV)

    def test_aspect_mismatch_is_refused_and_size_is_not(self):
        self.assertIn("refused", compare.compare_images(self.base, scene(w=480, h=360)))
        r = compare.compare_images(self.base, scene(w=1280, h=720))
        self.assertNotIn("refused", r)
        self.assertGreater(r["edges"]["f1"], 0.9)

    def test_sheet_size(self):
        r = compare.compare_images(self.base, self.base)
        w, h, rgb = compare.compare_sheet(r)
        self.assertEqual((w, h, len(rgb)), (640, 360, 640 * 360 * 3))


VIEWS = """# invented views
map = "Invented_P"
width = 640
height = 360
frames = 3

[[view]]
name = "alpha"
position = [0, 0, 100]
yaw = 90

[[view]]
name = "beta"
position = [0, 0, 0]
look_at = [100, 0, 100]

[[view]]
name = "gamma"
position = [5, 5, 5]
yaw = -90
pitch = -10
"""


class RunTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        d = self.tmp.name
        self.views = os.path.join(d, "views_invented.toml")
        with open(self.views, "w") as f:
            f.write(VIEWS)
        self.caps = os.path.join(d, "caps")
        os.makedirs(self.caps)
        img = scene()
        for n in ("alpha", "beta"):
            compare.write_png(os.path.join(self.caps, n + ".png"), *img)
        self.out = os.path.join(d, "out")

    def tearDown(self):
        self.tmp.cleanup()

    def test_pose_and_units(self):
        _, size, views = compare.read_views(self.views)
        self.assertEqual(size, (640, 360))
        pos, yaw, pitch = compare.pose(views[1])
        self.assertEqual((round(yaw, 6), round(pitch, 6)), (0.0, 45.0))
        self.assertEqual(compare.rotator_units(90), 16384)
        self.assertEqual(compare.rotator_units(-90), 49152)
        self.assertEqual(compare.set_name(self.views), "invented")

    def test_no_reference_folder(self):
        ref = os.path.join(self.tmp.name, "nowhere")
        buf = io.StringIO()
        with redirect_stdout(buf):
            code = compare.main(["--views", self.views, "--captures", self.caps, "--reference", ref, "--out", self.out])
        self.assertEqual(code, 0)
        self.assertIn("No references", buf.getvalue())
        self.assertIn("0 of 3 views compared", buf.getvalue())
        with open(os.path.join(self.out, "report.md")) as f:
            md = f.read()
        self.assertIn("does not exist", md)
        self.assertIn("| alpha | no reference |", md)
        self.assertIn("| beta | 0, 0, 0 | 0.00 | 45.00 | 0 | 8192 |", md)

    def test_partial_references(self):
        ref = os.path.join(self.tmp.name, "ref")
        os.makedirs(ref)
        compare.write_png(os.path.join(ref, "alpha.png"), *scene(shift=(2, 0)))
        compare.write_png(os.path.join(ref, "gamma.png"), *scene())       # no capture of gamma
        compare.write_png(os.path.join(ref, "delta.png"), *scene())       # names no view
        with open(os.path.join(ref, "beta.png"), "wb") as f:
            f.write(b"junk")
        report = compare.run(self.views, self.caps, ref, self.out)
        status = {r["view"]: r["status"] for r in report["rows"]}
        self.assertEqual(status["alpha"], "compared")
        self.assertTrue(status["beta"].startswith("reference unreadable"))
        self.assertEqual(status["gamma"], "no capture")
        self.assertEqual(report["compared"], 1)
        self.assertEqual(report["stray_references"], ["delta.png"])
        self.assertTrue(os.path.isfile(os.path.join(self.out, "alpha_compare.png")))
        self.assertTrue(os.path.isfile(os.path.join(self.out, "report.json")))

    def test_unknown_view_is_an_error(self):
        with redirect_stdout(io.StringIO()):
            import contextlib
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(compare.main(["--views", self.views, "--captures", self.caps, "--view", "nope",
                                               "--out", self.out]), 2)


if __name__ == "__main__":
    unittest.main()
