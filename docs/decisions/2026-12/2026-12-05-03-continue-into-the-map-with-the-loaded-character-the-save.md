## 2026-12-05: Continue into the map with the loaded character; the save applied in the map

AI-assisted (Claude Code). BL2_MMO fork (not upstream ReBased).

**What works (seen headless):** after picking a character, the main menu's **Continue** asks for a travel to the
level of the character's last visited station (`FrontendGFxMovie.LaunchSaveGameEx`, through `ApplyVisitedTeleporterData`
and `TravelStationDefinition.GetStationLevelName`). The host restarts on that map with the save file handed over
(`OW_SAVE_FILE`); there the spawn's `LoadCachedSaveGame` runs the game's whole `LoadPlayerSaveGame` to its end, and the
player's replication info carries the save's level (run report: "the loaded character in the map: level ..."). Skills,
items, weapons and missions are still not loaded from the file, so the unspent skill points are the level's whole
allowance.

**The save fields the PlayerSaveGame now carries:** `TotalPlayTime`, `LastVisitedTeleporter` and `VisitedTeleporters`
(field 16, a repeated list of station names, read in both of the maintainer's saves); the last two are written back
(the list only when it changed). `ow_save::proto::Message` gained `texts` and `set_all` for repeated fields (tested).

**Natives ported, each from its note** (every rule UNVERIFIED in game):
- `AttemptPreSaveGameLoadFixup` and the two "loaded from saved game" getters (NATIVE_SAVE_LOAD.md checklist);
  `GetExpPointsRequiredForLevel` (upstream's verified curve); `GetMaxExpLevel` and
  `GetNumberOfLicensedLevelCapUpgrades` (50 plus 11, 11 and 8 per pack, the packs counted from the install's
  `Gladiolus`, `Lobelia`, `Anemone` DLC folders, an UNVERIFIED identification), `GetMaximumPossibleOverpowerModifier`
  (8 with two packs, 10 with three; UNVERIFIED).
- `ResetSkillTree` (upstream's `SkillTree::reset`), `GetPawnInventoryManager` (on-foot rule),
  `InitializeAllCurrencyOnHand`, `Pawn.OnHealthPoolMaxValueModified` (`HealthMaxVar`), `WillowPawn.SetGameStage`,
  `GetAWillowPawn`, `Skill.GetEffectInstigator`, and **`Skill.AddSkillEffect` / `Skill.AdjustModifiers`**
  (`crates/ow-host/src/world/skill_effects.rs`, NATIVE_SKILL_EFFECTS_AND_CONSTRAINTS.md 2.2; the parts of the target
  gathering the note leaves open stop as NotYet).
- `SequenceOp.PopulateLinkedVariableValues` (op properties out to linked variables; `GameInfo.RestartPlayer` needs it
  to complete the spawn), `WorldInfo.GetStreamingPersistentMapName` (the loaded map),
  `TranslateLevelToBaseName` (a trailing `_P` removed; UNVERIFIED), `Object.ToHex` (`%08X`, tested).
- Upstream's inventory pack, skill natives pack and skill tree pack are now bound in the host (they bound cleanly).
  `InitPlayerSkillTree` delivers its definition request at once (the note's "already loaded" case), so the tree is
  initialized before the save is applied.
- The challenge manager (`crates/ow-host/src/world/challenges.rs`): one manager, registrations kept; challenge progress
  (`OnStatIncrement`) not ported, counted. Player stats counters (`player_stats.rs`): kept by name from 0; the saved stats
  blob is not read.

**Port answers where nothing was read (UNVERIFIED stand-ins, each counted or noted in code):** the experience pool's
"current value changed" hook taken as empty (a host service, `ow_world::pools::ExtraEmptyHooks`, so upstream's default
is unchanged); the Badass Rank values answer a fresh profile's 0 (`ow_attr::api::ProfileBadassRanks`, a new seam on
`AttrWorld`; the player's `profile.bin` decodes to its settings list, but which setting holds the rewards is not read);
`StatsAreReady` false; `IsCodeUnlocked` false; `DetectAndRestoreMissingProfileData`, `SetNeedsProfileWrite`
(counted), `NotifyReadyToLoadPendingSavegame`, `PlayerSkillTree.Register/UnRegisterListener`, telemetry
`PublishEvents`: nothing. `ApplyStatsSaveGameData`, `ApplyDLCExpansionData`, `FixupSavedWeapons`,
`RefreshSkills*Instigator` and `NotifySkillEvent` do nothing on empty input and stop as NotYet otherwise.

**Changed reading in upstream code:** `WeaponResourcePoolAttributeContextResolver` on a source that is not a weapon now
takes the `PrimaryHandResource` (the record's off-hand case is conditioned on the source weapon), instead of NotYet;
the Badass Rank skill's ammo effects resolve from the controller. Its test changed with it. Medium confidence.

**Later the same day: skills, ammo, slots and money from the save.** Fields 6 (`CurrencyOnHand`, packed), 8 (`SkillData`),
11 (`ResourceData`) and 13 (`InventorySlotData`) are read into the `PlayerSaveGame` (meanings in `ow_save::model`,
checked on both saves) and written back only when they changed. Seen headless: in the map the character has the save's
level and its skill tree holds the save's points (none left unspent). The game's own backup save right after a load
(`Save0006.sav.bak`) decodes to a message byte-identical to the original's, which checks the whole read and write path
on a real save. Also ported: `PlayerSkillTree.GetSkillState` / `GetBranchState` / `GetTierState` (upstream's readers),
`AttributeDefinitionBase.SetAttributeBaseValue` (upstream's `set_base`) and the forced skill refresh
(`Skill.ForceRefresh`, `RefreshSkillsForInstigator`: the modifier half of NATIVE_SKILLS.md 4.5; the constraint check
that may change a skill's state first is not run). The ammo pools' "current value changed" hook is taken as empty
like the experience pool's (UNVERIFIED). Not working yet: the Mechromancer's class set-up stops in upstream's
`ApplyCharacterClassStartingValues` (a pool that names one resource twice).

**Later still: missions.** Field 18 (`MissionPlaythroughs`: per playthrough the mission list, each entry's definition
path, status, objective progress, active set and game stage) is read into the `PlayerSaveGame` and written back merged
with the original entries, only when changed. `GBXDefinition.GetFullDefinitionName` answers the object path (the form
the save stores). `MissionTracker.InitializeWorldMissionState` with a saved list now restores it, per
NATIVE_SAVE_LOAD.md steps 2-5 and 7: records reset, each entry checked (progress length against `ObjectiveDefs`, or
Failed with none), entries whose `Dependencies` are not all Complete deferred into `DependentMissions` and retried after
each apply, the definition locked at the saved game stage, the record's fields copied. Shortcuts, UNVERIFIED: an
`ObjectiveDependency` waits for its owner mission to be Complete rather than for the one objective; the tracker's
`MissionList` is built on first use by either this native or `GetAllMissions` (when the game builds it is low
confidence). Not ported, counted in the run report: the activation of Active missions (objective listeners, the mission
weapon, starting the first set), re-evaluation and blocking, the region stage lowering, the behavior replay and the
observer notification. Seen headless on Save0006: 43 missions applied, none deferred, 3 restored as active without their
activation, both in the lobby and in the map; the backup save still decodes byte-identical to the original.

**Then: the world reads the restored missions.** Bound in the host, from the records (all UNVERIFIED):
- `MissionTracker.RegisterMissionObserver` / `UnregisterMissionObserver` (NATIVE_BEHAVIOR_POPULATION.md): nothing off the
  authority or for None; the observer's `MissionReactionLevelLoad(Tracker, Mission)` at once; stored per mission
  unless the mission is Complete and not `bRepeatable`. Kept in a host service, not in the tracker's `MissionObservers`
  property. After a save restore, every stored observer is told "level load" (step 9; step 8's behavior replay is still
  not ported, counted).
- `IsMissionObjectiveActive`, `IsObjectiveSetActive`, `IsMissionObjectiveComplete` (NATIVE_OBJECTIVE_TRIGGERS.md), and
  the base `MissionObjectiveSetDefinition.ContainsObjective`, read as membership of the set's `ObjectiveDefs` (the
  branching and collection overrides stay unbound).
- `RegisterWaypoint` / `UnregisterWaypoint`: the component kept per mission; the owner-kind skip (not decoded) is not
  applied, and the marker refresh is not run (the host draws no mission markers; counted).
- `MissionTracker.IsObjectiveBitSet(Objective, Bit)`: in no record. A name reading: bit `Bit` of the objective's raw
  progress (the record says remember-items objectives store a mask there).
- `WillowItem.CacheItemCard`: a counted host no-op (the host drives no item cards yet).

Seen headless (Save0006 in Sanctuary): 9 observers told level load after the restore, 9 waypoints registered; the
mission pickup spawners now get as far as `WillowItem.RecomputeAttributeBaseValues`, whose body was never read
(NATIVE_RECOMPUTE_ATTRIBUTE_BASE_VALUES.md, "the item variant"). That is the next stop for them.
