## 2026-12-07: Placed map effects: Kismet activation of emitters and unnamed particle looks

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-MAPFX of the visual parity plan (`docs/fork/VISUAL_PARITY_PLAN.md`). Code: `crates/ow-host/src/particles/placed.rs`
(new) and marked hooks in `particles/mod.rs`, `particles/sim.rs`, `particles/render.rs` (and its shader),
`particles/tests.rs`, `draw/movers.rs` (the load pass), `world.rs` (a `WorldFrame` field and its read-back),
`world/kismet.rs` (a `SeqAct_Toggle` op) and `play.rs`. It builds on lane V4-PSYSSIM (decision `2026-12-07-01`) and
lane V2-MOVERS's load pass.

Tools: bl-sdk and REA were not available on this machine (neither is installed), so nothing here was read from the
running game or decoded with REA. The evidence is the installed packages, read with the project's readers
(`ow_mission`'s Kismet executor over `ow_object` decoding), and stock UE3 behaviour as this lane understands it. No
listing, decompiler output or third-party code was used. **Everything below is UNVERIFIED in game** ("the host drew
this").

### What was decided

1. **`SeqAct_Toggle` at load.** The load pass (`crate::draw::movers::read_start_visibility`) now binds
   `Engine.SeqAct_Toggle`: each activation records its input ("Turn On", "Turn Off", "Toggle") for every `Target`
   variable's object and fires output 0, so the ops after it run as well. A placed emitter starts with its component's
   `bAutoActivate` and the recorded actions applied in order (stock UE3 `Emitter.OnToggle` and `bCurrentlyActive` as
   understood, UNVERIFIED for BL2). This replaces V4-PSYSSIM's rule "spawn when `bAutoActivate`". Firing output 0
   also lets the load pass reach further: its executor errors on Sanctuary fell from 51 to 28 (the 23 unsupported
   `SeqAct_Toggle` lines are gone), and its Toggle Hidden results are unchanged (5 targets).
2. **The source of every emitter that stays off** is counted from the level's Kismet graph read backwards (output
   links, remote events by name within the level, a subsequence's activation event to its sequence) from each op whose
   variable links name the emitter: a Matinee op naming it through a group (with whether that group has an
   `InterpTrackToggle`), a mission event upstream, a touch or use event, a load event the pass did not run through,
   another event class, no event, or no Kismet reference. Event classes are bucketed by name (`mission`, `touch`,
   `used`, `interactive`): UNVERIFIED.
3. **Play.** The world's `Engine.Emitter` actors' `bCurrentlyActive` is read back each tick
   (`placed::EmitterReader`); a change from the previous read-back spawns the emitter's system or stops its emitters
   spawning (`ParticleWorld::deactivate`; live particles finish their lives; `activate` restarts a stopped system).
   The world's Kismet gains `Engine.SeqAct_Toggle`, writing the same flag the Matinee toggle track already writes
   (`apply_toggle`). Not exercised headless here (see below).
4. **Looks with no named colour texture** (`placed::pick_unnamed`, labelled per rule in the looks census): (a) the
   graph's only texture parameter whatever its name (`ColumnTexture` of `Mat_GreySmoke` and `Mat_Heater_Steam`); (b) the
   cooked `_Dif` whose name carries the emitter's SubUV grid (`SubUV_2X2_` for 2 by 2); (c) the first cooked `_Dif`
   that is not a sheet, for an emitter with no grid, else the first `_Dif` (V0-GREY's rule 2 order); (d) with no
   texture anywhere and only parameter expressions surviving (`Math_Based_Spark_Mat`, `_Procedural`), untextured.
   Looks from (d), and from a tiling texture (`Tiling_` name) with no alpha channel, take a round falloff over the
   quad (`Look::falloff`, shader `flags.w`): a host stand-in for the mask the stripped graph applies. All name-based,
   UNVERIFIED.
5. **Looks are chosen for every placed template**, not only the auto-activated ones, so play can turn any emitter on.

### Counts (Sanctuary_P, this machine's overlay install)

- Placed particle components: 188 over 10 levels, all owned by `Emitter` actors, 54 templates.
- Load pass: 53 toggle actions over 46 actors; 400 actors named by Kismet variable links; 433 events.
- Start state by source: on 29 (`bAutoActivate`), on 8 (`SeqAct_Toggle` "Turn On" at load: `Part_Sanctuary_PylonBeams`
  of `Sanctuary_FX`), off 31 (`SeqAct_Toggle` "Turn Off" at load: 23 auto-activated ones of `Sanctuary_Dynamic`, among
  them the four `Part_SewerSteam`, the spark showers and dust trickles, turned off by the level-loaded chains of its
  `Episode_4` and `ShieldAndMoonshotScripting` sequences, and 8 `Part_Sanctuary_Sky_Fire`; 4 of them are also named
  by a mission-started Matinee); off 106 (Matinee with a toggle track: 75 mission-driven, 24 other event, 4 started at
  load, 3 no event); off 5 (mission-driven toggles); off 9 (no Kismet reference).
- Spawned at start: 37 systems (V4-PSYSSIM spawned 52).
- Looks: 80 materials (24 before), 1 undrawn. Of V4-PSYSSIM's 8 undrawn, 7 now draw: `Mat_GreySmoke` and
  `Mat_Heater_Steam` by rule (a) (`Tiling_GenericSmoke3_Dif`, with the falloff), `Mat_DustFallingThin`,
  `Mat_BloodSquirt` and `Mat_GrenadeFierySmoke` by rule (c), the two `Math_Based_Spark` materials by rule (d).
  `Mat_Splat_01` stays undrawn: its cooked list holds only a normal map, a packed `_DifPacked` sheet and a cube map,
  which no rule takes. Among the 56 materials added by rule 5, rules (a) to (d) drew 14 more (21 looks in all); rule (b) applied once
  (`Mat_SubUV_2X2_TireSmoke`).

### What is not done, and why

- The 4 Matinee ops with a toggle track that a load event starts are left off at start: the load pass does not run
  `SeqAct_Interp`, and the world's Matinee plays them in play.
- Whether the game shows the sewer steam at start depends on mission state this pass does not read (the
  `Episode_4` chain turns it off at every load; a mission-driven Matinee may turn it on). Captures follow the Kismet.
- Play activation was built and unit-tested on synthetic flags only. The headless bring-up run (0 bring-up
  failures) was killed for memory (exit 137, the known limit on this machine) before play reached its first frame,
  so no world emitter flag was observed driving the particles; `play particles:` reports the turned-on and
  turned-off counts at the end of a run.
- The falloff stand-in applies only to looks this lane picks; V4-PSYSSIM's looks that draw an opaque tiling texture
  (`Mat_Steam_Anim_Addative`, `Mat_Steam_Trans`) are unchanged.
- Peak memory of a full Sanctuary capture is about 6.2 GB resident on this machine, at the 6 GiB limit; captures were
  killed for memory whenever another lane's build ran at the same time and were rerun when the machine was idle.
