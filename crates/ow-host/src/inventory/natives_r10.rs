//! Lane R10-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The natives the R10 paths stop at: the HUD's and
//! controller's ticks once the pawn holds a weapon, and the item names. Decision: [`crate::inventory::RECORD_R10`].
//!
//! bl-sdk live reads, REA and Ghidra are not available on this machine: where a `NATIVE_*` note exists the answer is
//! that note's rule, named where it is bound; otherwise it is a stand-in read from the script's use, named as one.
//! Every call is counted in the run's report (`inventory (R9-INVENTORY) native ...`). **All UNVERIFIED** in the
//! running game.

use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::natives::note;
use super::world_items::{field, read};

fn bind(vm: &mut Vm, path: &str, what: &'static str, f: impl Fn(&mut NativeCall<'_>) -> Result<Value, VmError> + 'static) -> Result<(), VmError> {
    if vm.find_function(path).is_err() {
        return Ok(());
    }
    ow_combat::hit::bind_fn(vm, path, move |c| {
        note(c.vm, what);
        f(c)
    })
}

/// Binds the natives (module documentation).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    // `SpecialMoveComponent.IsPlaying(Def)`: no note reads the component's own body. NATIVE_SPECIAL_MOVE_PLAY.md
    // section 5 has the component report a started move as current, and `IsPlayingClass` (section 3) answers from
    // `CurrentSMData.SMD`; the script asks it with one definition (`WillowPawn`'s injured and death moves). Stand-in:
    // true when `Def` is not None and is the current move's definition (`CurrentSMData.SMD`). UNVERIFIED.
    for path in ["GearboxFramework.SpecialMoveComponent.IsPlaying", "WillowGame.SpecialMoveComponent.IsPlaying"] {
        bind(vm, path, "SpecialMoveComponent.IsPlaying (stand-in: Def is CurrentSMData.SMD)", |c| {
            let Some(component) = c.this else { return Ok(Value::Bool(false)) };
            let def = ow_combat::hit::arg_object(c, 0)?;
            let Some(def) = def else { return Ok(Value::Bool(false)) };
            let current = read(c.vm, component, "CurrentSMData").and_then(|d| field(c.vm, &d, "SMD"));
            Ok(Value::Bool(matches!(current, Some(Value::Object(Some(o))) if o == def)))
        })?;
    }
    // `WillowPlayerController.GetNumGoldenKeysAcquired` / `GetNumGoldenKeysAvailable`
    // (NATIVE_MISSION_VENDORS_AND_ATTR_RESOLVER_GAPS.md section 2.1): in standalone the controller is local, and a
    // local controller sums the records of the player profile's golden-key setting (acquired, or acquired - spent);
    // with no profile the list is empty and the sum 0. The fork loads no player profile, so 0 (the note's no-profile
    // case, not a stand-in for a profile's value).
    bind(vm, "WillowGame.WillowPlayerController.GetNumGoldenKeysAcquired", "WillowPlayerController.GetNumGoldenKeysAcquired (NATIVE_MISSION_VENDORS 2.1: no profile, 0)", |_| Ok(Value::Int(0)))?;
    bind(vm, "WillowGame.WillowPlayerController.GetNumGoldenKeysAvailable", "WillowPlayerController.GetNumGoldenKeysAvailable (NATIVE_MISSION_VENDORS 2.1: no profile, 0)", |_| Ok(Value::Int(0)))?;
    // `SetElementalFrame()` of the equipable items, grenade mods and relics (native; `WillowEquipAbleItem.
    // ClientInitializeFromItemDefinition` calls it). The weapon's own `SetElementalFrame` is script: `ElementalFrame`
    // := the globals definition's `ElementalFrameNames[DamageType]` of the weapon's damage type. Stand-in for the
    // items: that rule with damage type 0 (no element): the item's own element (a shield's nova, a grenade's
    // payload) is not read. The field only names the card's element icon frame. UNVERIFIED.
    for path in ["WillowGame.WillowEquipAbleItem.SetElementalFrame", "WillowGame.WillowGrenadeMod.SetElementalFrame", "WillowGame.WillowArtifact.SetElementalFrame"] {
        bind(vm, path, "SetElementalFrame of an item (stand-in: ElementalFrameNames[0], the item's element not read)", |c| {
            let Some(me) = c.this else { return Ok(Value::None) };
            if let Some(frame) = elemental_frame_zero(c.vm) {
                let _ = super::world_items::write(c.vm, me, "ElementalFrame", frame);
            }
            Ok(Value::None)
        })?;
    }
    // `WillowPlayerPawn.StopFirstPersonAnimations(BlendOut)`: stops the arms' first-person animations
    // (`WeaponChanged` calls it when the held weapon goes). Presentation: the fork's view model plays and stops its
    // own clips (crate::weapon::view), as R9's `PlayAnimation` answers rule. Counted no-op.
    bind(vm, "WillowGame.WillowPlayerPawn.StopFirstPersonAnimations", "WillowPlayerPawn.StopFirstPersonAnimations (view model plays its own clips; counted no-op)", |_| Ok(Value::None))?;
    // The backpack list's sort natives (`ApplySortConfiguration(Config)`, `SetSortLabel(Config)`): the game's sort is
    // native and not read (AGENTS.md: "the backpack sort is native"). Stand-ins: `ApplySortConfiguration` keeps the
    // configuration in the panel's `CurrentSortFilterConfig` (the field the script reads back) and leaves the order
    // as listed; `SetSortLabel` writes nothing. Both counted. UNVERIFIED.
    bind(vm, "WillowGame.InventoryListPanelGFxObject.ApplySortConfiguration", "InventoryListPanelGFxObject.ApplySortConfiguration (stand-in: config kept, order as listed)", |c| {
        if let (Some(me), Ok(v)) = (c.this, c.arg(0).cloned()) {
            let _ = super::world_items::write(c.vm, me, "CurrentSortFilterConfig", v);
        }
        Ok(Value::None)
    })?;
    bind(vm, "WillowGame.InventoryListPanelGFxObject.SetSortLabel", "InventoryListPanelGFxObject.SetSortLabel (counted no-op)", |_| Ok(Value::None))?;
    // `WillowInventory.IsDLCRequirementMet(PC)` for an item: NATIVE_UPDATE_AMMO_COUNTS_AND_TAKE.md section 3.6 reads
    // the weapon's body only (no balance, or a balance whose `DlcItemSet` is None: true) and refuses other classes
    // (ow_inventory::pickup_take). Stand-in for a `WillowItem`: the weapon's rule over the item's `DefinitionData`;
    // a set `DlcItemSet`, or any other class, still reaches the existing binding. UNVERIFIED that the item body is the
    // weapon's.
    super::natives::wrap(vm, "Engine.WillowInventory.IsDLCRequirementMet", "WillowInventory.IsDLCRequirementMet of an item (stand-in: the weapon's rule, no DlcItemSet)", |c| {
        let me = c.this?;
        let item = c.vm.find_class(super::gear::ITEM_CLASS).ok()?;
        let class = c.vm.space.heap.get(me).ok()?.class;
        if !c.vm.space.classes.is_child_of(class, item) {
            return None;
        }
        let data = read(c.vm, me, "DefinitionData")?;
        match field(c.vm, &data, "BalanceDefinition") {
            Some(Value::Object(None)) => Some(Value::Bool(true)),
            Some(Value::Object(Some(b))) if !c.vm.defs.is_unloaded(&c.vm.space, b) => match read(c.vm, b, "DlcItemSet") {
                Some(Value::Object(None)) | None => Some(Value::Bool(true)),
                _ => None,
            },
            _ => None,
        }
    })?;
    // `WillowPawn.GetBodyWeaponSMD(Action, Weapon)`: the third-person body special move for a weapon action (reload,
    // melee, equip), from the body's weapon hold definitions (`BodyWeaponHoldDefinition.GetWeaponSMD`, native); neither
    // is read. Stand-in: None (no body move), so the script plays none: the third-person body animation of the action
    // is not played (the fork draws the first-person view model; third-person weapon poses are not drawn from it).
    // Counted. UNVERIFIED.
    bind(vm, "WillowGame.WillowPawn.GetBodyWeaponSMD", "WillowPawn.GetBodyWeaponSMD (stand-in: None, no third-person body move)", |_| Ok(Value::Object(None)))?;
    // `SpecialMoveComponent.StopAnyLocal(Name, bForce, Mesh)` (not read; `StopWeaponRecoilAnim` calls it): with no
    // current move (`CurrentSMData.SMD` None) there is nothing to stop, and the answer is that. A current move is not
    // stopped here: refused, naming the gap.
    for path in ["GearboxFramework.SpecialMoveComponent.StopAnyLocal", "WillowGame.SpecialMoveComponent.StopAnyLocal"] {
        bind(vm, path, "SpecialMoveComponent.StopAnyLocal (no current move: nothing to stop)", |c| {
            let Some(component) = c.this else { return Ok(Value::None) };
            let current = read(c.vm, component, "CurrentSMData").and_then(|d| field(c.vm, &d, "SMD"));
            if matches!(current, Some(Value::Object(Some(_)))) {
                return Err(ow_core::NotYet::not_read("SpecialMoveComponent.StopAnyLocal of a current move", crate::inventory::RECORD_R10).into());
            }
            Ok(Value::None)
        })?;
    }
    // `LocalPlayer.ClearPostProcessSettingsOverride` / `OverridePostProcessSettings`: R8-UPINV's counted no-ops
    // (crate::inventory::status_menu::NOOP_NATIVES: the fork's post chain takes no override, so the 3D menu's look is
    // not applied), which another lane's `NotRead` binding had kept from applying; now they replace it. The menu's
    // close stopped there. UNVERIFIED.
    for path in ["Engine.LocalPlayer.ClearPostProcessSettingsOverride", "Engine.LocalPlayer.OverridePostProcessSettings"] {
        super::natives::wrap(vm, path, "LocalPlayer post-process override (R8 counted no-op: no override in the fork's post chain)", |_| Some(Value::None))?;
    }
    // `Weapon.WeaponPlayAkEvent(Event, bNoRepToOwner)`: a weapon sound. No audio in the fork (as the UI sounds are
    // counted, crate::world::movies): counted no-op.
    bind(vm, "Engine.Weapon.WeaponPlayAkEvent", "Weapon.WeaponPlayAkEvent (no audio; counted no-op)", |_| Ok(Value::None))?;
    // `WillowWeapon.OnEquip(Instigator, Providers)` / `OnUnequip(...)` (NATIVE_INVENTORY_EQUIP.md, "Equip, unequip and
    // pickup events": a behavior event of the native's name raised on the weapon's consumer with the instigator, link
    // filter any, no payload). The fork's definition-event rule for the items' `OnEquipped` / `OnUnequipped`
    // (crate::world::actor_natives, decision 2026-12-05-63) is applied to the weapon: the event fired with the weapon's
    // `ConsumerHandle` on each definition its `DefinitionData` names, once each. The `Providers` argument is not read
    // (no read caller fills it). UNVERIFIED.
    for (path, event) in [("WillowGame.WillowWeapon.OnEquip", "OnEquip"), ("WillowGame.WillowWeapon.OnUnequip", "OnUnequip")] {
        bind(vm, path, "WillowWeapon.OnEquip / OnUnequip (NATIVE_INVENTORY_EQUIP.md event on the definitions)", move |c| {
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
        })?;
    }
    // `WillowHUDGFxMovie.GetUncappedXP()` (not read): the HUD's experience figure (`CachedXP`). Stand-in: the owning
    // controller's `ExpPool` current value, truncated, else 0 (a new character with no save has none). UNVERIFIED.
    bind(vm, "WillowGame.WillowHUDGFxMovie.GetUncappedXP", "WillowHUDGFxMovie.GetUncappedXP (stand-in: the ExpPool's current value, else 0)", |c| {
        let xp = c
            .this
            .and_then(|m| super::world_items::object(c.vm, m, "WPCOwner"))
            .and_then(|pc| super::world_items::object(c.vm, pc, "ExpPool"))
            .and_then(|pool| read(c.vm, pool, "CurrentValue"));
        Ok(Value::Int(match xp {
            Some(Value::Float(f)) => f as i32,
            _ => 0,
        }))
    })?;
    // `PrimitiveComponent.SetRotation(NewRotation)` (public UE3: the component's `Rotation` set, then its transform
    // updated; the backpack cells' item previews turn their meshes with it). Stand-in: the `Rotation` field written;
    // the fork draws no world component for the previews. UNVERIFIED for BL2.
    bind(vm, "Engine.PrimitiveComponent.SetRotation", "PrimitiveComponent.SetRotation (public UE3: Rotation written)", |c| {
        if let (Some(me), Ok(v)) = (c.this, c.arg(0).cloned()) {
            let _ = super::world_items::write(c.vm, me, "Rotation", v);
        }
        Ok(Value::None)
    })?;
    // `ItemDefinition.PlayerClassRequirementMet(PC)` / `ClassModDefinition`'s (not read; `WillowItem.
    // IsPlayerRestricted` asks it). Stand-in: true when the definition's `RequiredPlayerClass` is None, else whether it
    // is the controller's class identifier (`PlayerClass.CharacterNameId.CharacterClassId`, the
    // `PlayerClassIdentifierDefinition` the Siren's name identifier names). UNVERIFIED.
    for path in ["WillowGame.ItemDefinition.PlayerClassRequirementMet", "WillowGame.ClassModDefinition.PlayerClassRequirementMet"] {
        bind(vm, path, "PlayerClassRequirementMet (stand-in: RequiredPlayerClass None or the controller's class id)", |c| {
            let Some(me) = c.this else { return Ok(Value::Bool(true)) };
            let required = super::world_items::object(c.vm, me, "RequiredPlayerClass");
            let Some(required) = required else { return Ok(Value::Bool(true)) };
            let pc = ow_combat::hit::arg_object(c, 0)?;
            let id = pc
                .and_then(|pc| super::world_items::object(c.vm, pc, "PlayerClass"))
                .and_then(|class| super::world_items::object(c.vm, class, "CharacterNameId"))
                .and_then(|name| super::world_items::object(c.vm, name, "CharacterClassId"));
            Ok(Value::Bool(id == Some(required)))
        })?;
    }
    // `WillowWeapon.IsPuttingDown()` (not read; the HUD asks it): whether the weapon is in its `WeaponPuttingDown`
    // state (or a child of it), through the state frame, load-free; false when that cannot be told. UNVERIFIED.
    bind(vm, "WillowGame.WillowWeapon.IsPuttingDown", "WillowWeapon.IsPuttingDown (stand-in: in state WeaponPuttingDown)", |c| {
        let Some(me) = c.this else { return Ok(Value::Bool(false)) };
        Ok(Value::Bool(ow_vm::states::is_in_state_load_free(c.vm, me, "WeaponPuttingDown")?.unwrap_or(false)))
    })?;
    // `Actor.ClearResourcePoolReference(out Ref)` (not read; `WillowWeapon.DisassociateAmmoPool` calls it when a weapon
    // leaves its owner, as on a drop). Stand-in: the reference set to its struct's zero value (no manager, index and
    // GUID 0), which NATIVE_COMBAT_GROUNDWORK.md 1.7's validity rule answers invalid (the slot is empty). The pool itself
    // is not touched. UNVERIFIED.
    bind(vm, "Engine.Actor.ClearResourcePoolReference", "Actor.ClearResourcePoolReference (stand-in: the reference zeroed)", |c| {
        if let Ok(Value::Struct(sv)) = c.arg(0).cloned() {
            let zero = c.vm.space.classes.zero_value(&ow_object::layout::PropKind::Struct(sv.ty));
            c.set_out(0, zero)?;
        }
        Ok(Value::None)
    })?;
    Ok(())
}

/// `GlobalsDefinition.ElementalFrameNames[0]` through the world's globals, when it reads.
fn elemental_frame_zero(vm: &mut Vm) -> Option<Value> {
    let f = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok()?;
    let Value::Object(Some(globals)) = vm.call(f, None, Vec::new()).ok()?.ret else { return None };
    let Some(Value::Object(Some(def))) = super::natives::call_method(vm, globals, "GetGlobalsDefinition", Vec::new()) else { return None };
    let class = vm.space.heap.get(def).ok()?.class;
    let p = vm.space.prop(class, "ElementalFrameNames")?;
    vm.space.read(def, ow_object::ids::PropAddr::element(p, 0)).ok().cloned()
}
