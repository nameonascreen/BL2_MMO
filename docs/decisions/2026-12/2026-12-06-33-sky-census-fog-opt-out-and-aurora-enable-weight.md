## 2026-12-06: Sky census, fog opt-out and aurora enable weight

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Lane V2-SKY of the visual parity plan. In the host's Sanctuary captures the sky showed large white bands with
hard edges, and the dome was fogged like any mesh (lane V3-FOG left `bAllowFog` unread). No sky placement besides the
dome had been counted.

**What the packages say** (read with `ow-package --properties` and the host's own readers on the installed base game,
Sanctuary, Glacial and Frost):

- The dome's master `Common_Materials.Sky.Mat_SkyTimeOfDay_Master` sets `bAllowFog` false and `bDisableEdgeDetection`
  true. Its graph is stripped: 13 texture sample parameters survive (`Masks` x6, `Transition_Track` x4, `clouds` x3),
  each with an empty `Coordinates` input. Some keep their editor description ("Sun Side Sky color lookup", "Day").
- `Prop_Skybox.Meshes.Sky_Dome` has two UV sets. UV0 runs once around the azimuth and from the apex (v 0.02, 90
  degrees) to the rim (v 1, about 0 to -3 degrees seen from each map's first player start). UV1 is a top-down planar
  projection: a least-squares fit `u = a x + b y + c z + d` leaves a residual of about 0.024 of its 0..1 range.
- `Clouds_01` (1024x256) is a cylindrical panorama: black top rows, clouds densest at the bottom, a lit cloud layer in
  R, a darker one in G, a sun-glow spot in B. That fits UV0, which the approximation already uses. No tiling, scroll
  or panner parameter survives, so none is applied.
- A day-night Matinee in each `_Light` level (an `InterpData` of length 200) drives the dome material's
  `Time_of_Day` (keys 75..180), `sky_brightness` (5..25), `p_CouldBrightness`, `Sun_spot_brightness` and
  `cloud_cap_opacity`. It also drives the moon's parameters and, on Frost, the aurora's `p_EnableAurara`.
- The hard-edged bands on Sanctuary were the aurora (`Common_Materials.Sky.Master_ArauraBorealis` on four
  `BorealisMesh` placements, additive), whose day-night instances set `p_EnableAurara` 0.
- The census counts these placements: Sanctuary 1 dome, 4 aurora, 6 cloud-layer planes, 1 moon, 30 backdrop (13 of
  them in the hidden `Sanctuary_Outer`). Glacial: 1, 7, 10, 1, 8 (1 hidden). Frost: 1 dome, 6 aurora (hidden), 1 moon,
  27 backdrop.

**What changed** (`crates/ow-host/src/sky.rs`, new; marked hooks in `material.rs`, `draw.rs`, `render.rs`,
`capture.rs`, `lib.rs`):

1. `ow-host --capture` prints a `capture sky:` census of each map. It lists each sky-related placement with its role,
   level, pose, start state and materials. Each sky material gets its base flags, outline opt-out, scalars, vectors,
   textures and surviving expressions. It also prints each mesh's UV ranges and planar fits, the dome's v-to-elevation
   rings, the Matinee material tracks that drive a sky material, and the counts of sky-related level exports.
2. The dome is not fogged where its base sets `bAllowFog` false (`SkyLook::fog`, written to the material uniform's
   `flags.w`). Where the flag does not read, the dome is fogged as before.
3. An aurora layer's colour is multiplied by its `p_EnableAurara`, clamped to 0..1, through the slot's tint
   (`sky::layer_weight`). On Sanctuary the four aurora slots draw nothing. Glacial's base default is 1, so its aurora
   draws as before.

**What is UNVERIFIED.**

- That BL2 honours `bAllowFog` on an opaque unlit sky. UE3 documents the flag for translucent materials.
- That `p_EnableAurara` gates the aurora's colour. The rule rests on its name only, because the graph is stripped.
- The aurora colours (`p_ArauraColorB`, `p_ArauraColorC`) are not applied, so Glacial's aurora draws white.
- The cloud mapping, which is still the approximation's UV0 sample of `Clouds_01.R`.
- The day-night tracks are read and printed but not applied. The Matinee's position at start (the game's time of
  day) is not read, and the instance's static values stay drawn.
- No real-game reference capture was compared. The host drew this.

**Not changed.** The outline: the dome's material opts out, and the host's sky pass writes no depth, so no dome facet
is inked. The dome stays out of the outline's opt-out mask, because the outline's nine-sample rule would also drop the
ink of every silhouette against the sky. The cloud-layer planes (`Mat_CloudLayer_*`) stay undrawn by lane
V1-TRANSLUCENT. The backdrop meshes (lit, opaque, `bAllowFog` true) draw through the ordinary path.

**Checks.** `cargo test --workspace --release` at the baseline (4 known numeric-oracle failures). Sanctuary bring-up
0 failures. Before and after captures under `local/visual/v2-sky/`.
