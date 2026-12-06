## 2026-12-05: Interactive object switches, icons and usability; remote sequence references

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** The script-behavior fallback (decision 61) counts each behavior class that stops on an unbound native.
Glacial_P's run, with a use at the level exit, listed these stops:
- `ResolveBehaviorProviderDefinitionReference` (3);
- `ChangeInstanceDataSwitch` (4);
- `SetInteractionIcon` (3);
- `WillowAIPawn.SetUsable` (1);
- `WorldSoundManager.StaticRegisterEventSource` (5).

**What.** These are host natives (`crates/ow-host`) in `ParityMode::Off`. None has a record, and each is UNVERIFIED in
the running game.

1. **`BehaviorHelpers.ResolveBehaviorProviderDefinitionReference(SourceBehavior, ProviderReference, PathName)`**
   (`actor_natives.rs`):
   - It answers `ProviderReference` when that is set.
   - Otherwise it looks up the object at the path `PathName` spells, through the definition store, which loads it. The
     path is the `PathComponentNames` joined with ".". If that finds nothing and `IsSubobjectMask` is not zero, ":" goes
     before each component whose mask bit is set and the lookup is tried again. The mask's meaning is not read.
   - It answers None when nothing is found.
   - `Behavior_ChangeRemoteBehaviorSequenceState` now reaches the kernel.
2. **`WillowInteractiveObject.ChangeInstanceDataSwitch(Switch, NewValue)`** (`touch.rs`) sets `Int` to the new value
   on the first `InstanceState.Data` entry named `Switch`. `Int` is the field the body composition's switch test reads.
   The entry layout was seen in the data: `Name`, `Type`, `Int`, `ComponentData` with `InteractIcon`, and others.
   - The body composition is not rebuilt, because the host draws the placements loaded with the map.
   - Replication is not modelled.
3. **`WillowInteractiveObject.SetInteractionIcon(Icon, UsedType)`** writes the icon into `InteractionIconOverride` at
   the use type's slot: primary 0, secondary 1. The field may be a static array, a dynamic array, or a single object.
   The host's use prompt shows no icons yet.
4. **`WillowAIPawn.SetUsable(bUsable, Component, UsabilityType)`** writes the pawn's `InstanceDataState` entry that
   holds the component. This is `SetUsabilityForComponent`'s rule (decision 64) on the pawn's state field. With no
   component it does nothing.
5. **`Engine.WorldSoundManager.StaticRegisterEventSource`** answers None. The host has no audio yet, so no ambient
   source is registered and the sound does not play. This stands in for a subsystem the host lacks; it is not a
   feature turned off.

**Checks.**
- `cargo test -p ow-host`: 201 passed.
- Glacial_P, headless, with a use at the exit: the five stops above are gone. The travel to SouthernShelf_P is still
  asked for.
- Sanctuary_P bring-up stays at 0 failures.

**Not yet.** These stops remain:
- `Behavior_AIHold`: entries with no `HoldName` and `Tag`;
- `ObjectFunctionAttributeValueResolver`;
- `Behavior_GFxMovieRegister.AddToRoot`;
- `BehaviorBase.GetBehaviorContextInterface`.
