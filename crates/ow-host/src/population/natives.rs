//! Lane R12-POPULATION: the natives the population factories' script stops at (module notes in
//! [`crate::population`]). None has an own-words note; each answer is a host stand-in, **UNVERIFIED**, and is counted
//! in the population report under "stand-in".
//!
//! - `PopulationMaster.SpawnPopulationControlledActor(class, ..., location, rotation, template, ...)`: the world's own
//!   `Spawn` of the class (with the template where the call names one), by the `WorldInfo`, at the location and
//!   rotation given, with no collision placement asked (as R7-ENEMY's test enemy); then `bPopulationControlled` set
//!   where the class declares it (the note's "flags the pawn as population-controlled", E4). The spawned actor is
//!   recorded for the driver. Parameters are found by name in the declaration (the first is the class).
//! - `PopulationFactoryInteractiveObject.GetObjectDefinition(GameStage, AwesomeLevel)`: the factory's
//!   `ObjectDefinition` when set, else its object balance's `DefaultInteractiveObject` (the grade's
//!   `CustomInteractiveObject` is not consulted).
//! - `AIPawnBalanceDefinition.GetPawnArchetype()`: the balance's `AIPawnArchetype` (a playthrough's own archetype,
//!   if the data has one, is not consulted).
//! - `BaseBalanceDefinition.SelectGradeIndex(GameStage, AwesomeLevel)` (only where the package set declares it native and
//!   nothing bound it): the first of the balance's `Grades` whose `GameStageRequirement` (`MinGameStage`,
//!   `MaxGameStage`) holds the stage, else 0.
//! - `InteractiveObjectBalanceDefinition.SetupInteractiveObjectLoot(Object, GradeIndex)`: the balance's `DefaultLoot`
//!   copied into the object's `Loot` where both are declared and the copy type-checks; nothing else (the grade's own
//!   loot is not consulted).
//! - `WillowInteractiveObject.SetAwesomeLevel(int)`, `SetExpLevel(int)`, `GetExpLevel()` and
//!   `WillowAIPawn.SetAwesomeLevel(int)` (where nothing bound them): the object's own field of that name written or read (`GetAwesomeLevel` and `SetGameStage` were already
//!   bound this way by `crate::world::actor_natives`).
//! - `WillowAnimNode_Simple.PlaySimpleAnim(player, tree, name)` (behaviour `Behavior_SimpleAnimPlay`, which then polls
//!   `PlayingSimpleAnim` every 0.01 s until it answers false): the request is recorded for the play drawer
//!   ([`take_simple_anims`]); `PlayingSimpleAnim` answers false at once, so the behaviour's chain goes on without
//!   waiting for the clip (its length is not timed here); `StopSimpleAnim` does nothing.
//! - `WillowVendingMachine.GenerateInventory()`: lane R14-LOOT's [`super::vending`] (from its own-words note).

use std::rc::Rc;

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

use super::world::{Population, count, loaded, number_of, object, read, write};

pub const SPAWN: &str = "GearboxFramework.PopulationMaster.SpawnPopulationControlledActor";
pub const GET_OBJECT_DEFINITION: &str = "WillowGame.PopulationFactoryInteractiveObject.GetObjectDefinition";
pub const GET_PAWN_ARCHETYPE: &str = "WillowGame.AIPawnBalanceDefinition.GetPawnArchetype";
pub const SELECT_GRADE: &str = "Engine.BaseBalanceDefinition.SelectGradeIndex";
pub const SETUP_LOOT: &str = "WillowGame.InteractiveObjectBalanceDefinition.SetupInteractiveObjectLoot";

fn this(c: &NativeCall<'_>) -> Option<ObjRef> {
    c.this
}

/// The declared parameter names of the running native.
fn names(c: &NativeCall<'_>) -> Vec<String> {
    c.vm.function(c.function).map(|d| d.params.iter().map(|p| c.vm.space.names.text(p.name).into_owned()).collect()).unwrap_or_default()
}

