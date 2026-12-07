## 2026-12-07: Dynamic lights: run-time point and spot lights, light census and the day-night light and fog tracks

AI-assisted (Claude Code). BL2_MMO fork.

Lane V3-DYNLIGHTS of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The host now reads every light
component of a map's levels, decides which the light maps already hold and which the game evaluates at run time,
draws the run-time ones per pixel (point and spot lights, UE3's radial falloff and spot cone, with specular) in
`fs_main`, `fs_terrain` and the pawn skin shader, and applies the day-night Matinee's light and fog property tracks
and the Kismet light toggles fired at load (`crates/ow-host/src/lighting/dynamic.rs`, with marked hooks in
`lighting.rs`, `render.rs`, `anim/gpu.rs`, `terrain/layers.rs`, `material/animated.rs`, `capture.rs`, `play.rs`,
`main.rs`, `args.rs`). `ow-host --game DIR --lights-census MAP...` prints the census for any map.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read through the definition store (archetype values applied) and
the tag reader; the rules are UE3's public documentation and the falloff of UE3's public shaders as UDK distributed
them. Every rule below is **UNVERIFIED for BL2**.

### What the packages hold

| | Sanctuary_P | Glacial_P | Frost_P |
|---|---|---|---|
| light components | 1033 (7 archetype templates) | 153 (5) | 317 (7) |
| placed point and spot lights | 1023 | 145 | 307 |
| held by a `StaticLightCollectionActor` | 1023 | 142 | 299 |
| movable / toggleable / dominant point owners | 0 | 3 `SpotLightMovable` | 4 `PointLightMovable`, 1 `SpotLightToggleable`, 3 `DominantPointLight` |
| `LAC_STATIC_AFFECTING` / `LAC_USER_SELECTED` / other | 999 / 24 / 0 | 122 / 20 / 3 dynamic-and-static | 195 / 112 / 0 |
| `bAllowCompositingIntoDLE` false | 465 | 52 | 0 |
| `bEnabled` false | 3 | 5 | 5 |
| GUID in a light map (oracle) | 862 | 125 | 202 |

- Every placed point and spot light serializes `CachedParentToWorld`; its translation is the light's position and
  its X axis the spot direction (the collection actors have no pose of their own for their lights; the old
  `SANCTUARY_SCENE_IMPORT_GAPS.md` reading of the same field). The store keeps that field at zero (its class
  declares it transient), so it is taken from the export's tags.
- The light-map oracle: each light's `LightGuid` searched as 16 raw bytes through every other export of the levels.
  Hits are in `StaticMeshComponent`, `ModelComponent` and `TerrainComponent` exports (light-map GUID lists) and in
  `ShadowMap1D` / `ShadowMap2D` exports. On all three maps every light the rule calls not static is absent from the
  light maps, except Frost's 3 dominant point lights and its toggleable spot light (found in light-map GUID lists:
  reported, not used).
- Every movable and toggleable light of Glacial and Frost serializes `bEnabled` false; the two Frost
  `SeqAct_Toggle`s that name one (`BloodshotSlums`) are not fired at load. Sanctuary has no Kismet toggle of a
  light.

### What is drawn

- **Baked** (UE3's rule: a static owner, `UseDirectLightMap`, not forced dynamic): drawn by the light maps on the
  world and not again. Sanctuary 1020, Glacial 140, Frost 299.
- **Run time on world geometry**: an enabled light that is not static and reaches static primitives by its
  classification or channels. Sanctuary 0, Glacial 0 (its 3 movable spots start disabled), Frost 3 (the dominant
  point lights; their `LightingChannels.bInitialized` is false with no channel set, read as UE3's defaults initialised
  at load). Drawn unshadowed: their static shadow maps are not sampled.
- **Pawns**: every enabled point and spot light that reaches dynamic primitives: a dynamic classification or
  channel, the outside-channel flag, or a `LAC_STATIC_AFFECTING` light whose `bAllowCompositingIntoDLE` is not false.
  Sanctuary 554, Glacial 73, Frost 298. UE3 composites these into the pawn's light environment; the host lights each
  per pixel (a simplification).
- **The frame's list**: candidates whose sphere is not wholly outside the view's side planes, nearest to the eye
  first, at most 64 (a uniform array after the fog in the per-frame globals, 4 `vec4`s a light). The Sanctuary
  captures drop up to 489 lights a view by the cap (only pawn lights; nothing is lost on world geometry there).
- **Falloff**: `pow(saturate(1 - (d / Radius)^2), FalloffExponent)`, a spot times
  `saturate((cos a - cos outer) / (cos inner - cos outer))^2`, colour `LightColor` (linear) times `Brightness` times
  `N.L`; specular with lane V1-SPEC's term, where the slot has a specular colour. All under the host's exposure, as
  the sun and sky are.

### Tracks and toggles

- The Matinee ops come from lane V1-ANIM's reader (`read_matinee`, now also returning every op's clock, gate and
  variable links). A property track's group name is the op's variable link of the same `LinkDesc`; its
  `SeqVar_Object` names the actor. The property is `PropertyName` after its last dot; a light actor's bare
  `Brightness` is read as its light component's (host reading).
- Applied on Sanctuary (12 of 34 property tracks): the sun's `Brightness` and `LightColor`; the sky light's
  `Brightness`, `LightColor`, `LowerBrightness`, `LowerColor`; the height fog's `Height`, `Density`,
  `LightBrightness`, `LightColor`, `ExtinctionDistance`, `StartDistance` (the fog uniform rebuilt each frame).
  Glacial and Frost: 12 each, the same set. A colour track's vector is used as linear colour.
- Not applied, with the reason in the census: the `FogExponential` group (the op links no actor), BL2's
  `TimeOfDayDiffuse*` / `TimeOfDaySpecular*` sun properties (no host field; their meaning is not read), light-shaft
  bloom, `Radius` tracks with no keys, and tracks of ops not started at load.
- At the start position V1-ANIM reads (0), the driven sun equals the serialized sun on Sanctuary (brightness 7); the
  sky colours and the fog differ from the serialized ones (the fog height goes from 8014.5 to about 16212), which is
  the largest change in the after captures. The exposure stays the one computed from the serialized lights (a
  viewer choice).

### Verified and not

- Host checks only: synthetic tests of the falloff, cone, uniform layout, GUID search, light-list cap and order, and
  track application; the captures are deterministic per frame step. "The host drew this", not parity.
- UNVERIFIED: every UE3 rule above as BL2's (static lighting, classification, channel defaults, the reading of
  `bAllowCompositingIntoDLE`, the falloff formulas, the colour track conversion), the pawn light environment being
  approximated per pixel, unshadowed run-time lights, and V1-ANIM's start position and rate.
