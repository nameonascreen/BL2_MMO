#!/usr/bin/env python3
"""Lane V6-AUDIT: the walkable audit's runner and report.

AI-assisted (Claude Code). BL2_MMO fork. Decision:
docs/decisions/2026-12/2026-12-08-08-walkable-audit-of-sanctuary-v6-audit.md.

`ow-host --game <install> --walk-audit --out <dir>` (crates/ow-host/src/nav/audit.rs) walks the H4 mover headless
along routes on the map's navigation mesh and straight at every placement that blocks only line traces, and writes
`findings.tsv`, `routes.tsv`, `probes.tsv` and `summary.txt` to <dir>. This tool runs it (or reads a folder an earlier
run wrote) and writes `report.md` and `counts.json` beside the tables: counts by category, and each finding with its
position, mesh and placement.

Every finding is "the host did this" (the host's mover on the host's collision world), UNVERIFIED as what the game
does: a list of spots for the maintainer to check in the running game. The tables hold game object names and
positions, so the output stays under ignored local/ (AGENTS.md rule 1).

The "looks solid by name" tag is a word match on the mesh's object name (WORDS below), the host's own heuristic: a
name says nothing certain about the shape.

Usage:
  python3 tools/visual/walk_audit.py --out local/visual/v6-audit [--run --ow-host <exe> --game <install>]
"""

import argparse
import collections
import json
import os
import subprocess
import sys

# Mesh name words that suggest a solid the player should not walk through (the host's own list).
WORDS = (
    "wall", "pillar", "column", "rail", "fence", "roof", "door", "stair", "step", "beam", "post", "pole",
    "building", "bldg", "tower", "gate", "barrier", "crate", "container", "pipe", "tank", "struct", "girder",
    "scaffold", "plank", "floor", "platform", "bridge", "block", "rock", "cliff",
)

MAX_ROWS = 400


def read_tsv(path):
    """The rows of a TSV table with a header line, as dicts; [] when the file is absent."""
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        lines = [l.rstrip("\n") for l in f if l.strip()]
    if not lines:
        return []
    head = lines[0].split("\t")
    rows = []
    for line in lines[1:]:
        cells = line.split("\t")
        if len(cells) != len(head):
            raise ValueError(f"{path}: {len(cells)} cells, header has {len(head)}: {line[:120]}")
        rows.append(dict(zip(head, cells)))
    return rows


def short_name(mesh):
    """The object name of a mesh path (the part after the last dot)."""
    return mesh.rsplit(".", 1)[-1] if mesh and mesh != "-" else ""


def name_words(mesh):
    """The WORDS found in a mesh's object name, lower case, in WORDS order."""
    n = short_name(mesh).lower()
    return [w for w in WORDS if w in n]


def looks_solid(row):
    """A pass-through whose shape bucket or name suggests a solid: a pillar, wall, waist-high or large shape, or a
    name word. Overhead and low shapes count only by name."""
    shape = row.get("shape", "")
    if shape in ("post or pillar", "wall or panel", "waist high (60 to 130 uu)", "large solid"):
        return True
    return bool(name_words(row.get("mesh", "")))


def summarise(findings, routes, probes):
    """Counts by category (dict of str to int, sorted keys)."""
    c = collections.Counter()
    for r in findings:
        c[f"finding {r['kind']}: {r['category']}"] += 1
        if r["kind"] in ("route-pass", "probe-pass"):
            c[f"finding {r['kind']}: looks solid" if looks_solid(r) else f"finding {r['kind']}: not obviously solid"] += 1
    for r in routes:
        c[f"route: {r['result']}"] += 1
    for r in probes:
        c[f"probe: {r['status']}"] += 1
        c[f"probe shape: {r['shape']}"] += 1
    return dict(sorted(c.items()))


def passes_by_placement(findings):
    """One row per line-only placement the pawn passed through (route or probe), the deeper result kept."""
    best = {}
    rank = {"pass-through: walked inside": 2, "pass-through: grazed": 1}
    for r in findings:
        if r["kind"] not in ("route-pass", "probe-pass"):
            continue
        key = (r["level"], r["placement"])
        cat = r["category"]
        if key not in best or rank.get(cat, 0) > rank.get(best[key]["category"], 0):
            best[key] = r
        best[key].setdefault("seen_by", set()).add(r["kind"])
    return list(best.values())


def md_row(cells):
    return "| " + " | ".join(str(c).replace("|", "/") for c in cells) + " |"


