#!/usr/bin/env python3
"""Lane V6-AUDIT: tests for tools/visual/walk_audit.py on invented tables (rule 9).

AI-assisted (Claude Code). BL2_MMO fork.
"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import walk_audit  # noqa: E402

FIND_HEAD = ("kind\tcategory\tx\ty\tz\torigin\tlevel\tplacement\tmesh\towner_class\tvisibility\tlo_x\tlo_y\tlo_z"
             "\thi_x\thi_y\thi_z\tshape\tdetail\tcount")


def frow(kind, cat, mesh, placement, shape, count="1"):
    cells = [kind, cat, "1.0", "2.0", "3.0", "mesh", "LevelA", placement, mesh, "Engine.StaticMeshActor", "drawn",
             "0", "0", "0", "10", "10", "10", shape, "detail", count]
    return "\t".join(cells)


class WalkAuditTest(unittest.TestCase):
    def write(self, d, name, text):
        with open(os.path.join(d, name), "w", encoding="utf-8") as f:
            f.write(text)

    def test_name_words_and_looks_solid(self):
        self.assertEqual(walk_audit.short_name("Pkg.Group.Big_WallPiece"), "Big_WallPiece")
        self.assertEqual(walk_audit.name_words("Pkg.Big_WallPiece"), ["wall"])
        self.assertTrue(walk_audit.looks_solid({"shape": "post or pillar", "mesh": "Pkg.Thing"}))
        self.assertFalse(walk_audit.looks_solid({"shape": "overhead", "mesh": "Pkg.Thing"}))
        self.assertTrue(walk_audit.looks_solid({"shape": "overhead", "mesh": "Pkg.Roof_A"}))

    def test_a_bad_row_is_an_error_not_a_guess(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d, "findings.tsv", FIND_HEAD + "\nonly\ttwo\n")
            with self.assertRaises(ValueError):
                walk_audit.read_tsv(os.path.join(d, "findings.tsv"))

    def test_report_counts_and_keeps_the_deeper_pass(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d, "findings.tsv", "\n".join([
                FIND_HEAD,
                frow("route-pass", "pass-through: grazed", "Pkg.Pillar_A", "P1", "post or pillar"),
                frow("probe-pass", "pass-through: walked inside", "Pkg.Pillar_A", "P1", "post or pillar"),
                frow("probe-pass", "pass-through: grazed", "Pkg.Lamp", "P2", "overhead"),
                frow("stall", "invisible wall: blocking volume", "-", "-", "-", "3"),
            ]) + "\n")
            self.write(d, "routes.tsv", "route\tfrom_x\tfrom_y\tfrom_z\tto_x\tto_y\tto_z\tresult\tdetail\n"
                       "0\t0\t0\t0\t1\t1\t1\treached\tok\n")
            self.write(d, "probes.tsv", "placement_index\tstatus\tx\ty\tz\torigin\tlevel\tplacement\tmesh\towner_class"
                       "\tvisibility\tlo_x\tlo_y\tlo_z\thi_x\thi_y\thi_z\tshape\tdetail\n"
                       "4\twalked inside\t0\t0\t0\tmesh\tL\tP1\tPkg.Pillar_A\tC\tdrawn\t0\t0\t0\t1\t1\t1\tpost or pillar\td\n")
            self.write(d, "summary.txt", "audit: invented\n")
            self.assertEqual(walk_audit.main(["--out", d]), 0)
            with open(os.path.join(d, "report.md"), encoding="utf-8") as f:
                md = f.read()
            self.assertIn("Pass-throughs that look solid (1 placements of 2 passed through)", md)
            self.assertIn("| walked inside | post or pillar | pillar | Pillar_A | P1 |", md)
            self.assertIn("invisible wall: blocking volume", md)
            counts = walk_audit.summarise(walk_audit.read_tsv(os.path.join(d, "findings.tsv")),
                                          walk_audit.read_tsv(os.path.join(d, "routes.tsv")),
                                          walk_audit.read_tsv(os.path.join(d, "probes.tsv")))
            self.assertEqual(counts["finding probe-pass: looks solid"], 1)
            self.assertEqual(counts["finding probe-pass: not obviously solid"], 1)
            self.assertEqual(counts["route: reached"], 1)
            self.assertEqual(counts["probe: walked inside"], 1)

    def test_a_missing_run_is_said(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(walk_audit.main(["--out", d]), 1)


if __name__ == "__main__":
    unittest.main()
