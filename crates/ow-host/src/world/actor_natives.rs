//! Owner: BL2_MMO fork. Actor, component and station natives in `ParityMode::Off` that no NATIVE note covers, coded from
//! records nearest them. AI-assisted (Claude Code, BL2_MMO fork). **UNVERIFIED**: neither was read in the executable.
//!
//! - `Actor.SetCollisionAndCollisionType(byte CollisionType)`: the interactive objects' `InitializeFromDefinition`
//!   passes its definition's `CollisionType` (an `Actor.ECollisionType`). Coded as the name says: the actor's own
//!   `CollisionType` is set to the value, and the value's row of the collision table recorded for body composition
//!   (NATIVE_INITIALIZE_BODY_COMPOSITION.md section 4.1, step 5; `ow_world`'s `collision_flags`) is applied to the
//!   actor's `CollisionComponent` (its flags set and cleared, when it is a `PrimitiveComponent`) and to the actor (its
//!   flags set). That the actor-level native uses the same table is the stand-in. The host's collision is built from
//!   the placements at load, so these writes change what script reads, not what the pawn collides with.
//! - `Actor.SetTickGroup(byte NewTickGroup)` (stock UE3, `ETickingGroup`): the actor's `TickGroup` is set to the
//!   value. The engine also moves the actor between its per-group tick lists; the host ticks its actors in its own
//!   order and keeps no such lists, so the field is the whole effect here (UNVERIFIED as to any other write).
//! - `PrimitiveComponent.GetRootBodyInstance()`: None. The host makes no rigid bodies (the `InitializeRBPhys`
//!   natives are its counted no-ops, `host_noops.rs`), so no component has a root body instance; the answer follows
//!   from that layer being absent and changes when one is built.
//! - `TravelStation.GetTravelStationDefinition()` and its `FastTravelStation` and `LevelTravelStation` overrides: the
//!   station's own `TravelDefinition` (the field each override's class declares), None for a class without one (the
//!   base, which `ResurrectTravelStation` uses). A getter by its name and the fields beside it.
//! - `MissionTracker.RegisterLevelTransition(LevelTransition, TargetLevel)`: the pair is appended to the tracker's
//!   `LevelTransitions` (an array of `LevelTransitionData { LevelTransition, TargetLevel }`, the struct whose members
//!   are the native's two parameters by name), once: a pair already listed is not added again (UNVERIFIED). The level
//!   travel stations call it from `PostBeginPlay`; mission waypoints toward another level read the list.
//! - `MissionTracker.RegisterMissionDirector(MissionDirector)` and `UnregisterMissionDirector(MissionDirector)`: the
//!   director is added to the tracker's `MissionDirectors` (once) or removed from it. The minimap and the mission
//!   markers read the list (UNVERIFIED: the list's other bookkeeping, if any, is not read).
//! - `WillowItem.BuildCompositeMesh(Component, DefinitionData)`: None when `DefinitionData.ItemDefinition` is None or
//!   its `bUseMeshCompositing` is clear. The reading is the script's own: `WillowItem.InitMeshes` takes the native's
//!   answer, and only when it is None and compositing is off falls back to the definition's `NonCompositeStaticMesh` or
//!   `NonCompositeSkeletalMesh`. A compositing item (the gestalt path, recorded for weapons only) stays `NotYet`; an
//!   item definition the store has not loaded is loaded first (an explicit set-up, as the body composition's).
//! - `WillowItem.BuildItemMaterial(Mesh, DefinitionData)` (BL2_MMO fork, decision 2026-12-05-63): None, with no
//!   material instance made. Its one caller, `WillowItem.InitMeshes`, stores the answer in `ItemMaterial` and sets it
//!   as the mesh's material 0, so None leaves the mesh's own material, which is what the host draws anyway. The game's
//!   instance (presumably the definition's material with the item's parameters) is not read. UNVERIFIED.
//! - `WillowItem.InitUIStats()` (BL2_MMO fork, decision 2026-12-05-63): nothing. It fills the item card's stat lines,
//!   which the host does not show yet; the lines stay as the item's defaults. UNVERIFIED.
//! - `WillowInventoryDefinition.GetLocalizedInventoryName()` (BL2_MMO fork, decision 2026-12-05-63): the
//!   definition's own `ItemName` string when it declares one, else empty. The game's localization lookup is not read;
//!   the cooked string is the package's (English) text. UNVERIFIED.
//! - `WillowItem.OnCreate(optional Providers)`, `OnPickupAssociated(Pickup, optional Providers)` and
//!   `OnPickupDisassociated` (BL2_MMO fork, decision 2026-12-05-63): the event of the native's name fired, with
//!   the item's `ConsumerHandle`, on each definition its `DefinitionData` names (the item definition and its parts,
//!   in the struct's field order, each once), through the definition-event rule of decision 61; the
//!   item and part definitions' natives of those names (and `OnEquipped`/`OnUnequipped`) use the same rule.
//!   `ClientInitializeFromItemDefinition` registers those definitions' providers before `OnCreate`. The `Providers`
//!   argument and the pickup are not read (no behavior variable is set from them). UNVERIFIED.
//!   `WillowUsableItem.OnUsed(User, optional Providers)` fires "OnUsed" by the same rule (decision 2026-12-11-04);
//!   the user is not passed as the event's instigator. UNVERIFIED.
//! - `ActorComponent.WorldBodyAttachComponent(Component, optional Translation, optional Rotation, optional BoneName)`
//!   (BL2_MMO fork, decision 2026-12-05-65): the component attached for the receiver's owner. When the attached
//!   component's `Owner` is None it becomes the receiver's `Owner`; then, with an owner, the pair goes into the attach
//!   record (`ow_world::actors::publish_attach`). Answers true. The bone or socket placement is not computed (the host
//!   has no bone transforms, and the callers attach particle effects the host does not draw). UNVERIFIED.
//! - `DynamicPylon.RebuildDynamicEdges()` (BL2_MMO fork, decision 2026-12-05-65): nothing. It rebuilds a moving
//!   navigation mesh's links to the static meshes around it; the host's AI does not path over the engine's navigation
//!   meshes yet. UNVERIFIED.
//! - `MissionTracker.MissionDependenciesMet(InMission)` (BL2_MMO fork, decision 2026-12-05-65): true when every
//!   mission in the mission's `Dependencies` is Complete by the mission-condition answers (no answers: none is) and
//!   its `ObjectiveDependency` names no objective; an objective dependency is taken as not met (the objective's state
//!   is not read here). A mission the store has not loaded is loaded first. UNVERIFIED.
//! - `WillowMind.InitNavigationHandle()` (BL2_MMO fork, decision 2026-12-05-66): nothing. It makes the mind's
//!   navigation-mesh path handle; the host's AI does not path over the engine's navigation meshes yet, so the handle
//!   stays as it was. UNVERIFIED.
//! - `Controller.SetFocalPoint(FP, optional bOffsetFromBase)` (stock UE3, no record; decision 2026-12-05-66): the
//!   controller's `FocalPosition.Position` := FP and its `Base` := None. With `bOffsetFromBase` and a pawn on a base,
//!   UE3 keeps the point relative to that base; that case is taken as world-space too. UNVERIFIED.
//! - `GearboxGlobals.GetGearboxAIFactory()` (BL2_MMO fork, decision 2026-12-05-66): the globals' `TheAIFactory` as
//!   it stands. The game presumably makes the factory when there is none; that is not read, so with none
//!   `GearboxMind.Possess` makes no rule engine and the AI stands without its rules. UNVERIFIED.
//! - `WillowPawn.ShouldCloak(Reason)` (BL2_MMO fork, decision 2026-12-05-66): false; nothing cloaks in this host
//!   (the cloak rule is not read). UNVERIFIED.
//! - `WillowAIPawn.SetSecondaryCollisionEnabled(bEnabled)` (BL2_MMO fork, decision 2026-12-05-66): each component
//!   in the pawn's `SecondaryCylinders` gets `CollideActors` := bEnabled. What else the game changes (blocking, the
//!   collision hash) is not read; the host's touch and collision do not use these cylinders. UNVERIFIED.
//! - `BehaviorHelpers.ResolveBehaviorProviderDefinitionReference(SourceBehavior, ProviderReference, PathName)`
//!   (BL2_MMO fork, decision 2026-12-05-68): `ProviderReference` when it is set; otherwise the object at the path
//!   `PathName` spells (`Object.NameBasedObjectPath`: its `PathComponentNames` joined with ".", or with ":" before a
//!   component whose bit in `IsSubobjectMask` is set when the "." form finds nothing), through the definition store,
//!   which loads it. None when nothing is found. UNVERIFIED (the native and the mask's meaning are not read).
//! - `WillowGameReplicationInfo.AddFastTravelLocation(TravelLocation)` / `IsStationInList(TravelLocation)` and
//!   `FastTravelStation.GetIsRegistered()` (BL2_MMO fork, decision 2026-12-05-71): the replication info's
//!   `FastTravelLocations` list, appended once / tested for the definition; a station is registered when its
//!   `TravelDefinition` is in the list of its world's `GRI`. The `FastTravelLocationsBitfield` the game replicates is
//!   not kept. UNVERIFIED.
//! - `Behavior_GFxMovieRegister.AddToRoot(Obj)` / `RemoveFromroot(Obj)` (BL2_MMO fork, decision 2026-12-06-02):
//!   nothing. By their names and callers they keep the registered movie definition from the garbage collector; the
//!   port collects no garbage, so every object is kept already. UNVERIFIED.
//! - Decision 2026-12-06-02, each UNVERIFIED and with no record:
//!   - `WillowInteractiveObject.GetGameStage()` / `SetGameStage(Stage)`: its own `GameStage` field;
//!     `GetAwesomeLevel()`: its own `AwesomeLevel` field, else 0;
//!   - `WillowInventory.Get`/`Set` `GameStage`, `AwesomeLevel` and `ExpLevel`: its own fields of those names (the
//!     balance work an item's set-up does around them is not read);
//!   - `Actor.GetWorldBodyLocation()`: the actor's `Location` (the host keeps no world bodies, so the body is taken
//!     to be at the actor);
//!   - `BehaviorHelpers.IsBehaviorsV2(KernelInfo)`: false (the port's kernel is the one behavior system the records
//!     read; the second version's marker is not read);
//!   - `WillowInteractiveObject.HasAnyMissionsForPlayer()`: false (no mission directives are offered by this host
//!     yet);
//!   - `SkelControlBase.SetSkelControlStrength(NewStrength, BlendTime)` (stock UE3): `StrengthTarget` := it,
//!     `BlendTimeToGo` := the time, and with a time not above 0 `ControlStrength` := it at once;
//!     `SetSkelControlActive(bActive)` (stock UE3): that with 1 and `BlendInTime`, or 0 and `BlendOutTime`;
//!   - `MaterialInterface.GetVectorParameterValue(ParameterName, out OutValue)`: the first `VectorParameterValues`
//!     entry with that `ParameterName` along the instance and its `Parent` chain; true with the value, false
//!     otherwise (a base material's expressions are not read).
//! - Decision 2026-12-06-05, each UNVERIFIED and with no record:
//!   - `WillowInteractiveObject.GetSMComponent()`: its own `SMComponent`;
//!   - `Actor.GetWorldBodyAttachmentLocationAndRotation(Name, out Location, out Rotation)`: the actor's `Location` and
//!     `Rotation` (no world bodies or attachment points in the host), answering true;
//!   - `ExplosionDefinition.DidAnExplosionForThisInstigatorJustGoOff(Context, Location)`: true when an explosion
//!     for the same context was already asked about at the same world time (the second and later asks of one moment),
//!     else false, the ask then remembered (by the name, a once-per-moment guard; its window is not read);
//!   - `BehaviorKernel.PublishObjectOutputVariable(KernelInfo, Output)`: nothing. The script-behavior fallback
//!     (decision 2026-12-05-61) passes an empty kernel information, so there is no running thread whose output
//!     variable it could publish; a behavior downstream that reads it sees its old value;
//!   - `Emitter.SetTemplate(NewTemplate, bDestroyOnFinish)` (stock UE3 by its name): the emitter's
//!     `ParticleSystemComponent.Template` := NewTemplate and its `bDestroyOnSystemFinish` := bDestroyOnFinish; the
//!     host draws no particles, so nothing plays;
//!   - `Actor.SetDrawScale(NewScale)` / `SetDrawScale3D(NewScale3D)` (stock UE3): `DrawScale` / `DrawScale3D` := the
//!     argument; the engine's component update after it has no counterpart (the host draws the placements loaded
//!     with the map);
//!   - `Actor.WorldBodyAttachActor(Other, Translation, Rotation, BoneName)`: the other actor moved to this actor's
//!     `Location` (the bone placement and the base link are not made; the host has no bone transforms), answering
//!     true;
//!   - `DamagePipeline.SetBarrelSourceTime(Time)` and `SetPlantSourceTime(Time)`: nothing (the barrel and planted-
//!     explosive chains' damage timing is not read);
//!   - `FastTravelStationsLookup.AddStationToNameListInOrder(Station, out Names)`: the list left as it is (the
//!     fast-travel menu's ordered names are not built yet);
//!   - `MissionTracker.FastTravelStationRegistered()` and `WillowPlayerStats.IncrementIntStat(Stat, Amount)`:
//!     nothing (no mission notification or player statistics in this host yet).
//! - `StaticMeshComponent.SetStaticMesh(NewMesh, optional bForce)` (stock UE3, no record): `StaticMesh` := `NewMesh`,
//!   answering true; the same mesh again without `bForce` writes nothing and answers false. The engine's reattach of
//!   the component (its render and collision state) has no counterpart here: the host draws and collides from the
//!   placements loaded with the map. UNVERIFIED.
//! - `WillowGlobals.AddBoundaryTurret(OneTurret)`: the turret is appended to the globals' `BoundaryTurretList`, once.
//! - `WillowVehicleCombatArea.AddToList()` / `RemoveFromList()`: the areas form a list through their
//!   `NextVehicleCombatArea` fields, whose head no script field holds; the host keeps the head ([`CombatAreas`]). An add
//!   puts the area at the front (its `NextVehicleCombatArea` := the old head); a remove unlinks it (its predecessor's
//!   link, or the head, takes its `NextVehicleCombatArea`, and its own is cleared). UNVERIFIED: front insertion and
//!   the native head's other readers.
//! - `MissionDefinition.CanBeFailed()`: the mission's `bCanBeFailed` (a getter by its name and the field beside it).
//! - `BehaviorVolume.IsWaterVolume()`: the volume's `bWaterVolume` (the stock `PhysicsVolume` field it inherits), by
//!   the name. A class without that field keeps the gap (`NotYet`).

