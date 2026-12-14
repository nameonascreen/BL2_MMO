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

### In-engine cutscenes: state on 2026-12-13 (decisions 2026-12-13-01 to -19)

AI-assisted (Claude Code). Host runs only; nothing here was checked in the running game.

**What a Matinee plays now.**
- Move tracks, including sub-track axes and look-at groups.
- Director cuts with the camera's FOV, its aspect-ratio bars and its post-process override (depth of field, bloom).
- Fade, slomo and colour-scale tracks.
- AkEvent tracks, through the dialog audio bridge.
- Property tracks on lights (the dominant sun), on components and on struct members.
- Toggle and visibility tracks.
- Event tracks and Behaviors tracks, with a director group's behaviors using the player controller.
- Not played: float particle parameters (the renderer reads no particle instance parameters).

**Kismet around the cutscenes.**
- Latent ops: `SeqAct_AkPostEvent` waits for its sound. `WillowSeqAct_AIScripted` is released through the holders'
  `LatentActions`.
- Scripted AI moves: a straight-line stand-in of the mind's FollowMoveNodes loop. It covers arrival, the node
  events, hold time, the next node and `ClearScriptedMove`. There is no nav mesh, no stance speeds and no node
  behaviors.
- A pawn target's handler also reaches its controller.
- Natives bound: `GetObjectVars`, `ActivateEventClass`, `IncrementFloat`/`IncrementInt`, `IsPIE`, and the
  RandomSwitch auto-disable, among others.

**Physics and attachment.** `SetPhysics`, `SetBase` and `FindBase` follow NATIVE_SET_PHYSICS_GAPS.md's census of all 410
actor classes (decision -18).

**The sweep method.** `OW_KISMET_ACTIVATE=@director` forces every Matinee with a director group; 20 s headless per
map; then read the report's "op not run" and "kismet note" lines.

**Sweep results.** Every installed map (37) runs with no halt.

**Still open:**

| Area | What stops | Where |
|---|---|---|
| Level collision | The world VM has no collision service, so base-search floor traces refuse. | Destroys of interp actors (Grass_Cliffs, IceCanyon) |
| Untouch | `SetLocation`'s un-touch step. | A teleport in Grass_Cliffs |
| Component bounds | A live component's bounds need the attach record. | A teleport in Interlude, Lynchwood |
| SetHardAttach | Not resolved for controllers and AI pawns. | Interlude |
| Bone pose | `GetBoneQuaternion` needs the live bone pose. | VOGChamber |
| APEX destructibles | `TakeDamage` is unbound. | Glacial |
| Mission behaviour | `Behavior_ActivateInstancedMissionBehaviorSequence` has no record. | HyperionCity |
| Boss bar | `InitBossBar` is unbound. | Cove |
| Marketing unlock | The marketing-unlock condition needs entitlements. | PandoraPark |
| Movie screens | In-world movie textures are not drawn: the material planner does not route `TextureSampleParameterMovie` samples. | Work in progress on branch `movie-textures-wip` |
| Subtitles | In Wwise streamed data, not available in the cloud copy. | — |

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

### The script player and state code (later on 2026-12-04)

- **State code runs**: upstream's state machine (`ow_vm::states::process_state`, with labels and latent actions) is now
  the world's state step; a refusal inside one actor's state code is counted and that actor's code stops, the world goes
  on. With it the game info enters `PendingMatch` and runs `StartMatch`.
- **The script player is on by default** (`OW_NO_SCRIPT_PLAYER=1` turns it off). It logs in through `Login` and
  `PostLogin`, waits in `PlayerWaiting`, takes the new-character path (no save manager while the save format waits on
  D9), loads its class's pawn data at once, and the pending class switch runs `SwitchPlayerClass` (a host step, by
  fit). `RestartPlayer` finds `WillowCoopPlayerStart_0`, but **the pawn is not spawned**: the world has no spawn
  collision service, so `Actor.Spawn` of the pawn refuses, and the controller goes to `Dead`. The player still walks the
  host's stand-in.
- **Two decoder layouts** fixed by the census (decision 2026-12-04-33): `DynArrayInsertItem`'s skip word and the sized
  switch `0x03`; 12,977 of 12,978 script functions now decode exactly.