def report(findings, routes, probes, summary_text):
    """The markdown report."""
    out = ["# V6-AUDIT walkable audit (host run)", ""]
    out.append("AI-assisted (Claude Code). Every line below is what the host's mover did on the host's collision "
               "world: UNVERIFIED as the game's behaviour, a list of spots to check in the running game.")
    out.append("")
    out.append("## Counts")
    out.append("")
    for k, n in summarise(findings, routes, probes).items():
        out.append(f"- {k}: {n}")
    out.append("")
    passes = passes_by_placement(findings)
    solid = [r for r in passes if looks_solid(r)]
    solid.sort(key=lambda r: (r["category"] != "pass-through: walked inside", r["shape"], r["mesh"], r["placement"]))
    out.append(f"## Pass-throughs that look solid ({len(solid)} placements of {len(passes)} passed through)")
    out.append("")
    out.append("Placements whose component blocks only line traces (`BlockNonZeroExtent` false under V6-MESHCOLL's "
               "rule), that the pawn walked into or grazed, and whose bounds shape or name suggests a solid.")
    out.append("")
    out.append(md_row(["result", "shape", "name words", "mesh", "placement", "level", "visibility", "at (x y z)",
                       "bounds lo", "bounds hi", "seen by"]))
    out.append(md_row(["---"] * 11))
    for r in solid[:MAX_ROWS]:
        out.append(md_row([
            r["category"].replace("pass-through: ", ""), r["shape"], " ".join(name_words(r["mesh"])) or "-",
            short_name(r["mesh"]), r["placement"], r["level"], r["visibility"],
            f"{r['x']} {r['y']} {r['z']}", f"{r['lo_x']} {r['lo_y']} {r['lo_z']}",
            f"{r['hi_x']} {r['hi_y']} {r['hi_z']}", ", ".join(sorted(r["seen_by"])),
        ]))
    if len(solid) > MAX_ROWS:
        out.append(f"\n({len(solid) - MAX_ROWS} more in findings.tsv)")
    out.append("")
    other = [r for r in passes if not looks_solid(r)]
    out.append(f"## Other pass-throughs ({len(other)})")
    out.append("")
    out.append(md_row(["result", "shape", "mesh", "placement", "level", "at (x y z)"]))
    out.append(md_row(["---"] * 6))
    for r in other[:MAX_ROWS]:
        out.append(md_row([r["category"].replace("pass-through: ", ""), r["shape"], short_name(r["mesh"]),
                           r["placement"], r["level"], f"{r['x']} {r['y']} {r['z']}"]))
    out.append("")
    for kind, title in (("stall", "Stall spots on navigation routes (blocked where the navigation mesh passes)"),
                        ("fall", "Falls")):
        rows = [r for r in findings if r["kind"] == kind]
        rows.sort(key=lambda r: (r["category"], -int(r["count"]) if r["count"].isdigit() else 0))
        out.append(f"## {title} ({len(rows)})")
        out.append("")
        out.append(md_row(["category", "at (x y z)", "origin", "mesh", "placement", "level", "visibility", "times",
                           "detail"]))
        out.append(md_row(["---"] * 9))
        for r in rows[:MAX_ROWS]:
            out.append(md_row([r["category"], f"{r['x']} {r['y']} {r['z']}", r["origin"], short_name(r["mesh"]),
                               r["placement"], r["level"], r["visibility"], r["count"], r["detail"]]))
        out.append("")
    out.append("## Probe results by status")
    out.append("")
    by = collections.Counter((r["status"], r["shape"]) for r in probes)
    out.append(md_row(["status", "shape", "placements"]))
    out.append(md_row(["---"] * 3))
    for (s, sh), n in sorted(by.items()):
        out.append(md_row([s, sh, n]))
    out.append("")
    out.append("## The run's summary")
    out.append("")
    out.append("```")
    out.append(summary_text.rstrip())
    out.append("```")
    out.append("")
    return "\n".join(out)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--out", required=True, help="the folder of the tables (written by --run, or by an earlier run)")
    ap.add_argument("--run", action="store_true", help="run ow-host --walk-audit first")
    ap.add_argument("--ow-host", help="the ow-host executable (with --run)")
    ap.add_argument("--game", help="the Borderlands 2 install (with --run)")
    ap.add_argument("--map", default="Sanctuary_P")
    a = ap.parse_args(argv)
    if a.run:
        if not (a.ow_host and a.game):
            ap.error("--run needs --ow-host and --game")
        cmd = [a.ow_host, "--game", a.game, "--walk-audit", "--map", a.map, "--out", a.out]
        print("running:", " ".join(cmd), flush=True)
        done = subprocess.run(cmd)
        if done.returncode != 0:
            print(f"ow-host --walk-audit exited {done.returncode}", file=sys.stderr)
            return done.returncode
    findings = read_tsv(os.path.join(a.out, "findings.tsv"))
    routes = read_tsv(os.path.join(a.out, "routes.tsv"))
    probes = read_tsv(os.path.join(a.out, "probes.tsv"))
    summary_path = os.path.join(a.out, "summary.txt")
    if not os.path.exists(summary_path):
        print(f"{summary_path} is missing: run with --run, or point --out at a finished run", file=sys.stderr)
        return 1
    with open(summary_path, encoding="utf-8") as f:
        summary_text = f.read()
    counts = summarise(findings, routes, probes)
    with open(os.path.join(a.out, "counts.json"), "w", encoding="utf-8") as f:
        json.dump(counts, f, indent=1, sort_keys=True)
    with open(os.path.join(a.out, "report.md"), "w", encoding="utf-8") as f:
        f.write(report(findings, routes, probes, summary_text))
    for k, n in counts.items():
        print(f"{k}: {n}")
    print(f"report: {os.path.join(a.out, 'report.md')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