use ow_core::NotYet;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

const RECORD: &str = "docs/fork/FORK_NOTES.md";

pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    ow_combat::hit::bind_fn(vm, "Engine.Actor.SetCollisionAndCollisionType", set_collision_and_collision_type)?;
    // BL2_MMO fork (decision 2026-12-13-10): `Actor.SetCollisionType(ECollisionType)`, which `SeqAct_ChangeCollision`
    // reaches through `OnChangeCollision`: the same rule as `SetCollisionAndCollisionType` (the actor's
    // `CollisionType`, then the recorded table's flags), by the shared parameter and name; UNVERIFIED.
    ow_combat::hit::bind_fn(vm, "Engine.Actor.SetCollisionType", set_collision_and_collision_type)?;
    // Decision 2026-12-13-13: natives the director sweeps of HyperionCity_P and VOGChamber_P reached.
    ow_combat::hit::bind_fn(vm, "Engine.WorldInfo.GetStreamingPersistentWorldInfo", persistent_world_info)?;
    ow_combat::hit::bind_fn(vm, "Engine.SkeletalMeshComponent.GetSocketByName", socket_by_name)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.NotifyActorDied", notify_actor_died)?;
    // Decision 2026-12-13-18: the component's `bEnableClothSimulation` written; the host simulates no cloth.
    ow_combat::hit::bind_fn(vm, "Engine.SkeletalMeshComponent.SetEnableClothSimulation", |c| {
        let on = matches!(c.arg(0)?, Value::Bool(true));
        movie_state(c, &[("bEnableClothSimulation", on)])
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.TextureMovie.Play", |c| movie_state(c, &[("Paused", false), ("Stopped", false)]))?;
    ow_combat::hit::bind_fn(vm, "Engine.TextureMovie.Pause", |c| movie_state(c, &[("Paused", true)]))?;
    ow_combat::hit::bind_fn(vm, "Engine.TextureMovie.Stop", |c| movie_state(c, &[("Stopped", true)]))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.BehaviorVolume.IsWaterVolume", is_water_volume)?;
    ow_combat::hit::bind_fn(vm, "Engine.PrimitiveComponent.GetRootBodyInstance", |_| Ok(Value::Object(None)))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.RegisterLevelTransition", register_level_transition)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.RegisterMissionDirector", |c| director_list(c, true))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.UnregisterMissionDirector", |c| director_list(c, false))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowItem.BuildCompositeMesh", item_composite_mesh)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowItem.BuildItemMaterial", |_| Ok(Value::Object(None)))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowItem.InitUIStats", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "Engine.ActorComponent.WorldBodyAttachComponent", world_body_attach)?;
    ow_combat::hit::bind_fn(vm, "Engine.DynamicPylon.RebuildDynamicEdges", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowMind.InitNavigationHandle", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPawn.ShouldCloak", |_| Ok(Value::Bool(false)))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.Behavior_GFxMovieRegister.AddToRoot", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.GetGameStage", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        Ok(match read(c.vm, me, "GameStage") {
            Some(v @ Value::Int(_)) => v,
            _ => Value::Int(0),
        })
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.SetGameStage", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let v = c.arg(0)?.clone();
        if matches!(v, Value::Int(_)) {
            write(c.vm, me, "GameStage", v)?;
        }
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "GearboxFramework.BehaviorHelpers.IsBehaviorsV2", |_| Ok(Value::Bool(false)))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.GetSMComponent", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        Ok(match read(c.vm, me, "SMComponent") {
            Some(v @ Value::Object(_)) => v,
            _ => Value::Object(None),
        })
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.Actor.GetWorldBodyAttachmentLocationAndRotation", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        if c.has(1) && let Some(l) = read(c.vm, me, "Location") {
            c.set_out(1, l)?;
        }
        if c.has(2) && let Some(r) = read(c.vm, me, "Rotation") {
            c.set_out(2, r)?;
        }
        Ok(Value::Bool(true))
    })?;
    if vm.service::<ExplosionMoments>().is_none() {
        vm.add_service(ExplosionMoments::default())?;
    }
    ow_combat::hit::bind_fn(vm, "WillowGame.ExplosionDefinition.DidAnExplosionForThisInstigatorJustGoOff", |c| {
        let context = match c.arg(0)? {
            Value::Object(o) => *o,
            _ => None,
        };
        // The moment: the context's world's `TimeSeconds` (0 without one).
        let now = context
            .and_then(|o| match read(c.vm, o, "WorldInfo") {
                Some(Value::Object(Some(w))) => match read(c.vm, w, "TimeSeconds") {
                    Some(Value::Float(t)) => Some(t),
                    _ => None,
                },
                _ => None,
            })
            .unwrap_or(0.0);
        let Some(cell) = c.vm.service::<ExplosionMoments>() else { return Ok(Value::Bool(false)) };
        let mut m = cell.borrow_mut();
        if m.at != now {
            m.at = now;
            m.seen.clear();
        }
        if m.seen.contains(&context) {
            return Ok(Value::Bool(true));
        }
        m.seen.push(context);
        Ok(Value::Bool(false))
    })?;
    ow_combat::hit::bind_fn(vm, "GearboxFramework.BehaviorKernel.PublishObjectOutputVariable", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.FastTravelStationRegistered", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerStats.IncrementIntStat", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.FastTravelStationsLookup.AddStationToNameListInOrder", |_| Ok(Value::None))?;
    for (key, field) in [("Engine.Actor.SetDrawScale", "DrawScale"), ("Engine.Actor.SetDrawScale3D", "DrawScale3D")] {
        ow_combat::hit::bind_fn(vm, key, move |c| {
            let Some(me) = c.this else { return Ok(Value::None) };
            let v = c.arg(0)?.clone();
            write(c.vm, me, field, v)?;
            Ok(Value::None)
        })?;
    }
    ow_combat::hit::bind_fn(vm, "Engine.Actor.WorldBodyAttachActor", |c| {
        let (Some(me), Value::Object(Some(other))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        if let Some(l) = read(c.vm, me, "Location") {
            write(c.vm, other, "Location", l)?;
        }
        Ok(Value::Bool(true))
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.DamagePipeline.SetBarrelSourceTime", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "Engine.DamagePipeline.SetPlantSourceTime", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "Engine.Emitter.SetTemplate", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let template = c.arg(0)?.clone();
        let destroy = c.has(1) && matches!(c.arg(1)?, Value::Bool(true));
        if let Some(Value::Object(Some(psc))) = read(c.vm, me, "ParticleSystemComponent") {
            if c.vm.defs.is_unloaded(&c.vm.space, psc) {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, psc);
                let log = c.vm.defs.take_log();
                c.vm.log.extend(log);
            }
            write(c.vm, psc, "Template", template)?;
        }
        write(c.vm, me, "bDestroyOnSystemFinish", Value::Bool(destroy))?;
        Ok(Value::None)
    })?;
    for field in ["GameStage", "AwesomeLevel", "ExpLevel"] {
        ow_combat::hit::bind_fn(vm, &format!("Engine.WillowInventory.Get{field}"), move |c| {
            let Some(me) = c.this else { return Ok(Value::Int(0)) };
            Ok(match read(c.vm, me, field) {
                Some(v @ Value::Int(_)) => v,
                _ => Value::Int(0),
            })
        })?;
        ow_combat::hit::bind_fn(vm, &format!("Engine.WillowInventory.Set{field}"), move |c| {
            let Some(me) = c.this else { return Ok(Value::None) };
            let v = c.arg(0)?.clone();
            if matches!(v, Value::Int(_)) {
                write(c.vm, me, field, v)?;
            }
            Ok(Value::None)
        })?;
    }
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.GetAwesomeLevel", |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        Ok(match read(c.vm, me, "AwesomeLevel") {
            Some(v @ Value::Int(_)) => v,
            _ => Value::Int(0),
        })
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.Actor.GetWorldBodyLocation", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        Ok(read(c.vm, me, "Location").unwrap_or(Value::None))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowInteractiveObject.HasAnyMissionsForPlayer", |_| Ok(Value::Bool(false)))?;
    ow_combat::hit::bind_fn(vm, "Engine.SkelControlBase.SetSkelControlStrength", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let strength = match c.arg(0)? { Value::Float(f) => *f, _ => 0.0 };
        let time = if c.has(1) { match c.arg(1)? { Value::Float(f) => *f, _ => 0.0 } } else { 0.0 };
        skel_strength(c.vm, me, strength, time)?;
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.SkelControlBase.SetSkelControlActive", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let active = matches!(c.arg(0)?, Value::Bool(true));
        let time = match read(c.vm, me, if active { "BlendInTime" } else { "BlendOutTime" }) {
            Some(Value::Float(f)) => f,
            _ => 0.0,
        };
        skel_strength(c.vm, me, if active { 1.0 } else { 0.0 }, time)?;
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.MaterialInterface.GetVectorParameterValue", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let Value::Name(want) = c.arg(0)?.clone() else { return Ok(Value::Bool(false)) };
        let mut cursor = Some(me);
        let mut steps = 0;
        while let Some(m) = cursor.filter(|_| steps < 32) {
            steps += 1;
            if c.vm.defs.is_unloaded(&c.vm.space, m) {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, m);
                let log = c.vm.defs.take_log();
                c.vm.log.extend(log);
            }
            if let Some(Value::Array(list)) = read(c.vm, m, "VectorParameterValues") {
                for e in list.iter() {
                    let Value::Struct(sv) = e else { continue };
                    let Some(layout) = c.vm.space.classes.struct_layout(sv.ty) else { continue };
                    let get = |n: &str| {
                        layout
                            .fields()
                            .find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n))
                            .and_then(|(i, _)| sv.fields.get(i as usize).cloned())
                    };
                    if get("ParameterName") == Some(Value::Name(want)) {
                        if let Some(v) = get("ParameterValue") {
                            if c.has(1) {
                                c.set_out(1, v)?;
                            }
                            return Ok(Value::Bool(true));
                        }
                    }
                }
            }
            cursor = match read(c.vm, m, "Parent") {
                Some(Value::Object(p)) => p,
                _ => None,
            };
        }
        Ok(Value::Bool(false))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.Behavior_GFxMovieRegister.RemoveFromroot", |_| Ok(Value::None))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGameReplicationInfo.AddFastTravelLocation", |c| {
        let (Some(me), Value::Object(Some(def))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::None) };
        let mut list = match read(c.vm, me, "FastTravelLocations") {
            Some(Value::Array(l)) => l.as_ref().clone(),
            _ => return Ok(Value::None),
        };
        if !list.iter().any(|v| matches!(v, Value::Object(Some(o)) if *o == def)) {
            list.push(Value::Object(Some(def)));
            write(c.vm, me, "FastTravelLocations", Value::array(list))?;
        }
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGameReplicationInfo.IsStationInList", |c| {
        let (Some(me), Value::Object(Some(def))) = (c.this, c.arg(0)?.clone()) else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(station_listed(c.vm, me, def)))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.FastTravelStation.GetIsRegistered", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let def = match read(c.vm, me, "TravelDefinition") {
            Some(Value::Object(Some(d))) => d,
            _ => return Ok(Value::Bool(false)),
        };
        let gri = match read(c.vm, me, "WorldInfo") {
            Some(Value::Object(Some(w))) => match read(c.vm, w, "GRI") {
                Some(Value::Object(Some(g))) => g,
                _ => return Ok(Value::Bool(false)),
            },
            _ => return Ok(Value::Bool(false)),
        };
        Ok(Value::Bool(station_listed(c.vm, gri, def)))
    })?;
    ow_combat::hit::bind_fn(vm, "GearboxFramework.BehaviorHelpers.ResolveBehaviorProviderDefinitionReference", resolve_provider_reference)?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowAIPawn.SetSecondaryCollisionEnabled", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let enabled = matches!(c.arg(0)?, Value::Bool(true));
        if let Some(Value::Array(list)) = read(c.vm, me, "SecondaryCylinders") {
            for v in list.iter() {
                if let Value::Object(Some(o)) = v {
                    write(c.vm, *o, "CollideActors", Value::Bool(enabled))?;
                }
            }
        }
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "GearboxFramework.GearboxGlobals.GetGearboxAIFactory", |c| {
        let Some(me) = c.this else { return Ok(Value::Object(None)) };
        Ok(match read(c.vm, me, "TheAIFactory") {
            Some(v @ Value::Object(_)) => v,
            _ => Value::Object(None),
        })
    })?;
    ow_combat::hit::bind_fn(vm, "Engine.Controller.SetFocalPoint", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let fp = c.arg(0)?.clone();
        let Some(mut pos) = read(c.vm, me, "FocalPosition") else { return Ok(Value::None) };
        if let Value::Struct(sv) = &mut pos
            && let Some(layout) = c.vm.space.classes.struct_layout(sv.ty)
        {
            let index = |n: &str| {
                layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n)).map(|(i, _)| i as usize)
            };
            let (p, b) = (index("Position"), index("Base"));
            let sv = std::rc::Rc::make_mut(sv);
            if let Some(slot) = p.and_then(|i| sv.fields.get_mut(i)) {
                *slot = fp;
            }
            if let Some(slot) = b.and_then(|i| sv.fields.get_mut(i)) {
                *slot = Value::Object(None);
            }
        }
        write(c.vm, me, "FocalPosition", pos)?;
        Ok(Value::None)
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionTracker.MissionDependenciesMet", mission_dependencies_met)?;
    for (path, event) in [
        ("WillowGame.WillowItem.OnCreate", "OnCreate"),
        ("WillowGame.WillowItem.OnPickupAssociated", "OnPickupAssociated"),
        ("WillowGame.WillowItem.OnPickupDisassociated", "OnPickupDisassociated"),
        // The usable item's use (money, ammo, health): the same rule with "OnUsed" (NATIVE_INVENTORY_EQUIP.md, "Ammo
        // pools and money": the change is in the definition's behavior data). The user argument is not read.
        ("WillowGame.WillowUsableItem.OnUsed", "OnUsed"),
    ] {
        ow_combat::hit::bind_fn(vm, path, move |c| item_event(c, event))?;
    }
    // SkeletalMeshComponent.MatchRefBone(BoneName) (stock UE3: the index of the bone of that name in the component's
    // mesh's reference skeleton, INDEX_NONE when there is no mesh or no such bone), through the world's skeletal mesh
    // layer (`ow_world::world::skeletal::reference_skeleton`, its fitted reader: UNVERIFIED). Decision 2026-12-11-06.
    ow_combat::hit::bind_fn(vm, "Engine.SkeletalMeshComponent.MatchRefBone", match_ref_bone)?;
    // WillowPlayerController.GetMaximumPossiblePlayerLevelCap(): the static constant 80 (50 + 11 + 11 + 8, no DLC
    // ownership check; NATIVE_LOOT_MAYA9_EQUIP_LOCALIZE_AND_BMU_GAPS.md section 2). Decision 2026-12-11-08.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowPlayerController.GetMaximumPossiblePlayerLevelCap", |_| Ok(Value::Int(80)))?;
    // WillowWeapon.UpdateVisibleAmmoBones(): shows the magazine's visible rounds by bone (cosmetic; the host draws a
    // gun from its own view model, not these bones). Not read: nothing is changed. Decision 2026-12-11-08.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowWeapon.UpdateVisibleAmmoBones", |_| Ok(Value::None))?;
    // WillowLocalMessage.OpenFontColorTag(C) / CloseFontColorTag(): the colour tags of a message's HTML text, as
    // Flash's HTML text writes them (`<font color="#RRGGBB">`, `</font>`; the alpha is not written). Not read from the
    // native: the form is the text format's own, UNVERIFIED. Decision 2026-12-11-16.
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowLocalMessage.OpenFontColorTag", |c| {
        let v = c.arg(0)?.clone();
        let channel = |n: &str| match read_struct_field(c.vm, &v, n) {
            Some(Value::Byte(b)) => b,
            _ => 255,
        };
        let (r, g, b) = (channel("R"), channel("G"), channel("B"));
        Ok(Value::string(&format!("<font color=\"#{r:02X}{g:02X}{b:02X}\">")))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowLocalMessage.CloseFontColorTag", |_| Ok(Value::string("</font>")))?;
    ow_combat::hit::bind_fn(vm, "Engine.WillowInventoryDefinition.GetLocalizedInventoryName", |c| {
        let name = c.this.and_then(|me| read(c.vm, me, "ItemName"));
        Ok(match name {
            Some(v @ Value::Str(_)) => v,
            _ => Value::Str(std::rc::Rc::from("")),
        })
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowGlobals.AddBoundaryTurret", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let turret = c.arg(0)?.clone();
        if matches!(turret, Value::Object(None) | Value::None) {
            return Ok(Value::None);
        }
        let mut list = match read(c.vm, me, "BoundaryTurretList") {
            Some(Value::Array(items)) => items.as_ref().clone(),
            Some(_) | None => return Err(NotYet::not_read("WillowGlobals.AddBoundaryTurret: no BoundaryTurretList", RECORD).into()),
        };
        if !list.iter().any(|v| ow_object::value::same_value(v, &turret)) {
            list.push(turret);
            write(c.vm, me, "BoundaryTurretList", Value::array(list))?;
        }
        Ok(Value::None)
    })?;
    if vm.service::<CombatAreas>().is_none() {
        vm.add_service(CombatAreas::default())?;
    }
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowVehicleCombatArea.AddToList", |c| combat_area(c, true))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowVehicleCombatArea.RemoveFromList", |c| combat_area(c, false))?;
    ow_combat::hit::bind_fn(vm, "Engine.StaticMeshComponent.SetStaticMesh", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        let new = c.arg(0)?.clone();
        let force = c.has(1) && matches!(c.arg(1)?, Value::Bool(true));
        let same = read(c.vm, me, "StaticMesh").is_some_and(|v| ow_object::value::same_value(&v, &new));
        if same && !force {
            return Ok(Value::Bool(false));
        }
        write(c.vm, me, "StaticMesh", new)?;
        Ok(Value::Bool(true))
    })?;
    ow_combat::hit::bind_fn(vm, "WillowGame.MissionDefinition.CanBeFailed", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        // A mission the store has not loaded is loaded first (a definition read, as the item definitions are).
        if c.vm.defs.is_unloaded(&c.vm.space, me) {
            let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, me);
            let log = c.vm.defs.take_log();
            c.vm.log.extend(log);
        }
        match read(c.vm, me, "bCanBeFailed") {
            Some(Value::Bool(b)) => Ok(Value::Bool(b)),
            _ => Err(NotYet::not_read("MissionDefinition.CanBeFailed: a mission without bCanBeFailed", RECORD).into()),
        }
    })?;
    for path in [
        "WillowGame.TravelStation.GetTravelStationDefinition",
        "WillowGame.FastTravelStation.GetTravelStationDefinition",
        "WillowGame.LevelTravelStation.GetTravelStationDefinition",
    ] {
        ow_combat::hit::bind_fn(vm, path, |c| {
            let Some(me) = c.this else { return Ok(Value::Object(None)) };
            Ok(match read(c.vm, me, "TravelDefinition") {
                Some(v @ Value::Object(_)) => v,
                _ => Value::Object(None),
            })
        })?;
    }
    ow_combat::hit::bind_fn(vm, "Engine.Actor.SetTickGroup", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let group = match c.arg(0)? {
            Value::Byte(b) => *b,
            Value::Int(i) => u8::try_from(*i).unwrap_or(0),
            _ => return Ok(Value::None),
        };
        write(c.vm, me, "TickGroup", Value::Byte(group))?;
        Ok(Value::None)
    })?;
    Ok(())
}

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

