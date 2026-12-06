## 2026-12-06: Pawns drawn from their package meshes with diffuse materials

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-PAWNS of `docs/fork/VISUAL_PARITY_PLAN.md`. New modules `crates/ow-host/src/anim/pawns/mesh.rs`,
`look.rs` and `placed.rs`; changes in `anim/pawns.rs`, `anim/gpu.rs` (sections with a texture, a tint and a clip;
the colour prelude), `anim/pawns/tests.rs`; small marked hooks in `ow-assets/src/skeletal_lods.rs` (LOD 0 geometry
kept, material references kept, three constructors), `ow-assets/src/scene.rs` (`Scene::add_material`,
`read_vector` made public), `draw.rs` (`MaterialSlot::of`), `capture.rs` (placed pawns drawn), `main.rs` (every
world pawn loaded, before the material library), `play.rs` (`attach` takes the queue), `args.rs` (usage text). A new
views file, `tools/visual/views_sanctuary_pawns.toml`, has one close view per pawn.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for; the
evidence is the installed Sanctuary packages read with this repository's readers, and the host's own runs and tests.

### Why only 1 of 11 pawns was drawn

The H-WORLD baseline drew a world pawn only when a UModel `.psk` export of its mesh (and `.psa` exports of its
AnimSets) sat under a `--world-pawns` folder. On this machine there are none, so 0 of 11 loaded, each with "no
export SkeletalMesh3/<mesh>.psk". Every archetype itself read: its `Mesh` component, `SkeletalMesh`,
`AnimTreeTemplate` and `AnimSets` resolved for all 11.

### What changed

1. **The mesh comes from the package.** `ow_assets::skeletal_lods::read_lod0_geometry` is the existing full-export
   reader (decision 2026-11-25-09, fitted, every structural check unchanged) with LOD 0's sections, indices and
   vertices kept: position (bytes 16-27), UV set 0 (bytes 28-31, two binary16 halves converted by the public
   format), and the four influences with each index mapped through its chunk's bone map, each weight its byte over
   255. The reference skeleton is the one decision 2026-11-25-27 compared, bone for bone, with the `.psk` reader's
   over 106 meshes. Vertices with bit-identical positions share a point, so the bind normals are smoothed across UV
   seams (a host choice; the packed tangent words are not used). The field meanings stay **UNVERIFIED**.
2. **Clips still need exports.** There is no package `AnimSequence` reader. `--world-pawns` folders now only add the
   AnimSets' `.psa` clips; without them (or when a set has no export, the tree does not load, or it does not
   evaluate) the pawn stands in its bind pose and the reason is printed.
3. **Materials.** The mesh's material references (kept by the prefix read), each overridden by the pawn component's
   `Materials` entry of the same index where set (UE3's `MeshComponent` rule, **UNVERIFIED** for BL2), are read into
   the scene with `Scene::add_material`, exactly as a placement's material is, before the material library is read.
   Each section then takes `MaterialSlot`'s diffuse candidates (the static meshes' rule, with lane V0-GREY's package
   rules) and decodes them through the scene's texture source, a candidate that does not decode giving way to the
   next. A masked material keeps its clip; a blended one (translucent, additive, modulate) is not drawn and is
   counted; a material with no diffuse is drawn in the pawn's flat colour, with the reason. Skin and gear colour
   parameters are lane V1-CHARMAT's and not applied.
4. **Attachments.** The archetype's `Components` array is read for other mesh components; a skeletal one would be
   drawn in its own bind pose, a static one listed as not drawn. On Sanctuary none of the 11 archetypes has one:
   each lists a special-move, dialog, status-effects, dynamic-light-environment and cover component only. Heads are
   part of each body mesh (2 sections each). Weapons and hats an AI pawn gets at spawn (its balance's items) are not
   read; that is runtime behaviour, not package data.
5. **`--capture` draws the placed pawns.** The capture runs no world (loading one would hold a second store; the play
   mode already reaches this machine's memory limit on Sanctuary). It reads each scene level's exports at
   `TheWorld.PersistentLevel.<name>` whose class derives from `Engine.Pawn`, with their `Location`, `Rotation` and
   archetype: the selection `crate::world` makes from the world's actor list at load. Their clock advances by
   `FRAME_SECONDS` per frame from 0 at each view, so captures stay deterministic.

### Counts (Sanctuary_P, this machine, no UModel exports)

- Placed pawns: 11 in the world's actor list at load (bring-up run) and 11 from the levels' packages (capture), the
  same paths and archetypes. Spawned pawns: 0 (the world spawns none before it halts; population, Kismet and
  mission spawns are not run).
- Drawn: 11 of 11 in the capture. Not drawn: 0. Meshes: 9 distinct (`Skel_GenericMale` for three pawns), LOD 0,
  4,931 to 10,928 vertices, 30 to 114 bones; the skin reader refused none.
- Sections: 22; 21 textured, 1 flat colour (Claptrap's second section: its material gives no diffuse candidate);
  0 blended; 17 textures decoded, 0 failed (lower resident mips here: no `CharTextures.tfc`).
- Pose: 0 animated by their AnimTree, 11 in the bind pose (no `.psa` exports here). The trees load: 9 to 37 nodes,
  `WillowAnimNodeBlendByStance` (and Claptrap's `AnimNodeRandom` and `WillowAnimNode_Audio`) passed to the first
  child as before.
- Attachments: 0 found, 0 drawn.
- In the play window (bring-up with `--play`) the 11 meshes load the same way; the process is then killed for memory
  (exit 137, the known limit here) while the material library is read, earlier than before this change (it used to
  get past the draw plan), so the play report of looks was not seen on this machine. 0 bring-up failures.

### UNVERIFIED

- The fitted vertex layout (positions, UVs, influences) as the game's: only the structural oracles and the host's
  drawing say it fits.
- The component placement composition for skeletal components (as H-PAWNS said), and the component `Materials`
  override rule. Zed's mesh component reads a zero `Translation` where the others read about -80 uu, so he may be
  drawn that much higher than the game draws him.
- That the pawns' look matches the game: they are lit by the scene's sun and sky only (the game lights them through
  their `DynamicLightEnvironmentComponent`, not read), in the bind pose, with no character colour parameters.
- That no attachment exists: only the archetypes' `Components` arrays were read.
