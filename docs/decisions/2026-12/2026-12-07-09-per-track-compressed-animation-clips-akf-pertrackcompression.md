## 2026-12-07: Per-track compressed animation clips (AKF_PerTrackCompression and variable-key frame tables)

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-ANIMPERTRACK of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-assets/src/anim_sequence/per_track.rs`;
changes in `ow-assets/src/anim_sequence.rs` (the tags' per-track offsets, frame tables on `DecodedTrack`, sampling at
key frames, the variable-key frame tables, `ReadSet::bind_translation_bones` and `apply_bind_translations`) and
`anim_sequence/tests.rs` (synthetic tests; the `#[ignore]`d installed-package census now takes several packages and
prints rotation steps by key encoding); marked hooks in `ow-host/src/anim/package_clips.rs` (bind translations
applied after binding; per-track and variable-key sequences counted by encoding) and `ow-host/src/weapon/view.rs`
(one doc sentence; one census line, the posed `Camera` bone in mesh space and in the bind pose). No sensitive
file was touched (no change under `crates/ow-package/`, `crates/ow-container/`, `Cargo.toml` or
`rust-toolchain.toml`).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. No
UModel source is on this machine. The evidence is the installed packages read with this repository's readers
(throwaway probe tests, not kept) and the host's own capture. No executable analysis was done.

### Why

Lane V2-VIEWMODEL found that the first-person arms' AnimSets decode 4 sequences and refuse 59 as
`AKF_PerTrackCompression`, so the hands tree fell back to the reference pose and the gun hung below the game's
26-degree foreground view (only `OW_VIEWMODEL_FOV=150` showed it).

### The fitted layout (all UNVERIFIED against the running game)

The shape is UE3's public per-track codec (a header word per part, a component mask, optional frame indices,
`INDEX_NONE` for an empty part). The details were fitted against the packages; AGENTS.md rule 4.

- **Format numbers** come from the package itself: `Engine.upk`'s `AnimSequence.AnimationCompressionFormat` lists
  `ACF_None, ACF_Float96NoW, ACF_Fixed48NoW, ACF_IntervalFixed32NoW, ACF_Fixed32NoW, ACF_Float32NoW, ACF_Delta40NoW,
  ACF_Delta48NoW, ACF_Identity, ACF_PolarEncoded32, ACF_PolarEncoded48` (0 to 10). The per-track sequences tag both
  formats `ACF_Identity`; the real format is in each part's header.
- **Offsets:** `CompressedTrackOffsets` holds two integers per track (translation part, rotation part), `-1` for an
  empty part; byte offsets into the stream after the tail's zero word and byte count (the constant-key tail).
- **Part:** header word, format in bits 28-31, flags in bits 24-27 (bits 0-2 the X/Y/Z component mask, bit 3 a frame
  table follows), key count in bits 0-23. Then the keys; with the flag, padding to 4 with `0x55` and one frame index
  per key, a byte when `NumFrames` is below 256, else 16 bits; then padding to 4 with `0x55`.
- **Translation `ACF_Float96NoW`:** one float per masked component per key; absent components 0.
- **Translation `ACF_IntervalFixed32NoW`:** per masked component its minimum then its range (interleaved, unlike
  the constant-key form's three minimums then three ranges), then 32-bit keys packed as the constant-key form
  (X bits 0-9, Y 10-20, Z 21-31, `min + (q - h) / h * range`). Evidence: over the census interval parts every
  present field spans exactly `h ..= 2h` (511..1022 and 1023..2046) and every absent or zero-range field stays at
  `h`; with the interleaved reading the stored ranges are all non-negative and the bind translation of the arms'
  finger bones falls inside `[min, min + range]` on each axis.
- **Rotation `ACF_PolarEncoded32/48`** (BL2's own forms, lane V2-ANIMSEQ's decode) and `ACF_Float96NoW`, mask 7.
  A one-key part is stored in its format (no full-precision rule as in the constant-key form).
- **A translation part of `-1`** is taken as the bone's bind translation: these parts sit on bones whose bind
  translations are far from zero (a spine bone 123 uu above its parent, the clavicles 16 uu out), and one-key
  translations stored elsewhere equal the arms' bind translation (median difference 1e-5 uu). The first-person sets
  do not set `bAnimRotationOnly`. A rotation part of `-1` occurs in no census sequence and is refused.
- **Frames:** with a table a key sits at its frame (interpolated between keys, held outside them); without one the
  keys are spread evenly, as in the constant-key form.
- **Variable-key (`AKF_VariableKeyLerp`):** the constant-key layout (four offsets per track) with a frame table after
  every part of more than one key, aligned and padded the same way.

Structural oracles met by every census sequence (the decoder enforces each): every present part starts where the
previous one ended and the last ends at the stream's end; every pad byte is `0x55`; key counts lie in
`1..=NumFrames`; frame tables increase strictly within `0..NumFrames` (86 rotation and 2 translation tables are
16-bit, from sequences of 256 frames or more, and fit only with that width); every rotation key is unit length.

### Counts

Reader census (`anim_sequence::tests::installed_package_census`, run per package):

| Package | Constant-key | Per-track | Variable-key | Refused |
|---|---|---|---|---|
| GD_Siren_Streaming_SF | 81 | 228 | 0 | 0 |
| Startup | 0 | 107 | 0 | 0 |
| Sanctuary_P | 24 | 1 | 2 | 0 |
| Sanctuary_Dynamic | 455 | 2 | 0 | 0 |
| Sanctuary_Combat | 94 | 0 | 0 | 0 |
| Glacial_Dynamic | 167 | 2 | 3 | 0 |
| SouthernShelf_Dynamic | 476 | 1 | 0 | 0 |

(before: every per-track and variable-key sequence refused.) Worst unit-length error of a rotation key 1.2e-7.
Frame-to-frame rotation steps of the decoded per-track clips, median / 99th percentile: GD_Siren_Streaming_SF 0.000 /
18.4 degrees, Startup 0.000 / 14.7, Glacial_Dynamic 0.16 / 26.2, Sanctuary_Dynamic 0.04 / 7.3 (constant-key clips in
the same package: 0.13 / 12.7). Sanctuary_P's one per-track clip (a vending machine's `Idle`, one rotating track,
5 keys) steps 97, 83, 83 and 97 degrees about Z: one full turn, played at its `RateScale` of 0.025. Part formats
seen: translation Float96 (masks 1 to 7) and IntervalFixed32 (masks 3 to 7), rotation Float96, Polar32 and Polar48.

Arms (`OW_CAPTURE_FX=fire@start_street`, `--view start_street`): 4 sets from the packages, **63 sequences decoded
(3 IntervalFixed32/Polar32, 1 IntervalFixed32/Polar48, 59 per-track), 0 refused** (before: 4 decoded, 59 refused).
The hands tree's `Idle` comes from `1st_Person_Pistol` (the last set that has it). At the game's 45-degree
horizontal foreground FOV the capture now shows the arms and the gun (before: neither in view). Sanctuary's 11 pawns:
unchanged, 879 sequences decoded, 0 refused (none of their sets uses the new encodings).

### UNVERIFIED

Everything in "The fitted layout", in particular the bind translation for `-1` parts, the frame interpolation and
the hold outside the first and last keys; that the pose the host draws is the game's (judged by eye in the host's
capture, not against a real-game reference capture). `OW_VIEWMODEL_FOV` stays as V2-VIEWMODEL's debug switch.