/// Writes `name` on `o` when its class declares it; a class without it is skipped.
fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    // Decision 2026-12-13-11: a lazy handle (a component not yet loaded, such as a kill volume's brush component)
    // is loaded first; its slots are short until then.
    let _ = vm.defs.ensure_loaded(&mut vm.space, o);
    let class = vm.space.heap.get(o)?.class;
    if let Some(p) = vm.space.prop(class, name) {
        vm.space.write(o, PropAddr::scalar(p), v)?;
    }
    Ok(())
}

fn is_primitive(vm: &mut Vm, o: ObjRef) -> bool {
    let Ok(primitive) = vm.find_class("Engine.PrimitiveComponent") else { return false };
    let Ok(obj) = vm.space.heap.get(o) else { return false };
    vm.space.classes.is_child_of(obj.class, primitive)
}

fn set_collision_and_collision_type(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let t = match c.arg(0)? {
        Value::Byte(b) => *b,
        Value::Int(i) => u8::try_from(*i).unwrap_or(u8::MAX),
        _ => 0,
    };
    write(c.vm, me, "CollisionType", Value::Byte(t))?;
    let (on, off, owner_on) = ow_world::world::body_composition::collision_flags(t);
    if let Some(Value::Object(Some(component))) = read(c.vm, me, "CollisionComponent")
        && is_primitive(c.vm, component)
    {
        for f in on {
            write(c.vm, component, f, Value::Bool(true))?;
        }
        for f in off {
            write(c.vm, component, f, Value::Bool(false))?;
        }
    }
    for f in owner_on {
        write(c.vm, me, f, Value::Bool(true))?;
    }
    Ok(Value::None)
}

