## 2026-12-06: Movers and InterpActors drawn where and whether the game draws them

AI-assisted (Claude Code). BL2_MMO fork.

Lane V2-MOVERS of `docs/fork/VISUAL_PARITY_PLAN.md`. Changed: a new `crates/ow-host/src/draw/movers.rs` (with its
tests in `draw/movers/tests.rs`), and small hooks marked "Lane V2-MOVERS" in `draw.rs` (`DrawPlan::build_visible`, the
start-state check, the mover slots, the `movers` field), `render.rs` (instance buffer `COPY_DST`,
`SceneRenderer::write_instance`), `world.rs` (`WorldFrame::movers` and `movers_changed`, read after each tick),
`play.rs` (`PlayDrawer::with_movers`, the animator applied before each frame, the movers line of the world report),
`capture.rs` and `main.rs` (the plan built with the start visibility), and a `movers: Default::default()` line in five
test `DrawPlan` literals. No sensitive file (`crates/ow-package/`, `crates/ow-container/`, `Cargo.toml`,
`rust-toolchain.toml`) was touched, and no dependency was added.

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages, read with this repository's readers (`ow-package --exports`, `--properties`,
`--object-dump`, `--kismet-run`) and the host's own captures. No layout was read or fitted (rule 4).

### What hides the "teleported Sanctuary"

The white wall on the left of `town_square` and most white slabs in `rooftops` are `Prop_Skybox.Meshes.SanctuarySky`
on `TheWorld.PersistentLevel.InterpActor_29` of **`Sanctuary_Outer`** (another `InterpActor_29`, in
`Sanctuary_Dynamic`, is an articulated arm). Neither the actor nor its component serializes `bHidden` or
`HiddenGame`. `Sanctuary_Outer` is the Episode 8 take-off set: 28 InterpActors, one Matinee with 84 groups, and no
level-load event of its own. The persistent level's Kismet names it in two `SeqAct_LevelVisibility` ops (and a
play-in-editor `SeqAct_MultiLevelStreaming` behind a `CompareBool`). Run with `--kismet-run` on
`GD_Episode08.M_Ep8_SanctuaryTakesOff`'s mission remote events: `SanctuaryFlying` reaches `SeqAct_LevelVisibility_2`
"Make Visible", `SanctuaryGround` reaches `SeqAct_LevelVisibility_1` "Hide". No level-load event reaches either.
So the set is shown only during that mission's take-off. The material's opacity mask with `Phased` = 0 may hide it
too; that is the material graph's question (lanes V1-GRAPH / V1-CODEGEN) and is not relied on here.

### The rule

- **Level visibility.** A streaming level named by any `Engine.SeqAct_LevelVisibility` op of the loaded levels is
  hidden at start unless the load pass leaves its last such action at "Make Visible". Levels no visibility op names
  are drawn as before. UNVERIFIED in game: what loads the other Kismet-streamed levels in the cooked game is not read
  (in Sanctuary only the play-in-editor sequence streams them).
- **Toggle Hidden at load.** `Engine.SeqAct_ToggleHidden` ops the load pass reaches set their `Target` actors'
  hidden state over the owner's serialized `bHidden`, in the order they run. UNVERIFIED in game.
- **The load pass** runs every `Engine.Sequence` of each loaded level through `ow_mission`'s executor, in a store and
  object space of its own: level-load events fire the outputs the world's Kismet runtime fires ("Beginning of Level",
  "Loaded and Visible", else output 0), then the executor runs and its clock is advanced until idle (30 steps of 1 s
  at most). Only the two op classes above are recorded; any other world-acting op fires nothing, so an action behind
  one is not reached. Links between sequences are not followed.

### Movers in play

Every drawn placement owned by `Engine.InterpActor`, `WillowGame.WillowInteractiveObject` or
`GearboxFramework.WiringActor` is recorded with its batch slots. A mover hidden at start by its owner's flag is
uploaded as a zero matrix (no pixel), so the world can show it. A level hidden at start stays hidden, because the
world does not run `SeqAct_LevelVisibility`. Each world tick reads back each mover actor's `Location`, `Rotation`,
`DrawScale`, `DrawScale3D`, `bHidden` and `Base`. Each frame the drawer rewrites the world and normal matrices of
the instances whose state changed: the component's serialized pose under the actor's current pose. An actor the world
did not move follows a moved `Base` rigidly, one level deep. A pose that would flip mirroring is refused and counted.
UNVERIFIED in game: the poses are the fork's Kismet and Matinee runtime's (`crate::world::kismet`), and the game's
attachment rules (`bHardAttach`, relative pose) are not read.

### Counts (Sanctuary_P, installed game, this machine)

- Load pass: 41 sequences (0 unread), 48 load events, 3 visibility ops naming 1 level (`Sanctuary_Outer`, hidden at
  start), 5 Toggle Hidden targets (`Sanctuary_Dynamic` `InterpActor_12` and `_2` Hide, `_46` UnHide; `Sanctuary_Land`
  `InterpActor_1` Hide, `_0` UnHide), 51 executor errors (ops the executor does not run: `SeqAct_Toggle`,
  `WillowSeqAct_AIScripted`, `SeqAct_Interp` and others, listed by the capture). `SeqEvent_LevelStartup` does not
  exist in this install and is reported.
- Static plan: 4446 placements, 4115 drawn (was 4141). Not drawn: 277 component `HiddenGame`, 22 owner `bHidden`
  (was 28: 6 unhidden at load), 29 in the hidden level, 3 hidden by Toggle Hidden at load. Batches 1944 to 1926,
  meshes 428 to 420.
- Movers in play: the world's read-back and the animator are covered by the synthetic tests only. On this machine the
  play run (`--play` and headless `--play-script`) is killed for memory after bring-up and before the first frame
  (exit 137, the brief's known limit), so no runtime count of movers moved was observed. The play run prints
  "movers animated: ..." when it finishes and "play world movers: ..." in the world report.

### Not done

Level visibility changes during play (mission events), `SeqAct_LevelStreaming` load and unload, Toggle Hidden behind
ops the executor does not run, Matinee poses in captures (a Matinee started at load, such as `Sanctuary_Dynamic`'s
`SeqAct_Interp_0` "Last Frame", is drawn at its serialized pose in captures; play takes the world's pose), base chains
deeper than one, and a mover whose pose flips mirroring.
