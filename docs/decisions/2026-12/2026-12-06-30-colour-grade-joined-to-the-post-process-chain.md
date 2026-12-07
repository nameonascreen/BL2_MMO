## 2026-12-06: Colour grade joined to the post-process chain

AI-assisted (Claude Code). BL2_MMO fork.

Edits: docs/decisions/2026-12/2026-12-06-28-post-process-chain-and-volumes-hdr-scene-target-ordered.md
Edits: docs/decisions/2026-12/2026-12-06-31-colour-grading-from-the-uber-entry-and-the-levels-post.md

Why: both get a closing line pointing here. The chain's Uber slot is no longer a pass-through stub and a slot may
hold several passes; the grade's file was renumbered from 28 (which lane V5-CHAIN's file also took), and its volume
rule, its own reading of the levels, its 8-bit target and its output encode are replaced below.

Lanes V5-CHAIN (the post-process chain, `crates/ow-host/src/post/chain.rs`) and V5-GRADE (colour grading,
`crates/ow-host/src/post/grade.rs`) were built in parallel and each read the levels' post-process settings and
drew its own way. This join leaves one settings path and one render path.

Tools: bl-sdk and REA were not available on this machine; nothing here was read from the running game or decoded.
The evidence is the installed packages (the census both lanes print) and the public UDK pages the two lane files
name.

**One settings rule.** The lanes disagreed on how a volume combines with the level's defaults:

- V5-CHAIN: the highest-priority enabled volume holding the camera replaces the WorldInfo's
  `DefaultPostProcessSettings` whole (blended over `<Category>_InterpolationDuration`), and each `bOverride_<field>`
  flag of the settings in effect decides whether an effect with `bUseWorldSettings` draws that resolved value or its
  own property (`chain::effective`).
- V5-GRADE: the WorldInfo settings are the base and the winning volume replaces each field it flags, no blending.

The packages favour the chain's reading. Sanctuary_P's WorldInfo sets `bOverride_Scene_TonemapperScale` True (the
struct default is False) next to its `Scene_TonemapperScale` 1.5, and its flags are mixed (colorize, image grain and
the lookup table False, the other scene fields True). Under the grade's rule the WorldInfo's own flags gate nothing,
since nothing lies under the world settings for them to override; under the chain's they decide between the level's
value and the Uber effect's own property, which is what a level designer setting one would be doing. UDK's
`PostProcessTechnicalGuide.html` names three sources and picks one, not a field merge: the effect's own properties
when `bUseWorldSettings` is False, else the volume the player is inside, else the WorldInfo defaults; that page
does not describe the flags. All four Sanctuary volumes also set `bOverride_Scene_TonemapperScale` True explicitly,
consistent with either reading. The chain's rule is kept; it is **UNVERIFIED for BL2** (the effects' render proxies
are native and were not read).

What changes in practice: where a volume's flag is False, the field is the Uber effect's own value, not the
world's. On Sanctuary the scene-colour values drawn are the same as V5-GRADE's except `Sanctuary_Light`'s
priority-1 volume, which flags colorize and now draws its (0.95, 1, 1); a lookup table, which the Uber effect does
not declare, is drawn only where the settings in effect flag `bOverride_Scene_ColorGradingLUT` (no Sanctuary,
Glacial or Frost level names one). Settings also blend now when the camera moves between volumes in the window.

**One render path.** The grade is a `chain::PostPass` (`grade::GradePass`) in the chain's Uber slot, reading and
writing the HDR linear image (`Rgba16Float`). Its own 8-bit target, its sRGB decode of that target and its output
encode are gone; the chain's output pass applies lane V0-COLOUR's transform. `SceneRenderer::encode_with` keeps only
the chain's structure (V5-GRADE's `encode_scene` split, `set_grade` and `grade_settings` are gone). The pass is
installed in `SceneRenderer::new`, so the window (`play.rs`, which calls `encode_with`) grades as captures do. A
slot may now hold several passes in order (`PostChain::install_ordered`, `chain::PassOrder`): the grade sits at
`UBER_ORDER_GRADE` (100), after `UBER_ORDER_BLOOM` (10) and after anything installed with plain `install` (0), so
lane V5-BLOOM's pass runs before the tone curve whatever the install order (a marked install point in `render.rs`).
UDK applies bloom before tone mapping; UNVERIFIED for BL2.

Kept from V5-GRADE: what the Uber effect itself contributes, which `PostProcessSettings` does not declare
(`TonemapperType`, `TonemapperRange`, `TonemapperToeFactor`, now read from the chain's copy of the effect's values,
`grade::UberGrade::of`), the pass's formulas and the CPU twin `GradeSettings::apply`, the lookup-table decode, and
the census and per-view lines (`capture grade ...`), now sourced from the chain's resolution. Removed from V5-GRADE:
`SceneGrade` (its second reading of the chain, the WorldInfos and the volumes, and its brush reading, which refused
transformed brushes where the chain applies the public UE3 transform), `PpSettings` with its per-field override,
the recorded fallback values (with the chain unread the grade is not drawn rather than drawn from recorded values,
which also leaves the renderer's synthetic-plan tests unchanged), and its own target and encode. Removed from
V5-CHAIN: nothing; the Uber slot stopped being a pass-through stub and the census labels it accordingly.

**The exposure, a known mismatch kept.** The HDR image is not in one unit: lit surfaces carry the host's exposure
(the sun-and-sky peak normalised to 1; 0.14 on Sanctuary), while the sky dome, unlit and emissive materials and
lane V3-FOG's fog are in the lights' own units. The game's tonemapper takes scene colour in the lights' units (a
`TonemapperRange` of 14 only means something for inputs well above 1), so the exposure is the odd one out. Removing
it is one line and was tried (captures in `local/visual/v5-grade-join/no-exposure-experiment/`): lit surfaces then
reach the host's Customizable curve, which has no public formula and is the host's own, at up to about 7x, and
Sanctuary draws washed out to near white. Since that result rests on an invented curve, the exposure stays until the
game's tone curve is read (bl-sdk or REA); the grade runs on the exposed image, as V5-GRADE's did.

Visual check: before (the chain alone) and after (the joined grade) captures of the ten Sanctuary views in
`local/visual/v5-grade-join/`. The eight views outside volumes draw the world settings (Customizable, scale 1.5,
shadows 0.025, red midtone 1.1: slightly brighter, a faint cyan cast); `zed_clinic` draws its volume's teal cast and
`raiders_hq` its volume's desaturation. The host drew this; no real-game reference capture has been compared.

UNVERIFIED: the override-flag rule and the whole-replacement rule; bloom before the grade; the Customizable curve;
colorize as a multiply; the luminance weights; the lookup-table layout and its path matching a decodable texture.