fn is_water_volume(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Bool(false)) };
    match read(c.vm, me, "bWaterVolume") {
        Some(Value::Bool(b)) => Ok(Value::Bool(b)),
        _ => Err(NotYet::not_read("BehaviorVolume.IsWaterVolume: a volume without bWaterVolume", RECORD).into()),
    }
}

fn register_level_transition(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let transition = c.arg(0)?.clone();
    let level = c.arg(1)?.clone();
    let class = c.vm.space.heap.get(me)?.class;
    let Some(p) = c.vm.space.prop(class, "LevelTransitions") else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: a tracker without LevelTransitions", RECORD).into());
    };
    let Some(ow_object::layout::PropKind::Array(inner)) = c.vm.space.classes.decl(p).map(|d| d.kind.clone()) else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitions is not an array", RECORD).into());
    };
    let ow_object::layout::PropKind::Struct(ty) = *inner else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitions holds no structs", RECORD).into());
    };
    let Value::Struct(zero) = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(ty)) else {
        return Ok(Value::None);
    };
    let Some(layout) = c.vm.space.classes.struct_layout(ty) else { return Ok(Value::None) };
    let slot = |name: &str| {
        layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(name)).map(|(i, _)| i as usize)
    };
    let (Some(ts), Some(ls)) = (slot("LevelTransition"), slot("TargetLevel")) else {
        return Err(NotYet::not_read("MissionTracker.RegisterLevelTransition: LevelTransitionData's members", RECORD).into());
    };
    let mut fields = zero.fields.clone();
    fields[ts] = transition;
    fields[ls] = level;
    let entry = Value::structure(ty, fields);
    let mut list = match c.vm.space.read(me, PropAddr::scalar(p))? {
        Value::Array(items) => items.as_ref().clone(),
        _ => Vec::new(),
    };
    if !list.contains(&entry) {
        list.push(entry);
        c.vm.space.write(me, PropAddr::scalar(p), Value::array(list))?;
    }
    Ok(Value::None)
}