- More host answers and placeholders (each documented where it is bound): the engine's player objects (viewport client,
  `GamePlayers`, UI controller), restart-after-login and startup-teleporter flags, `WillowPauseTicker` timers,
  `GetHUDMovie`, the black market manager, `IsMenuLevel`, `IsInPersistentLevel`, registry data store reads,
  `SetRotation` where a turn cannot encroach, view target and view point with no camera.

### The script player's pawn (later on 2026-12-04)

The game's own `RestartPlayer` now runs to the end: `FindPlayerStart` picks `WillowCoopPlayerStart_0`,
`SpawnDefaultPawnFor` spawns a `WillowPlayerPawn` (Axton, the default class), `Possess` runs, and the startup
teleporter step moves it (two `SetLocation` calls). What it took, each documented where it lives:

- **`Object.Class`, `Outer`, `Name` read from the object's header** (ow-vm `header_field`): they are intrinsic, not
  stored slots, so `Spawn(Archetype.Class, ...)` had been spawning with no class.
- **A counted collision fallback** (`ow_world::fork_spawn`, on only in the host): for `Pawn`, `Inventory` and
  `InteractionProxy` classes, the spot search, base checks, encroachment check, `SetPhysics`' base search and
  `SetLocation`'s collision move go on as if nothing blocked, each counted (`spawn collision fallback ...`). Upstream's
  `NothingTouched` harness setting is on too.
- **The character's data loaded before its pawn** (the at-once pawn-data load loads the package and everything the
  archetype reaches; `InitializePawnMeshes` loads what the body class reaches), and every loaded class's interface
  table resolved at set-up.
