## 2026-12-07: Character materials: normal maps, colour zones and a status-effect hook on pawns and the arms

AI-assisted (Claude Code). BL2_MMO fork.

Lane V1-CHARMAT of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/anim/materials.rs` (tests in
`anim/materials/tests.rs`); small marked hooks in `anim/gpu.rs` (the skin shader: a skinned tangent per vertex, the
section's character block and two textures, a status block at the end of the globals), `anim/pawns/look.rs`
(`SectionChoice::character`, `TextureCache::force_linear`, `fetch` crate-visible), `anim/pawns/mesh.rs`
(`PackageMesh::packed`), `anim/pawns.rs` (tangents, census, `set_status`, `nearest`), `anim/pawns/tests.rs` (two
`SectionLook` literals), `anim/mod.rs`, `weapon/view.rs` (the arms and gun get the same), `particles/combat.rs` (the
status effects' material parameters decoded, `CombatDefs::status_look`) and `capture.rs` (census lines, a status event
applied to the nearest pawn), plus `LodVertex::packed` and `LodVertex::tangent_basis` in
`crates/ow-assets/src/skeletal_lods.rs` (bytes 0-7 kept as read; no check changed). No sensitive file
(`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`, `rust-toolchain.toml`) was touched, and no dependency
was added. Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked
for; the evidence is the installed packages read with this repository's readers, the earlier records named below, and
the host's own captures.

### Census (Sanctuary_P, the 11 placed pawns, `--capture`)

- 22 pawn sections. Masters: `Master_Creature` 14, `Master_NPC` 4, `Mat_MasterPCBody` 2 (Lilith),
  `Master_CreatureShock` 1 and `Master_HyperionEye` 1 (Claptrap). The first-person arms (`Char_Siren.Hands_Siren`,
  material `Mati_Siren_Hands`, master `Master_Player`) are printed by the view model census (`capture view ...:
  charmat ...` with `OW_CAPTURE_VIEWMODEL=1`): two half-width lookups of its mask, nine zone vectors, a normal map.
  The stand-in gun's `Master_Gun` sections carry the same zone vector names but look their mask up at full U and half
  V, so they are not taken as the character layout. No Frost or Glacial pawn was looked at.
- Parameters: every creature/NPC/player chain carries `p_Diffuse`, `p_Normal`, `p_Masks`, the nine zone vectors
  `p_[ABC]Color{Shadow,Midtone,Hilight}`, `p_ColorD`, `p_HighlightsIntensity`, `p_ShadowsIntensity` (2.0 on every
  section) and `p_MuscleFat`; `Master_Creature` adds `p_EmissiveScale`, `p_DissolveColor`, `p_ElementalDeathColor`,
  `p_DeathsValue`, `p_Fade`, `p_UVChannelSelect` and the pattern family; Lilith's master adds `p_Tat_Color`,
  `p_Tat_Mask`, `p_FresnelColor`. Switches: `p_MuscleFatSwitch`, `p_PatternSwitch`, `p_ClothingSwitch`.
- Mask layout, from the permutations' lookups: every `Master_Creature` and `Mat_MasterPCBody` permutation looks up the
  `p_Masks` entry twice at U scale 0.5, `Master_NPC` once. The lookups name the base default's list entry (a stub),
  not the instance's own mask appended at the list's end. Two half-width lookups agree with the records' layout
  (light/dark map left, zone mask right: `PHASELOCK_STOCK_DATA.md`, "Master_Creature's colour model", and
  `SANCTUARY_AMBIENT_NPCS.md` round 3).
- 8 sections (Marcus, Tannis, Hammerlock, Zed's head, Claptrap's body) have a stub `p_Masks`: no zones drawn.
- Customisation: every pawn's body class names the run-time colour parameters `PrimaryColor`, `SecondaryColor`,
  `ShieldColor`, `ShieldEnabled` (not drawn: the game sets them at run time); body composition index 0, or 1 for Van
  Owen and the Resistance fighter; no placed pawn or archetype names a balance definition.
- Tangents: of 73,776 pawn vertices, the packed Z lies on the bind normal's side for 73,266, opposite for 493, zero
  for 17; 141 have a zero packed X (no normal mapping there). That supports the fit that bytes 4-6 are the vertex
  normal and bytes 0-2 its tangent; it does not prove the binormal sign convention. The arms: 2,204 of 2,204 on the
  normal's side (4 zero X); the gun: 26,289 of 26,681 (391 opposite).
- Status effects: the four elemental status effects' coordinated effects set only `P_DeathsValue` and
  `p_ElementalDeathColor`, each as a value over time (a distribution struct).

### What is drawn

1. Normal maps on 21 of 22 pawn sections and the arms (the gun's normal candidates do not decode with a vector form) (lane V1-NORMAL's slot rule and V1-MASTERS' gate; stubs skipped), with the
   packed tangent skinned with the normal. UNVERIFIED: the fitted tangent bytes, the binormal sign and green-channel
   convention (V1-NORMAL's reading).
2. Colour zones on 13 pawn sections (9 `Master_Creature`, 2 `Master_NPC`, 2 `Mat_MasterPCBody`) and the arms: the diffuse times
   `mix(mix(mix(p_ColorD, zoneA, maskR), zoneB, maskG), zoneC, maskB)`, a zone being
   `mix(mix(Midtone, Hilight, sat(lightR x p_HighlightsIntensity)), Shadow, sat(lightG x p_ShadowsIntensity))`, the
   vectors as stored. With two half-width lookups the light/dark map is the left half and the zone mask the right;
   with one (`Master_NPC`) the zones come from the right half and no light/dark map is read. `p_EmissiveScale` x the
   light/dark B adds the zoned diffuse as glow on `Master_Creature` only. **UNVERIFIED**: the mix is the earlier UE5
   host's model; the scales and "vectors as stored" come from one master's compiled shader read in our words; that
   `p_ColorD` is the colour outside the zones is a host choice; the right half for `Master_NPC` is a guess the lookup
   does not settle.
3. Specular: lane V1-SPEC's slot rule finds no specular on any pawn section (counted, unchanged).
4. Status hook: a per-mesh tint and glow in the skin globals, set by `PawnLayer::set_status`; `OW_CAPTURE_FX=status:E`
   applies it to the pawn nearest the event (300 uu). The installed parameters are death-effect names whose use is in
   `Master_Creature`'s stripped graph, so the mapping draws nothing for them (reported per element); the hook stays.

Not honoured, counted: the pattern family, `p_MuscleFat`/`p_HidePart`, `p_Fade`/dissolve, `p_UVChannelSelect`,
Lilith's tattoo and fresnel, `Master_CreatureShock`'s shock terms, `Master_HyperionEye`'s eye colours, and the body
class's run-time colours.

### What is UNVERIFIED

All of the look: no real-game reference capture of these pawns was compared ("the host drew this"). Before and after
captures are under ignored `local/visual/v1-charmat/` (four pawn views, `start_street` with the view model, and a
`start_street_viewmodel_fov150` debug pair: in the normal capture the arms stand in their reference pose outside the
frame, because their idle clip's per-track keys are not decoded yet, lane V2-ANIMPERTRACK). A status run
(`OW_CAPTURE_FX=status:fire@pawn_marcus`) reached Marcus (pawn 2), the pawn nearest the hit, with the empty look.

### Checks run (this machine, Linux)

`cargo test --workspace --release --no-fail-fast`: 5,200 passed, 4 failed, 75 ignored; the 4 are the known Linux
numeric-oracle failures (ow-core `num::tests` x3, ow-attr `pow_forms_differ_next_to_a_midpoint`), nothing else. The
six new tests in `anim/materials/tests.rs` pass (synthetic values). Sanctuary_P bring-up (`--play`, Maya, idle
script): 0 "world bring-up failure" lines (the process was then killed for memory, exit 137, the known limit here).