fn director_list(c: &mut NativeCall<'_>, add: bool) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let director = c.arg(0)?.clone();
    if matches!(director, Value::Interface(None) | Value::Object(None) | Value::None) {
        return Ok(Value::None);
    }
    let class = c.vm.space.heap.get(me)?.class;
    let Some(p) = c.vm.space.prop(class, "MissionDirectors") else {
        return Err(NotYet::not_read("MissionTracker: a tracker without MissionDirectors", RECORD).into());
    };
    let mut list = match c.vm.space.read(me, PropAddr::scalar(p))? {
        Value::Array(items) => items.as_ref().clone(),
        _ => Vec::new(),
    };
    // As the array's element kind: an interface list holds interface values (the argument may come as an object).
    let director = match (c.vm.space.classes.decl(p).map(|d| d.kind.clone()), director) {
        (Some(ow_object::layout::PropKind::Array(inner)), Value::Object(o))
            if matches!(*inner, ow_object::layout::PropKind::Interface { .. }) =>
        {
            Value::Interface(o)
        }
        (Some(ow_object::layout::PropKind::Array(inner)), Value::Interface(o))
            if matches!(*inner, ow_object::layout::PropKind::Object { .. }) =>
        {
            Value::Object(o)
        }
        (_, d) => d,
    };
    let same = |v: &Value| ow_object::value::same_value(v, &director);
    let before = list.len();
    if add {
        if !list.iter().any(same) {
            list.push(director);
        }
    } else {
        list.retain(|v| !same(v));
    }
    if list.len() != before {
        c.vm.space.write(me, PropAddr::scalar(p), Value::array(list))?;
    }
    Ok(Value::None)
}

