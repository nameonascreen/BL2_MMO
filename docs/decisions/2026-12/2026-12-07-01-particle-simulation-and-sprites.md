## 2026-12-07: Particle simulation and sprites

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-PSYSSIM of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/particles/`
(new: `mod.rs`, `sim.rs`, `render.rs`, `tests.rs`) and marked hooks in `ow-host/src/lib.rs`, `render.rs` (a
`SceneRenderer::particles` field, drawn after the blended meshes), `capture.rs`, `play.rs` and `main.rs`. It builds on
lane V4-PSYSREAD's reader (`ow_assets::particles`, decision `2026-12-06-32`).

Tools: bl-sdk and REA were not available on this machine (neither is installed), so nothing here was read from the
running game or decoded with REA. The evidence is the installed packages, read with the project's readers, and UE3's
public particle behaviour as this lane understands it. No listing, decompiler output or third-party code was used.
**Every rule below is UNVERIFIED against the running game**; the captures show what the host drew.

**What is spawned.** Every `ParticleSystemComponent` under a level's `TheWorld.PersistentLevel` (Sanctuary: 188, all
on `Emitter` actors, 54 templates), at its component transform under its owner's (the static meshes' composition),
when `bAutoActivate` is set (absent read as UE3's default true), neither `HiddenGame` nor the owner's `bHidden` (after
lane V2-MOVERS's load-time toggles) is set, and its level is not hidden at start. On Sanctuary 52 are spawned (17
templates) and 136 are not auto-activated (left to Kismet and map effects, lane V4-MAPFX). The templates are read
through a package store of the lane's own before the scene's store opens and dropped after, so the two stores' memory
does not add up. A template's `PhysxParticleSystemRef` swap (`docs/verification/NATIVE_PARTICLE_ACTIVATION_GAPS.md`)
is not applied.

**What is simulated** (`particles/sim.rs`). Each emitter's LOD 0, compiled once per template; an emitter with type
data (mesh, beam, trail, PhysX) is skipped and counted for lane V4-PSYSTYPES (10 of Sanctuary's spawned instances,
all `TypeDataMesh`). The step follows UE3's public order: kill expired particles, reset velocity, size, rotation rate
and colour to their base values, age, run the update modules in template order, move and turn, then spawn by rate and
bursts, each new particle moved on by the part of the step it already lived. Emitter clock: delay (once with
`bDelayFirstLoopOnly`), duration (a random range with `bEmitterDurationUseRange`), loops (0 for ever). Rate is the
spawn module's `Rate x RateScale` at the emitter time. Bursts are the spawn module's `BurstList`; BL2 keeps a
`BurstList` in `ParticleModuleRequired` too, which with `ConvertedModules` set (every Sanctuary emitter) is read as
the pre-conversion copy and not fired (8 spawned templates' emitters have one; UNVERIFIED which list BL2 fires).
Modules simulated: Lifetime, Size, Velocity, Color, ColorOverLife, ColorScaleOverLife, Rotation, RotationRate,
RotationRateMultiplyLife, SizeMultiplyLife, SizeScale, SizeScaleByTime, Acceleration, AccelerationOverLifetime,
VelocityOverLifetime, Location, LocationPrimitiveSphere and Cylinder, SubUV, KillHeight, OrientationAxisLock, and
VelocityInheritParent and SourceMovement (zero for the static owners spawned here). Unknown modules are counted and
skipped: on the spawned templates ParameterDynamic 2, AttractorPoint 1, Collision 1, EventGenerator 1,
EventReceiverSpawn 1, LocationEmitter 1. Rotation values are turns (times 2 pi); a primitive's velocity is its spawn
offset times `VelocityScale`; the over-life modules evaluate with a fixed random fraction. A host limit of 4,000
particles an emitter (counted when hit).

**What is drawn** (`particles/render.rs`). Camera-facing quads built on the CPU each frame from the camera's right and
up (rows 0 and 1 of the view-projection) and drawn in one pass after the blended meshes, depth-tested against the
scene's depth (reverse-Z, no depth write), farthest system first, a system's emitters in template order, an emitter's
particles by its `SortMode`. A quad is the particle's full size (`PSA_Square` X both ways; `PSA_Rectangle` X by Y)
times the component scale, turned by its rotation; `PSA_Velocity` aligns Y with the velocity; an axis lock lays the
sprite in the plane facing the component axis. Sub-UV images run left to right, then down; `PSUVIM_Linear_Blend`
blends to the next image; the random modes pick an image at spawn and again after `RandomImageTime`. A system beyond
its template's `MaxDrawDistance` is not drawn; `MaxDrawCount` caps an emitter.

**Looks.** The emitter material is read into a scene and material library of the lane's own (the map's library and
census are unchanged) and given a `MaterialSlot` as a mesh section is: blend mode, the diffuse candidates in the tool's
order with lane V0-GREY's rules, lane V1-PARAMS's tint, lane V1-TRANSLUCENT's mask source and opacity scalar, then
lane V1-EMISSIVE's emissive candidates. Two name-based additions for the FX master shaders (UNVERIFIED): a texture
under `Emissive_GP` is a colour texture when nothing else names one, and one under `Opc_GP`, `SubUV_Alpha` or the
mask names is an opacity texture whose R is the alpha. A translucent material whose only texture has no alpha channel
takes its opacity from that texture's R (smoke and dust sheets cooked without alpha; lane V1-TRANSLUCENT leaves such a
mesh out instead). Colour is texel x look colour x particle colour; additive adds colour times alpha; modulate
multiplies by `lerp(1, colour, alpha)`; unlit, no fog. Sanctuary's 24 spawned emitter materials: 16 drawn (4 additive
diffuse, 1 modulate, 3 translucent diffuse, 6 translucent with R as opacity, 1 colour plus opacity texture, 1 opacity
texture in the material colour), 8 not drawn (6 with several cooked textures and none named, among them the sewer
and vent steam's `Mat_GreySmoke` and the heater steam's material; 2 with no texture, the stripped graph drawing the
sparks). Known look gaps: a tiling cloud texture picked by the diffuse rules (`Mat_Steam_Anim_Addative`) draws with
square edges, its falloff being in the stripped graph; a channel-packed `_GP_` texture draws as colour.

**Clocks.** A capture view resets every system to its spawn state and warms up 8 s (longer than the longest spawned
LOD 0 lifetime, 5 s, and long enough for the one-shot emitters that fire at load to finish, 43 of them on Sanctuary)
in steps of `capture::FRAME_SECONDS`, then steps one `FRAME_SECONDS` a frame, with a seeded random stream of the
host's own (not the game's), so captures stay deterministic. Play warms up the same at load and steps by each frame's
interval, at most 0.1 s.

**Cost.** Reading the emitter materials loads the packages their textures resolve to: the Sanctuary capture's peak
resident memory went from 5.01 GB to 5.46 GB on this machine (one view; measured by polling `VmHWM`).

**Entry points for the next lanes.** `ParticleWorld::spawn(def, affine, label)` spawns any template at a world
transform (combat and map effects); `ParticleLayer::world` holds the live systems; `LookSet::choose` picks the looks of
new materials. Type data is skipped with its class for lane V4-PSYSTYPES.
