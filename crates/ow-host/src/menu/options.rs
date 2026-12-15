//! Lane V7-OPTIONS (BL2_MMO fork, AI-assisted, Claude Code): the natives under the game's own options menu, backed
//! by the host's settings layer (`crate::settings`). The menu itself is the game's: its movie (`UI_Options.Options`,
//! run by `crate::world::movies`) and its script (`OptionsGFxMovie` and the `WillowScrollingListDataProvider*Options`
//! pages) run unchanged in the VM; this module answers what they ask of the engine. Census and own-words notes:
//! `docs/verification/OPTIONS_MENU.md`. **Every rule here is UNVERIFIED in the running game**; the stand-ins are named.
//!
//! - **The profile.** `GearboxPlayerController.GetProfileSettings` returns the controller's `CachedProfileSettings`,
//!   which the game fills when its online subsystem reads the player's profile. The host has no online subsystem and
//!   does not read the player's profile, so the first call makes a `WillowProfileSettings` from its class defaults
//!   and stores it there (stand-in). Its `ProfileMappings` (names, value ids, slider ranges) are the class defaults the
//!   menu's script reads itself; its values are the host's: the pages' settings live in the settings file, any other
//!   profile value in memory for the run, and an id with no value answers the class defaults' `DefaultSettings`.
//! - **`OnlinePlayerStorage` / `OnlineProfileSettings` natives** (get/set by value id, int and float, name, mapping
//!   type, range, defaults): as UE3's public declarations describe them (UNVERIFIED for BL2: the natives are not read).
//!   A value id outside an id-mapped setting's list is refused (false), as the public behaviour reads.
//! - **`WillowSystemSettings.LoadSystemSettings`**: the native that loads the engine's system settings into the
//!   menu's `SystemOptions`. Here each entry's `CurrValue` comes from the settings file; the resolution entry's list is
//!   the display's modes (`crate::settings::resolutions`) and `SupportedResolutions` is filled to match; window mode
//!   and vsync are the window's now. The original's mapping from engine values to choices is native and not read.
//! - **`WillowSystemSettings.UpdateSystemOption`** (script) runs unchanged; afterwards (a wrapper) every entry it
//!   stored a `CurrValue` for is taken into the settings file. **`PlayerController.ConsoleCommand`**: the
//!   `SCALE SET`, `SetRes` and `gamma` commands the options script sends are applied to the settings (a confirmed
//!   resolution, window mode and vsync are saved; a `SetRes` the confirm dialog has not accepted changes only the
//!   window now). Any other command is counted and answers an empty string (stand-in: no console is hosted).
//! - **`WillowSystemSettings.UpdateTextureFade`**: counted (the host has no texture fade-in); the choice is saved by
//!   the wrapper above.
//! - Lane R2-OPTIONS: the `gamma` command sets the post chain's output gamma; a wrapper after
//!   `OptionsGFxMovie.OnClose` applies what the original applies on close (`crate::settings::options_closed`); the
//!   keyboard bindings' defaults are read from the globals' input device collection at registration
//!   ([`read_default_bindings`]), with the stored rebinding (profile 149) applied, and `WillowPlayerInput.GetKeyForAction`
//!   / `SetKeyRebindings` answer from them (stand-ins, UNVERIFIED: the natives are not read).

use std::collections::BTreeMap;
use std::rc::Rc;

use ow_object::ids::{ObjRef, PropAddr, StructId};
use ow_object::value::Value;
use ow_vm::api::{CallResult, NativeCall, NativeFn, ScriptBody, Vm};
use ow_vm::error::VmError;

use crate::settings::{self, Command, ProfileValue};

/// The profile settings class the host makes (the game's is the online subsystem's; `WillowProfileSettings` is the
/// one the installed packages carry for this game).
pub const PROFILE_CLASS: &str = "WillowGame.WillowProfileSettings";
const GET_PROFILE: &str = "GearboxFramework.GearboxPlayerController.GetProfileSettings";
const STORAGE: &str = "Engine.OnlinePlayerStorage";
const PROFILE: &str = "Engine.OnlineProfileSettings";
const SYSTEM: &str = "WillowGame.WillowSystemSettings";
const CONSOLE: &str = "Engine.PlayerController.ConsoleCommand";
/// Lane R2-OPTIONS: the movie's close, wrapped to apply the on-close settings.
const ON_CLOSE: &str = "WillowGame.OptionsGFxMovie.OnClose";

/// One profile mapping as the class defaults give it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mapping {
    pub name: String,
    /// `EPropertyValueMappingType` as a byte: 0 raw value (the menu's sliders), 3 id-mapped (the menu's spinners).
    pub mapping_type: u8,
    pub value_ids: Vec<(i32, String)>,
    pub range: (f32, f32, f32),
}

/// The run's profile: its object, the class defaults' mappings and defaults, the values not kept in the file, and
/// what the natives did.
#[derive(Debug, Default)]
pub struct Options {
    pub object: Option<ObjRef>,
    pub mappings: BTreeMap<i32, Mapping>,
    pub defaults: BTreeMap<i32, ProfileValue>,
    pub extra: BTreeMap<i32, ProfileValue>,
    /// The globals' colour blind mode once set this run.
    pub colour_blind: Option<i32>,
    pub counts: BTreeMap<String, usize>,
}

