//! BL2_MMO fork (AI-assisted, Claude Code). `Skill.AddSkillEffect` and `Skill.AdjustModifiers`, coded from
//! NATIVE_SKILL_EFFECTS_AND_CONSTRAINTS.md section 2.2 (upstream's `ow-skills` leaves both unbound: the applied-effect
//! record was not named when it was written; the packages now name it `Skill.AppliedSkillEffect`, with `EffectData`,
//! `Modifier` and `Contexts`). Loading a save reaches them: `HandleBadassSkillActivation` activates the Badass Rank
//! skill. **Every rule is UNVERIFIED in game**; the note's confidence applies.
//!
//! **AddSkillEffect(EffectInstigator, out EffectData)**: a new `AppliedSkillEffect` appended to `SkillEffects`, carrying
//! a copy of the effect data and a new `Core.AttributeModifier` owned by the skill (`Type` the data's `ModifierType`,
//! `Value` from `CalculateModifierValue` at the skill's `Grade`, with the instigator as the context source); then the
//! entry's contexts (`UpdateSkillEffectContexts`). It attaches nothing.
//!
//! **UpdateSkillEffectContexts** (the parts ported): nothing when the instigator or `AttributeToModify` is None; the
//! sources are the skill itself when the attribute's first context resolver is a `SkillAttributeContextResolver`, else
//! the instigator when `bIncludeSelfAsTarget` or the target is Self, and `AdditionalSkillTarget` when set; each source
//! resolved through the attribute (`ResolveContexts`) into `Contexts`; `NextContextUpdateTime` = world time +
//! `SkillEffectUpdateIterval`. Not ported, each `NotYet`: a `TargetInstanceDataName` redirect, pets, the scans for
//! allies and enemies, and the ranked selection (`TargetCriteria` 1).
//!
//! **AdjustModifiers(Mode, bSuppressNotify)**: nothing without a definition or an instigator; for every entry with an
//! attribute and every context: mode 0 adds the modifier, mode 1 adds it to non-simple attributes only, mode 2 removes it
//! from non-simple attributes only (upstream's `AddAttributeModifier` / `RemoveAttributeModifier`).

use ow_attr::api::EvalCx;
use ow_core::NotYet;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::value::Value;
use ow_vm::api::{NativeCall, Vm};
use ow_vm::error::VmError;

const RECORD: &str = "NATIVE_SKILL_EFFECTS_AND_CONSTRAINTS.md section 2.2";

fn read(vm: &Vm, o: ObjRef, name: &str) -> Option<Value> {
    let class = vm.space.heap.get(o).ok()?.class;
    let p = vm.space.prop(class, name)?;
    vm.space.read(o, PropAddr::scalar(p)).ok().cloned()
}

fn write(vm: &mut Vm, o: ObjRef, name: &str, v: Value) -> Result<(), VmError> {
    let class = vm.space.heap.get(o)?.class;
    if let Some(p) = vm.space.prop(class, name) {
        vm.space.write(o, PropAddr::scalar(p), v)?;
    }
    Ok(())
}

fn obj(v: Option<Value>) -> Option<ObjRef> {
    match v {
        Some(Value::Object(o)) => o,
        _ => None,
    }
}

fn field(vm: &Vm, v: &Value, name: &str) -> Option<Value> {
    let s = v.as_struct()?;
    let layout = vm.space.classes.struct_layout(s.ty)?;
    let (slot, _) = layout.fields().find(|(_, d)| vm.space.names.text(d.name).eq_ignore_ascii_case(name))?;
    s.fields.get(slot as usize).cloned()
}

fn int_of(v: Option<Value>) -> i32 {
    match v {
        Some(Value::Int(i)) => i,
        Some(Value::Byte(b)) => i32::from(b),
        Some(Value::Float(f)) => f as i32,
        _ => 0,
    }
}

