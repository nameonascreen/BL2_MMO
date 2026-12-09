## 2026-12-08: Animation decode agrees with UModel: constant-key keys sit at k times NumFrames over n

AI-assisted (Claude Code). BL2_MMO fork.

Lane R2-ANIMORACLE. Tools line: bl-sdk live reads and REA are not installed on this machine, so neither was used and
nothing was substituted for them; the oracle is UE Viewer (umodel), already listed in `THIRD_PARTY.md` as a run-only
oracle and run from outside the repository against the installed packages. Its exports stayed under ignored `/tmp`.

**Oracle and coverage.** Every `AnimSet` the Sanctuary_P pawns use (the capture's `capture pawn` lines, resolved by
the new diagnostic below) and every first-person arms set of `GD_Siren_Streaming_SF` (`1st_Person_Pistol`,
`_AssaultRifle`, `_SMG`, `_Shotgun`, `_SniperRifle`, `_RocketLauncher`, `_Unarmed`, `_Generic` and `Siren_1st`) was
exported to `.psa` with umodel and compared with our decode, clip by clip, bone by bone and frame by frame: 20 sets,
513 clips (Claptrap's two same-named sets included; see "Same-named sets"). Two comparisons, the same numbers where both ran:
- `installed_sets_against_umodel_exports` (an ignored `ow-assets` test; `OW_ANIMCMP` lists package, set and export)
  compares the raw keys by track name;
- `OW_DIAG_CLIPCMP_ROOT=<umodel -out dir>` (host, `anim/package_clips/oracle.rs`) compares every set a pawn or view
  model library decodes, bound to its mesh, and prints one `diag clipcmp-set` line per set; `OW_DIAG_CLIPCMP_EXTRA`
  adds sets the library does not use (the other arms sets beside the view model's).

**The cause: key placement.** Before the change, most sets had clips off by up to 44 degrees and 45 uu (a pawn's
idles and gestures, the SMG and rifle reloads, `Siren_1st`), always growing toward the clip's end, while each clip's
first frames agreed. Our resampler spread a track's `n` evenly spaced keys over frames `0 ..= NumFrames - 1` (key `k`
at `k * (NumFrames - 1) / (n - 1)`); umodel places key `k` at frame `k * NumFrames / n` and holds the last key after
its frame, which is UE3's public rule for a looping sequence (the key after the last wraps to the first). Learned by
reading UE Viewer's public MIT source as a format reference (its track sampler); nothing was copied or translated, and
`sample` in `crates/ow-assets/src/anim_sequence.rs` is our own. Whether reading its source this way needs its own
provenance entry is the maintainer's call (rule 3; `THIRD_PARTY.md` not edited). After the change every translation
agrees to 0.0004 uu and every rotation to 4.3 degrees; 23 of 513 clips are over 0.5 degrees (worst: Claptrap's
`antic_dance_var4`).

**What remains, and why it is kept: interpolation.** umodel slerps between keys; we take a normalised lerp, UE3's
public runtime interpolation for compressed keys. The two agree at keys and differ between keys far apart (fast
reloads, gestures). A run with a slerp swapped in (not committed) put all 20 sets within 0.112 degrees of the export,
the float rounding floor, so nothing else in the decode differs. The lerp stays: it is what UE3 does, and the game's
own rule is UNVERIFIED either way.

**Checked and not changed** (each by the comparison, no difference above the floor once placement and interpolation
are accounted for): polar 32 and 48 rotations (decision 2026-12-08-13), the remaining 2.5 degrees on the pistol's
`Incap_F` (key placement; now under 0.32 degrees, under 0.11 with slerp), the per-track part headers and frame tables, variable-key
frame tables (no census set in these 19 uses them), Float96 one-key completion (the non-negative `w`, as umodel), the
IntervalFixed32 translation bit order (X bits 0-9, Y 10-20, Z 21-31; every translation agrees), additive sequences
(12 clips, compared as stored, agree), `RateScale` and frame counts (0 rates and 0 frame counts differ in 513 clips).

**Same-named sets.** A package can hold several `AnimSet`s of one name (`SanctuaryAir_Dynamic` has 5 `Gestures`,
`Ash_Dynamic` 2 `Anim_Claptrap`); umodel writes them all to one file, the last winning. `-groups` exports each under
its group; the test picks the candidate whose clip names and frame counts match the export. The host diagnostic prefers
`<root>/<package file>/AnimSet/<set>.psa` and then any folder, so a same-named set can be compared with the wrong
export there (it then shows as frame counts that differ).

**Not verified.** Nothing here was checked against the running game: umodel is a second reading of the packages, not
the game, and where it and UE3's public rules differ (interpolation) this decode follows UE3. Every reduced-key clip's
frames changed, most toward the clip's end; the 10 Sanctuary captures sample the pawns early in their idles, where both
placements agree, so they barely change (at most 11 pixels over 16 levels, Zed's head in `zed_clinic`; 5 views are pixel-
identical). Before and after captures are under ignored `local/visual/r2-animoracle/`.