impl Options {
    fn count(&mut self, k: impl Into<String>) {
        *self.counts.entry(k.into()).or_default() += 1;
    }

    /// The report lines.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "options: profile {} ({} mappings, {} defaults, {} values held for the run only)",
            if self.object.is_some() { "made" } else { "not asked for" },
            self.mappings.len(),
            self.defaults.len(),
            self.extra.len()
        )];
        out.extend(self.counts.iter().map(|(k, n)| format!("options {k} x{n}")));
        out
    }
}

fn err(m: impl Into<String>) -> VmError {
    VmError::Script { function: "options".into(), message: m.into() }
}

fn service(vm: &Vm) -> Result<Rc<std::cell::RefCell<Options>>, VmError> {
    vm.service::<Options>().ok_or_else(|| err("the options service is not installed"))
}

fn count(vm: &Vm, k: impl Into<String>) {
    if let Ok(s) = service(vm) {
        s.borrow_mut().count(k);
    }
}

// ---------------------------------------------------------------------------------------------- value helpers

fn prop_value(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn set_prop(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    let p = vm.space.prop(class, name).ok_or_else(|| err(format!("no property {name}")))?;
    vm.space.write(o, PropAddr::scalar(p), v)?;
    Ok(())
}

fn field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (slot, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    s.fields.get(slot as usize).cloned()
}

fn with_fields(vm: &Vm, v: &Value, values: &[(&str, Value)]) -> Value {
    let Some(s) = v.as_struct() else { return v.clone() };
    let Some(layout) = vm.space.classes.struct_layout(s.ty) else { return v.clone() };
    let mut fields = s.fields.clone();
    for (name, x) in values {
        if let Some((slot, _)) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))
            && let Some(f) = fields.get_mut(slot as usize)
        {
            *f = x.clone();
        }
    }
    Value::structure(s.ty, fields)
}

fn int_of(v: Option<&Value>) -> Option<i32> {
    match v? {
        Value::Int(i) => Some(*i),
        Value::Byte(b) => Some(i32::from(*b)),
        Value::Float(f) => Some(*f as i32),
        Value::Bool(b) => Some(i32::from(*b)),
        _ => None,
    }
}

fn float_of(v: Option<&Value>) -> Option<f32> {
    match v? {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f32),
        Value::Byte(b) => Some(f32::from(*b)),
        _ => None,
    }
}