- **The host installs the skeletal mesh layer and the aim-offset profiles reader** over the packages (the package half
  of `ow-cli`'s sources), and a no-missions-started answer for the behavior kernel's mission conditions.
- **SetBase's relative pose on a turned base** (`ow_world::fork_pose`): the inverse of the stock actor-to-world
  transform, under the fork switch.
- **Actor failure isolation** (`World::isolate_actor_failures`, on in the host): a failing actor tick stops that actor,
  counted (`actor tick stopped ...`), not the world.
- About 40 more natives (component setters, anchor, view target and view point, vehicles on foot, pause ticker,
  targetable registry, telemetry as counted no-ops, and so on).

### The host drives the script player's pawn (later on 2026-12-04)

Once the game's player pawn exists, the host's mover starts where the game put it (the play report says so: "the
mover was moved to the game's player pawn at ..."), and before every world tick the mover's result is written into
that pawn: its `Location` (the cylinder's centre; both sides use it), its `Rotation` (the view's yaw) and the
controller's `Rotation` (pitch and yaw). `crate::world::apply_player_pose` holds the rule; the play report's last
world line gives the pawn's pose after the run. The movement itself is the host's mover (the recorded walking rules
over the host's collision), not the game's `PHYS_Walking`, which is not ported; so this is a stand-in, UNVERIFIED as
engine behaviour. In Sanctuary the pawn starts at about (-2428, -9873, 2706) and stands there.

### Upstream merged (2026-12-04)

`upstream/main` at 75ea2cdd merged (84 commits: the damage pipeline's shield stage, hit-region cap, protection timer and
recent-damage tracking; the bleed-out and death-tail natives; Phaselock targeting and the AI hold types; the
controller list join). Where upstream ported a native the fork had stood in for, upstream's port is kept and the
fork's copy removed: `IsLocalController`, `SetLocation`, `SetRotation`, `SetHidden`, `IsUsingVehicleEx`,
`IsAliveAndWell`. Where upstream's port still refuses a case the fork's script player reaches, the fork's counted
fallback now sits inside upstream's function, behind the same switch (`ow_combat::bleed_natives::fork_fallback`,
counted as `spawn collision fallback ...`):

- `SetLocation` on a pawn, inventory or interaction proxy: past the spot search and encroachment check, the unbasing,
  the attached actors and the touch update (none of which happens).
- `SetRotation` on such an actor with attached actors or encroacher collision: turned alone.
- `RefreshPawnGearLikenessComponents` on a pawn with an inventory or meshes: skipped, nothing written (the host does
  not draw gear-likeness meshes).

The host also turns on upstream's two Off harness settings, `HeadlessPresentation` and `HeadlessNoGeometryTeleport`,
and tallies the VM's log each frame instead of letting it grow (`vm log xN: ...` lines in the play report).
`SkeletalMeshComponent.Blink` (the pawn's eye-blink timer) is a counted host no-op. The bytecode decision was renumbered
2026-12-04-33 (upstream had taken -01). After the merge the scripted walk in Sanctuary gives the same path digest as
before it (933adeabb9caf562), and a 60 s idle run completes 3,600 of 3,600 ticks with no actor stopped.

### Maya by default (2026-12-04)

The script player starts as Maya. With no save, the new-character path takes its class from the controller's
`DefaultPlayerCharacterClassName` (the class default holds Axton's); the host writes the chosen class's path there on
the play controller class's default object before the login (`crate::world::character`), standing in for the
character select. `OW_CHARACTER` picks another: `axton`, `salvador`, `zero`, `gaige`, `krieg`, a full class path, or
`default`. The play report's last world line names the controller's `PlayerClass` (`GD_Siren.Character.CharClass_Siren`
in Sanctuary). Only Maya's path is used elsewhere in the project; the others are by name, checked at run time.

### The game's own menus under Ruffle (2026-12-04)

The maintainer chose to embed Ruffle (THIRD_PARTY.md "Ruffle crates") to run the game's own UI movies. `--map
Menumap` now plays the real front end's first screens in the host:

- **Conversion at run time** (`ow_ui::gfx`, decision 2026-12-04-34): a movie definition's `SwfMovie` and the
  libraries it imports are converted from the player's install into a per-run cache under the temp folder; the output
  is identical to the Python tools'. The wrapper SWF (`ow_ui::harness`) gives the host its `ow(...)` callback.
- **The bridge** (`crate::world::movies`, after NATIVE_GFX_BRIDGE.md): `SpawnPlayerMovie` (a stand-in),
  `Start`/`Close`/`Advance`, the `ActionScript*` family with the caller's parameters (`Vm::caller_frame`, a new
  read-only VM API), `SetVariable*`/`GetVariable*`/`Invoke`, `GetVariableObject` wrappers as movie paths, `ext*`
  calls dispatched to script right after the movie call that raised them (not inside it: a value an `ext*` function
  returns does not reach the movie), and keys to the movie's `OnInputKey` delegate. Everything not read is a counted
  stand-in, listed in the module notes and in the run report (`play world movies ...`).
- **Menumap's Kismet**: `SeqAct_ApplyBehavior` (behaviours applied to the op's targets, `SeqVar_PrimaryLocalPlayer`
  as the local controller), `WillowSeqCond_GoStraightToMainMenu` (from the registry) and `SeqCond_HasValidSaveGame`
  ("No": no saves are read yet, D9). `BehaviorBase.GetBehaviorContext` is bound in the host with the rule of
  NATIVE_BEHAVIOR_CONTEXT.md. The registry data store is an in-session key/value store now.
- **A VM fix** (decision 2026-12-04-35): `DelegateFunction`'s operands are read as the bytecode shows them in Off;
  before, every delegate call was skipped.
- **Offline answers**: no Gearbox online service (`GetSparkInterface` None), no attract video, a shipping build, the
  per-player device-selection and save-games flags kept for the run.
- **The window**: the movie draws over the scene (`crate::movie_overlay`); keys go to it while it plays.
- **Seen (headless, software GL, screenshots)**: the logos and the legal text from the install's localization, the
  autosave notice, the title, "press any key" (the `$<StringAliasMap:...>` key markup is not resolved yet), a key
  plays the title's out animation, and the startup steps run through DLC, patcher files and Spark.
- **Where it stops**: the storage-device step loads the default save of a new character (`LoadGame "default ..."`),
  whose native `WillowGlobals.GetDefaultPlayerSaveGame` is not read and sits on decision D9. The main menu
  (`UI_FrontEnd_TitleMenusClik`, `FrontendGFxMovie`) comes after it and also needs the CLIK list data protocol.

**Next:** the default player save game (D9) so the startup steps reach `ContinueToMenu`; the main menu movie and its
CLIK list; the key-alias markup from `DefaultGame.ini`; then the pawn's mesh drawn from the game's own pawn (today the
host draws its own stand-in body), and the use key going through the game's own `InteractionProxy` search.

## 2026-12-04: the main menu works under Ruffle

AI-assisted (Claude Code). BL2_MMO fork. Decision 2026-12-04-36.

`ow-host --map Menumap`: after the legal screen and the title, the game's own main menu draws (New Game, Find Games,
Network Options, Select Character, Options, Extras, Downloadable Content, Quit) with its party panel; Up / Down move
the selection and Enter on Options opens the Options submenu. Debugging aid: `OW_MENU_TRACE=1` prints every bridge
call to the movie and its answer. Not done yet: the green panels the game fills with a 3D view, the key glyphs in the
tooltips (they come from the install's settings, so they show on a real install, not in the cloud overlay), the CLIK
data protocol (`_`-prefixed calls, counted), and what each menu item leads to past its first screen.

## 2026-12-04: New Game travels to the first map

AI-assisted (Claude Code). BL2_MMO fork.

Enter on **New Game** runs the game's own `WillowGameInfo.StartNewGame` and `openlArg`; the intro video is skipped (no
Bink decoder, a counted no-op) and the travel is read from `SetPersistentMap` and `WorldInfo.SeamlessTravel` /
`NextURL` (`crates/ow-host/src/world/travel.rs`). In a window, the host then starts itself again on the destination
(`--map` replaced, `OW_CHARACTER` set to the character `StartNewGame` chose) and exits, so the window closes and
reopens on the map; a headless run reports `play world travel asked: to Glacial_P (character ...)`. Seen headless:
the request names Glacial_P and Maya, and `--map Glacial_P` with that character loads, spawns Maya and runs 1,200
ticks with no halt. Not seen: the relaunch itself in a window (no window in the cloud test machine). UNVERIFIED stand-ins:
`GetLevelDependencyList` (the globals' master list, else their definition's), `Actor.GetPackageGuid` (zero),
`WorldInfo.IsPreparingMapChange` (false), `SeamlessTravel` (kept, not run), and the loader map and streaming, which
are not modelled.

## 2026-12-05: real BL2 saves

AI-assisted (Claude Code). BL2_MMO fork. Decision 2026-12-05-01.

The host reads and writes the player's own `.sav` files (`%USERPROFILE%\Documents\My Games\Borderlands 2\WillowGame\SaveData\<id>`,
the folder with the newest save; `OW_SAVE_DIR` overrides it). **Select Character** lists the saved characters in the
game's own Load Character screen; picking one loads its class, level, experience and name (not yet its skills, gear or
missions). The game re-saves a character right after loading it: the host keeps a `.owbak` copy of each file before
its first overwrite in a run and checks every written file reads back. Saves of DLC classes show the game's "Unloadable
Save Data" dialog until the host scans the `DLC` folders.

## 2026-12-05: Load Character works end to end in the menus

AI-assisted (Claude Code). BL2_MMO fork. Decision 2026-12-05-02.

Up / Down move the Load Character list, and picking a character loads it and returns to the main menu with
**Continue** and the character in the party panel. The installed DLC folders are scanned, so DLC characters (a
Mechromancer) list, load and reach the game's playthrough choice; "Create New" rows appear for the DLC classes too.
Correction to the section above: the game does not re-save the loaded `.sav`; it writes a backup copy next to it,
`<file>.sav.bak` (read from script), which the host now does too. Not yet: Continue into a map, and skills, gear and
missions from the save.

## 2026-12-05: Continue takes the loaded character into its map

AI-assisted (Claude Code). BL2_MMO fork. Decision 2026-12-05-03.

After picking a character, **Continue** travels to the level of its last visited station; the host restarts there
with the save handed over, and the game's own save load runs in the map: the character has its level. Skills, gear,
weapons and missions are not loaded from the save yet; Badass Rank bonuses are a fresh profile's (none).

## 2026-12-05 (later): skills, missions, the Mechromancer, terrain and collision

AI-assisted (Claude Code). BL2_MMO fork. Decisions 2026-12-05-03 (addenda) to 2026-12-05-14.

- **From the save:** skills, ammo, inventory slots, money and missions load and write back (only when changed; the
  game's post-load backup decodes byte-identical to the original). Restored missions reach the world: mission
  observers, objective queries and waypoint registration are bound. Items and weapons are **not** loaded (their
  serial format needs a reference that is a maintainer decision: Gibbed's save editor, `docs/TOOLING.md`).
- **The Mechromancer** (DLC class) loads through the lobby, the playthrough dialog and Continue, with her level, skill
  points and missions; the travel takes the class from the save.
- **World bring-up:** far more actors finish their set-up (in PandoraPark_P the failures fall from 1,369 to 181): the
  physics level filter, body composition for spawners, perches and interactive objects, property objects and
  `Core.Class` as script constants, `DynamicLoadObject`, and counted host no-ops for layers the host does not keep
  (rigid bodies, navigation network, cloth, decals, replication).
- **Terrain, BSP and blocking volumes** collide (ports of our own `tools/terrain_decode.py`, `tools/bsp_decode.py` and
  `tools/collision_volumes.py`), and terrain and BSP are drawn (terrain with its first layer's material, BSP
  untextured). The H4 walk still passes unchanged.
- Later still: map-saved body compositions rebuild when their old entries hold nothing (decision 2026-12-05-15; the
  resurrect stations and most interactive objects now build their bodies), BSP is drawn with its materials and
  texture axes (decision 2026-12-05-16), and PandoraPark_P's bring-up failures are down to 110.
- **Not yet:** items, enemies (population spawning), mission activation and progress, rebuilds whose old entries hold
  a component, `Actor.SetCollisionAndCollisionType`, the item variant of `RecomputeAttributeBaseValues`, the Badass
  Rank values from the profile. Every rule above is UNVERIFIED in the running game.

## 2026-12-05 (evening): the menu in the window, travel, and the interactive objects

AI-assisted (Claude Code). BL2_MMO fork. Decisions 2026-12-05-53 to 2026-12-05-58.

- **Upstream merged again** (decision 53); the README is upstream's.
- **The front end in the window:** menu movies started before the window's device are queued and play once it exists;
  while a UI movie is shown the mouse is the menu's (moves and left clicks go to the topmost movie, nothing fires).
  A travel's new process is detached from the console when its output goes to a file, so a batch file's console
  closing does not end it.
- **Travel into maps with no player start** (decision 57): the scene collects its travel stations and the level each
  leads to; with no player start the spawn is in front of the station leading back to the map left (`OW_TRAVEL_FROM`),
  then the script world's own start decides. Frost_P loads.
- **The interactive objects finish their set-up** (chests, switches, vending machines, stations):
  - the VM answers reads of an intrinsic class's property through host readers (`StaticMesh.BodySetup` from the mesh
    reader's native layout);
  - pass 2 of the behavior kernel finds its conditions loaded;
  - the definitions' spawn events (`AIClassDefinition`/`AIDefinition.OnSpawned` by NATIVE_BEHAVIOR_POPULATION.md
    section F; the interactive object, projectile and vehicle `OnSpawn` by analogy);
  - `GetRegionGameStage` over upstream's port; `SetCollisionAndCollisionType`, `SetTickGroup`,
    `GetRootBodyInstance`, the stations' definition getters, the tracker's level transitions and mission directors;
  - body-composition rebuilds over components their owner keeps (`DeleteByOwner` clear);
  - **actor template attachments spawn** (the fire barrels' damage areas), and the fork's spawn fallback also covers
    an actor that blocks nothing at the encroachment check and base search.
- **Headless bring-up failures now:** Sanctuary_P (save) 31, Glacial_P 3, IceCanyon_P 4, Dam_P 10, SouthernShelf_P 14,
  Frost_P 19, Ice_P 20, Grass_P 29.
- **Not yet, and no record to code from:** `WillowItem.BuildCompositeMesh`, `BehaviorSequenceEnableByMultipleConditions`
  and per-instance objectives in pass 2, `CopyAnimTree`'s link fix-up, `IDT_Object` and `IDT_PickupTemplate`
  attachments, `ActorComponent.WorldBodyAttachComponent`. Items and weapons from the save still wait on the maintainer's
  decision about a serial-format reference. Terrain is drawn without its light maps. Every rule above is UNVERIFIED in
  the running game.

## 2026-12-05 (night): touching, using, and leaving a map on foot

AI-assisted (Claude Code). Decisions 59 to 61.

- **Inherited anim-node rules** (59): node classes the port has no rule for take their nearest ancestor's rule in the
  tree copy, the per-node set-up and the per-tick step.
- **Small natives** (60): `BuildCompositeMesh` without compositing, `SetStaticMesh`, the boundary turrets and the
  vehicle combat areas. The menus answer the mouse headless too (`OW_MENU_MOUSE`).
- **Touch and use** (61): the player's pawn touches trigger cylinders and volumes, and **E uses** the nearest usable
  thing it touches through the game's own `Use` script. The definitions' `OnUsedBy`/`OnTouch`/`OnEntry` events fire,
  the "change any sequence" behavior reaches every provider, and behavior classes with no handler run their own
  script. **Walking up to a level exit and pressing E travels** (headless: Glacial_P to SouthernShelf_P). Paid objects
  (vending machines, the slot machines) answer "not yet".
- Bring-up failures unchanged (Sanctuary_P 31, Glacial_P 3). Every rule above is UNVERIFIED in the running game.

## 2026-12-05 (late night): fast-travel stations, mission pickups, the use prompt

AI-assisted (Claude Code). Decisions 62 to 64.

- **Multi-condition sequences** (62): a `BehaviorSequenceEnableByMultipleConditions` combines its members by its
  and/or operator and is re-evaluated on mission changes; a per-instance objective of a mission not started takes the
  verdict. Southern Shelf's fast-travel stations finish their set-up; Dam_P's bring-up is clean.
- **Mission pickups spawn** (63): the item natives a pickup spawner reaches, the pickup's spawn and physics
  stand-ins, `SetCollision` changes followed by the host's touch step. Sanctuary's 14 mission pickups now spawn.
- **The use prompt** (64): an E key cap under the crosshair while the player touches something usable.
- **Headless bring-up failures now:** Sanctuary_P (save) 13, Glacial_P 1, Dam_P 0, SouthernShelf_P 6, Ice_P 5,
  Frost_P 7, Grass_P 11.
- **Still open:** Sanctuary's placed AI pawns share their archetype's components (the loader's instancing for placed
  actors is not ported), so 7 of them stop in `InitializeRBPhysics`; pickups do not fall; paid objects (vending
  machines) answer "not yet". Every rule above is UNVERIFIED in the running game.

## 2026-12-05/06 (overnight): clean bring-up on six maps

AI-assisted (Claude Code). Decisions 65 and 66.

- **Turrets, missions, waypoints** (65): boundary turrets attach their laser effects, mission dependencies are read
  from `Dependencies`, the pass 2 waypoint hooks make no waypoint, an empty multi-condition is only linked.
- **AI pawns finish begin-play** (66): `WillowAIPawn.InitializeBehaviorProviders` from NATIVE_BEHAVIOR_POPULATION.md
  section F, and stand-ins through the AI pawn's `PostBeginPlay` (rigid-body walk, default physics, attribute
  recalculation, the mind's navigation handle, focal point and AI factory). The NPCs stand without AI rules (no AI
  factory yet).
- **Headless bring-up failures now:** Sanctuary_P (save), Glacial_P, SouthernShelf_P, Dam_P, Frost_P and Grass_P 0;
  Ice_P 4; Interlude_P 3. Every rule above is UNVERIFIED in the running game.

## 2026-12-06 (early): Interlude clean, interactive object natives

AI-assisted (Claude Code). Decisions 67 and 68.

- **Interlude** (67): per-bone blend nodes take `AnimNodeBlend`'s `SetBlendTarget`, unrendered blends are immediate,
  object and pickup-template attachments and hit regions are skipped in the body composition. Interlude_P's bring-up
  is clean.
- **Interactive objects** (68): remote behavior sequence references resolve by path, instance-data switches and
  interaction icons are written, AI pawns' component usability is written, and ambient sound registration answers
  None (no host audio).
- **Headless bring-up failures now:** 0 on Sanctuary_P (save), Glacial_P, SouthernShelf_P, Dam_P, Frost_P, Grass_P
  and Interlude_P; Ice_P 3 (two volumes that load short, one encroachment check). Every rule above is UNVERIFIED in
  the running game.

## 2026-12-06 (after midnight): behavior contexts, AI holds, Ice

AI-assisted (Claude Code). Decisions 69 and 70.

- **Behavior contexts and AI holds** (69): `GetBehaviorContextInterface` from NATIVE_BEHAVIOR_CONTEXT.md; the AI hold
  natives read the installed `AIHoldData`'s `HoldTag` (the record names it `Tag`).
- **Ice** (70): the collision setters load a component the store has not loaded (the two dynamic blocking volumes'
  `CollisionComponent`) and refuse a short one with `NotRead`; spawned interactive objects take the spawn fallback.
- **The NPCs' AI** waits on native analysis: `GearboxAIFactory.GetRuleEngineFromTemplate` and the rule engine are all
  native, with no record yet.
- **Headless bring-up failures now:** 0 on seven maps; Ice_P 1 (a body-composition rebuild over old entries). Every
  rule above is UNVERIFIED in the running game.

## 2026-12-06 (overnight): the behaviors the maps run

AI-assisted (Claude Code). Decisions 2026-12-06-01 to -06.

- **Function value resolvers and fast travel** (01): `ObjectFunctionAttributeValueResolver` calls its function on the
  context (a new `AttrWorld::script_function_value`); stations' `GetIsRegistered` reads the replication info's list.
- **Sanctuary's behaviors** (02): pawn switches and icons, game stage and level fields, skel control strength,
  material vector parameters, sound and V2 markers, the flag interfaces, and the loot pool natives bound in the host.
  Glacial's run has no stopped behavior; Sanctuary's stopped classes went from 13 to 5.
- **Item spawn** (03): `GetInventoryDefinitionForManufacturerGrade` as a script native over NATIVE_LOOT.md's rule.
  Spawned items next need `GetInventoryPartListCollection`, which has no record.
- **Broadcasts** (04): an event broadcast to a provider whose behavior is running is deferred until it is back in its
  slot, so custom events reach their own consumer.
- **More behavior natives** (05): the `>>`/`<<` vector-by-rotator operators, special move components, attachment
  points, an explosion once-per-moment guard, emitter templates, draw scale. Southern Shelf's behavior run has no
  stops. Frost has an explosion that runs every tick (597 runs in 20 s, with an instance-data switch 1201 times):
  Happy Pig steam vents (`IO_HappyPigSteamVent`), whose `Behavior_Delay` takes its `Delay` input from a
  `BVAR_BinaryMath` variable (a random 5 to 10 seconds by its two Float operands). The port's variables keep only
  object values, so the input is not bound, the delay is the behavior's own 0, and the vent loops on its 0.1 s link
  delay. Left stopped before its damage step on purpose.
- **Script behaviors wait, numeric inputs** (06): the script-behavior fallback honours the wait a script asks for in
  its `KernelInfo` (`Behavior_Delay` everywhere) and starts its links when the wait is over; float, int, bool and
  `BVAR_BinaryMath` variables bind into numeric behavior inputs (the math layout fitted). Frost's vents now puff every
  5 to 10 seconds (6 explosions in 20 s instead of 597).
- Every rule above is UNVERIFIED in the running game.

## 2026-12-06: upstream merge

Merged 229 upstream commits (decision `2026-12-06-07`). Upstream's ports replace the fork's context-resolver,
default-physics archetype and tree-tick rules. The fork's Off delegate reading is now behind the
`ForkDelegateReading` service, and the fork's `SetCollision` rule is re-applied on upstream's new collision planner.
Bring-up failures match the pre-merge baseline on all eight test maps (Ice still 1).

## 2026-12-09: travel stays in the window, behind a loading screen

AI-assisted (Claude Code). BL2_MMO fork. Decision `2026-12-09-03`.

A level change no longer closes the window and starts a new process (the sections above that say so are history).
The old level is dropped, the destination loads on a level thread while the window shows a loading screen, and the
player arrives in the same process with the same weapons, ammunition and save (`crates/ow-host/src/level_load.rs`).
The game's own loading movie is a native Bink movie (or a loose `Generic.swf`) that the host cannot play, so the
loading screen is a host stand-in: black with the install's "LOADING" text. The loader map is not modelled; the host
goes straight to the destination. Restarting the process is kept only as the fallback when the in-process load
fails. Every rule here is UNVERIFIED in the running game.
