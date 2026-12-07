## 2026-12-06: Animation clips read from the packages (AnimSequence decoder, BL2 polar rotations)

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-ANIMSEQ of `docs/fork/VISUAL_PARITY_PLAN.md`. New modules `crates/ow-assets/src/anim_sequence.rs` (with
`anim_sequence/tests.rs`) and `crates/ow-host/src/anim/package_clips.rs`; small marked hooks in `ow-assets/src/lib.rs`
(the module line), `ow-assets/src/animation.rs` (one doc sentence), `ow-host/src/anim/mod.rs` (the module line),
`anim/pawns.rs` (the clip library from the packages, `Pawn::clip_census`, a summed report line), `anim/tree/eval.rs`
(`ClipLibrary::append`) and `anim/tree/report.rs` (`set_tags` and its notifies made crate-visible). No sensitive file
was touched (no change under `crates/ow-package/`, `crates/ow-container/`, `Cargo.toml` or `rust-toolchain.toml`).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. UModel
is listed in `THIRD_PARTY.md` as a format reference, but no copy of its source is on this machine, so it was not
consulted. The evidence is the installed packages read with this repository's readers (and throwaway analysis
scripts under `/tmp`, not kept), and the host's own captures and tests. No executable analysis was done.

### Why

Since V2-PAWNS, Sanctuary's 11 placed pawns are drawn from their package meshes, but their clips still came only
from UModel `.psa` exports, which neither this machine nor normally the user has, so all 11 stood in the bind pose.

### What changed

1. **`AnimSequence` reader** (`ow_assets::anim_sequence`). The tags (`SequenceName`, `NumFrames`, `RateScale`,
   `SequenceLength`, the translation and rotation compression formats, `KeyEncodingFormat`,
   `CompressedTrackOffsets`; `CompressedScaleOffsets` refused when it holds data) and the untagged tail, decoded
   track by track, then resampled to one key per frame in the `.psa` reader's form (`animation::AnimSet`), so
   `AnimSet::bind`, the AnimTree driver and the pose code are unchanged.
2. **The pawn's clip library from the packages** (`anim::package_clips`). Each `AnimSet` the archetype names is found
   through the store and read from its package; a `.psa` export of the set under the export roots still wins. Track
   bones the mesh lacks are left out of the binding (UE3 maps mesh bones to tracks by name; Claptrap's sets carry 21
   such tracks), and `bAnimRotationOnly` is honoured as UE3 does (no census set sets it).

### The fitted layout (all UNVERIFIED against the running game)

Recovered from the installed packages; no public spec covers 832/46 or BL2's own formats (AGENTS.md rule 4).

- **Tail:** a 4-byte word, 0 in every census sequence (else refused), then a byte count that fills the export
  exactly, then the stream.
- **Stream (constant-key encoding, `KeyEncodingFormat` absent):** per track the translation, padding to 4 bytes with
  `0x55`, the rotation, the same padding. Every track starts where the previous one ended, the last ends at the
  stream's end, every pad byte is `0x55`, every key count is between 1 and `NumFrames`. A track with one key stores
  it in full (translation 3 floats; rotation `x, y, z` with `w = sqrt(1 - x² - y² - z²)`).
- **Translation `ACF_IntervalFixed32NoW`:** 3 minimums and 3 ranges (floats), then 32-bit keys with X in bits 0-9,
  Y in bits 10-20, Z in bits 21-31, each `min + (q - h) / h * range` (`h` 511 or 1023). Field order from tracks with a
  degenerate per-axis range (their field stays at `h`; a hip bobbing only vertically varies only bits 21-31); the
  formula from the stored values, which use only `h ..= 2h`. A weaker oracle (bone lengths of animated translation
  tracks) did not separate the orders clearly; the degenerate-range evidence is what the order rests on.