fn name_text(vm: &Vm, v: Option<&Value>) -> String {
    match v {
        Some(Value::Name(n)) => vm.space.names.text(*n).into_owned(),
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

fn array(v: Option<Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.as_ref().clone(),
        _ => Vec::new(),
    }
}

fn arg_int(c: &NativeCall<'_>, i: usize) -> Result<i32, VmError> {
    if i >= c.arg_count() {
        return Ok(0);
    }
    Ok(int_of(Some(c.arg(i)?)).unwrap_or(0))
}

// ------------------------------------------------------------------------------------------------- the schema

/// Reads the class defaults' `ProfileMappings` and `DefaultSettings` from the profile object.
pub fn read_schema(vm: &Vm, o: ObjRef) -> (BTreeMap<i32, Mapping>, BTreeMap<i32, ProfileValue>) {
    let mut mappings = BTreeMap::new();
    for m in array(prop_value(vm, o, "ProfileMappings")) {
        let Some(id) = int_of(field(vm, &m, "Id").as_ref()) else { continue };
        let value_ids = array(field(vm, &m, "ValueMappings"))
            .iter()
            .filter_map(|v| Some((int_of(field(vm, v, "Id").as_ref())?, name_text(vm, field(vm, v, "Name").as_ref()))))
            .collect();
        let range = (
            float_of(field(vm, &m, "MinVal").as_ref()).unwrap_or(0.0),
            float_of(field(vm, &m, "MaxVal").as_ref()).unwrap_or(0.0),
            float_of(field(vm, &m, "RangeIncrement").as_ref()).unwrap_or(0.0),
        );
        mappings.insert(
            id,
            Mapping {
                name: name_text(vm, field(vm, &m, "Name").as_ref()),
                mapping_type: int_of(field(vm, &m, "MappingType").as_ref()).unwrap_or(0) as u8,
                value_ids,
                range,
            },
        );
    }
    let mut defaults = BTreeMap::new();
    for d in array(prop_value(vm, o, "DefaultSettings")) {
        let Some(setting) = field(vm, &d, "ProfileSetting") else { continue };
        let Some(id) = int_of(field(vm, &setting, "PropertyId").as_ref()) else { continue };
        let Some(data) = field(vm, &setting, "Data") else { continue };
        let ty = int_of(field(vm, &data, "Type").as_ref()).unwrap_or(0);
        let v1 = int_of(field(vm, &data, "Value1").as_ref()).unwrap_or(0);
        // `ESettingsDataType` as UE3 declares it (UNVERIFIED for BL2): 5 a float held in Value1's bits, 4 a string
        // (its text is not in the defaults), others an int in Value1.
        let v = match ty {
            5 => ProfileValue::Float(f32::from_bits(v1 as u32)),
            4 => ProfileValue::Text(String::new()),
            _ => ProfileValue::Int(v1),
        };
        defaults.insert(id, v);
    }
    (mappings, defaults)
}

/// The profile object, made on first use (module notes).
fn profile_object(vm: &mut Vm, pc: Option<ObjRef>) -> Result<Option<ObjRef>, VmError> {
    if let Some(pc) = pc
        && let Some(Value::Object(Some(o))) = prop_value(vm, pc, "CachedProfileSettings")
    {
        return Ok(Some(o));
    }
    let existing = service(vm)?.borrow().object;
    let o = match existing {
        Some(o) => o,
        None => {
            let class = vm.find_class(PROFILE_CLASS)?;
            let o = ow_vm::interp::instantiate_from_defaults(vm, class)?;
            let (mappings, defaults) = read_schema(vm, o);
            let from_file = player_profile();
            let s = service(vm)?;
            let mut s = s.borrow_mut();
            s.object = Some(o);
            s.mappings = mappings;
            s.defaults = defaults;
            for (id, v) in from_file.values {
                if !settings::kept_in_file(id) {
                    s.extra.insert(id, v);
                }
            }
            for line in from_file.notes {
                s.count(line);
            }
            o
        }
    };
    if let Some(pc) = pc {
        set_prop(vm, pc, "CachedProfileSettings", Value::Object(Some(o)))?;
    }
    Ok(Some(o))
}

/// What the player's own `profile.bin` gave (BL2_MMO fork, decision 2026-12-14-03).
#[derive(Default)]
struct FromFile {
    values: Vec<(i32, ProfileValue)>,
    notes: Vec<String>,
}

/// BL2_MMO fork (decision 2026-12-14-03): the player's `profile.bin` beside the saves (`crate::world::saves::save_dir`)
/// seeds the profile's values, as the game reads its profile at start (read only; the file is never written). Ints,
/// floats and bytes are taken, strings as text; blobs and the 64-bit types are skipped and counted. The settings the
/// host's settings file keeps (the options pages) stay the file's.
fn player_profile() -> FromFile {
    let mut out = FromFile::default();
    let Some(dir) = crate::world::saves::save_dir() else {
        out.notes.push("profile.bin: no save folder".into());
        return out;
    };
    let path = dir.join("profile.bin");
    let Ok(bytes) = std::fs::read(&path) else {
        out.notes.push("profile.bin: not found beside the saves".into());
        return out;
    };
    match ow_save::sav::read_profile(&bytes) {
        Ok(list) => {
            let mut skipped = 0usize;
            for p in &list {
                let v = match &p.value {
                    ow_save::sav::ProfileData::Int(i) => ProfileValue::Int(*i),
                    ow_save::sav::ProfileData::Byte(b) => ProfileValue::Int(i32::from(*b)),
                    ow_save::sav::ProfileData::Float(f) => ProfileValue::Float(*f),
                    ow_save::sav::ProfileData::Text(t) => ProfileValue::Text(String::from_utf8_lossy(t).trim_end_matches('\0').to_string()),
                    _ => {
                        skipped += 1;
                        continue;
                    }
                };
                out.values.push((p.id, v));
            }
            out.notes.push(format!("profile.bin: {} settings read, {skipped} blob or 64-bit values skipped", list.len()));
        }
        Err(e) => out.notes.push(format!("profile.bin: not read: {e}")),
    }
    out
}

fn profile_get(vm: &Vm, id: i32) -> Option<ProfileValue> {
    if settings::kept_in_file(id)
        && let Some(v) = settings::with_live(|l| l.saved.profile.get(&id).cloned())
    {
        return Some(v);
    }
    let s = service(vm).ok()?;
    let s = s.borrow();
    s.extra.get(&id).or_else(|| s.defaults.get(&id)).cloned()
}

fn profile_set(vm: &Vm, id: i32, v: ProfileValue) -> bool {
    let Ok(s) = service(vm) else { return false };
    {
        let s = s.borrow();
        if let Some(m) = s.mappings.get(&id)
            && m.mapping_type == 3
            && let ProfileValue::Int(i) = v
            && !m.value_ids.iter().any(|(vid, _)| *vid == i)
        {
            return false;
        }
    }
    if settings::kept_in_file(id) {
        settings::update(true, |l| {
            l.saved.profile.insert(id, v);
        });
    } else {
        s.borrow_mut().extra.insert(id, v);
    }
    true
}

// ---------------------------------------------------------------------------------------------- registration

/// Binds a counted no-op only where nothing is bound yet (a later lane's real binding, or an earlier one, wins).
fn bind_noop_if_unbound(vm: &mut Vm, path: &str, what: &'static str, answer: Value) {
    let Ok(id) = vm.find_function(path) else {
        count(vm, format!("{path} not declared"));
        return;
    };
    if vm.is_bound(id) {
        return;
    }
    let f: NativeFn = Rc::new(move |c: &mut NativeCall<'_>| {
        count(c.vm, what);
        Ok(answer.clone())
    });
    if let Err(e) = vm.register_native_for(id, f) {
        count(vm, format!("{path} not bound: {}", e.to_string().lines().next().unwrap_or_default()));
    }
}

