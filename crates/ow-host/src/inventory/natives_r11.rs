//! Lane R11-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The natives the gear, drop and pick-up paths stop at
//! after R10. Decision: [`crate::inventory::RECORD_R11`].
//!
//! bl-sdk live reads, REA and Ghidra are not available on this machine: where a `NATIVE_*` note exists the answer is
//! that note's rule, named where it is bound; otherwise it is a stand-in read from the script's use, named as one.
//! Every call is counted in the run's report (`inventory (R9-INVENTORY) native ...`). **All UNVERIFIED** in the
//! running game.

use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::natives::note;
use super::world_items::{field, object, read, set_field};

fn bind(vm: &mut Vm, path: &str, what: &'static str, f: impl Fn(&mut NativeCall<'_>) -> Result<Value, VmError> + 'static) -> Result<(), VmError> {
    if vm.find_function(path).is_err() {
        return Ok(());
    }
    ow_combat::hit::bind_fn(vm, path, move |c| {
        note(c.vm, what);
        f(c)
    })
}

fn float_of(vm: &Vm, v: &Value, name: &str) -> f32 {
    match field(vm, v, name) {
        Some(Value::Float(x)) => x,
        _ => 0.0,
    }
}

/// `o`'s float property `name`, 0 when absent.
fn float_prop(vm: &Vm, o: ow_object::ids::ObjRef, name: &str) -> f32 {
    match read(vm, o, name) {
        Some(Value::Float(x)) => x,
        _ => 0.0,
    }
}

/// The eye point of `controller` (stand-in, module documentation of [`register`]): the view location and the rotation.
pub(crate) fn eye_point(vm: &Vm, controller: ow_object::ids::ObjRef) -> Option<(Value, Value)> {
    let rotation = read(vm, controller, "Rotation")?;
    let Some(pawn) = object(vm, controller, "Pawn") else {
        return Some((read(vm, controller, "Location")?, rotation));
    };
    let mut at = read(vm, pawn, "Location")?;
    let (x, y, z) = (float_of(vm, &at, "X"), float_of(vm, &at, "Y"), float_of(vm, &at, "Z"));
    // NATIVE_PLAYER_MOVEMENT.md, "Pawn view location": with `bUpdateEyeheight`, Location + WalkBob + (0, 0, EyeHeight);
    // otherwise Location + (0, 0, BaseEyeHeight).
    let (dx, dy, dz) = if matches!(read(vm, pawn, "bUpdateEyeheight"), Some(Value::Bool(true))) {
        let bob = read(vm, pawn, "WalkBob");
        let b = |n: &str| bob.as_ref().map_or(0.0, |v| float_of(vm, v, n));
        (b("X"), b("Y"), b("Z") + float_prop(vm, pawn, "EyeHeight"))
    } else {
        (0.0, 0.0, float_prop(vm, pawn, "BaseEyeHeight"))
    };
    set_field(vm, &mut at, "X", Value::Float(x + dx)).ok()?;
    set_field(vm, &mut at, "Y", Value::Float(y + dy)).ok()?;
    set_field(vm, &mut at, "Z", Value::Float(z + dz)).ok()?;
    Some((at, rotation))
}

