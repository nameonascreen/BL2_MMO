## 2026-12-07: Light environments for pawns from the light census

AI-assisted (Claude Code). BL2_MMO fork.

Lane V3-LIGHTENV of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Each pawn is now lit by its own
light set, built at the pawn's bounds from lane V3-DYNLIGHTS's light census, in place of the camera-chosen list of
up to 64 lights (`crates/ow-host/src/lighting/environment.rs`, with marked hooks in `lighting.rs`,
`lighting/dynamic.rs`, `anim/gpu.rs`, `anim/pawns.rs`, `capture.rs`, `play.rs`, `main.rs`, `render.rs`). World
geometry keeps V3-DYNLIGHTS's list.

Tools: bl-sdk and REA were not available on this machine, so nothing here was read from the running game or decoded
with REA. The evidence is the installed packages, read through the definition store (class defaults applied); the
method is UE3's public description of `DynamicLightEnvironmentComponent`. Every rule below is **UNVERIFIED for
BL2**.

### What the packages hold (Sanctuary_P)

- All 11 placed pawns name a `DynamicLightEnvironmentComponent` (`<archetype>.MyLightEnvironment`) through their mesh
  component's `LightEnvironment`.
- Shared values on all 11: `bEnabled` true, `bCastShadows` false, `bDynamic` true, `InvisibleUpdateTime` 5,
  `MinTimeBetweenFullUpdates` 1, `NumVolumeVisibilitySamples` 1, `LightingBoundsScale` 1, `LightDistance` 10,
  `ShadowDistance` 5, `bShadowFromEnvironment` true, `bUseBooleanEnvironmentShadowing` false,
  `bSynthesizeDirectionalLight` true, `bForceCompositeAllLights` false, `bIsCharacterLightEnvironment` true,
  `AmbientGlow` (0,0,0,1), `AmbientShadowColor` (0.001,0.001,0.001,1), `ModShadowFadeoutTime` 1,
  `BoundsMethod` `DLEB_OwnerComponents`.
- `bSynthesizeSHLight` is true on 8 pawns and false on 3 (the generic male NPC, Van Owen, the resistance fighter).
- Not declared by BL2's class (left at neutral host values, listed in the census): `LightDesaturation`,
  `DominantShellShadowTransitionDistance`, `LightShadowMode`, `MinShadowResolution`, `MaxShadowResolution`.

### The rule (host form of UE3's public approach)

- Bounds: the body mesh's bind-pose box through the pawn's placement, as a sphere, times `LightingBoundsScale`.
- Gathered: every light V3-DYNLIGHTS marks as reaching pawns (tracks applied) whose sphere meets the bounds sphere;
  the camera plays no part.
- Composited: static-lighting lights whose BL2 `bAllowCompositingIntoDLE` is not false, lights on the
  `CompositeDynamic` channel, or everything with `bForceCompositeAllLights`. Others are direct (per pixel, as
  before). A pawn without a light environment would take direct lights only.
- Visibility of composited lights: `NumVolumeVisibilitySamples` points in the bounds, each swept from the light
  as a 1 uu cylinder against the H4 collision brushes (collision geometry, not render triangles: a coarse test). A
  shape of no size passes through the collision world's zero-thickness triangle brushes (found by a synthetic test),
  hence the 1 uu shape. Captures trace once ahead
  (their pawns do not move) and drop the collision before the upload; play traces against a copy of the play
  world's collision when an environment is rebuilt.
- Kept: with `bSynthesizeDirectionalLight`, the 3 composited lights of largest contribution at the bounds stay
  point lights at their own positions (UE3 synthesizes one directional light; keeping the strongest whole is the
  host's form). The rest go into a first-order SH irradiance term (`0.25 I` constant, `0.5 I d` linear per light, at
  the bounds centre) when `bSynthesizeSHLight` is true; when it is false they are counted and not drawn (what UE3
  does with the remainder then was not read).
- `AmbientGlow` is added after the SH term. The sun and the sky hemisphere stay as the skin shader drew them.
- Over time: play rebuilds after `MinTimeBetweenFullUpdates` on the renderer's clock or a move of a quarter radius,
  without UE3's interpolation; captures rebuild every frame, so they depend only on their fixed clock.
- Not done: `bCastShadows` / modulated shadows (`AmbientShadowColor`, `ModShadowFadeout*`), `InvisibleUpdateTime`,
  velocity-scaled updates, and movers (static meshes that move keep the scene shader's lighting).

### What the host drew (Sanctuary_P captures, every view the same: the pawns do not move)

11 pawns, 67 lights gathered, 0 direct, 67 composited: 24 kept, 39 into the SH term, 4 not drawn
(`bSynthesizeSHLight` false); 67 visibility rays traced ahead against 15,183 collision brushes, 10 lights fully
blocked; 0 dropped by the cap. Two pawns gather no light at their bounds. Outside the pawns the capture pixels are
unchanged (checked by image difference on the pawn views).

Status: UNVERIFIED as the game's lighting ("the host drew this"); no real-game reference capture was compared.