fn skel_strength(vm: &mut Vm, me: ObjRef, strength: f32, time: f32) -> Result<(), VmError> {
    write(vm, me, "StrengthTarget", Value::Float(strength))?;
    write(vm, me, "BlendTimeToGo", Value::Float(time.max(0.0)))?;
    if time <= 0.0 {
        write(vm, me, "ControlStrength", Value::Float(strength))?;
    }
    Ok(())
}

fn station_listed(vm: &Vm, gri: ObjRef, def: ObjRef) -> bool {
    matches!(read(vm, gri, "FastTravelLocations"), Some(Value::Array(l)) if l.iter().any(|v| matches!(v, Value::Object(Some(o)) if *o == def)))
}

fn resolve_provider_reference(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    if let Value::Object(Some(o)) = c.arg(1)?.clone() {
        return Ok(Value::Object(Some(o)));
    }
    let Value::Struct(path) = c.arg(2)?.clone() else { return Ok(Value::Object(None)) };
    let Some(layout) = c.vm.space.classes.struct_layout(path.ty) else { return Ok(Value::Object(None)) };
    let get = |n: &str| {
        layout
            .fields()
            .find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n))
            .and_then(|(i, _)| path.fields.get(i as usize).cloned())
    };
    // Lane R13-LOOT: the slots keep their index, and a slot that holds `None` is left out (the strong box's
    // `Behavior_ChangeRemoteBehaviorSequenceState` paths fill slots 2 to 5 of 6 and leave 0 and 1 `None`).
    // A static array field of a struct value holds one field slot per element (`array_dim` slots from its entry), so
    // the elements are read from there; an array value is read as before.
    let slots: Vec<Value> = match layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case("PathComponentNames")) {
        Some((i, d)) if d.array_dim > 1 => {
            let (start, n) = (i as usize, usize::try_from(d.array_dim).unwrap_or(1));
            path.fields.get(start..(start + n).min(path.fields.len())).map(<[Value]>::to_vec).unwrap_or_default()
        }
        _ => match get("PathComponentNames") {
            Some(Value::Array(list)) => list.iter().cloned().collect(),
            Some(v) => vec![v],
            None => Vec::new(),
        },
    };
    let names: Vec<(usize, String)> = slots
        .iter()
        .enumerate()
        .filter_map(|(i, v)| if let Value::Name(n) = v { Some((i, c.vm.space.names.text(*n).to_string())) } else { None })
        .filter(|(_, n)| !n.is_empty() && n != "None")
        .collect();
    if names.is_empty() {
        return Ok(Value::Object(None));
    }
    let mask = match get("IsSubobjectMask") {
        Some(Value::Int(m)) => m as u32,
        _ => 0,
    };
    let mut candidates = vec![names.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(".")];
    if mask != 0 {
        // Which slot a mask bit marks is not read: ":" before a slot whose own bit is set, then (R13-LOOT) before a
        // slot whose predecessor's bit is set (the strong box's mask 16 with its sub-object in slot 5).
        for shift in [0usize, 1] {
            let mut s = names[0].1.clone();
            for (i, n) in names.iter().skip(1) {
                let bit = i.checked_sub(shift).filter(|b| *b < 32);
                s.push(if bit.is_some_and(|b| (mask >> b) & 1 == 1) { ':' } else { '.' });
                s.push_str(n);
            }
            candidates.push(s);
        }
    }
    for text in candidates {
        let Ok(p) = ow_core::ObjectPath::parse(&text) else { continue };
        let found = c.vm.defs.find(&mut c.vm.space, &p);
        let log = c.vm.defs.take_log();
        c.vm.log.extend(log);
        if let Ok(Some(o)) = found {
            return Ok(Value::Object(Some(o)));
        }
    }
    // Lane R13-LOOT: a path that names nothing is logged (its slots), so a silent early return is visible.
    let slots: Vec<String> = names.iter().map(|(i, n)| format!("{i}={n}")).collect();
    c.vm.log.push(format!("ResolveBehaviorProviderDefinitionReference: nothing found for slots [{}] mask {mask}", slots.join(", ")));
    Ok(Value::Object(None))
}