fn spawn(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let names = names(c);
    let class = match c.arg(0)? {
        Value::Class(k) => *k,
        _ => None,
    };
    let find = |want: &[&str]| names.iter().position(|n| want.iter().any(|w| n.contains(w)));
    let mut req = ow_world::actors::SpawnRequest::new(class).with_no_collision_fail(true);
    if let Some(i) = find(&["Location"]).filter(|i| c.has(*i)) {
        req = req.with_location(c.arg(i)?.clone());
    }
    if let Some(i) = find(&["Rotation"]).filter(|i| c.has(*i)) {
        req = req.with_rotation(c.arg(i)?.clone());
    }
    if let Some(i) = find(&["Template", "Archetype"]).filter(|i| c.has(*i))
        && let Value::Object(t) = c.arg(i)?.clone()
    {
        req = req.with_template(t);
    }
    let world_info = ow_world::actors::actors_of(c.vm)?.try_borrow().map_err(|_| VmError::ServiceBorrowed("Actors"))?.world_info();
    let Some(wi) = world_info else {
        count(c.vm, "skipped: the master's spawn found no WorldInfo");
        return Ok(Value::Object(None));
    };
    count(c.vm, "stand-in: PopulationMaster.SpawnPopulationControlledActor as the world's Spawn");
    let made = match ow_world::actors::spawn_tracking_inserted(c.vm, wi, &req) {
        Ok(ow_world::actors::SpawnTracked::Live(a)) => Some(a),
        Ok(ow_world::actors::SpawnTracked::NotInserted) => {
            count(c.vm, "skipped: the world's Spawn made no actor");
            None
        }
        Ok(ow_world::actors::SpawnTracked::DestroyedDuringBeginPlay(_)) => {
            count(c.vm, "skipped: the actor was destroyed during its begin play");
            None
        }
        Err((inserted, e)) => {
            let text: String = e.to_string().lines().next().unwrap_or_default().chars().take(150).collect();
            count(c.vm, format!("the world's Spawn stopped: {text}"));
            // An actor that joined the list stays (as the world's spawn leaves it); the driver keeps it.
            inserted
        }
    };
    if let Some(a) = made {
        write(c.vm, a, "bPopulationControlled", Value::Bool(true));
        if let Some(p) = c.vm.service::<Population>() {
            p.borrow_mut().last_spawned = Some(a);
        }
    }
    Ok(Value::Object(made))
}

fn get_object_definition(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(f) = this(c) else { return Ok(Value::Object(None)) };
    count(c.vm, "stand-in: PopulationFactoryInteractiveObject.GetObjectDefinition");
    if let Some(d) = object(c.vm, f, "ObjectDefinition") {
        return Ok(Value::Object(Some(d)));
    }
    let d = object(c.vm, f, "ObjectBalanceDefinition").and_then(|b| object(c.vm, b, "DefaultInteractiveObject"));
    Ok(Value::Object(d))
}

fn get_pawn_archetype(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(b) = this(c) else { return Ok(Value::Object(None)) };
    count(c.vm, "stand-in: AIPawnBalanceDefinition.GetPawnArchetype");
    Ok(Value::Object(object(c.vm, b, "AIPawnArchetype")))
}

fn select_grade(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(b) = this(c) else { return Ok(Value::Int(0)) };
    count(c.vm, "stand-in: BaseBalanceDefinition.SelectGradeIndex");
    let stage = number_of(c.arg(0)?).unwrap_or(0.0);
    let grades: Vec<Value> = match read(c.vm, b, "Grades") {
        Some(Value::Array(items)) => items.iter().cloned().collect(),
        _ => return Ok(Value::Int(0)),
    };
    for (i, g) in grades.iter().enumerate() {
        let req = crate::world::damage::struct_field(&c.vm.space, g, "GameStageRequirement");
        let bound = |n: &str| req.as_ref().and_then(|r| crate::world::damage::struct_field(&c.vm.space, r, n)).and_then(|v| number_of(&v));
        let (lo, hi) = (bound("MinGameStage").unwrap_or(0.0), bound("MaxGameStage").unwrap_or(f64::MAX));
        if stage >= lo && stage <= hi {
            return Ok(Value::Int(i32::try_from(i).unwrap_or(0)));
        }
    }
    Ok(Value::Int(0))
}