/// Binds the natives.
///
/// - `WillowItem.ChooseRandomNameParts()`: `ow_inventory::equip::name_parts::choose_item_name_parts`, the weapon's
///   note (NATIVE_CACHE_WEAPON_CARD.md section 2) over the item's fields. Stand-in for the item body. UNVERIFIED.
/// - `Controller.GetActorEyesViewPoint(out Location, out Rotation)`: no note reads it. The script asks it where a toss
///   starts (`WillowPlayerController.ServerThrowInventory`, `Pawn.TossInventory`). Stand-in, public UE3's shape: with a
///   pawn, the pawn's view location (NATIVE_PLAYER_MOVEMENT.md's `GetPawnViewLocation` rule) and the controller's
///   `Rotation`; with none, the controller's own `Location` and `Rotation`. UNVERIFIED.
/// - `Pawn.GetActorEyesViewPoint`: the same with the pawn's own controller (its `Controller`), else the pawn's own
///   `Rotation`. UNVERIFIED.
/// - `Actor.IsPlayerOwned()`: NATIVE_OBJECTIVE_TRIGGERS.md's rule (below). UNVERIFIED.
/// - `WillowEquipAbleItem.OnEquipped` / `OnUnequipped`: R10's weapon event rule (below). UNVERIFIED.
/// - `WillowHUDGFxMovie.ResetShieldPrimeCachedValues`: counted no-op (below).
/// - `SkeletalMeshComponent.GetSocketWorldLocationAndRotation` on the player pawn's own mesh: [`socket_on_unposed_player_mesh`].
/// - `Actor.PlayAkEvent` on a pickup or the player's controller or pawn: [`pickup_audio`].
/// - `WillowItem.GetInventoryStatNumberData` / `WillowClassMod`'s: stand-in, no rows. UNVERIFIED.
/// - `WillowPlayerPawn.SetMenuMeshVisibility(bVisible, bForce)`: shows or hides the third-person menu mesh of the
///   status menu's character view. The fork draws no menu mesh (the inventory's character panel is the movie's), so
///   it is a counted no-op that keeps `bLastMenuMeshHidden` as the script reads it (`!bVisible`). UNVERIFIED.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    bind(vm, "WillowGame.WillowItem.ChooseRandomNameParts", "WillowItem.ChooseRandomNameParts (stand-in: the weapon's NATIVE_CACHE_WEAPON_CARD 2 rule over the item's fields)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        ow_inventory::equip::name_parts::choose_item_name_parts(c.vm, me)?;
        Ok(Value::None)
    })?;
    bind(vm, "Engine.Controller.GetActorEyesViewPoint", "Controller.GetActorEyesViewPoint (stand-in: the pawn's view location, the controller's Rotation)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        if let Some((at, rot)) = eye_point(c.vm, me) {
            c.set_out(0, at)?;
            c.set_out(1, rot)?;
        }
        Ok(Value::None)
    })?;
    bind(vm, "Engine.Pawn.GetActorEyesViewPoint", "Pawn.GetActorEyesViewPoint (stand-in: the view location, the controller's Rotation)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let answer = match object(c.vm, me, "Controller") {
            Some(ctrl) if object(c.vm, ctrl, "Pawn") == Some(me) => eye_point(c.vm, ctrl),
            _ => read(c.vm, me, "Location").zip(read(c.vm, me, "Rotation")).map(|(at, rot)| {
                let mut at = at;
                let z = float_of(c.vm, &at, "Z") + float_prop(c.vm, me, "BaseEyeHeight");
                let _ = set_field(c.vm, &mut at, "Z", Value::Float(z));
                (at, rot)
            }),
        };
        if let Some((at, rot)) = answer {
            c.set_out(0, at)?;
            c.set_out(1, rot)?;
        }
        Ok(Value::None)
    })?;
    // `Actor.IsPlayerOwned()`: NATIVE_OBJECTIVE_TRIGGERS.md "Actor.IsPlayerOwned": the `Owner` chain to its root, the
    // root's controller (a controller itself, else its `Controller`), true when that controller is a player's (the
    // note's "true for a PlayerController", medium). The equip path asks it of an item owned by the pawn. The mission
    // bridge binds the same rule on its own VM (ow_mission::bridge); the play world had none. UNVERIFIED.
    bind(vm, "Engine.Actor.IsPlayerOwned", "Actor.IsPlayerOwned (NATIVE_OBJECTIVE_TRIGGERS: the owner chain's controller is a PlayerController)", |c| {
        let Some(mut root) = c.this else { return Ok(Value::Bool(false)) };
        for _ in 0..16 {
            match object(c.vm, root, "Owner") {
                Some(o) if o != root => root = o,
                _ => break,
            }
        }
        let is = |vm: &Vm, o: ow_object::ids::ObjRef, path: &str| {
            vm.space.classes.by_path(path).zip(vm.space.heap.get(o).ok().map(|x| x.class)).is_some_and(|(k, c)| vm.space.classes.is_child_of(c, k))
        };
        let controller = if is(c.vm, root, "Engine.Controller") { Some(root) } else { object(c.vm, root, "Controller") };
        Ok(Value::Bool(controller.is_some_and(|k| is(c.vm, k, "Engine.PlayerController"))))
    })?;
    // `WillowEquipAbleItem.OnEquipped(Instigator, Providers)` / `OnUnequipped(...)` (NATIVE_INVENTORY_EQUIP.md, "Equip,
    // unequip and pickup events": the event of the native's name raised on the item's consumer, link filter any, no
    // payload). Bound as R10 bound `WillowWeapon.OnEquip`: the fork's definition-event rule (decision 2026-12-05-63),
    // the event fired with the item's `ConsumerHandle` on each definition its `DefinitionData` names, once each.
    // `Providers` not read. UNVERIFIED.
    for (path, event) in [("WillowGame.WillowEquipAbleItem.OnEquipped", "OnEquipped"), ("WillowGame.WillowEquipAbleItem.OnUnequipped", "OnUnequipped")] {
        bind(vm, path, "WillowEquipAbleItem.OnEquipped / OnUnequipped (NATIVE_INVENTORY_EQUIP.md event on the definitions)", move |c| {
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
    // `WillowHUDGFxMovie.ResetShieldPrimeCachedValues(Shield)` (not read): the HUD movie's cached shield figures, reset
    // when a shield is equipped (`WillowShield`'s equip path calls it). The fork's HUD draws the shield from the world
    // pawn's pools each tick, so nothing is cached: counted no-op. UNVERIFIED.
    bind(vm, "WillowGame.WillowHUDGFxMovie.ResetShieldPrimeCachedValues", "WillowHUDGFxMovie.ResetShieldPrimeCachedValues (no cached shield values in the fork's HUD; counted no-op)", |_| Ok(Value::None))?;
    // `WillowItem.GetInventoryStatNumberData(out TopStats, CompareAgainst, WPC)` and `WillowClassMod`'s (no note): the
    // item card's stat rows. With the gear in the world, selecting or comparing stops here. Stand-in: no rows (the
    // out array left as it is; the card shows the item's name and no top stats). UNVERIFIED.
    bind(vm, "WillowGame.WillowClassMod.GetInventoryStatNumberData", "WillowItem.GetInventoryStatNumberData (stand-in: no stat rows)", |_| Ok(Value::None))?;
    // BL2_MMO fork (decision 2026-12-11-20): a shield gets Capacity, Recharge Rate and Recharge Delay from the item rule
    // run on the world's item (`crate::inventory::item_stats`); other items keep the stand-in above (no rows).
    bind(vm, "WillowGame.WillowItem.GetInventoryStatNumberData", "WillowItem.GetInventoryStatNumberData (a shield's rows; else none)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        // BL2_MMO fork (decision 2026-12-11-21): a grenade mod gets its rows the same way, from its own side.
        let grenade = super::item_stats::is_grenade_mod(c.vm, me);
        if !grenade && !super::item_stats::is_shield(c.vm, me) {
            return Ok(Value::None);
        }
        let numbers_of = move |vm: &mut Vm, o: ow_object::ids::ObjRef| {
            if grenade { super::item_stats::grenade_numbers(vm, o) } else { super::item_stats::shield_numbers(vm, o) }
        };
        let numbers = match numbers_of(c.vm, me) {
            Ok(n) => n,
            Err(e) => {
                super::natives::note(c.vm, &format!("item card rows not made: {e}"));
                return Ok(Value::None);
            }
        };
        let other = ow_combat::hit::arg_object(c, 1)?
            .filter(|o| *o != me && if grenade { super::item_stats::is_grenade_mod(c.vm, *o) } else { super::item_stats::is_shield(c.vm, *o) })
            .and_then(|o| numbers_of(c.vm, o).ok());
        let kind = c.vm.function(c.function).and_then(|d| d.params.first().map(|p| p.kind.clone()));
        let Some(ow_object::layout::PropKind::Array(inner)) = kind else { return Ok(Value::None) };
        let zero = c.vm.space.classes.zero_value(&inner);
        let mut rows = Vec::new();
        for (label, value) in &numbers {
            let theirs = other.as_ref().and_then(|o| o.iter().find(|(l, _)| l == label).map(|(_, v)| *v));
            let mut v = zero.clone();
            for (name, x) in [
                ("LabelText", Value::string(label)),
                ("ValueText", Value::string(&super::item_stats::shown(label, *value))),
                ("CompareArrow", Value::Byte(super::item_stats::arrow(label, *value, theirs))),
                ("AuxText", Value::string("")),
            ] {
                if let Some(n) = super::natives::with_field(c.vm, &v, name, x) {
                    v = n;
                }
            }
            rows.push(v);
        }
        c.set_out(0, Value::Array(std::rc::Rc::new(rows)))?;
        Ok(Value::None)
    })?;
    socket_on_unposed_player_mesh(vm)?;
    pickup_audio(vm)?;
    bind(vm, "WillowGame.WillowPlayerPawn.SetMenuMeshVisibility", "WillowPlayerPawn.SetMenuMeshVisibility (no menu mesh drawn; counted, bLastMenuMeshHidden kept)", |c| {
        let Some(me) = c.this else { return Ok(Value::None) };
        let visible = matches!(c.arg(0), Ok(Value::Bool(true)));
        let _ = super::world_items::write(c.vm, me, "bLastMenuMeshHidden", Value::Bool(!visible));
        Ok(Value::None)
    })?;
    Ok(())
}

/// `SkeletalMeshComponent.GetSocketWorldLocationAndRotation` (NATIVE_L5_LOOT_TOSS_AND_PICKUP_SPAWN.md section 4.4,
/// bound in Off by `ow_combat::l5_pickup_spawn`): when the socket and its bone match, the native needs the component's
/// bone transforms, which the fork does not build, and refuses. A weapon dropped from the menu asks it on the player
/// pawn's own third-person mesh (`WillowWeapon.GetDroppedPickupRotation`, the weapon's attachment socket) for the
/// pickup's spawn rotation only. The fork poses no third-person body for the player, so there is no world matrix to
/// give. Stand-in for that receiver only (a mesh whose `Owner` is a `WillowPlayerPawn`): the native's own miss answer,
/// false with zeroed outputs, so the script's fallback (rotation zero) applies and the drop goes on. Any other
/// receiver, and any other refusal, are the binding's own. UNVERIFIED (the dropped weapon spawns unturned).
fn socket_on_unposed_player_mesh(vm: &mut Vm) -> Result<(), VmError> {
    use ow_object::layout::PropKind;
    const PATH: &str = "Engine.SkeletalMeshComponent.GetSocketWorldLocationAndRotation";
    let Ok(id) = vm.find_function(PATH) else { return Ok(()) };
    let Some(key) = vm.function(id).and_then(|d| d.native_key.clone()) else { return Ok(()) };
    let Some(old) = vm.native_in("Engine", &key) else { return Ok(()) };
    vm.replace_native_for(
        id,
        std::rc::Rc::new(move |c: &mut NativeCall<'_>| match old(c) {
            Err(VmError::NotYet(n)) if n.what == ow_combat::l5_pickup_spawn::SOCKET_WORLD_TRANSFORM_MSG => {
                let player_mesh = c.this.and_then(|m| object(c.vm, m, "Owner")).is_some_and(|o| {
                    c.vm.space.classes.by_path("WillowGame.WillowPlayerPawn").zip(c.vm.space.heap.get(o).ok().map(|x| x.class)).is_some_and(|(k, cl)| c.vm.space.classes.is_child_of(cl, k))
                });
                if !player_mesh {
                    return Err(VmError::NotYet(n));
                }
                note(c.vm, "SkeletalMeshComponent.GetSocketWorldLocationAndRotation on the player's unposed mesh (stand-in: the miss answer, false and zero)");
                for i in [1usize, 2] {
                    if c.has(i)
                        && let Some(ty) = c.arg(i).ok().and_then(|v| v.as_struct()).map(|s| s.ty)
                    {
                        let zero = c.vm.space.classes.zero_value(&PropKind::Struct(ty));
                        c.set_out(i, zero)?;
                    }
                }
                Ok(Value::Bool(false))
            }
            other => other,
        }),
    )
}

