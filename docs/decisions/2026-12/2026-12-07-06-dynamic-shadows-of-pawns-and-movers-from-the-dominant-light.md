## 2026-12-07: Dynamic shadows of pawns and movers from the dominant light

AI-assisted (Claude Code). BL2_MMO fork.

Lane V3-SHADOWS of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). The static world's shadows stay baked
(the dominant light's shadow maps on static meshes, terrain and BSP). The host now also draws the dominant
directional light's shadow from the things that move, pawns and movers, into one depth map, and applies it to world
geometry (`fs_main`, `fs_terrain`) and pawns (the skin shader) (`crates/ow-host/src/lighting/shadows.rs`, with marked
hooks in `lighting.rs`, `render.rs`, `anim/gpu.rs`, `anim/pawns.rs`, `terrain/layers.rs`, `draw.rs`, `draw/movers.rs`,
`capture.rs`, `play.rs`, `main.rs`, `args.rs`). `ow-host --game DIR --shadows-census MAP...` prints the census for any
map; `--capture` and `--play` print it too, with the pawns.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read through the definition store (archetype and class defaults
applied) and the anchored tag stream of the dominant light's component (`crate::lighting::anchored_tags`); the rules
are UE3's public documentation of its shadow settings. Every rule below is **UNVERIFIED for BL2**.

### What the packages hold

The dominant directional light of all eight test maps (Sanctuary, Glacial, SouthernShelf, Dam, Frost, Grass,
Interlude, Ice) serializes only `LightmassSettings`, `LightGuid`, `LightmapGuid`, `Brightness`, `LightColor`,
`ModShadowColor`, bloom and occlusion tags: every shadow setting is its class default, the same on every map:
`CastShadows`, `CastDynamicShadows` and `bCastCompositeShadow` true, `LightShadowMode` `LightShadow_Normal`,
`ShadowFilterQuality` `SFQ_Medium`, `ShadowProjectionTechnique` `ShadowProjTech_Default`,
`WholeSceneDynamicShadowRadius` 5000, `NumWholeSceneDynamicShadowCascades` 3, `CascadeDistributionExponent` 1,
`ModShadowFadeoutTime` 0, `ModShadowFadeoutExponent` 3, the min, max and fade resolutions 0. `ModShadowColor` (a
`LinearColor`) differs per map; it is unused by a normal-mode light.

Placed static mesh components, read through the store (`CastShadow`, `bCastDynamicShadow`, `bSelfShadowOnly`, and
whether a `LightEnvironment` is set); a mover is a placement whose owner is one of lane V2-MOVERS' mover classes:

| map | movers | movers casting (flags) | movers with a light environment | static | static with `bSelfShadowOnly` | mover section instances drawn / casting |
|---|---|---|---|---|---|---|
| Sanctuary_P | 129 | 110 | 117 | 4317 | 1 | 86 / 81 |
| Glacial_P | 87 | 69 | 78 | 2041 | 0 | 62 / 47 |
| SouthernShelf_P | 238 | 220 | 223 | 4434 | 2 | 141 / 74 |
| Dam_P | 84 | 51 | 50 | 6005 | 0 | 67 / 26 |
| Frost_P | 256 | 210 | 195 | 4168 | 7 | 224 / 152 |
| Grass_P | 128 | 124 | 88 | 4391 | 46 | 127 / 81 |
| Interlude_P | 129 | 92 | 61 | 4798 | 0 | 121 / 64 |
| Ice_P | 161 | 107 | 77 | 4234 | 5 | 131 / 46 |

(The last column counts the plan's section instances of drawn mover placements, from `--shadows-census`, whose plan
has no material library; `--capture` on Sanctuary gives the same 86 / 81.)

- `bNoModSelfShadow` and `bAcceptsDynamicDominantLightShadows` are not declared by BL2's primitive classes.
- The movers' light environments (`DynamicLightEnvironmentComponent`): every one has `bCastShadows` true,
  `bDynamic` true, `ShadowDistance` 5 (in UE3 the synthesized shadow light's distance in bounds radii, not a fade
  distance); some have `bEnabled` false (Sanctuary 24 of 117). `LightShadowMode` and `ShadowFilterQuality` are not
  declared on BL2's light environment class.
- Sanctuary's 11 placed pawns (the capture's): every pawn's `Mesh` has `CastShadow` and `bCastDynamicShadow` true and
  `bSelfShadowOnly` false; every pawn's light environment has `bEnabled` true and **`bCastShadows` false**,
  `ModShadowFadeoutTime` 1.