fn setup_loot(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(b) = this(c) else { return Ok(Value::Bool(false)) };
    let target = match c.arg(0)? {
        Value::Object(Some(o)) => *o,
        _ => return Ok(Value::Bool(false)),
    };
    loaded(c.vm, b);
    let copied = match read(c.vm, b, "DefaultLoot") {
        Some(v) => write(c.vm, target, "Loot", v),
        None => false,
    };
    count(
        c.vm,
        if copied {
            "stand-in: SetupInteractiveObjectLoot copied the balance's DefaultLoot"
        } else {
            "stand-in: SetupInteractiveObjectLoot copied nothing (no DefaultLoot or no Loot field that takes it)"
        },
    );
    Ok(Value::Bool(copied))
}

/// A field setter or getter on a spawned interactive object (`Set<Field>(int)` writes its own field of that name,
/// `Get<Field>()` reads it, 0 when the class declares none); a stand-in, counted.
fn field_native(vm: &mut Vm, path: &'static str, field: &'static str, set: bool) -> Result<(), VmError> {
    ow_combat::hit::bind_fn(vm, path, move |c| {
        let Some(me) = c.this else { return Ok(Value::Int(0)) };
        if set {
            let v = c.arg(0)?.clone();
            let ok = write(c.vm, me, field, v);
            count(c.vm, format!("stand-in: {path} ({})", if ok { "its own field written" } else { "no such field, nothing written" }));
            Ok(Value::None)
        } else {
            Ok(match read(c.vm, me, field) {
                Some(v @ Value::Int(_)) => v,
                _ => Value::Int(0),
            })
        }
    })
}

/// Lane R12-POPULATION: the simple-anim requests the world made (actor path, tree path, anim name), not yet taken by
/// the drawer.
static SIMPLE_ANIMS: std::sync::Mutex<Vec<(String, String, String)>> = std::sync::Mutex::new(Vec::new());

static SIMPLE_SEEN: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Takes the simple-anim requests made since the last call (for the play drawer).
pub fn take_simple_anims() -> Vec<(String, String, String)> {
    // Lane R13-LOOT: a request made while the object was being spawned names it by its object before its host label
    // was set; it is named by its label now. Both lists are taken under the requests' lock (the world pushes to both
    // under it).
    let Ok(mut g) = SIMPLE_ANIMS.lock() else { return Vec::new() };
    let taken = std::mem::take(&mut *g);
    let objects = SIMPLE_OBJECTS.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default();
    drop(g);
    taken
        .into_iter()
        .zip(objects.into_iter().map(Some).chain(std::iter::repeat(None)))
        .map(|((p, t, n), o)| (o.flatten().and_then(super::label).unwrap_or(p), t, n))
        .collect()
}

/// Lane R13-LOOT: the object of each request in [`SIMPLE_ANIMS`], in the same order.
static SIMPLE_OBJECTS: std::sync::Mutex<Vec<Option<ObjRef>>> = std::sync::Mutex::new(Vec::new());

fn push_object(o: Option<ObjRef>) {
    if let Ok(mut g) = SIMPLE_OBJECTS.lock() {
        g.push(o);
    }
}