fn mission_dependencies_met(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Value::Object(Some(mission)) = c.arg(0)?.clone() else { return Ok(Value::Bool(false)) };
    let load = |vm: &mut Vm, o: ObjRef| {
        if vm.defs.is_unloaded(&vm.space, o) {
            let _ = vm.defs.ensure_loaded(&mut vm.space, o);
            let log = vm.defs.take_log();
            vm.log.extend(log);
        }
    };
    load(c.vm, mission);
    if let Some(Value::Struct(dep)) = read(c.vm, mission, "ObjectiveDependency")
        && dep.fields.iter().any(|v| matches!(v, Value::Object(Some(_))))
    {
        return Ok(Value::Bool(false));
    }
    let deps: Vec<ObjRef> = match read(c.vm, mission, "Dependencies") {
        Some(Value::Array(list)) => list.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
        _ => Vec::new(),
    };
    if deps.is_empty() {
        return Ok(Value::Bool(true));
    }
    let Some(answers) = ow_vm::mission_conditions::answers(c.vm)? else { return Ok(Value::Bool(false)) };
    for d in deps {
        load(c.vm, d);
        if !answers.mission_complete(c.vm, d)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn world_body_attach(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Bool(false)) };
    let Value::Object(Some(component)) = c.arg(0)?.clone() else { return Ok(Value::Bool(false)) };
    let owner = match read(c.vm, me, "Owner") {
        Some(Value::Object(Some(o))) => o,
        _ => return Ok(Value::Bool(true)),
    };
    if matches!(read(c.vm, component, "Owner"), Some(Value::Object(None))) {
        write(c.vm, component, "Owner", Value::Object(Some(owner)))?;
    }
    if matches!(read(c.vm, component, "Owner"), Some(Value::Object(Some(o))) if o == owner) {
        ow_world::actors::publish_attach(c.vm, component, owner)?;
    }
    Ok(Value::Bool(true))
}

/// Field `name` of struct value `v`, by its layout.
fn read_struct_field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let Value::Struct(sv) = v else { return None };
    let layout = vm.space.classes.struct_layout(sv.ty)?;
    let (i, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    sv.fields.get(i as usize).cloned()
}

fn match_ref_bone(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    const NONE: i32 = -1;
    let Some(me) = c.this else { return Ok(Value::Int(NONE)) };
    let name = match c.arg(0)? {
        Value::Name(n) => c.vm.space.names.text(*n).to_string(),
        _ => return Ok(Value::Int(NONE)),
    };
    let Some(Value::Object(Some(mesh))) = read(c.vm, me, "SkeletalMesh") else { return Ok(Value::Int(NONE)) };
    if c.vm.defs.is_unloaded(&c.vm.space, mesh) {
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, mesh);
        let log = c.vm.defs.take_log();
        c.vm.log.extend(log);
    }
    let skeleton = ow_world::world::skeletal::reference_skeleton(c.vm, mesh)?;
    Ok(Value::Int(skeleton.bone_index(&name).and_then(|i| i32::try_from(i).ok()).unwrap_or(NONE)))
}

fn item_event(c: &mut NativeCall<'_>, event: &str) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let Some(handle) = read(c.vm, me, "ConsumerHandle") else { return Ok(Value::None) };
    let Some(Value::Struct(data)) = read(c.vm, me, "DefinitionData") else { return Ok(Value::None) };
    let mut seen = Vec::new();
    for v in data.fields.iter() {
        if let Value::Object(Some(o)) = v
            && !seen.contains(o)
        {
            seen.push(*o);
        }
    }
    for o in seen {
        ow_behavior::kernel::natives::fire_definition_event(c.vm, o, &handle, event)?;
    }
    Ok(Value::None)
}

