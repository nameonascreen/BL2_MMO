## 2026-12-08: Reference comparison of host captures (V0-DIFF)

AI-assisted (Claude Code). BL2_MMO fork.

Lane V0-DIFF of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `tools/visual/compare.py` (new) and
its tests `tools/visual/compare_test.py` (new, invented images only). The how-to for the maintainer is a marked section
of `docs/TOOLING.md`, "Reference screenshots for the visual comparison (V0-DIFF)". No Rust code, no sensitive file
(`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) and no dependency changed.

Tools: bl-sdk and REA are not installed on this lane's machine, and there are no real-game reference screenshots on
it yet. Nothing here was read from the running game, and no host capture has been compared with the game.

### What was built

`python tools/visual/compare.py --views <views.toml> --captures <dir> [--reference <dir>] [--out <dir>] [--view NAME]`
pairs the host's captures (lane V0-VIEWS: `ow-host --capture` writes `<out>/<name>.png` per `[[view]]`) with
screenshots of the same names in the reference folder (default `local/visual/reference/<set>/`, `<set>` being the views
file's name without `views_` and `.toml`) and writes `report.md`, `report.json` and a `<view>_compare.png` sheet per
compared view (default `local/visual/compare/<set>/`). Every view is listed with its status: compared, no reference,
no capture, unreadable (with the reason), or refused (the aspect differs by more than 1 %). A reference named after no
view is listed and ignored. With no reference folder it writes the report, says so on its first line and exits 0. The
report also tabulates each view's camera pose (position; yaw and pitch from `yaw`/`pitch` or from `look_at`, in
degrees and in 65536-to-the-turn rotator units) for placing the real-game camera.

The score, per view (the tool's own measure, for ranking views; it does not say a view looks like the game):
- Both images go to a 320-wide work grid (area average in linear light) and to CIE L*a*b* (public sRGB D65 formulas).
- **Edges:** Sobel magnitude of L*, an edge being in the image's own top 12 % and at least 8 (own threshold per image,
  so a brightness change moves colour, not edges). Precision and recall within 2 work pixels, each rescaled to
  (share - chance) / (1 - chance), where chance is the share of the image the other's grown edge mask covers (about
  0.1 to 0.4 here; without it, unrelated views scored an edge F1 near 0.6). Edge score = F1 of the two, at the best
  whole-pixel shift within 4 work pixels (16 px at 1280), the shift chosen by the summed F1 at radii 0, 1 and 2.
- **Colour:** at that shift, mean colour of 10 x 10 work-pixel cells, CIE76 Delta E per cell; colour score
  1 / (1 + mean Delta E / 10). Mean dL*, da*, db* and chroma differences, and mean Delta E per screen ninth, say which
  way and where the host is off.
- **Score** = mean of the two. A **scale hint** searches the edge score over host magnifications 0.80 to 1.20; when one
  gains at least 0.05 it is reported with the vertical FOV it implies, without changing the score (on unrelated views
  it can fire on noise: it means something only when the views roughly match).

PNG is read with the standard library (the row filters from the PNG specification; 8- and 16-bit grey, RGB, palette,
with or without alpha; not interlaced). Other formats go through Pillow only when it is importable (other tools here
already use it); otherwise the row says to save as PNG. No dependency was added.

### What was run (this machine, 2026-12-08)

- `python3 tools/visual/compare_test.py`: 15 tests, all pass (PNG round trip and every filter and colour type,
  refusals, identical images score 1, a 6 x 4 px shift found exactly, a darker or bluer reference moves colour and not
  edges, a different invented scene scores more than 0.3 lower, a 1.1 magnification found by the scale hint, the
  aspect refusal, the no-reference run, a partial reference folder).
- Against the existing host captures (`local/visual/integrated/`, 10 Sanctuary views) with no reference folder:
  "No references ... 0 of 10 views compared", every view "no reference".
- Against an invented pair (`local/visual/v0-diff/synthetic/`, images drawn by the test's generator): shifted copy
  score 1.000 with shift (6, 4) px; tinted copy edge F1 1.000, mean Delta E 19.8, host brighter and yellower; 1.1x
  magnified copy score 0.403, scale hint x1.1 (edge F1 1.000, implied vertical FOV 65.0).
- A host-against-host check, not a reference comparison: the V0-VIEWS lane's first captures
  (`local/visual/v0-views/`) taken as "references" for the integrated branch's captures (`local/visual/integrated/`),
  the same cameras with many lanes' rendering changes between them. All 10 views compared, every chosen shift (0, 0)
  (the cameras are the same), edge F1 0.357 to 0.814, mean Delta E 19.3 to 43.3. It shows the tool runs on real
  captures; the numbers say only how much the host's drawing moved.
- About 2.5 to 4 s per compared view at 1280x720 on this machine.

### UNVERIFIED and open

- No real-game reference exists yet, so the score has never been computed on a real pair; its weights (half edges, half
  colour; Delta E 10 = 0.5) are the tool's own choice, to be revisited once references exist.
- The how-to's FOV value (about 102 for a 70-degree vertical angle) rests on the native note's maths
  (`NATIVE_PLAYER_MOVEMENT.md`, section 18) and is not checked against the setting; how to hide the HUD and gun, hold
  the pawn in the air for high views, and whether the game clamps a near-vertical pitch, are not recorded.
- Time of day, placed and spawned pawns and particles are not matched between the host and the game; they show up as
  colour and edge differences.