- **Rotation `ACF_PolarEncoded32` / `ACF_PolarEncoded48`** (4 / 6 bytes): the top 3 bits are the signs of the axis's
  X, Y, Z; then an index `n` (18 / 29 bits); then the angle `q` (11 / 16 bits), `angle = q / (2^bits - 1) * pi`. With
  `i = floor(sqrt(n))`, `j = n - i²`: `theta = i / R * 90°` from +Z (`R` 511 / 16383) and `phi = j / (2i) * 90°`
  from +X toward +Y. The key is `(axis * sin(angle/2), cos(angle/2))`. Evidence: the bit-flip profile of consecutive
  keys shows the three field boundaries; a twist bone whose bind axis is X stores exactly `511²` (32-bit) and `16373²`
  (48-bit, 10 rings from the equator in an animated pose); bones whose bind rotation is about Z store index 0; the
  sign bits match the signs of the conjugated bind axis; idle first keys lie near the bind pose (for example a
  forearm twist within 0.06°, a clavicle within 3°); consecutive keys lie close together (median step 1.15° for the
  32-bit form, 0.24° for the 48-bit one, over the Sanctuary_Dynamic census).
- **Convention:** stored keys of non-root bones are the conjugate of the package skeleton's bind rotations (one-key
  tracks equal the conjugated bind rotation, and their translations the bind translation, to the printed
  precision), the same convention as the `.psa` keys, so the existing binder applies.
- **Frames:** key `k` of `n` sits at frame `k * (NumFrames - 1) / (n - 1)` (a 71-frame idle has 36 keys, a 41-frame
  clip 21: every second frame); frames between keys are interpolated linearly / by normalised lerp. The rate is
  `NumFrames / SequenceLength * RateScale`. How the game spaces and interpolates keys is not confirmed.
- UE3's public layouts for translation `ACF_None`/`ACF_Identity` and rotation `ACF_None`/`ACF_Float96NoW`/
  `ACF_Identity` are implemented but no census multi-key track uses them. Other formats and the variable-key and
  per-track encodings are refused by name.

### Counts

Reader census (`anim_sequence::tests::installed_package_census`, `#[ignore]`d, run per package):

| Package | Decoded (IntervalFixed32 / Polar32) | Decoded (IntervalFixed32 / Polar48) | Refused |
|---|---|---|---|
| Sanctuary_Dynamic | 421 | 34 | 2 per-track compression |
| Sanctuary_P | 20 | 4 | 1 per-track, 2 variable-key |
| Sanctuary_Combat | 81 | 13 | 0 |
| Glacial_Dynamic | 164 | 3 | 2 per-track, 3 variable-key |
| SouthernShelf_Dynamic | 473 | 3 | 1 per-track |

Every decoded rotation key is a unit quaternion within 1.2e-7. No other translation or rotation format occurs in
these packages.

Pawns (`ow-host --capture tools/visual/views_sanctuary_pawns.toml`): 11 drawn, **11 animated by their AnimTree**
(before: 0, all 11 in the bind pose). Their libraries read 26 sets from the packages and 0 from `.psa` exports;
879 sequences decoded (763 Polar32, 116 Polar48), 0 refused, 21 track bones the mesh lacks ignored (summed over the
pawns: sets shared between pawns count once per pawn).

### Tests and runs

- `cargo test --workspace --release --no-fail-fast`: 4971 passed, 4 failed (the known Linux numeric-oracle four:
  ow-core `num::tests` x3, ow-attr `pow_forms_differ_next_to_a_midpoint`), 70 ignored. After the last two edits (the
  key encoding checked before the offsets' grouping, and the `#[ignore]`d census test) `ow-assets` and `ow-host` were
  run again: 365 passed, 0 failed, 35 ignored. New synthetic tests (11 in
  `anim_sequence/tests.rs`): polar axes and signs, unit length over 2000 pseudo-random words, the interval field
  order, a two-track stream, layout breaks refused, the tail, key spacing over frames, `bAnimRotationOnly`, and
  dropped track bones.
- World bring-up (`--play`, idle20 script): 0 bring-up failures; the process was then killed for memory (exit 137),
  the known limit on this machine, before the play window drew a frame, so the pawns' idles were seen in captures
  only, not in play.
- Captures: `local/visual/v2-animseq/before/` and `after/` (the 10 Sanctuary views and the 8 pawn views).

### UNVERIFIED

Everything in "The fitted layout", the frame spacing and interpolation, the `bAnimRotationOnly` and missing-track
rules (UE3 behaviour, not checked for BL2), and whether the poses the host draws match the game's: they were
judged by eye in the host's own captures (arms down from the bind pose's A-pose, natural stances), not against a
real-game reference capture.