fn simple_anim(c: &mut NativeCall<'_>, play: bool) -> Result<Value, VmError> {
    let player = match c.arg(0)? {
        Value::Object(Some(o)) | Value::Interface(Some(o)) => Some(*o),
        _ => None,
    };
    let tree = match c.arg(1)? {
        Value::Object(Some(o)) => super::world::path_of(c.vm, *o),
        _ => "None".into(),
    };
    let name = match c.arg(2)? {
        Value::Name(n) => c.vm.space.names.text(*n).into_owned(),
        _ => String::new(),
    };
    if play {
        count(c.vm, "stand-in: WillowAnimNode_Simple.PlaySimpleAnim recorded for the drawer (the world poses nothing)");
        if let Some(p) = player.and_then(|p| crate::world::damage::actor_path(c.vm, p))
            && let Ok(mut g) = SIMPLE_ANIMS.lock()
        {
            g.push((p, tree, name));
            push_object(player);
        }
        return Ok(Value::None);
    }
    count(c.vm, "stand-in: WillowAnimNode_Simple.PlayingSimpleAnim answered false (the clip's run is not timed)");
    // The fork's script-behavior runner gives `Behavior_SimpleAnimPlay` a zero kernel information, so its initial-run
    // branch (the `PlaySimpleAnim` call) is skipped and only this poll is reached: the request is recorded here, once
    // per actor and name.
    if let Some(p) = player.and_then(|p| crate::world::damage::actor_path(c.vm, p))
        && let Ok(mut g) = SIMPLE_ANIMS.lock()
    {
        let mut seen = SIMPLE_SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !seen.iter().any(|(a, n)| *a == p && *n == name) {
            seen.push((p.clone(), name.clone()));
            g.push((p, tree, name.clone()));
            push_object(player);
            drop(seen);
            drop(g);
            count(c.vm, format!("simple anim asked: {name}"));
        }
    }
    Ok(Value::Bool(false))
}

/// Binds the natives above where the package set declares them native and nothing bound them yet.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    for (path, f) in [
        (SPAWN, Rc::new(spawn) as ow_vm::api::NativeFn),
        (GET_OBJECT_DEFINITION, Rc::new(get_object_definition)),
        (GET_PAWN_ARCHETYPE, Rc::new(get_pawn_archetype)),
        (SELECT_GRADE, Rc::new(select_grade)),
        (SETUP_LOOT, Rc::new(setup_loot)),
    ] {
        ow_combat::hit::bind(vm, path, f)?;
    }
    // Lane R14-LOOT: the shelf fill from its own-words note (`super::vending`), in place of R12's empty shelf.
    ow_combat::hit::bind_fn(vm, super::vending::GENERATE, super::vending::native)?;
    // The shop's prices and currency (decision 2026-12-11-07).
    ow_combat::hit::bind_fn(vm, super::vending::SELLING_PRICE, super::vending::selling_price)?;
    ow_combat::hit::bind_fn(vm, super::vending::CURRENCY_SOLD_IN, super::vending::currency_native)?;
    // The shop movie's reset countdown text (`UpdateTimeRemaining`, the item-of-the-day panel's `SetTimeRemaining`):
    // not read; nothing is shown (counted). The countdown itself is the game info's, not the movie's.
    for path in ["WillowGame.VendingMachineExGFxMovie.UpdateTimeRemaining", "WillowGame.ItemOfTheDayPanelGFxObject.SetTimeRemaining"] {
        ow_combat::hit::bind_fn(vm, path, move |c| {
            count(c.vm, format!("stand-in: {path} (the countdown text is not shown)"));
            Ok(Value::None)
        })?;
    }
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowAnimNode_Simple.PlaySimpleAnim", |c| simple_anim(c, true))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowAnimNode_Simple.PlayingSimpleAnim", |c| simple_anim(c, false))?;
    ow_combat::hit::bind_fn(vm, "WillowGame.WillowAnimNode_Simple.StopSimpleAnim", |c| {
        count(c.vm, "stand-in: WillowAnimNode_Simple.StopSimpleAnim (nothing to stop)");
        Ok(Value::None)
    })?;
    field_native(vm, "WillowGame.WillowInteractiveObject.SetAwesomeLevel", "AwesomeLevel", true)?;
    field_native(vm, "WillowGame.WillowInteractiveObject.SetExpLevel", "ExpLevel", true)?;
    field_native(vm, "WillowGame.WillowAIPawn.SetAwesomeLevel", "AwesomeLevel", true)?;
    field_native(vm, "WillowGame.WillowInteractiveObject.GetExpLevel", "ExpLevel", false)?;
    Ok(())
}
