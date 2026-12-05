//! BL2_MMO fork (AI-assisted, Claude Code). The game's challenge manager (`WillowGame.ChallengeManager`), which loading
//! a save reaches (`WillowPlayerController.LoadPlayerSaveGame` resets and re-registers the player's challenges).
//!
//! **What is known** (the class's declarations in the packages; its natives were not read): the game info hands out one
//! manager (`WillowGameInfo.GetChallengeManager`); the manager keeps a map from stat ids to registered challenges
//! (`StatIdChallengeMap`, a map property, which the object model holds as nothing, decision 2026-11-15-06) and has
//! `RegisterChallenge(ChallengeData)`, `UnregisterChallenge(ChallengeData)`, `UnregisterChallenges(PCOwner)` and
//! `OnStatIncrement(StatId, Amount, StatContext)`.
//!
//! **This port (UNVERIFIED port answers):** one manager object per run, made from the class defaults the first time it
//! is asked for; the registrations kept here (a challenge data struct: its `PCOwner` and `ChallengeDefinition`), an
//! unregistration removing those of the same owner and definition, `UnregisterChallenges` every one of the owner's.
//! `OnStatIncrement` (challenge progress) is not ported: counted, nothing changes. Challenge progress is not written to
//! a save by this host either (`saves::fill_message` writes only the fields it loads).

use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

/// The manager and its registrations.
#[derive(Default)]
pub struct Challenges {
    manager: Option<ObjRef>,
    /// (owner, definition) of each registered challenge, in registration order.
    registered: Vec<(Option<ObjRef>, Option<ObjRef>)>,
    pub counts: std::collections::BTreeMap<String, usize>,
}

impl Challenges {
    fn count(&mut self, k: &str) {
        *self.counts.entry(k.to_string()).or_default() += 1;
    }

    /// The report lines.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.counts.iter().map(|(k, n)| format!("challenges {k} x{n}")).collect();
        if !self.registered.is_empty() {
            out.push(format!("challenges registered now: {}", self.registered.len()));
        }
        out
    }
}

fn service(vm: &mut Vm) -> Result<std::rc::Rc<std::cell::RefCell<Challenges>>, VmError> {
    match vm.service::<Challenges>() {
        Some(s) => Ok(s),
        None => vm.add_service(Challenges::default()),
    }
}

/// A challenge data struct's `PCOwner` and `ChallengeDefinition`.
fn owner_and_definition(vm: &Vm, v: &Value) -> (Option<ObjRef>, Option<ObjRef>) {
    let Some(s) = v.as_struct() else { return (None, None) };
    let Some(layout) = vm.space.classes.struct_layout(s.ty) else { return (None, None) };
    let get = |name: &str| {
        layout
            .fields()
            .find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))
            .and_then(|(slot, _)| match s.fields.get(slot as usize) {
                Some(Value::Object(o)) => *o,
                _ => None,
            })
    };
    (get("PCOwner"), get("ChallengeDefinition"))
}

fn get_manager(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let svc = service(c.vm)?;
    if let Some(m) = svc.borrow().manager {
        return Ok(Value::Object(Some(m)));
    }
    let class = c.vm.find_class("WillowGame.ChallengeManager")?;
    let m = ow_vm::interp::instantiate_from_defaults(c.vm, class)?;
    svc.borrow_mut().manager = Some(m);
    Ok(Value::Object(Some(m)))
}

/// Binds the manager natives (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    service(vm)?;
    bind_fn(vm, "WillowGame.WillowGameInfo.GetChallengeManager", get_manager)?;
    bind_fn(vm, "WillowGame.ChallengeManager.RegisterChallenge", |c| {
        let key = owner_and_definition(c.vm, c.arg(0)?);
        let svc = service(c.vm)?;
        let mut s = svc.borrow_mut();
        if !s.registered.contains(&key) {
            s.registered.push(key);
        }
        s.count("registered");
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.ChallengeManager.UnregisterChallenge", |c| {
        let key = owner_and_definition(c.vm, c.arg(0)?);
        let svc = service(c.vm)?;
        svc.borrow_mut().registered.retain(|k| *k != key);
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.ChallengeManager.UnregisterChallenges", |c| {
        let owner = match c.arg(0)? {
            Value::Object(o) => *o,
            _ => None,
        };
        let svc = service(c.vm)?;
        svc.borrow_mut().registered.retain(|(o, _)| *o != owner);
        Ok(Value::None)
    })?;
    // WillowPlayerController.ReceiveChallenge(Definition, bool, bool): the player takes on a challenge. Taken as a
    // registration of (this controller, the definition) with the manager (UNVERIFIED: the two flags and any progress
    // set-up are not read; its callers reset the player's challenges from the globals' list on a load).
    bind_fn(vm, "WillowGame.WillowPlayerController.ReceiveChallenge", |c| {
        let def = match c.arg(0)? {
            Value::Object(o) => *o,
            _ => None,
        };
        let key = (c.this, def);
        let svc = service(c.vm)?;
        let mut s = svc.borrow_mut();
        if !s.registered.contains(&key) {
            s.registered.push(key);
        }
        s.count("received by a player");
        Ok(Value::None)
    })?;
    bind_fn(vm, "WillowGame.ChallengeManager.OnStatIncrement", |c| {
        service(c.vm)?.borrow_mut().count("stat increments not applied (challenge progress is not ported)");
        Ok(Value::None)
    })?;
    Ok(())
}