/// Binds (or replaces) one native; a function the install does not declare is counted, not fatal, so one missing
/// name does not leave the rest unbound.
fn bind(vm: &mut Vm, path: &str, f: impl Fn(&mut NativeCall<'_>) -> Result<Value, VmError> + 'static) -> Result<(), VmError> {
    let f: NativeFn = Rc::new(f);
    let r = vm.find_function(path).and_then(|id| if vm.is_bound(id) { vm.replace_native_for(id, f) } else { vm.register_native_for(id, f) });
    if let Err(e) = r {
        count(vm, format!("{path} not bound: {}", e.to_string().lines().next().unwrap_or_default()));
    }
    Ok(())
}

/// Installs the service and binds the natives (module notes). Call after the movie host's registration.
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    if vm.service::<Options>().is_none() {
        vm.add_service(Options::default())?;
    }
    vm.find_function(GET_PROFILE)?;
    vm.override_script(
        GET_PROFILE,
        Rc::new(|c: &mut NativeCall<'_>| {
            let pc = c.this;
            Ok(Value::Object(profile_object(c.vm, pc)?))
        }),
    )?;
    // GetProfileSettingValueId(Id, out ValueId, optional out ListIndex): the list index is the value's place in the
    // mapping's value list (the options pages show it as the spinner's choice).
    bind(vm, &format!("{STORAGE}.GetProfileSettingValueId"), |c| {
        let id = arg_int(c, 0)?;
        match profile_get(c.vm, id).and_then(|v| v.as_int()) {
            Some(v) => {
                c.set_out(1, Value::Int(v))?;
                if c.arg_count() > 2 {
                    let index = service(c.vm)?
                        .borrow()
                        .mappings
                        .get(&id)
                        .and_then(|m| m.value_ids.iter().position(|(vid, _)| *vid == v))
                        .unwrap_or(0);
                    c.set_out(2, Value::Int(index as i32))?;
                }
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingValueInt"), |c| {
        let id = arg_int(c, 0)?;
        match profile_get(c.vm, id).and_then(|v| v.as_int()) {
            Some(v) => {
                c.set_out(1, Value::Int(v))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingValueFloat"), |c| {
        let id = arg_int(c, 0)?;
        let v = match profile_get(c.vm, id) {
            Some(ProfileValue::Float(f)) => Some(f),
            Some(ProfileValue::Int(i)) => Some(i as f32),
            _ => None,
        };
        match v {
            Some(f) => {
                c.set_out(1, Value::Float(f))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingValue"), |c| {
        let id = arg_int(c, 0)?;
        let mapped = service(c.vm)?.borrow().mappings.get(&id).cloned();
        let text = match profile_get(c.vm, id) {
            Some(ProfileValue::Text(t)) => Some(t),
            Some(ProfileValue::Int(i)) => Some(
                mapped
                    .filter(|m| m.mapping_type == 3)
                    .and_then(|m| m.value_ids.iter().find(|(v, _)| *v == i).map(|(_, n)| n.clone()))
                    .unwrap_or_else(|| i.to_string()),
            ),
            Some(ProfileValue::Float(f)) => Some(format!("{f}")),
            None => None,
        };
        match text {
            Some(t) => {
                c.set_out(1, Value::Str(t.into()))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    for setter in ["SetProfileSettingValueId", "SetProfileSettingValueInt"] {
        bind(vm, &format!("{STORAGE}.{setter}"), move |c| {
            let (id, v) = (arg_int(c, 0)?, arg_int(c, 1)?);
            let ok = profile_set(c.vm, id, ProfileValue::Int(v));
            count(c.vm, format!("profile {id} set to {v}{}", if ok { "" } else { " refused" }));
            Ok(Value::Bool(ok))
        })?;
    }
    bind(vm, &format!("{STORAGE}.SetProfileSettingValueFloat"), |c| {
        let id = arg_int(c, 0)?;
        let f = float_of(Some(c.arg(1)?)).unwrap_or(0.0);
        Ok(Value::Bool(profile_set(c.vm, id, ProfileValue::Float(f))))
    })?;
    bind(vm, &format!("{STORAGE}.SetProfileSettingValue"), |c| {
        let id = arg_int(c, 0)?;
        let t = match c.arg(1)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        Ok(Value::Bool(profile_set(c.vm, id, ProfileValue::Text(t))))
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingName"), |c| {
        let id = arg_int(c, 0)?;
        let name = service(c.vm)?.borrow().mappings.get(&id).map(|m| m.name.clone()).unwrap_or_default();
        let n = c.vm.space.names.intern(if name.is_empty() { "None" } else { &name });
        Ok(Value::Name(n))
    })?;
    bind(vm, &format!("{STORAGE}.IsProfileSettingIdMapped"), |c| {
        let id = arg_int(c, 0)?;
        Ok(Value::Bool(service(c.vm)?.borrow().mappings.get(&id).is_some_and(|m| m.mapping_type == 3)))
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingMappingType"), |c| {
        let id = arg_int(c, 0)?;
        let t = service(c.vm)?.borrow().mappings.get(&id).map(|m| m.mapping_type);
        match t {
            Some(t) => {
                c.set_out(1, Value::Byte(t))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind(vm, &format!("{STORAGE}.GetProfileSettingRange"), |c| {
        let id = arg_int(c, 0)?;
        let r = service(c.vm)?.borrow().mappings.get(&id).map(|m| m.range);
        match r {
            Some((lo, hi, inc)) => {
                c.set_out(1, Value::Float(lo))?;
                c.set_out(2, Value::Float(hi))?;
                c.set_out(3, Value::Float(inc))?;
                if c.arg_count() > 4 {
                    c.set_out(4, Value::Byte(1))?;
                }
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    for getter in ["GetProfileSettingDefaultId", "GetProfileSettingDefaultInt"] {
        bind(vm, &format!("{PROFILE}.{getter}"), |c| {
            let id = arg_int(c, 0)?;
            let d = service(c.vm)?.borrow().defaults.get(&id).and_then(ProfileValue::as_int);
            match d {
                Some(v) => {
                    c.set_out(1, Value::Int(v))?;
                    Ok(Value::Bool(true))
                }
                None => Ok(Value::Bool(false)),
            }
        })?;
    }
    bind(vm, &format!("{PROFILE}.GetProfileSettingDefaultFloat"), |c| {
        let id = arg_int(c, 0)?;
        let d = match service(c.vm)?.borrow().defaults.get(&id) {
            Some(ProfileValue::Float(f)) => Some(*f),
            Some(ProfileValue::Int(i)) => Some(*i as f32),
            _ => None,
        };
        match d {
            Some(f) => {
                c.set_out(1, Value::Float(f))?;
                Ok(Value::Bool(true))
            }
            None => Ok(Value::Bool(false)),
        }
    })?;
    bind(vm, &format!("{SYSTEM}.LoadSystemSettings"), |c| {
        if let Some(this) = c.this {
            load_system_settings(c.vm, this)?;
        }
        count(c.vm, "system settings loaded into the menu");
        Ok(Value::None)
    })?;
    bind(vm, &format!("{SYSTEM}.UpdateTextureFade"), |c| {
        count(c.vm, "texture fade asked (the host has no texture fade-in)");
        Ok(Value::None)
    })?;
    vm.find_function(&format!("{SYSTEM}.UpdateSystemOption"))?;
    vm.wrap_script(
        &format!("{SYSTEM}.UpdateSystemOption"),
        Rc::new(|vm: &mut Vm, this: Option<ObjRef>, body: &mut ScriptBody<'_>| -> Result<CallResult, VmError> {
            let r = body(vm)?;
            if let Some(this) = this {
                take_choices(vm, this);
            }
            Ok(r)
        }),
    )?;
    // The colour blind mode the globals hold (stand-in: the game keeps it in the globals object natively, not read).
    // Starts from profile 16 (stored 1..4 for modes 0..3, as SetColorBlindModeProfileSetting writes it).
    bind(vm, "WillowGame.WillowGlobals.GetColorBlindMode", |c| {
        let mode = service(c.vm)?.borrow().colour_blind;
        let mode = mode.unwrap_or_else(|| profile_get(c.vm, 16).and_then(|v| v.as_int()).map_or(0, |v| (v - 1).clamp(0, 3)));
        Ok(Value::Int(mode))
    })?;
    bind(vm, "WillowGame.WillowGlobals.SetColorBlindMode", |c| {
        let mode = arg_int(c, 0)?;
        service(c.vm)?.borrow_mut().colour_blind = Some(mode);
        count(c.vm, "colour blind mode set (loot beam and card colours are not drawn by the host)");
        Ok(Value::None)
    })?;
    // The view distance the video page applies on leaving (`SetGlobalViewDistance(choice)`). Lane R2-OPTIONS: the
    // host's cull distances take the `ViewDistance` choice the page's `SCALE SET` already stored
    // (crate::settings::draw_scales); this call names the same choice, so it is counted.
    bind(vm, "WillowGame.WillowPlayerController.SetGlobalViewDistance", |c| {
        let v = arg_int(c, 0)?;
        count(c.vm, format!("global view distance {v} (the cull distances take the ViewDistance choice)"));
        Ok(Value::None)
    })?;
    // Lane R2-OPTIONS: after the menu's own close (`OptionsGFxMovie.OnClose`: save, `SetSettingsFromProfile`, the
    // decal cap), what the original applies on close takes the saved values (crate::settings::options_closed).
    if vm.find_function(ON_CLOSE).is_ok() {
        vm.wrap_script(
            ON_CLOSE,
            Rc::new(|vm: &mut Vm, _this: Option<ObjRef>, body: &mut ScriptBody<'_>| -> Result<CallResult, VmError> {
                let r = body(vm)?;
                settings::options_closed();
                count(vm, "options closed: the on-close settings applied");
                Ok(r)
            }),
        )?;
    } else {
        count(vm, format!("{ON_CLOSE} not declared"));
    }
    // The volume sliders' sample sounds (`Play*VolumeSound` / `StopLoopingSound`): the host has no audio; counted.
    for native in ["WillowGame.WillowPlayerController.StopLoopingSound"] {
        bind(vm, native, |c| {
            count(c.vm, "a volume sample sound (no audio)");
            Ok(Value::None)
        })?;
    }
    // What the options' save (`SetSettingsFromProfile`, `OnClose`) calls that the host does not do yet: counted
    // no-ops where nothing else binds them (stand-ins; the values stay in the settings file).
    for (path, what) in [
        ("Engine.PlayerController.SetShowSubtitles", "subtitles flag set (the host draws no subtitles yet)"),
        ("WillowGame.WillowPlayerController.DirtyViewPoint", "view point marked dirty (no-op)"),
        ("WillowGame.WillowPlayerController.UnpackBadassRewardArray", "badass rewards unpacked (the profile holds none)"),
        ("WillowGame.WillowPlayerController.SetAudioProfileAkRtpc", "an audio volume RTPC set (no audio)"),
        ("Engine.DecalManager.ClearAllPoolComponents", "the decal pool cleared (no-op)"),
    ] {
        bind_noop_if_unbound(vm, path, what, Value::None);
    }
    // `Engine.GetEngine()` (static): the world's engine object (`ow_world::world::online::EngineObject`) where the
    // world has one, else None; the save's audio step writes the engine's volumes into it. Bound only where unbound.
    if let Ok(id) = vm.find_function("Engine.Engine.GetEngine")
        && !vm.is_bound(id)
    {
        let f: NativeFn = Rc::new(|c: &mut NativeCall<'_>| {
            let e = c.vm.service::<ow_world::world::online::EngineObject>().and_then(|e| e.try_borrow().ok().map(|e| e.0));
            Ok(Value::Object(e))
        });
        if let Err(e) = vm.register_native_for(id, f) {
            count(vm, format!("Engine.GetEngine not bound: {e}"));
        }
    }
    // BL2_MMO fork (decision 2026-12-14-21): `BadassRanksPerToken(Tokens)`, the badass rank `Tokens` tokens need, in
    // our words from the executable: 0 for no tokens; otherwise the token count goes into global attribute slot 1
    // (`GlobalAttributeValueResolver`) and the globals definition's `BadassRanksForToken` is evaluated against the
    // first local player, truncated. The stand-in that answered 0 made `SetupBadassInfo`'s search for the next token
    // loop until the step limit (the rank needed never grew).
    let _ = bind(vm, "WillowGame.WillowPlayerController.BadassRanksPerToken", badass_ranks_per_token);
    // BL2_MMO fork (decision 2026-12-14-21): `TryUpdateProfileCounts()`, reached when the options screen closes. In our
    // words from the executable: it compares counts kept in the player's profile with ones kept per save slot and
    // copies the newer over, returning true; without the profile's data it returns false and changes nothing. The
    // host keeps no such profile data, so false (UNVERIFIED stand-in: the profile path is not modelled).
    let _ = bind(vm, "WillowGame.WillowPlayerController.TryUpdateProfileCounts", |_c| Ok(Value::Bool(false)));
    // Lane R2-OPTIONS: the keyboard bindings by the game's action names (crate::settings::bindings): the defaults from
    // the globals' input device collection, the stored rebinding applied, and the two `WillowPlayerInput` natives the
    // keyboard page asks (stand-ins; the natives are not read).
    match read_default_bindings(vm) {
        Ok(defaults) => {
            let n = defaults.len();
            let text = match profile_get(vm, settings::ids::KEY_REBINDING) {
                Some(ProfileValue::Text(t)) => t,
                _ => String::new(),
            };
            settings::bindings::set_defaults(defaults, &text);
            count(vm, format!("key bindings: {n} action defaults read, rebinding of {} pairs applied", settings::bindings::parse_rebinding(&text).len()));
            // BL2_MMO fork (diagnosis): what the play keys are bound to.
            let sample: Vec<String> = ["W", "A", "S", "D", "SpaceBar", "LeftShift", "R", "C", "LeftControl", "E", "Escape", "Tab", "I", "M", "K", "L", "P", "F"]
                .iter()
                .map(|k| format!("{k}={:?}", settings::bindings::actions_for_key(k)))
                .collect();
            count(vm, format!("key bindings, play keys: {}", sample.join(" ")));
        }
        Err(e) => count(vm, format!("key bindings not read: {e}")),
    }
    // GetKeyForAction(ActionName, ..., bDefault): the page's populate and reset ask with the third argument empty (the
    // key now), its leaving with it true (the default, the left half of each rebinding pair).
    bind(vm, "WillowGame.WillowPlayerInput.GetKeyForAction", |c| {
        let action = name_text(c.vm, Some(c.arg(0)?));
        let default = c.arg_count() > 2 && matches!(c.arg(2)?, Value::Bool(true));
        let key = settings::bindings::key_for_action(&action, default).unwrap_or_else(|| "None".into());
        Ok(Value::Name(c.vm.space.names.intern(&key)))
    })?;
    bind(vm, "WillowGame.WillowPlayerInput.SetKeyRebindings", |c| {
        let text = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        settings::bindings::apply_rebinding(&text);
        count(c.vm, "key rebinding applied to the play bindings");
        Ok(Value::None)
    })?;
    // No PhysX in the host: the GPU question answers false (stand-in, UNVERIFIED; the game asks the PhysX runtime).
    bind(vm, "GearboxFramework.GearboxGlobals.HasPhysXCapableGPU", |_| Ok(Value::Bool(false)))?;
    bind(vm, CONSOLE, |c| {
        let text = match c.arg(0)? {
            Value::Str(s) => s.to_string(),
            _ => String::new(),
        };
        let what = console_command(&text);
        count(c.vm, what);
        Ok(Value::Str("".into()))
    })?;
    Ok(())
}

/// Lane R2-OPTIONS: the globals definition the keyboard page reads its devices from (`GetGlobalsDefinition`, the
/// object the installed packages name).
const GLOBALS: &str = "GD_Globals.General.Globals";

/// Lane R2-OPTIONS: each action's default key, as the keyboard page's script reads them: the globals'
/// `InputDeviceCollection`, its `PCInputDevices`, each device's `Axes` (`AxisName`, `ActionName`) and `Buttons`
/// (`KeyName`, the press, tap and hold actions' `ActionName`).
pub fn read_default_bindings(vm: &mut Vm) -> Result<Vec<settings::bindings::DefaultBinding>, String> {
    use settings::bindings::DefaultBinding;
    let object = |vm: &mut Vm, path: &str| -> Option<ObjRef> {
        let parsed = ow_core::ObjectPath::parse(path).ok()?;
        let found = vm.defs.find(&mut vm.space, &parsed);
        vm.log.extend(vm.defs.take_log());
        let o = found.ok()??;
        let _ = vm.defs.ensure_loaded(&mut vm.space, o);
        Some(o)
    };
    let obj_of = |vm: &mut Vm, v: Option<Value>| -> Option<ObjRef> {
        match v? {
            Value::Object(Some(o)) => {
                let _ = vm.defs.ensure_loaded(&mut vm.space, o);
                Some(o)
            }
            _ => None,
        }
    };
    let globals = object(vm, GLOBALS).ok_or_else(|| format!("{GLOBALS} not found"))?;
    let collection = obj_of(vm, prop_value(vm, globals, "InputDeviceCollection")).ok_or("no InputDeviceCollection")?;
    let mut out = Vec::new();
    for device in array(prop_value(vm, collection, "PCInputDevices")) {
        let Some(device) = obj_of(vm, Some(device)) else { continue };
        for axis in array(prop_value(vm, device, "Axes")) {
            let key = name_text(vm, field(vm, &axis, "AxisName").as_ref());
            let action = name_text(vm, field(vm, &axis, "ActionName").as_ref());
            if !key.is_empty() && !action.is_empty() && action != "None" {
                out.push(DefaultBinding { action, key });
            }
        }
        for button in array(prop_value(vm, device, "Buttons")) {
            let key = name_text(vm, field(vm, &button, "KeyName").as_ref());
            for list in ["PressActions", "TapActions", "HoldActions"] {
                for a in array(field(vm, &button, list)) {
                    let Some(a) = obj_of(vm, Some(a)) else { continue };
                    let action = name_text(vm, prop_value(vm, a, "ActionName").as_ref());
                    if !key.is_empty() && !action.is_empty() && action != "None" {
                        out.push(DefaultBinding { action, key: key.clone() });
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err("the devices hold no bindings".into());
    }
    Ok(out)
}

/// Fills the menu's `SystemOptions` (and `SupportedResolutions`) from the settings (module notes).
pub fn load_system_settings(vm: &mut Vm, this: ObjRef) -> Result<(), VmError> {
    let (saved, window_now, vsync_now) = settings::with_live(|l| (l.saved.clone(), l.window_now, l.vsync_now));
    let list = settings::resolutions((window_now.width, window_now.height));
    let res_index = list.iter().position(|&r| r == (window_now.width, window_now.height)).unwrap_or(0) as i32;
    let mut options = array(prop_value(vm, this, "SystemOptions"));
    for o in &mut options {
        let name = name_text(vm, field(vm, o, "Name").as_ref());
        let curr = match name.as_str() {
            "Resolution" => {
                let strings: Vec<Value> = list.iter().map(|(w, h)| Value::Str(format!("{w}x{h}").into())).collect();
                *o = with_fields(
                    vm,
                    o,
                    &[("ValueCount", Value::Int(list.len() as i32)), ("ValueStrings", Value::array(strings))],
                );
                res_index
            }
            "Fullscreen" => window_now.mode(),
            "VSync" => i32::from(!vsync_now),
            other => match saved.choice(other) {
                Some(c) => c,
                None => continue,
            },
        };
        *o = with_fields(vm, o, &[("CurrValue", Value::Int(curr))]);
    }
    set_prop(vm, this, "SystemOptions", Value::array(options))?;
    if let Some(sid) = resolution_struct(vm) {
        let zero = vm.space.classes.struct_defaults(sid).map_err(|e| err(e.to_string()))?;
        let rows: Vec<Value> = list
            .iter()
            .map(|&(w, h)| with_fields(vm, &zero, &[("Width", Value::Int(w as i32)), ("Height", Value::Int(h as i32))]))
            .collect();
        set_prop(vm, this, "SupportedResolutions", Value::array(rows))?;
    }
    Ok(())
}

fn resolution_struct(vm: &Vm) -> Option<StructId> {
    vm.space.classes.struct_by_path(&format!("{SYSTEM}.Resolution"))
}

/// Takes the choices `UpdateSystemOption` stored into the settings (all but the queued resolution, window mode and
/// vsync, which reach the settings through the console commands).
fn take_choices(vm: &Vm, this: ObjRef) {
    let mut changed = Vec::new();
    let saved = settings::current();
    for o in array(prop_value(vm, this, "SystemOptions")) {
        let name = name_text(vm, field(vm, &o, "Name").as_ref());
        if matches!(name.as_str(), "Resolution" | "Fullscreen" | "VSync") {
            continue;
        }
        let Some(curr) = int_of(field(vm, &o, "CurrValue").as_ref()) else { continue };
        if saved.choice(&name).is_some_and(|c| c != curr) {
            changed.push((name, curr));
        }
    }
    if !changed.is_empty() {
        settings::update(true, |l| {
            for (n, v) in &changed {
                l.saved.set_choice(n, *v);
            }
        });
        count(vm, format!("system options saved: {}", changed.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(", ")));
    }
}

/// Applies one console command to the settings and says what it did (the count's key).
pub fn console_command(text: &str) -> String {
    match settings::parse_command(text) {
        Command::ScaleSet(key, value) => {
            let lower = key.to_ascii_lowercase();
            let num = value.trim().parse::<u32>().ok().filter(|v| *v > 0);
            let truth = matches!(value.to_ascii_lowercase().as_str(), "true" | "1");
            match lower.as_str() {
                "resx" | "resy" => {
                    let Some(v) = num else { return format!("SCALE SET {key} with a bad value") };
                    settings::update(true, |l| {
                        if lower == "resx" {
                            l.saved.window.width = v;
                        } else {
                            l.saved.window.height = v;
                        }
                    });
                }
                "fullscreen" => settings::update(true, |l| {
                    l.saved.window.fullscreen = truth;
                    l.window_now.fullscreen = truth;
                }),
                "windowedfullscreen" => settings::update(true, |l| {
                    l.saved.window.windowed_fullscreen = truth;
                    l.window_now.windowed_fullscreen = truth;
                }),
                _ => match settings::choice_from_scale_set(&key, &value) {
                    Some((name, choice)) => settings::update(true, |l| {
                        l.saved.set_choice(name, choice);
                        if name == "VSync" {
                            l.vsync_now = choice % 2 == 0;
                        }
                    }),
                    None => return format!("SCALE SET {key} not applied (no host setting)"),
                },
            }
            format!("SCALE SET {key}")
        }
        Command::SetRes { width, height, mode } => {
            settings::update(false, |l| {
                l.window_now.width = width;
                l.window_now.height = height;
                match mode {
                    Some('f') => l.window_now.set_mode(0),
                    Some('w') => l.window_now.set_mode(1),
                    Some('z') => l.window_now.set_mode(2),
                    _ => {}
                }
            });
            "SetRes (the window now; saved once confirmed)".into()
        }
        // Lane R2-OPTIONS: the post chain's output takes it (crate::settings::display_gamma).
        Command::Gamma(g) => {
            settings::set_gamma_now(g);
            "gamma (the post chain's output gamma)".into()
        }
        Command::Other(t) => {
            let verb = t.split_whitespace().next().unwrap_or("").to_string();
            format!("console command `{verb}` not hosted")
        }
    }
}

#[cfg(test)]
mod tests;

/// `WillowPlayerController.BadassRanksPerToken(Tokens)` (decision 2026-12-14-21; the binding's note). Missing data (no
/// globals, no `BadassRanksForToken`) answers 0, as the executable does without the globals.
fn badass_ranks_per_token(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let tokens = match c.arg(0)? {
        Value::Int(n) => *n,
        _ => 0,
    };
    if tokens <= 0 {
        return Ok(Value::Int(0));
    }
    let globals = {
        let Ok(path) = ow_core::ObjectPath::parse(GLOBALS) else { return Ok(Value::Int(0)) };
        let found = c.vm.defs.find(&mut c.vm.space, &path);
        c.vm.log.extend(c.vm.defs.take_log());
        let Ok(Some(o)) = found else { return Ok(Value::Int(0)) };
        let _ = c.vm.defs.ensure_loaded(&mut c.vm.space, o);
        c.vm.log.extend(c.vm.defs.take_log());
        o
    };
    let player = c.this;
    let sys = c.vm.attrs.clone();
    let mut cx = ow_attr::api::EvalCx::new(c.vm);
    let Ok(v) = ow_attr::eval::required(&mut cx, globals, "BadassRanksForToken") else { return Ok(Value::Int(0)) };
    let Ok(data) = ow_attr::eval::init_data(cx.world.parts().space, &v) else { return Ok(Value::Int(0)) };
    cx.world.global_slots().set(1, tokens as f32).map_err(|e| VmError::Script {
        function: "WillowPlayerController.BadassRanksPerToken".into(),
        message: e.to_string(),
    })?;
    let f = sys.evaluate_init(&data, player, None, &mut cx).map_err(|e| VmError::Script {
        function: "WillowPlayerController.BadassRanksPerToken".into(),
        message: e.to_string(),
    })?;
    Ok(Value::Int(f.trunc() as i32))
}