/// The play world's set-up for the pickups a drop spawns, as `ow-cli`'s pickup world does it for the equip run
/// (`equip_run::particle_preload`; hub ruling 1 on #581 and on #597, NATIVE_SPAWN_PICKUP_PARTICLES.md section 4): the
/// globals definition's `PartPickup` template loaded, the `ParticleSystemComponent` class and default object recorded
/// for `WillowPickup.SpawnPickupParticles`' preflight, and the hub's slice engine flags. Each an UNVERIFIED harness
/// input (in the game those packages are loaded already); returns the lines for the report. Nothing when already done.
pub fn pickup_world_setup(vm: &mut Vm) -> Vec<String> {
    use ow_inventory::attach_mesh::{particle_activation as pa, pickup_particles as pp};
    let mut out = Vec::new();
    if vm.service::<pp::ParticlePreload>().is_some() {
        return out;
    }
    // The globals definition, through the script's own getters (`GetWillowGlobals`, `GetGlobalsDefinition`).
    let globals = vm.find_function("WillowGame.WillowGlobals.GetWillowGlobals").ok().and_then(|f| match vm.call(f, None, Vec::new()) {
        Ok(r) => match r.ret {
            Value::Object(o) => o,
            _ => None,
        },
        Err(_) => None,
    });
    let definition = globals.and_then(|g| match super::natives::call_method(vm, g, "GetGlobalsDefinition", Vec::new()) {
        Some(Value::Object(Some(d))) => Some(d),
        _ => None,
    });
    match definition.and_then(|d| object(vm, d, "PartPickup")) {
        Some(template) => {
            let loaded = vm.defs.ensure_loaded(&mut vm.space, template);
            vm.log.extend(vm.defs.take_log());
            let path = ow_attr::eval::class_path(&vm.space, template);
            out.push(match loaded {
                Ok(_) => format!("pickup set-up (harness input): the globals definition's PartPickup ({path}) loaded (UNVERIFIED)"),
                Err(e) => format!("pickup set-up (harness input): PartPickup ({path}) not loaded: {e}"),
            });
        }
        None => out.push("pickup set-up (harness input): no globals definition's PartPickup found; nothing loaded".into()),
    }
    // The pickup class default's particle component's own template (the "old template" `SetTemplate` stops the audio
    // of), loaded as the globals' template is (a harness input, UNVERIFIED).
    let held = vm.defs.class_default(&mut vm.space, "WillowGame.WillowPickup");
    vm.log.extend(vm.defs.take_log());
    if let Ok(cdo) = held {
        match object(vm, cdo, "PickupParticleComponent").and_then(|c| object(vm, c, "Template")) {
            Some(template) => {
                let loaded = vm.defs.ensure_loaded(&mut vm.space, template);
                vm.log.extend(vm.defs.take_log());
                let path = ow_attr::eval::class_path(&vm.space, template);
                out.push(format!("pickup set-up (harness input): the pickup's particle component template ({path}) {}", if loaded.is_ok() { "loaded (UNVERIFIED)" } else { "not loaded" }));
            }
            None => out.push("pickup set-up (harness input): the pickup class default holds no particle component template".into()),
        }
        // Lane R14-LOOT: the class default's own `PickupParticles` template too (the one `SpawnPickupParticles` sets on
        // a chest's or a death drop's pickup), loaded the same way (a harness input, UNVERIFIED).
        match object(vm, cdo, "PickupParticles") {
            Some(template) => {
                let loaded = vm.defs.ensure_loaded(&mut vm.space, template);
                vm.log.extend(vm.defs.take_log());
                let path = ow_attr::eval::class_path(&vm.space, template);
                out.push(format!("pickup set-up (harness input): the pickup's PickupParticles template ({path}) {}", if loaded.is_ok() { "loaded (UNVERIFIED)" } else { "not loaded" }));
            }
            None => out.push("pickup set-up (harness input): the pickup class default holds no PickupParticles template".into()),
        }
    }
    let class = match vm.find_class(pp::COMPONENT_CLASS) {
        Ok(c) => c,
        Err(e) => {
            out.push(format!("pickup set-up: {} not found: {e}", pp::COMPONENT_CLASS));
            return out;
        }
    };
    let defaults = vm.defs.class_default(&mut vm.space, pp::COMPONENT_CLASS);
    vm.log.extend(vm.defs.take_log());
    match defaults {
        Ok(defaults) => {
            let r = pp::add_particle_preload(vm, pp::ParticlePreload { class, defaults });
            out.push(format!("pickup set-up (harness input): {} class and default object recorded {}", pp::COMPONENT_CLASS, if r.is_ok() { "(UNVERIFIED)" } else { "failed" }));
        }
        Err(e) => out.push(format!("pickup set-up: the {} default object not read: {e}", pp::COMPONENT_CLASS)),
    }
    if vm.service::<pa::ParticleEngineFlags>().is_none() {
        let r = pa::add_particle_engine_flags(vm, pa::ParticleEngineFlags::SLICE);
        out.push(format!("pickup set-up (harness input): the hub's slice particle engine flags {}", if r.is_ok() { "(UNVERIFIED)" } else { "failed" }));
    }
    out
}