### What is drawn

- **The rule**: a primitive casts when the light has `CastShadows` and `CastDynamicShadows` and the primitive has
  `CastShadow` and `bCastDynamicShadow` and not `bSelfShadowOnly`. The light environment does not decide it: UE3
  documents that a dominant light is not composited into a light environment but lights and shadows the dynamic
  primitive itself (whole-scene dynamic shadows within `WholeSceneDynamicShadowRadius`), so the light environment's
  `bCastShadows` is read as governing the composite shadow of the lights it gathers. Read the other way, no Sanctuary
  pawn would cast. Static primitives never cast here (their shadow is baked).
- **One cascade fitted to the casters**, not UE3's per-object projected shadows nor its three whole-scene cascades:
  each frame one 2048x2048 `Depth32Float` map from the light, an orthographic box fitted to the bounding spheres of
  the casters within 5000 uu (`WholeSceneDynamicShadowRadius`) of the camera (movers: the section's mesh bounds
  through its current instance matrix; pawns: the bind-pose bounds through their placement, widened by a quarter
  for animation). Why: few casters, one pass and one binding in three shaders, pawn-on-pawn and mover-on-pawn
  shadows without an atlas. Casters draw both faces, with a slope-scaled depth bias. A host choice. On Sanctuary's
  views the box spans the movers near the camera and its texel is 5.4 to 5.6 uu.
- **Receivers**: the fragment, pushed out a texel and a half along its normal, compared in the map with a 3x3 PCF of
  bilinear comparison taps (`SFQ_Medium`; low is one tap, high 5x5; UE3's filter sizes are not read), faded to lit
  over the last fifth of the 5000 uu. A normal-mode light (all eight maps): the baked shadow visibility becomes
  `min(baked, dynamic)` on the sun term only (and the sun's specular), so a pawn standing in a baked shadow is not
  shadowed twice. A modulated light (none here) would multiply the lit colour by `ModShadowColor`, as far as the
  baked visibility lets the sun through. Pawns have no baked shadow: their sun term takes the dynamic one alone
  (self-shadowing included). The first-person arms bind a placeholder map and take no shadow.
- **Movers in play** follow lane V2-MOVERS' instance rewrites (`SceneRenderer::write_instance` updates the caster's
  matrix); a mover hidden by a zero matrix casts nothing. Pickups are not casters yet (no pickup is drawn).

### Verified and not

- Host checks only: synthetic tests of the fit (every caster inside the box, depth increasing away from the light),
  the caster rule, the settings' derivation, the uniform's layout, a world sphere's scale, and one GPU test (ignored
  without an adapter, run here on llvmpipe) where a mover between the sun and a lit triangle darkens it through the
  map and the same scene without shadow settings is lit. Captures are deterministic per frame step. "The host drew
  this", not parity: no real-game reference was compared.
- On Sanctuary's ten views the pawns stand in baked shadow or indoors, so their shadows change little there; the
  visible changes are movers' shadows and self-shadowing (`local/visual/v3-shadows/`).
- UNVERIFIED: every UE3 rule above as BL2's (the light environment not deciding the dominant light's shadow, the
  PCF sizes, the fade, `min` instead of the game's combination of static and dynamic
  shadowing), the single fitted cascade standing in for three, the pawn bounds margin, the casters' depth bias and
  the receivers' normal offset (host values), and the masked materials of movers casting as opaque.
