## 2026-12-06: Level streaming: streamed levels shown and hidden by the game's streaming rules

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-STREAMING of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/streaming.rs` (tests in
`streaming/tests.rs`), and small hooks marked "Lane V2-STREAMING" in `draw/movers.rs` (the load pass records the
level ops through `streaming`, and `streaming::read` now decides `StartVisibility::hidden_levels`; `Visibility::streams`
and `owner_hidden`; `MoverEntry::level` and `owner_hidden_at_start`; `PlanMovers::levels`; the animator hides a hidden
level's movers), `draw.rs` (a dynamic level's placements recorded with their drawn matrix), `play.rs` (the streamer
run before each frame), `world.rs` and `world/kismet.rs` (the level ops run in the world record requests;
`WorldFrame::level_requests`), `render.rs` and `foliage.rs` (`FoliageGpu::rewritten`: an instance rewrite keeps a
foliage entry's cull state), and `lib.rs`. No sensitive file was touched and no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine and no real-game session was asked for. Ghidra is
not available here either. The evidence is the installed packages read with this repository's readers
(`ow-package --exports`, `--object-dump`, `research/script_disasm.py`) and the host's own runs. No layout was read or
fitted: the streaming objects read from the prefix the definition store derives for them (4), the volumes from the
placed-actor prefix (26), and a volume's brush with the existing `read_brush_aggregate`.

### What the maps hold

- Sanctuary_P: 9 streaming objects, one `LevelStreamingAlwaysLoaded` (`Sanctuary_Px`) and eight
  `LevelStreamingKismet`. Glacial_P: one always-loaded (`Glacial_Px`) and six Kismet. Frost_P: one always-loaded
  (`Frost_Px`) and four Kismet. No `LevelStreamingDistance`, no `LevelStreamingVolume`, no `SeqAct_LevelStreaming`
  in any of the 552 packages of this install (an export census); the volume and distance rules run on synthetic
  tests only.
- Every Kismet object serializes only `PackageName`, `DrawColor` and `bShouldBeVisibleInEditorOnLoad` (true):
  `bShouldBeLoaded` and `bShouldBeVisible` are the class defaults, false.
- Glacial and Frost each have one `SeqAct_MultiLevelStreaming` in `Main_Sequence` naming all their Kismet levels,
  `bMakeVisibleAfterLoad` true; the load pass reaches its "Load" input from a level-load event. Sanctuary's only
  stream op is the play-in-editor `SeqAct_MultiLevelStreaming` behind a `CompareBool` on the named variable `PIE`,
  which the load pass does not pass. Sanctuary has three `SeqAct_LevelVisibility` ops naming `Sanctuary_Outer`
  (decision 2026-12-06-15), none reached at load.
- No script function of `WillowGame`, `GearboxFramework` or `Engine` writes `bShouldBeLoaded` or `bShouldBeVisible`
  on a streaming level (a scan of the disassembled script for those names and `StreamingLevels`: only
  `OnJoinGameComplete`, two `AutoTestManager` functions, `GameInfo.ReplicateStreamingStatus` and
  `TriggerStreamingLevel.Touch` mention them). `LevelStreaming` carries a Gearbox flag
  `bSkipVisibleFlagTestForMissionLevelLoad`, which points at native, mission-driven level loading; it is not read.

### The rules (all UNVERIFIED in game)

Start, per streamed level (public UE3 behaviour, except the stand-in):
1. Always loaded: visible.
2. Named by an enabled streaming volume whose brush reads: the volumes at the first player start decide (loaded when
   one contains it; visible when a containing one's usage is `SVB_LoadingAndVisibility` or
   `SVB_VisibilityBlockingOnLoad`). A level with a volume that does not read falls to the rules below, reported.
3. Distance: visible within `MaxDistance` of `Origin` from the first player start.
4. Otherwise the serialized flags, changed in order by the load pass's level actions ("Load" makes it loaded and, with
   `bMakeVisibleAfterLoad`, visible; "Unload" clears both; "Make Visible" sets both; "Hide" clears visible). With no
   action: visible if both flags are set; hidden if a `SeqAct_LevelVisibility` op names it (the V2-MOVERS rule);
   otherwise visible as a **stand-in** for the native map load, which the shipped game evidently performs (it draws
   Sanctuary's Kismet levels though nothing in the packages' Kismet or script streams them).

In play, a level is dynamic when it is a volume or distance level or a level op names it. Its non-mover instances are
recorded with their drawn matrices, one hidden at start uploaded as zero matrices. Each frame the view location drives
volume and distance levels (a volume level hides only after the view has been outside its volumes for
`MinTimeBetweenVolumeUnloadRequests`, 2 s by the class default: an approximation of the public UE3 throttle), and the
world's `SeqAct_LevelStreaming`, `SeqAct_MultiLevelStreaming` and `SeqAct_LevelVisibility` (now run by the fork's
Kismet runtime: a request recorded, output 0 fired at once) drive the others. A change writes the level's instances
(drawn or zero) through `SceneRenderer::write_instance`, and the mover animator hides or shows the level's movers. A
foliage instance rewritten while culled stays culled.

Not done: blocking loads (everything is resident); a hidden level's BSP and terrain are still drawn (Sanctuary_Outer
has 1 BSP model); pawns and spawned actors of a hidden level are not hidden; a hidden-at-start level's foliage is not
culled after it is shown (it is registered as a mover-like instance, as V2-FOLIAGE treats hidden movers).

### Results (installed game, this machine)

| Map | Level | Kind | Start | Why |
|---|---|---|---|---|
| Sanctuary_P | Sanctuary_Px | always loaded | visible | always loaded |
| | Sanctuary_Light, _Side, _Audio, _Combat, _Dynamic, _FX, _Land | Kismet | visible | stand-in (no load-time op; only the PIE op names them); dynamic |
| | Sanctuary_Outer | Kismet | hidden | 3 `SeqAct_LevelVisibility` ops name it, none at load; dynamic |
| Glacial_P | Glacial_Px | always loaded | visible | always loaded |
| | Glacial_Light, _Audio, _Dynamic, _FX, _Skybox, _Tundra | Kismet | visible | load-time `SeqAct_MultiLevelStreaming` Load (visible after load); dynamic |
| Frost_P | Frost_Px | always loaded | visible | always loaded |
| | Frost_Audio, _Dynamic, _FX, _Light | Kismet | visible | load-time `SeqAct_MultiLevelStreaming` Load (visible after load); dynamic |

Volumes read: 0 on each map. Sanctuary's start visibility is unchanged from V2-MOVERS (29 placements of
`Sanctuary_Outer` not drawn); the ten Sanctuary captures are byte-identical before and after. The play-time streamer
was not exercised on installed data here: the headless bring-up run is killed for memory (exit 137) before the draw
plan is built, with the build before this lane too; its behaviour is covered by the synthetic tests.
