# BL2_MMO fork notes

AI-assisted (Claude Code).

BL2_MMO is a fork of [BL2_ReBased](https://github.com/zuhuHix/bl2_rebased) by zuhuHix (MIT). Upstream's legal rules
(`AGENTS.md`, "Rules that do not bend", and `docs/LEGAL.md`) still apply here in full: no game files or game-derived
data in the repository, no leaked source, no decompiler output, the player's own install required.

The fork's goal is a playable game first (the vertical slice: Sanctuary, Maya, one mission), then co-op, then the
larger multiplayer work. This file records where the fork's working rules differ from upstream's.

## Where the fork differs

**The world does not halt on what it cannot run yet, where the gap can be reported instead.** Upstream stops the
world on the first `NotYet`. The fork keeps that for rules whose absence would corrupt state (falling physics, a
pawn walking with no movement rule), but lets the world go on where the missing part can be counted and named
without inventing a value. Every such gap is listed in the run's report; nothing is skipped silently.

## What the fork has added

### Kismet in the world (`crates/ow-host/src/world/kismet.rs`)

Runs once per world tick before the actor pass (Off only):

- fires the level-load events' "Beginning of Level" and "Loaded and Visible" outputs on the first tick;
- carries impulses along the loaded map's links (output and input `ActivateDelay`, disabled inputs, depth-first in link
  order, at most 1,000 activations per tick);
- runs events, sequences (into `SeqEvent_SequenceActivated` by input label, out through `SeqAct_FinishSequence`),
  remote events, `SeqAct_Delay`, `SeqAct_Gate`, `SeqAct_SetBool` / `SetFloat` / `SetInt`, `SeqCond_CompareBool` /
  `CompareFloat` / `CompareInt`, the float and int arithmetic ops, `SeqAct_RandomSwitch`, `SeqAct_ToggleHidden`;
- resolves `SeqVar_Named` against every variable of the loaded map files by `VarName`;
- plays `SeqAct_Interp` (Matinee) by NATIVE_KISMET_MATINEE.md: activation, update, step, apply, deactivation with
  Completed / Reversed, move tracks (world and relative-to-initial frames; the pose written to the actor's `Location`
  and `Rotation`) and event tracks (named op outputs).

The run report (`play world kismet ...` lines from `ow-host --map <map> --play-script <file>`) lists every op class
that was entered but not run and every Matinee track class not played, with counts. UNVERIFIED in game: all of it.

### Physics (`crates/ow-host/src/world.rs`, `crates/ow-world/src/world.rs`)

In Off:

- `PHYS_Interpolating`: moves nothing in the physics step; the Kismet runtime places the actors Matinee binds.
- `PHYS_Rotating`: `Rotation += RotationRate x dt` per axis, truncated to whole units; with `bRotateToDesired`, towards
  `DesiredRotation` the short way round. Collision does not block the turn.
- `PHYS_Walking` and `PHYS_NavMeshWalking`: a pawn with zero `Velocity` and zero `Acceleration` stays where it is (no
  floor check). A moving pawn still stops the world (the walking step is not written).
- An actor with a `Base`: its physics runs unless the base is itself a rigid body (no rigid-body step exists in this
  world, so nothing else can be moving the base that way).

## State on 2026-12-04

Sanctuary (`ow-host --map Sanctuary --play-script <60 s idle>`, Off, headless, on a Steam install): 2,363 actors and
11 pawns load; **3,600 of 3,600 ticks complete, no halt** (upstream: halted at tick 1). Kismet: 48 level-load events,
5 Matinee ops started, 6 actors moved. Not run yet, by count: `SeqAct_Toggle` 25, `WillowSeqAct_AIScripted` 11,
`SeqAct_ApplyBehavior` 3, `WillowSeqAct_ActivateInstancedBehaviorSequences` 3, `GearboxSeqAct_TriggerDialogName` 1,
`WillowSeqAct_ConfigureLevelMusic` 1, `WillowSeqAct_RunCustomEvent` 1; tracks not played: material parameter, colour
and float property, toggle and Ak (sound) tracks. Speed: about 23 s of wall time for 60 s of world time on the cloud
test machine, so the world tick needs to get faster before it is played in real time.

Still pending before any of this is a game, from upstream's own list: the begin-play pass, the game info, the local
player (NATIVE_MAP_LOAD.md sections 2 to 4), AI controllers, and the slice gate's links in `ow-host --play`.

### Map bring-up in the host (`crates/ow-host/src/world/bringup.rs`, 2026-12-04)

Off only, before and after the map load, as `ow-cli`'s combat map route:

- the CLI's native packs, the globals (`GD_Globals.General.Globals`) and an `Engine.LocalPlayer`;
- **each placed actor's `WorldInfo`** (a `const transient` field no level file carries; NATIVE_ENGINE_CORE.md records it
  is the world's world info). Without it every placed actor failed `GameInfo.CheckRelevance` through an Accessed None
  and shut itself down in `PreBeginPlay` (281 destroyed); with it none is;
- the levels' navigation, cover and pylon lists, located by a **fitted search** of each level's tail
  (`mapload::locate_list_pairs`) and checked by structural oracles (entry classes, the chain walk to the end with None
  after it, no predecessor of a start, a shifted window set aside). Sanctuary_P and Sanctuary_Dynamic are located and
  match NATIVE_MAP_LOAD.md 5.1's two recorded samples; eight levels are not located (reported). UNVERIFIED;
- upstream's `bring_up_map_for_play` (game info `WillowCoopGameInfo`, `InitGame`, the begin-play passes), failures counted
  by step in the report;
- the script player's login (`spawn_play_actor`): reaches `Login` and `PostLogin` and returns a `WillowPlayerController`,
  **opt-in with `OW_SCRIPT_PLAYER=1`** because its tick then stops the world on the Scaleform HUD natives.

New Off natives, all UNVERIFIED, each module documenting its source: `fov.rs` (NATIVE_PLAYER_MOVEMENT.md 18),
`controller.rs` (stock-UE3 placeholders and host facts: PC platform, standalone answers, the root Kismet sequence,
`FindSeqObjectsByClass`, the `GearboxGlobals` getters), `pause_ticker.rs` (`WillowPauseTicker` timers on its script
array), `host_noops.rs` (natives with nothing to do in this host, and answers no script use depends on; **every call is
counted** in the run report as `host no-op ...`). The state-code runner is not built: an actor's state code is skipped
and counted (`state code not run ...`). `New` builds a missing class default on demand (ow-vm) instead of refusing.

**Next:** the Scaleform HUD natives (`WillowPlayerController.GetHUDMovie` first) so the script player can be on by
default; the state-code runner; `InnerSetOnlineStatus`'s bytecode-size mismatch (654 vs 638, reported by the ticker).