fn item_composite_mesh(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let data = c.arg(1)?.clone();
    let Value::Struct(sv) = &data else { return Ok(Value::Object(None)) };
    let Some(layout) = c.vm.space.classes.struct_layout(sv.ty) else { return Ok(Value::Object(None)) };
    let slot = layout
        .fields()
        .find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case("ItemDefinition"))
        .map(|(i, _)| i as usize);
    let Some(Value::Object(Some(def))) = slot.and_then(|i| sv.fields.get(i)).cloned() else {
        return Ok(Value::Object(None));
    };
    // Lane R10-INVENTORY: the parts the item twin's walk reads (loaded below, before the walk).
    let mut wanted: Vec<ObjRef> = ow_inventory::gestalt::ITEM_WALKED_PARTS
        .iter()
        .filter_map(|n| layout.fields().find(|(_, d)| c.vm.space.names.text(d.name).eq_ignore_ascii_case(n)).map(|(i, _)| i as usize))
        .filter_map(|i| match sv.fields.get(i) {
            Some(Value::Object(Some(o))) => Some(*o),
            _ => None,
        })
        .collect();
    if c.vm.defs.is_unloaded(&c.vm.space, def) {
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, def);
        let log = c.vm.defs.take_log();
        c.vm.log.extend(log);
    }
    match read(c.vm, def, "bUseMeshCompositing") {
        Some(Value::Bool(false)) => Ok(Value::Object(None)),
        // Lane R10-INVENTORY: a compositing item takes the weapon's rule over its definition data
        // (ow_inventory::gestalt::build_item_composite_mesh; that the item twin follows it is UNVERIFIED).
        Some(Value::Bool(true)) => {
            // As the definition above: the gestalt definition and the parts the walk reads are loaded first.
            if let Some(Value::Object(Some(g))) = read(c.vm, def, "GestaltMesh") {
                wanted.push(g);
            }
            for o in wanted {
                if c.vm.defs.is_unloaded(&c.vm.space, o) {
                    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
                    let log = c.vm.defs.take_log();
                    c.vm.log.extend(log);
                }
            }
            let component = ow_combat::hit::arg_object(c, 0)?;
            let mesh = ow_inventory::gestalt::build_item_composite_mesh(c.vm, component, &data)?;
            // BL2_MMO fork (decision 2026-12-18-13): the answer is loaded too, as the definition above, since its
            // caller hands it to `SetSkeletalMesh`, which refuses an unloaded handle (a host set-up step).
            if let Some(m) = mesh
                && c.vm.defs.is_unloaded(&c.vm.space, m)
            {
                let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, m);
                let log = c.vm.defs.take_log();
                c.vm.log.extend(log);
            }
            Ok(Value::Object(mesh))
        }
        _ => Err(NotYet::not_read("WillowItem.BuildCompositeMesh: an item definition that does not read", RECORD).into()),
    }
}

/// The explosion asks of the current world moment (module documentation, decision 2026-12-06-05), a host service.
#[derive(Debug, Default)]
pub struct ExplosionMoments {
    at: f32,
    seen: Vec<Option<ObjRef>>,
}

/// The head of the vehicle combat areas' list (module documentation), a host service.
#[derive(Debug, Default)]
pub struct CombatAreas(pub Option<ObjRef>);

fn combat_area(c: &mut NativeCall<'_>, add: bool) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let Some(cell) = c.vm.service::<CombatAreas>() else { return Ok(Value::None) };
    let next = |vm: &Vm, o: ObjRef| match read(vm, o, "NextVehicleCombatArea") {
        Some(Value::Object(x)) => x,
        _ => None,
    };
    let head = cell.borrow().0;
    // Walk the list once (bounded by the actor count: a cycle would be the list's own fault).
    let mut chain = Vec::new();
    let mut at = head;
    while let Some(o) = at {
        if chain.contains(&o) || chain.len() > 100_000 {
            break;
        }
        chain.push(o);
        at = next(c.vm, o);
    }
    if add {
        if chain.contains(&me) {
            return Ok(Value::None);
        }
        write(c.vm, me, "NextVehicleCombatArea", Value::Object(head))?;
        cell.borrow_mut().0 = Some(me);
    } else {
        let Some(i) = chain.iter().position(|&o| o == me) else { return Ok(Value::None) };
        let after = next(c.vm, me);
        if i == 0 {
            cell.borrow_mut().0 = after;
        } else {
            write(c.vm, chain[i - 1], "NextVehicleCombatArea", Value::Object(after))?;
        }
        write(c.vm, me, "NextVehicleCombatArea", Value::Object(None))?;
    }
    Ok(Value::None)
}

/// `WorldInfo.GetStreamingPersistentWorldInfo()` (static; decision 2026-12-13-13): the persistent level's WorldInfo.
/// The host loads one world whose WorldInfo is the persistent level's, so that one (stock UE3's meaning). UNVERIFIED.
fn persistent_world_info(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let wi = c.vm.service::<ow_world::actors::Actors>().and_then(|a| a.try_borrow().ok().and_then(|a| a.world_info()));
    Ok(Value::Object(wi))
}

/// `SkeletalMeshComponent.GetSocketByName(name)` (decision 2026-12-13-13): the first `SkeletalMeshSocket` of the
/// component's `SkeletalMesh.Sockets` whose `SocketName` is the name, else None (stock UE3: the mesh's `FindSocket`;
/// the same walk as `ow_world`'s `skeletal::find_socket`, answering the socket object). UNVERIFIED.
fn socket_by_name(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::Object(None)) };
    let Value::Name(want) = c.arg(0)?.clone() else { return Ok(Value::Object(None)) };
    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, me);
    let Some(Value::Object(Some(mesh))) = read(c.vm, me, "SkeletalMesh") else { return Ok(Value::Object(None)) };
    let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, mesh);
    let Some(Value::Array(list)) = read(c.vm, mesh, "Sockets") else { return Ok(Value::Object(None)) };
    for v in list.iter() {
        let Value::Object(Some(socket)) = v else { continue };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, *socket);
        if matches!(read(c.vm, *socket, "SocketName"), Some(Value::Name(n)) if n == want) {
            return Ok(Value::Object(Some(*socket)));
        }
    }
    Ok(Value::Object(None))
}

/// `MissionTracker.NotifyActorDied(DeadActor)` (NATIVE_COMBAT_GROUNDWORK.md section 4.1; decision 2026-12-13-13):
/// defend bookkeeping over `DefendMissions`. With no entry whose `Target` is the dead actor nothing happens, as
/// recorded. A matching entry (clear the active `DefendTarget`, fail a Failable mission, remove the entry) stays
/// `NotPorted`, as `ow-mission`'s kill credit leaves it. UNVERIFIED.
fn notify_actor_died(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    let dead = match c.arg(0)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let entries = match read(c.vm, me, "DefendMissions") {
        Some(Value::Array(a)) => a,
        _ => return Ok(Value::None),
    };
    let hit = entries.iter().any(|e| matches!(crate::world::field(&c.vm.space, e, "Target"), Some(Value::Object(t)) if *t == dead && dead.is_some()));
    if hit {
        return Err(NotYet::not_ported("MissionTracker.NotifyActorDied: a defend entry for the dead actor", "docs/verification/NATIVE_COMBAT_GROUNDWORK.md").into());
    }
    Ok(Value::None)
}

/// `TextureMovie.Play(bool)`, `Pause()` and `Stop()` (decision 2026-12-13-13): the movie's own `Paused` and `Stopped`
/// flags written (stock UE3's meaning). The host decodes no movie textures, so nothing plays on the in-world screen
/// yet; the state is what script and a later decoder read. UNVERIFIED.
fn movie_state(c: &mut NativeCall<'_>, flags: &[(&str, bool)]) -> Result<Value, VmError> {
    let Some(me) = c.this else { return Ok(Value::None) };
    for (name, v) in flags {
        write(c.vm, me, name, Value::Bool(*v))?;
    }
    Ok(Value::None)
}