/// `Actor.PlayAkEvent` (bound in Off by `ow_inventory::link6`, which refuses: the fork has no audio layer). The
/// game's pick-up (`WillowPlayerController.PickupSomething` and on) plays its sounds through it. As R10 did for
/// `Weapon.WeaponPlayAkEvent`, a counted no-op, here only for that refusal and only on a `DroppedPickup`, a
/// `PlayerController` or a `WillowPlayerPawn` receiver; any other receiver keeps the refusal. No audio. UNVERIFIED.
fn pickup_audio(vm: &mut Vm) -> Result<(), VmError> {
    // BL2_MMO fork (decision 2026-12-13-07): the world's script sounds play `PlayAkEvent` now; no stand-in over them.
    if vm.service::<crate::world::sound::SoundCount>().is_some() {
        return Ok(());
    }
    let path = ow_inventory::link6::PLAY_AK_EVENT;
    let Ok(id) = vm.find_function(path) else { return Ok(()) };
    let Some(key) = vm.function(id).and_then(|d| d.native_key.clone()) else { return Ok(()) };
    let Some(old) = vm.native_in("Engine", &key) else { return Ok(()) };
    vm.replace_native_for(
        id,
        std::rc::Rc::new(move |c: &mut NativeCall<'_>| match old(c) {
            Err(VmError::NotYet(n)) if n.what == ow_inventory::link6::AUDIO => {
                let ours = c.this.is_some_and(|o| {
                    ["Engine.DroppedPickup", "Engine.PlayerController", "WillowGame.WillowPlayerPawn"].iter().any(|p| {
                        c.vm.space.classes.by_path(p).zip(c.vm.space.heap.get(o).ok().map(|x| x.class)).is_some_and(|(k, cl)| c.vm.space.classes.is_child_of(cl, k))
                    })
                });
                if !ours {
                    return Err(VmError::NotYet(n));
                }
                note(c.vm, "Actor.PlayAkEvent on a pickup or the player (no audio; counted no-op)");
                Ok(Value::None)
            }
            other => other,
        }),
    )
}