fn truth(v: Option<Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

fn name_set(vm: &Vm, v: Option<Value>) -> bool {
    match v {
        Some(Value::Name(n)) => !vm.space.names.text(n).eq_ignore_ascii_case("None"),
        _ => false,
    }
}

fn not_ported(what: &str) -> VmError {
    NotYet::not_read(format!("UpdateSkillEffectContexts: {what}"), RECORD).into()
}

fn attr_err(e: impl std::fmt::Display) -> VmError {
    VmError::Script { function: "Skill.AdjustModifiers".to_string(), message: e.to_string() }
}

/// The contexts of one effect (module notes, `UpdateSkillEffectContexts`).
fn effect_contexts(vm: &mut Vm, skill: ObjRef, instigator: Option<ObjRef>, data: &Value) -> Result<Vec<ObjRef>, VmError> {
    let Some(instigator) = instigator else { return Ok(Vec::new()) };
    let Some(attr) = obj(field(vm, data, "AttributeToModify")) else { return Ok(Vec::new()) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, attr);
    let first_resolver = match read(vm, attr, "ContextResolverChain") {
        Some(Value::Array(a)) => a.first().and_then(|v| if let Value::Object(o) = v { *o } else { None }),
        _ => None,
    };
    let skill_shortcut = first_resolver.is_some_and(|r| {
        let _ = vm.defs.ensure_loaded(&mut vm.space, r);
        let class = vm.space.heap.get(r).map(|o| o.class).ok();
        let base = vm.space.classes.by_path("WillowGame.SkillAttributeContextResolver");
        matches!((class, base), (Some(c), Some(b)) if vm.space.classes.is_child_of(c, b))
    });
    let mut sources = Vec::new();
    if skill_shortcut {
        sources.push(skill);
    } else {
        if name_set(vm, field(vm, data, "TargetInstanceDataName")) {
            return Err(not_ported("a TargetInstanceDataName redirect"));
        }
        let target = int_of(field(vm, data, "EffectTarget"));
        if truth(field(vm, data, "bIncludeSelfAsTarget")) || target == 1 {
            sources.push(instigator);
        }
        if target == 5 {
            return Err(not_ported("the instigator's pets"));
        }
        if let Some(extra) = obj(read(vm, skill, "AdditionalSkillTarget")) {
            sources.push(extra);
        }
        match (int_of(field(vm, data, "TargetCriteria")), target) {
            (0, 2..=4) => return Err(not_ported("the ally and enemy scans")),
            (0, _) => {}
            _ => return Err(not_ported("the ranked target selection")),
        }
    }
    let sys = vm.attrs.clone();
    let mut contexts = Vec::new();
    for s in sources {
        let found = sys.resolve_contexts(attr, Some(s), &mut EvalCx::new(vm)).map_err(attr_err)?;
        contexts.extend(found);
    }
    Ok(contexts)
}

fn add_skill_effect(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(skill) = c.this else { return Ok(Value::None) };
    let instigator = match c.arg(0)? {
        Value::Object(o) => *o,
        _ => None,
    };
    let data = c.arg(1)?.clone();
    let vm = &mut *c.vm;
    let grade = int_of(read(vm, skill, "Grade"));
    let value = ow_skills::action_skill::calculate_modifier_value(vm, &data, grade, instigator)?;
    let modifier_class = vm.find_class("Core.AttributeModifier")?;
    let modifier = ow_vm::interp::instantiate_from_defaults(vm, modifier_class)?;
    if let Some(t) = field(vm, &data, "ModifierType") {
        write(vm, modifier, "Type", t)?;
    }
    write(vm, modifier, "Value", Value::Float(value))?;
    let contexts = effect_contexts(vm, skill, instigator, &data)?;
    let Some(PropKind::Array(inner)) = ({
        let class = vm.space.heap.get(skill)?.class;
        vm.space.prop(class, "SkillEffects").and_then(|p| vm.space.classes.decl(p).map(|d| d.kind.clone()))
    }) else {
        return Ok(Value::None);
    };
    let PropKind::Struct(ty) = *inner else { return Ok(Value::None) };
    let Value::Struct(zero) = vm.space.classes.zero_value(&PropKind::Struct(ty)) else { return Ok(Value::None) };
    let mut fields = zero.fields.clone();
    if let Some(layout) = vm.space.classes.struct_layout(ty) {
        for (slot, d) in layout.fields() {
            let name = vm.space.names.text(d.name).to_string();
            let v = match name.as_str() {
                "EffectData" => data.clone(),
                "Modifier" => Value::Object(Some(modifier)),
                "Contexts" => Value::Array(std::rc::Rc::new(contexts.iter().map(|o| Value::Object(Some(*o))).collect())),
                _ => continue,
            };
            if let Some(f) = fields.get_mut(slot as usize) {
                *f = v;
            }
        }
    }
    let mut list = match read(vm, skill, "SkillEffects") {
        Some(Value::Array(a)) => a.to_vec(),
        _ => Vec::new(),
    };
    list.push(Value::structure(ty, fields));
    write(vm, skill, "SkillEffects", Value::Array(std::rc::Rc::new(list)))?;
    // NextContextUpdateTime: the world time plus the definition's update interval.
    let now = obj(read(vm, skill, "SkillInstigator"))
        .and_then(|i| obj(read(vm, i, "WorldInfo")))
        .and_then(|wi| match read(vm, wi, "TimeSeconds") {
            Some(Value::Float(f)) => Some(f),
            _ => None,
        })
        .unwrap_or(0.0);
    let interval = obj(read(vm, skill, "Definition"))
        .and_then(|d| match read(vm, d, "SkillEffectUpdateIterval") {
            Some(Value::Float(f)) => Some(f),
            _ => None,
        })
        .unwrap_or(0.0);
    write(vm, skill, "NextContextUpdateTime", Value::Float(now + interval))?;
    Ok(Value::None)
}

fn adjust_modifiers(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(skill) = c.this else { return Ok(Value::None) };
    let mode = match c.arg(0)? {
        Value::Byte(b) => i32::from(*b),
        Value::Int(i) => *i,
        _ => 0,
    };
    let suppress = matches!(c.arg(1)?, Value::Bool(true));
    let vm = &mut *c.vm;
    if obj(read(vm, skill, "Definition")).is_none() || obj(read(vm, skill, "SkillInstigator")).is_none() {
        return Ok(Value::None);
    }
    let entries = match read(vm, skill, "SkillEffects") {
        Some(Value::Array(a)) => a.to_vec(),
        _ => Vec::new(),
    };
    let sys = vm.attrs.clone();
    for e in entries {
        let Some(data) = field(vm, &e, "EffectData") else { continue };
        let Some(attr) = obj(field(vm, &data, "AttributeToModify")) else { continue };
        let Some(modifier) = obj(field(vm, &e, "Modifier")) else { continue };
        let simple = truth(read(vm, attr, "bIsSimpleAttribute"));
        let contexts: Vec<ObjRef> = match field(vm, &e, "Contexts") {
            Some(Value::Array(a)) => a.iter().filter_map(|v| if let Value::Object(o) = v { *o } else { None }).collect(),
            _ => Vec::new(),
        };
        for ctx in contexts {
            match mode {
                0 => {
                    sys.add_modifier(attr, Some(ctx), modifier, suppress, &mut EvalCx::new(vm)).map_err(attr_err)?;
                }
                1 if !simple => {
                    sys.add_modifier(attr, Some(ctx), modifier, suppress, &mut EvalCx::new(vm)).map_err(attr_err)?;
                }
                2 if !simple => {
                    sys.remove_modifier(attr, Some(ctx), modifier, suppress, &mut EvalCx::new(vm)).map_err(attr_err)?;
                }
                _ => {}
            }
        }
    }
    Ok(Value::None)
}

/// `Skill.NotifySkillEvent(Event, ...)`: the event-response machinery for skills whose definition has `EventResponses`
/// (NATIVE_SKILLS.md, "Not read yet"). A definition with none has nothing to respond with, so nothing happens; with
/// responses it stops as NotYet.
fn notify_skill_event(c: &mut NativeCall<'_>) -> Result<Value, VmError> {
    let Some(skill) = c.this else { return Ok(Value::None) };
    let vm = &mut *c.vm;
    let Some(def) = obj(read(vm, skill, "Definition")) else { return Ok(Value::None) };
    let _ = vm.defs.ensure_loaded(&mut vm.space, def);
    match read(vm, def, "EventResponses") {
        Some(Value::Array(a)) if !a.is_empty() => Err(NotYet::not_read("Skill.NotifySkillEvent on a skill with event responses", "NATIVE_SKILLS.md").into()),
        _ => Ok(Value::None),
    }
}

/// Binds the natives (module notes).
pub fn register(vm: &mut Vm) -> Result<(), VmError> {
    use ow_combat::hit::bind_fn;
    bind_fn(vm, "WillowGame.Skill.NotifySkillEvent", notify_skill_event)?;
    bind_fn(vm, "WillowGame.Skill.AddSkillEffect", add_skill_effect)?;
    bind_fn(vm, "WillowGame.Skill.AdjustModifiers", adjust_modifiers)?;
    Ok(())
}
