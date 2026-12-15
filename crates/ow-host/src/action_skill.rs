//! Lane R5-PHASELOCK (BL2_MMO fork, AI-assisted, Claude Code). Maya's action skill, Phaselock, cast in the play mode:
//! the key, the target, the lift and hold, the release, the cooldown pool, the HUD's cooldown icon and lock bar, and
//! the cast's first-person special move. Decision: [`RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running game
//! or decoded with REA, and nothing stands in for them. The script was read with `research/script_disasm.py`
//! (listings under ignored `local/analysis/r5-phaselock/`, none reproduced); the natives from the own-words records
//! named on each rule. **Every rule is UNVERIFIED in the running game** unless it says how it was confirmed; the live
//! confirmations quoted are the records' (the 2026-10-02 and 2026-11-12 sessions), not this host's.
//!
//! **What is read from the packages** ([`read`]): the action's name from `InputAction_ActionSkill` (the key the game's
//! devices bind to it is `crate::settings::bindings`'); `Skill_Phaselock` through `ow_skills::skills::read_skill`
//! (grade rules, toggle flag, constraints, archetype); the archetype's `LiftDuration`, `LockFadeOutTime`,
//! `ReleaseBufferTime`, `LiftBobAmplitude`, `LiftBobFrequency`, `LiftSnapHeightPct`, `LiftSnapTimePct`,
//! `LockDurationFormula` (reduced by `ow_skills::skills::Reader`), `DefaultPhaseLockDef` and `LiftBodyMap` (each
//! definition's `HeightFromGround`, `DropTime` and its `LiftAnim`, `LoopAnim` and `DropAnim` special moves), and
//! `PhaselockSMD_Hit` / `PhaselockSMD_Miss` with their `FirstPersonSM` (the arms clip, node, blends and rate) and the
//! clip's `SequenceLength` in Maya's first-person AnimSet; the class's `SkillCooldownPoolDefinition`
//! (`crate::loadout::read_pool_definition`: `BaseMaxValue` and `BaseConsumptionRate`); the two helper skills'
//! effects (`Skill_Phaselock_CooldownManager`, `Skill_Phaselock_DiminishingReturns`); `GD_Autoaim.Default`; Maya's
//! pawn archetype's `Allegiance`; and, for each pawn archetype the world placed, its `Allegiance`, `bAutoAimTarget`,
//! `bHidden`, collision height, `BaseEyeHeight` and `BodyClass` (for its Phaselock definition). A value that does not
//! read makes the skill not castable (every refusal says which value), never a stand-in number.
//!
//! **The cast** ([`ActionSkill::step`], the order of NATIVE_ACTION_SKILL.md sections 1, 2, 4, 5, 7 and 10 and the
//! script read here):
//! - a press (the bound key, or a play-script segment named `phaselock`) asks the auto-aim strategy for its best
//!   target this frame (NATIVE_PHASELOCK_TARGETING.md sections 2-3, `ow_skills::phaselock::score`) among the world's
//!   pawns that are auto-aim targets; no client-side refusal;
//! - `ServerStartActionSkill`: a ladder refuses first (the play mover has no ladder); no action skill: nothing; on
//!   cooldown (`pool > 0`) or active: nothing (Phaselock is not `bCanBeToggledOff` and allows no active or cooldown
//!   ability); else `ActivateSkill` with the grade: the grade test (`bSubjectToGradeRules` and grade 0 refuses
//!   silently), then the activation constraints (weapon action available, healthy, not in a vehicle);
//! - `LiftActionSkill.OnActionSkillStarted`: with a target, `SkillDuration = LiftDuration + LockDuration x
//!   TimeScale(target)` and the hit or miss special move (`GetPlayerAnimation`); then `SelectTarget`: a target that is
//!   not friendly to Maya (`Pawn.IsFriendly`, NATIVE_IS_FRIENDLY.md), alive and well and not already phaselocked is
//!   lifted when `CanLiftTargetIf` passes, blocked when it does not; any other is a fizzle;
//! - the delegate then refills the cooldown pool (`StartActiveSkillCooldown`); the cooldown manager (switched on by
//!   `OnSelectedTarget`) stops its drain until the release; a fizzle zeroes the pool after `ReleaseBufferTime`;
//! - the lift (`BeginLifting`, `GetLiftLocation`, `GetBobLocation`, `UpdateLiftedPawn`): `LiftEndLocation` is the
//!   floor under the target (a trace down `HeightFromGround`) plus the target's collision height plus
//!   `HeightFromGround`, lowered under a ceiling; the lift eases in to `LiftSnapHeightPct` of the height in
//!   `LiftSnapTimePct` of `LiftDuration`, then eases out; then the bob, `VInterpTo` at speed 1 (confirmed live to RMS
//!   0.001 uu, 2026-10-02, NATIVE_PHASELOCK_TARGETING.md section 5);
//! - `LockTarget` at `LiftDuration`, `StartOutro` at `SkillDuration - LockFadeOutTime`, `ReleaseTarget` at
//!   `SkillDuration` (the drain starts, the target gets the diminishing-returns time scale), `EndSkill` at
//!   `SkillDuration + ReleaseBufferTime` (base first lock 5.7 s and 6.7 s: confirmed live within about two frames on
//!   two casts, 2026-11-12); after the release the target falls (`DropTarget`: default physics, the drop move stretched
//!   to `DropTime`);
//! - the cast move blocks weapon actions (`bBlocksWeaponActions`, NATIVE_ACTION_SKILL.md 12b): a reload in progress is
//!   aborted (confirmed live 2026-10-02) and the trigger is held off for the move's duration.
//!
//! **What the host does not have, each said in the report:** the world's own pawn state (`bIsDead`, `bIsInjured`,
//! `bDeleteMe`, `DrivenVehicle`, charm links, the mind's flag store) is not handed to play, so a pawn the world lists
//! is taken as alive and well, undriven and uncharmed, and `CanLiftTargetIf` reads the flags from the pawn's class
//! data only (the flag store the AI's behaviours write at run time is not run in play). The auto-aim radius and centre
//! (`Mesh.Bounds`) are not read: the records' "no mesh" branch (radius 0, the actor's location) is used, so only the
//! magnetism cone picks. The line of sight is a line trace against the play mode's collision (no actors) to the
//! target's `Location + BaseEyeHeight` (the records' fallback; the socket the game asks for is not read). The lifted
//! pawn is drawn where the lift puts it; the world's own copy of the pawn is not moved (play does not write into the
//! world). Behaviour-provider effects (sounds, dialog, AI provoke and hold, the bubble and hand particles, the blocked
//! target's damage) are not run.

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;

use ow_attr::AttributeSystem;
use ow_attr::api::EvalCx;
use ow_attr::stack::ModifierType;
use ow_core::units::Rotator;
use ow_core::ParityMode;
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_skills::phaselock::{AutoAim, Candidate};
use ow_vm::api::Vm;

use crate::movement::collide::{CollisionWorld, Shape};
use crate::movement::geom::V3;
use crate::scene::{read as prop, struct_field};

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-01-phaselock-castable-in-play.md";

/// The input action whose `ActionName` the key binds (NATIVE_ACTION_SKILL.md section 1).
pub const INPUT_ACTION: &str = "GD_Input.Actions.InputAction_ActionSkill";
/// The record's name of that action, used only when the input action does not read (said in the report).
pub const RECORD_ACTION_NAME: &str = "ActionSkill";
/// Maya's action skill (PHASELOCK_STOCK_DATA.md, "Identity").
pub const SKILL: &str = "GD_Siren_Skills.Phaselock.Skill_Phaselock";
/// The helper skills its behaviour provider switches (PHASELOCK_STOCK_DATA.md, "Identity").
pub const COOLDOWN_MANAGER: &str = "GD_Siren_Skills.Phaselock.Skill_Phaselock_CooldownManager";
pub const DIMINISHING_RETURNS: &str = "GD_Siren_Skills.Phaselock.Skill_Phaselock_DiminishingReturns";
/// The auto-aim definition (NATIVE_PHASELOCK_TARGETING.md section 2).
pub const AUTO_AIM: &str = "GD_Autoaim.Default";
/// Maya's first-person AnimSet, where the cast clips are (PHASELOCK_STOCK_DATA.md, "Maya's first-person cast").
pub const FIRST_PERSON_SET: &str = "Anim_Siren.Siren_1st";
/// The script segment whose first tick presses the key.
pub const SEGMENT: &str = "phaselock";
/// The environment variable that gives Phaselock's grade when the save gives none: a labelled test input (a new
/// character has it at 0, which refuses the cast), never a default.
pub const GRADE_ENV: &str = "OW_PHASELOCK_GRADE";
/// The most event lines a run keeps.
pub const LOG_LIMIT: usize = 4096;

// ------------------------------------------------------------------------------------------------- what is read

/// A first-person special move (`SpecialMove_FirstPerson`): its arms clip and how it is played.
#[derive(Debug, Clone, PartialEq)]
pub struct FirstPersonMove {
    pub path: String,
    pub clip: String,
    /// `AnimNodeName`: the hands tree node it plays on.
    pub node: String,
    pub rate: f32,
    pub blend_in: f32,
    pub blend_out: f32,
    /// The clip's `SequenceLength` in [`FIRST_PERSON_SET`], when it reads.
    pub seconds: Option<f64>,
    /// `bBlocksWeaponActions` of the third-and-first-person move that names it.
    pub blocks_weapons: bool,
}

impl FirstPersonMove {
    /// How long the move plays, seconds: the clip length over the rate (`PerformSharedWeaponActions` is given the
    /// move's duration; that it is this is UNVERIFIED, NATIVE_ACTION_SKILL.md 12b); 1 s when not positive, as the
    /// script does.
    pub fn duration(&self) -> f64 {
        match self.seconds {
            Some(s) if s > 0.0 && self.rate > 0.0 => s / f64::from(self.rate),
            _ => 1.0,
        }
    }
}

/// A target-side special move (`SpecialMove_PhaseLock`): clip, node and blends.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetMove {
    pub path: String,
    pub clip: String,
    pub node: String,
    pub rate: f32,
    pub blend_in: f32,
    pub blend_out: f32,
    /// The definition's `EndingCondition` value name, when it reads.
    pub ending: Option<String>,
}

/// A `PhaseLockDefinition`.
#[derive(Debug, Clone, PartialEq)]
pub struct LockDef {
    pub path: String,
    pub height_from_ground: f64,
    pub drop_time: f64,
    pub lift: Option<TargetMove>,
    pub hold: Option<TargetMove>,
    pub drop: Option<TargetMove>,
}

/// A `PawnAllegiance`, as the opinion rule reads it (NATIVE_IS_FRIENDLY.md section 3). Opinions are their value names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AllegianceDef {
    pub path: String,
    pub self_opinion: String,
    /// `MyOpinions`: (allegiance path, opinion), in order.
    pub my_opinions: Vec<(String, String)>,
    pub other_opinions: Vec<(String, String)>,
    pub force_all_other: bool,
    pub forced_other: String,
    pub default_opinion: String,
}

/// The opinion `a` (this pawn's allegiance) has of a pawn with allegiance `b` (NATIVE_IS_FRIENDLY.md section 3, steps
/// 2-7; no charm links in play). `b` `None`: Neutral.
pub fn opinion(a: &AllegianceDef, b: Option<&AllegianceDef>) -> String {
    let Some(b) = b else { return "OPINION_Neutral".into() };
    if a.path == b.path {
        return a.self_opinion.clone();
    }
    if let Some((_, o)) = a.my_opinions.iter().find(|(p, _)| *p == b.path) {
        return o.clone();
    }
    if let Some((_, o)) = b.other_opinions.iter().find(|(p, _)| *p == a.path) {
        return o.clone();
    }
    if b.force_all_other { b.forced_other.clone() } else { a.default_opinion.clone() }
}

/// One pawn archetype, as the targeting and the lift read it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PawnInfo {
    pub archetype: String,
    pub allegiance: Option<AllegianceDef>,
    /// `bAutoAimTarget` and not `bHidden` (NATIVE_STATUS_EFFECTS_APPLY_AND_PHASELOCK.md 3.2, query 1).
    pub auto_aim_target: bool,
    pub collision_height: f64,
    pub base_eye_height: f64,
    /// The pawn's Phaselock definition (`GetPhaseLockDefinition`), by path in [`PhaselockData::lock_defs`].
    pub lock_def: Option<String>,
    /// `CanLiftTargetIf` from the class data: `Some(false)` when a flag the evaluator needs false is set true in the
    /// pawn's class data; `None` when that was not read.
    pub can_lift: Option<bool>,
    /// What did not read, for the report.
    pub notes: Vec<String>,
}

/// Everything [`read`] gathers (module documentation).
#[derive(Debug, Clone, PartialEq)]
pub struct PhaselockData {
    pub action_name: String,
    pub skill: String,
    pub subject_to_grade_rules: bool,
    pub can_be_toggled_off: bool,
    /// The constraints' evaluator classes (short names) and their activation and while-active flags.
    pub constraints: Vec<(Vec<String>, bool, bool)>,
    pub lift_duration: f64,
    pub lock_fade_out: f64,
    pub release_buffer: f64,
    pub bob_amplitude: f64,
    pub bob_frequency: f64,
    pub snap_height_pct: f64,
    pub snap_time_pct: f64,
    /// `LockDurationFormula`'s attribute (when it names one) and its base value.
    pub lock_attribute: Option<String>,
    pub lock_base: f64,
    pub default_lock_def: String,
    pub lock_defs: BTreeMap<String, LockDef>,
    /// `LiftBodyMap`: body tag -> definition path.
    pub body_map: Vec<(String, String)>,
    pub hit_move: Option<FirstPersonMove>,
    pub miss_move: Option<FirstPersonMove>,
    pub pool_definition: String,
    /// `BaseMaxValue`'s attribute (when it names one), for skill effects on it.
    pub pool_max_attribute: Option<String>,
    pub pool_max: f64,
    pub consumption_rate: f64,
    /// The cooldown manager's modifiers of the consumption rate while it is active.
    pub manager_modifiers: Vec<(ModifierType, f32)>,
    /// The diminishing-returns skill: its modifiers of the target's time scale and its `InitialDuration`.
    pub diminishing_modifiers: Vec<(ModifierType, f32)>,
    pub diminishing_seconds: f64,
    pub auto_aim: AutoAim,
    pub player_allegiance: Option<AllegianceDef>,
    /// The flags `CanLiftTargetIf` needs false (`None`: its shape was not followed, said in the report).
    pub lift_needs_false: Option<Vec<String>>,
    pub pawns: BTreeMap<String, PawnInfo>,
}

// ------------------------------------------------------------------------------------------------- reading

/// The reads' VM: a store over the install with the core natives, as `crate::loadout::build` makes one.
struct Rd {
    vm: Vm,
    sys: Rc<AttributeSystem>,
    lines: Vec<String>,
}

fn number(v: Option<&Value>, name: &str) -> Result<f64, String> {
    match v {
        Some(Value::Float(f)) if f.is_finite() => Ok(f64::from(*f)),
        Some(Value::Int(i)) => Ok(f64::from(*i)),
        Some(v) => Err(format!("{name} holds a {}", v.kind_name())),
        None => Err(format!("no {name}")),
    }
}

impl Rd {
    fn open(cooked: &Path) -> Result<Rd, String> {
        let defs = DefStore::open(cooked.to_path_buf(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).map_err(|e| e.to_string())?;
        let sys = Rc::new(AttributeSystem::standard().map_err(|e| e.to_string())?);
        let mut vm = Vm::new(ObjectSpace::new(), defs, Rc::clone(&sys), ParityMode::Off);
        ow_vm::natives_core::register(&mut vm).map_err(|e| e.to_string())?;
        Ok(Rd { vm, sys, lines: Vec::new() })
    }

    fn find(&mut self, path: &str) -> Result<ObjRef, String> {
        let parsed = ow_core::ObjectPath::parse(path).map_err(|e| format!("{path}: {e:?}"))?;
        let found = self.vm.defs.find(&mut self.vm.space, &parsed);
        let _ = self.vm.defs.take_log();
        let o = found.map_err(|e| format!("{path}: {e}"))?.ok_or_else(|| format!("{path} not found"))?;
        self.load(o)?;
        Ok(o)
    }

    fn load(&mut self, o: ObjRef) -> Result<(), String> {
        self.vm.defs.ensure_loaded(&mut self.vm.space, o).map_err(|e| e.to_string())
    }

    fn path(&self, o: ObjRef) -> String {
        ow_vm::path_name::path_name(&self.vm, o).unwrap_or_else(|_| format!("{o:?}"))
    }

    fn value(&self, o: ObjRef, name: &str) -> Result<Option<Value>, String> {
        Ok(prop(&self.vm.space, o, name)?.cloned())
    }

    fn float(&self, o: ObjRef, name: &str) -> Result<f64, String> {
        number(prop(&self.vm.space, o, name)?, name)
    }

    fn flag(&self, o: ObjRef, name: &str) -> Result<bool, String> {
        match prop(&self.vm.space, o, name)? {
            Some(Value::Bool(b)) => Ok(*b),
            Some(v) => Err(format!("{name} holds a {}", v.kind_name())),
            None => Err(format!("no {name}")),
        }
    }

    fn object(&mut self, o: ObjRef, name: &str) -> Result<Option<ObjRef>, String> {
        let r = match prop(&self.vm.space, o, name)? {
            Some(Value::Object(r)) => *r,
            Some(v) => return Err(format!("{name} holds a {}", v.kind_name())),
            None => return Err(format!("no {name}")),
        };
        if let Some(r) = r {
            self.load(r)?;
        }
        Ok(r)
    }

    fn name_text(&self, v: &Value) -> Option<String> {
        match v {
            Value::Name(n) => Some(self.vm.space.names.text(*n).into_owned()),
            Value::Str(s) => Some(s.to_string()),
            _ => None,
        }
    }

    fn name(&self, o: ObjRef, name: &str) -> Result<String, String> {
        let v = prop(&self.vm.space, o, name)?.ok_or_else(|| format!("no {name}"))?;
        self.name_text(v).ok_or_else(|| format!("{name} holds a {}", v.kind_name()))
    }

    /// The value name of enum property `name` of `o`.
    fn enum_name(&self, o: ObjRef, name: &str) -> Result<String, String> {
        let space = &self.vm.space;
        let class = space.heap.get(o).map_err(|e| e.to_string())?.class;
        let p = space.prop(class, name).ok_or_else(|| format!("no {name}"))?;
        let b = match space.read(o, ow_object::ids::PropAddr::scalar(p)).map_err(|e| e.to_string())? {
            Value::Byte(b) => *b,
            v => return Err(format!("{name} holds a {}", v.kind_name())),
        };
        let decl = space.classes.decl(p).ok_or_else(|| format!("{name}: no declaration"))?;
        let ow_object::layout::PropKind::Byte { enum_: Some(e) } = &decl.kind else { return Ok(b.to_string()) };
        let values = space.classes.enum_layout(*e).ok_or("no enum layout")?.values();
        Ok(values.get(usize::from(b)).map_or_else(|| b.to_string(), |n| space.names.text(*n).into_owned()))
    }

    /// The value name of enum field `field` of struct `v`.
    fn field_enum(&self, v: &Value, field: &str) -> Option<String> {
        let space = &self.vm.space;
        let n = match struct_field(space, v, field)? {
            Value::Byte(b) => *b,
            _ => return None,
        };
        let s = v.as_struct()?;
        let layout = space.classes.struct_layout(s.ty)?;
        let (_, decl) = layout.field(space.names.find(field)?)?;
        let ow_object::layout::PropKind::Byte { enum_: Some(e) } = &decl.kind else { return Some(n.to_string()) };
        let values = space.classes.enum_layout(*e)?.values();
        Some(space.names.text(*values.get(usize::from(n))?).into_owned())
    }

    /// An `AttributeInitializationData` value reduced to a number (`ow_skills::skills::Reader`), with the attribute it
    /// names.
    fn init_value(&mut self, data: &Value, what: &str) -> Result<(f64, Option<String>), String> {
        let d = ow_attr::eval::init_data(&self.vm.space, data).map_err(|e| format!("{what}: {e}"))?;
        let attribute = d.base_value_attribute.map(|a| self.path(a));
        let sys = Rc::clone(&self.sys);
        let mut reader = ow_skills::skills::Reader::new(&sys);
        let v = reader.value(&mut EvalCx::new(&mut self.vm), &d).map_err(|e| format!("{what}: {e}"))?;
        let v = v.ok_or_else(|| format!("{what} needs run-time state (it does not reduce to a number)"))?;
        Ok((f64::from(v), attribute))
    }

    /// A number property that may be a plain float or an `AttributeInitializationData`.
    fn float_or_init(&mut self, o: ObjRef, name: &str) -> Result<f64, String> {
        match self.value(o, name)? {
            Some(Value::Struct(_)) => {
                let v = self.value(o, name)?.unwrap_or(Value::None);
                self.init_value(&v, name).map(|(x, _)| x)
            }
            other => number(other.as_ref(), name),
        }
    }

    fn take(&mut self, what: &str, from: &str, v: Result<f64, String>, missing: &mut Vec<String>) -> f64 {
        match v {
            Ok(x) => {
                self.lines.push(format!("phaselock data: {what} {} ({from})", ow_core::fmt::fmt_py_repr(x)));
                x
            }
            Err(e) => {
                self.lines.push(format!("phaselock data: {what} not read ({e})"));
                missing.push(what.to_string());
                f64::NAN
            }
        }
    }

    fn allegiance(&mut self, o: ObjRef) -> Result<AllegianceDef, String> {
        let path = self.path(o);
        let list = |rd: &mut Rd, name: &str| -> Result<Vec<(String, String)>, String> {
            let v = rd.value(o, name)?.unwrap_or(Value::None);
            let Value::Array(a) = v else { return Ok(Vec::new()) };
            let mut out = Vec::new();
            for e in a.iter() {
                let Some(Value::Object(Some(r))) = struct_field(&rd.vm.space, e, "Allegiance") else { continue };
                let r = *r;
                let op = rd.field_enum(e, "Opinion").ok_or_else(|| format!("{name}: an entry with no Opinion"))?;
                out.push((rd.path(r), op));
            }
            Ok(out)
        };
        Ok(AllegianceDef {
            path,
            self_opinion: self.enum_name(o, "SelfOpinion")?,
            my_opinions: list(self, "MyOpinions")?,
            other_opinions: list(self, "OtherOpinions")?,
            force_all_other: self.flag(o, "bForceAllOtherOpinions").unwrap_or(false),
            forced_other: self.enum_name(o, "ForcedOtherOpinion").unwrap_or_default(),
            default_opinion: self.enum_name(o, "DefaultOpinion")?,
        })
    }

    fn target_move(&mut self, def: ObjRef, name: &str) -> Result<Option<TargetMove>, String> {
        let Some(m) = self.object(def, name)? else { return Ok(None) };
        Ok(Some(TargetMove {
            path: self.path(m),
            clip: self.name(m, "AnimName")?,
            // `None` names no node: the pawn's special-move node is used (`crate::action_skill::target_node`).
            node: self.name(m, "AnimNodeName").ok().filter(|n| n != "None").unwrap_or_default(),
            rate: self.float(m, "PlayRate").unwrap_or(1.0) as f32,
            blend_in: self.float(m, "BlendInTime").unwrap_or(0.0) as f32,
            blend_out: self.float(m, "BlendOutTime").unwrap_or(0.0) as f32,
            ending: self.enum_name(m, "EndingCondition").ok(),
        }))
    }

    fn lock_def(&mut self, def: ObjRef) -> Result<LockDef, String> {
        Ok(LockDef {
            path: self.path(def),
            height_from_ground: self.float(def, "HeightFromGround")?,
            drop_time: self.float(def, "DropTime")?,
            lift: self.target_move(def, "LiftAnim")?,
            hold: self.target_move(def, "LoopAnim")?,
            drop: self.target_move(def, "DropAnim")?,
        })
    }

    /// The first-person move of a `SpecialMove_FirstAndThirdPersonAnimation`.
    fn first_person(&mut self, smd: ObjRef) -> Result<FirstPersonMove, String> {
        let blocks = self.flag(smd, "bBlocksWeaponActions").unwrap_or(false);
        let fp = self.object(smd, "FirstPersonSM")?.ok_or("no FirstPersonSM")?;
        let clip = self.name(fp, "AnimName")?;
        let seconds = self.sequence_length(&clip).ok();
        Ok(FirstPersonMove {
            path: self.path(fp),
            node: self.name(fp, "AnimNodeName").unwrap_or_default(),
            rate: self.float(fp, "PlayRate").unwrap_or(1.0) as f32,
            blend_in: self.float(fp, "BlendInTime").unwrap_or(0.0) as f32,
            blend_out: self.float(fp, "BlendOutTime").unwrap_or(0.0) as f32,
            seconds,
            blocks_weapons: blocks,
            clip,
        })
    }

    /// `SequenceLength` of the sequence named `clip` in [`FIRST_PERSON_SET`].
    fn sequence_length(&mut self, clip: &str) -> Result<f64, String> {
        let set = self.find(FIRST_PERSON_SET)?;
        let Some(Value::Array(seqs)) = self.value(set, "Sequences")? else { return Err("no Sequences".into()) };
        for s in seqs.iter() {
            let Value::Object(Some(s)) = s else { continue };
            let s = *s;
            self.load(s)?;
            if self.name(s, "SequenceName").ok().as_deref() == Some(clip) {
                return self.float(s, "SequenceLength");
            }
        }
        Err(format!("{FIRST_PERSON_SET} holds no {clip}"))
    }

    /// Whether attribute `attr` is the property `property` of the pool of resource `resource`: its context resolver
    /// chain holds a `ResourcePoolAttributeContextResolver` of that `Resource` and its value resolver chain an
    /// `ObjectPropertyAttributeValueResolver` of that `PropertyName` (the attribute's own data).
    fn is_pool_property(&mut self, attr: ObjRef, resource: &str, property: &str) -> bool {
        let list = |rd: &mut Rd, name: &str| -> Vec<ObjRef> {
            match rd.value(attr, name) {
                Ok(Some(Value::Array(a))) => a.iter().filter_map(|v| if let Value::Object(Some(o)) = v { Some(*o) } else { None }).collect(),
                _ => Vec::new(),
            }
        };
        let contexts = list(self, "ContextResolverChain");
        let values = list(self, "ValueResolverChain");
        let ctx_ok = contexts.into_iter().any(|c| {
            self.load(c).is_ok() && self.object(c, "Resource").ok().flatten().is_some_and(|r| self.path(r) == resource)
        });
        let val_ok = values.into_iter().any(|v| self.load(v).is_ok() && self.name(v, "PropertyName").ok().as_deref() == Some(property));
        ctx_ok && val_ok
    }

    /// The modifiers of a helper skill's effects whose attribute `keep` accepts (each other effect is named in the
    /// report as left out) and its `InitialDuration`.
    fn helper_skill(&mut self, path: &str, keep: &mut dyn FnMut(&mut Rd, ObjRef) -> bool) -> Result<(Vec<(ModifierType, f32)>, f64, Vec<String>), String> {
        let o = self.find(path)?;
        let def = ow_skills::skills::read_skill(&mut EvalCx::new(&mut self.vm), o).map_err(|e| e.to_string())?;
        let mut mods = Vec::new();
        let mut names = Vec::new();
        let sys = Rc::clone(&self.sys);
        for e in &def.effects {
            let mut reader = ow_skills::skills::Reader::new(&sys);
            let base = reader.value(&mut EvalCx::new(&mut self.vm), &e.base).map_err(|x| x.to_string())?;
            let per = reader.value(&mut EvalCx::new(&mut self.vm), &e.per_grade).map_err(|x| x.to_string())?;
            let (Some(base), Some(per)) = (base, per) else { return Err(format!("{path}: an effect needs run-time state")) };
            let v = ow_skills::skills::modifier_value(e, 1, base, per);
            let kept = e.attribute.is_some_and(|a| keep(self, a));
            if kept {
                mods.push((e.modifier_type, v));
            }
            names.push(format!(
                "{}{} {} {}",
                if kept { "" } else { "(not this rule's attribute, left out) " },
                e.attribute.map_or_else(|| "none".to_string(), |a| self.path(a)),
                ow_skills::skills::modifier_type_label(e.modifier_type),
                ow_core::fmt::fmt_py_repr(f64::from(v))
            ));
        }
        Ok((mods, f64::from(def.initial_duration), names))
    }

    /// One pawn archetype (module documentation).
    fn pawn(&mut self, archetype: &str, data: &PhaselockData) -> PawnInfo {
        let mut info = PawnInfo { archetype: archetype.to_string(), ..PawnInfo::default() };
        let o = match self.find(archetype) {
            Ok(o) => o,
            Err(e) => {
                info.notes.push(format!("the archetype did not load ({e})"));
                return info;
            }
        };
        match self.object(o, "Allegiance") {
            Ok(Some(a)) => match self.allegiance(a) {
                Ok(a) => info.allegiance = Some(a),
                Err(e) => info.notes.push(format!("its Allegiance did not read ({e})")),
            },
            Ok(None) => {}
            Err(e) => info.notes.push(format!("Allegiance: {e}")),
        }
        let auto = self.flag(o, "bAutoAimTarget");
        let hidden = self.flag(o, "bHidden").unwrap_or(false);
        match auto {
            Ok(a) => info.auto_aim_target = a && !hidden,
            Err(e) => info.notes.push(format!("bAutoAimTarget: {e}")),
        }
        match self.object(o, "CylinderComponent").and_then(|c| c.ok_or_else(|| "none".to_string())) {
            Ok(c) => match self.float(c, "CollisionHeight") {
                Ok(h) => info.collision_height = h,
                Err(e) => info.notes.push(format!("CollisionHeight: {e}")),
            },
            Err(e) => info.notes.push(format!("CylinderComponent: {e}")),
        }
        match self.float(o, "BaseEyeHeight") {
            Ok(h) => info.base_eye_height = h,
            Err(e) => info.notes.push(format!("BaseEyeHeight: {e}")),
        }
        // `GetPhaseLockDefinition`: the body class (through `AnimationParentBody` while `bUseParentPhaselockDef`),
        // then `LiftBodyMap` by the body's `BodyTag`, then `DefaultPhaseLockDef`.
        let mut def = None;
        if let Ok(Some(mut body)) = self.object(o, "BodyClass") {
            let first = body;
            for _ in 0..16 {
                let parent = self.object(body, "AnimationParentBody").ok().flatten();
                if self.flag(body, "bUseParentPhaselockDef").unwrap_or(false) && let Some(p) = parent {
                    body = p;
                    continue;
                }
                break;
            }
            if let Ok(Some(d)) = self.object(body, "PhaseLockDef") {
                let p = self.path(d);
                if !data.lock_defs.contains_key(&p) {
                    info.notes.push(format!("its body's PhaseLockDef {p} was not read with the archetype's"));
                }
                def = Some(p);
            } else if let Ok(tag) = self.object(first, "BodyTag").map(|t| t.map(|t| self.path(t))) {
                if let Some(tag) = tag
                    && let Some((_, p)) = data.body_map.iter().find(|(t, _)| *t == tag)
                {
                    def = Some(p.clone());
                }
            }
        }
        info.lock_def = Some(def.unwrap_or_else(|| data.default_lock_def.clone()));
        info.can_lift = match &data.lift_needs_false {
            Some(f) => self.can_lift_from_class(o, f, &mut info.notes),
            None => None,
        };
        info
    }

    /// The leaf flags `CanLiftTargetIf` needs false (NATIVE_FLAG_EXPRESSION_EVALUATE.md section 5): each `FLAG_IsFalse`
    /// entry of an `And` chain, and those of the `EvaluationExpression` of a flag an entry needs true. `Err` for a shape
    /// this does not follow (an `Or` chain, a time test).
    fn required_false(&mut self, evaluator: ObjRef, depth: usize) -> Result<Vec<String>, String> {
        if depth > 8 {
            return Err("flag expressions nested deeper than 8".into());
        }
        let op = self.enum_name(evaluator, "FlagChainOperator")?;
        let Some(Value::Array(chain)) = self.value(evaluator, "FlagChain")? else { return Err("no FlagChain".into()) };
        if op != "CEOP_And" && chain.len() > 1 {
            return Err(format!("a {op} chain"));
        }
        let mut out = Vec::new();
        for e in chain.iter() {
            let kind = self.field_enum(e, "FlagEvalType").ok_or("an entry with no FlagEvalType")?;
            let Some(Value::Object(Some(flag))) = struct_field(&self.vm.space, e, "FlagDefinition") else { return Err("an entry with no FlagDefinition".into()) };
            let flag = *flag;
            self.load(flag)?;
            match kind.as_str() {
                "FLAG_IsFalse" => out.push(self.path(flag)),
                "FLAG_IsTrue" => match self.object(flag, "EvaluationExpression")? {
                    Some(inner) => out.extend(self.required_false(inner, depth + 1)?),
                    None => return Err(format!("{} must be true and has no expression", self.path(flag))),
                },
                k => return Err(format!("a {k} entry")),
            }
        }
        Ok(out)
    }

    /// `CanLiftTargetIf` from the pawn's class data: a flag it needs false that the AI class's
    /// `DesignerFlagStartingValues` sets true with a `ChanceTrue` of 1 or more blocks the lift (NATIVE_DAMAGE_DEATH.md
    /// section 9: the target dummy's class sets `Flag_Skills_DisablePhaseLock`). Flags the AI's behaviours or functions
    /// set at run time (holds, human control) are not run in play: read as false. `None` when nothing reads.
    fn can_lift_from_class(&mut self, o: ObjRef, needs_false: &[String], notes: &mut Vec<String>) -> Option<bool> {
        let class = match self.object(o, "AIClass") {
            Ok(Some(c)) => c,
            Ok(None) => {
                notes.push("no AIClass: no starting flags".into());
                return Some(true);
            }
            Err(e) => {
                notes.push(format!("AIClass: {e}"));
                return None;
            }
        };
        let Ok(Some(Value::Array(flags))) = self.value(class, "DesignerFlagStartingValues") else {
            notes.push("its AI class's DesignerFlagStartingValues did not read".into());
            return None;
        };
        for f in flags.iter() {
            let Some(Value::Object(Some(def))) = struct_field(&self.vm.space, f, "FlagToSet") else { continue };
            let path = self.path(*def);
            if !needs_false.contains(&path) {
                continue;
            }
            let chance = struct_field(&self.vm.space, f, "ChanceTrue").cloned().map(|c| self.init_value(&c, "ChanceTrue"));
            match chance {
                Some(Ok((c, _))) if c >= 1.0 => return Some(false),
                Some(Ok((c, _))) if c > 0.0 => notes.push(format!("{path} starts true with chance {c}: not rolled, taken as false")),
                Some(Ok(_)) => {}
                Some(Err(e)) => notes.push(format!("{path}: ChanceTrue {e}")),
                None => notes.push(format!("{path}: no ChanceTrue")),
            }
        }
        Some(true)
    }
}

/// Reads every value (module documentation) through a store over `cooked`, and the archetypes in `pawn_archetypes`.
/// `Err` only when the store does not open; a value that does not read is a report line and makes [`PhaselockData`]
/// absent (the `Vec` names what is missing).
pub fn read(cooked: &Path, pawn_archetypes: &[String]) -> Result<(Option<PhaselockData>, Vec<String>), String> {
    let mut rd = Rd::open(cooked)?;
    let mut missing = Vec::new();
    // The action's name.
    let action_name = match rd.find(INPUT_ACTION).and_then(|o| rd.name(o, "ActionName")) {
        Ok(n) => {
            rd.lines.push(format!("phaselock data: action name {n} ({INPUT_ACTION})"));
            n
        }
        Err(e) => {
            rd.lines.push(format!("phaselock data: action name not read ({e}); the record's {RECORD_ACTION_NAME} is used"));
            RECORD_ACTION_NAME.to_string()
        }
    };
    let skill_def = rd.find(SKILL).and_then(|o| ow_skills::skills::read_skill(&mut EvalCx::new(&mut rd.vm), o).map_err(|e| e.to_string()));
    let skill_def = match skill_def {
        Ok(d) => d,
        Err(e) => {
            rd.lines.push(format!("phaselock data: {SKILL} not read ({e}): Phaselock is not castable"));
            return Ok((None, rd.lines));
        }
    };
    let mut constraints = Vec::new();
    for c in &skill_def.constraints {
        let classes = c.evaluators.iter().map(|e| ow_skills::skills::class_of(&rd.vm.space, *e).rsplit('.').next().unwrap_or("").to_string()).collect();
        constraints.push((classes, c.on_activation, c.while_active));
    }
    rd.lines.push(format!(
        "phaselock data: {SKILL}: bSubjectToGradeRules {}, bCanBeToggledOff {}, InitialDuration {}, {} constraint(s): {}",
        skill_def.subject_to_grade_rules,
        skill_def.can_be_toggled_off,
        skill_def.initial_duration,
        constraints.len(),
        constraints.iter().map(|(c, a, w): &(Vec<String>, bool, bool)| format!("{} (activation {a}, while active {w})", c.join("+"))).collect::<Vec<_>>().join(", ")
    ));
    let Some(arch) = skill_def.action_skill_archetype else {
        rd.lines.push("phaselock data: the skill names no ActionSkillArchetype: Phaselock is not castable".into());
        return Ok((None, rd.lines));
    };
    let _ = rd.load(arch);
    let arch_path = rd.path(arch);
    let f = |rd: &mut Rd, name: &str, missing: &mut Vec<String>| {
        let v = rd.float(arch, name);
        rd.take(name, &arch_path, v, missing)
    };
    let lift_duration = f(&mut rd, "LiftDuration", &mut missing);
    let lock_fade_out = f(&mut rd, "LockFadeOutTime", &mut missing);
    let release_buffer = f(&mut rd, "ReleaseBufferTime", &mut missing);
    let bob_amplitude = f(&mut rd, "LiftBobAmplitude", &mut missing);
    let bob_frequency = f(&mut rd, "LiftBobFrequency", &mut missing);
    let snap_height_pct = f(&mut rd, "LiftSnapHeightPct", &mut missing);
    let snap_time_pct = f(&mut rd, "LiftSnapTimePct", &mut missing);
    let (lock_base, lock_attribute) = match rd.value(arch, "LockDurationFormula").and_then(|v| {
        let v = v.ok_or("no LockDurationFormula")?;
        rd.init_value(&v, "LockDurationFormula")
    }) {
        Ok((v, a)) => {
            rd.lines.push(format!(
                "phaselock data: lock duration {} ({}LockDurationFormula)",
                ow_core::fmt::fmt_py_repr(v),
                a.as_ref().map_or(String::new(), |a| format!("{a} through "))
            ));
            (v, a)
        }
        Err(e) => {
            rd.lines.push(format!("phaselock data: lock duration not read ({e})"));
            missing.push("LockDurationFormula".into());
            (f64::NAN, None)
        }
    };
    // The Phaselock definitions: the default and the body map's.
    let mut lock_defs = BTreeMap::new();
    let mut default_lock_def = String::new();
    match rd.object(arch, "DefaultPhaseLockDef").and_then(|d| d.ok_or_else(|| "none".to_string())).and_then(|d| rd.lock_def(d)) {
        Ok(d) => {
            rd.lines.push(lock_def_line(&d, "the default"));
            default_lock_def = d.path.clone();
            lock_defs.insert(d.path.clone(), d);
        }
        Err(e) => {
            rd.lines.push(format!("phaselock data: DefaultPhaseLockDef not read ({e})"));
            missing.push("DefaultPhaseLockDef".into());
        }
    }
    let mut body_map = Vec::new();
    if let Ok(Some(Value::Array(map))) = rd.value(arch, "LiftBodyMap") {
        for e in map.iter() {
            let tag = match struct_field(&rd.vm.space, e, "BodyTag") {
                Some(Value::Object(Some(t))) => rd.path(*t),
                Some(v) => rd.name_text(v).unwrap_or_default(),
                None => continue,
            };
            let Some(Value::Object(Some(d))) = struct_field(&rd.vm.space, e, "PhaseLockDef") else { continue };
            let d = *d;
            if rd.load(d).is_err() {
                continue;
            }
            match rd.lock_def(d) {
                Ok(def) => {
                    rd.lines.push(lock_def_line(&def, &format!("body tag {tag}")));
                    body_map.push((tag, def.path.clone()));
                    lock_defs.insert(def.path.clone(), def);
                }
                Err(e) => rd.lines.push(format!("phaselock data: the body map's definition for {tag} not read ({e})")),
            }
        }
    }
    // The cast moves.
    let fp = |rd: &mut Rd, name: &str| -> Option<FirstPersonMove> {
        match rd.object(arch, name).and_then(|m| m.ok_or_else(|| "none".to_string())).and_then(|m| rd.first_person(m)) {
            Ok(m) => {
                rd.lines.push(format!(
                    "phaselock data: {name}: first-person {} clip {} on {} (rate {}, blend {} / {}), {} s, blocks weapon actions {}",
                    m.path,
                    m.clip,
                    if m.node.is_empty() { "no node" } else { &m.node },
                    m.rate,
                    m.blend_in,
                    m.blend_out,
                    m.seconds.map_or_else(|| "length not read".to_string(), |s| ow_core::fmt::fmt_f(s, 3)),
                    m.blocks_weapons
                ));
                Some(m)
            }
            Err(e) => {
                rd.lines.push(format!("phaselock data: {name} not read ({e}); the cast plays no arms move"));
                None
            }
        }
    };
    let hit_move = fp(&mut rd, "PhaselockSMD_Hit");
    let miss_move = fp(&mut rd, "PhaselockSMD_Miss");
    // The cooldown pool.
    let (pool_definition, pool_max, pool_max_attribute, consumption_rate, resource) = match pool(&mut rd) {
        Ok(p) => p,
        Err(e) => {
            rd.lines.push(format!("phaselock data: the cooldown pool not read ({e})"));
            missing.push("the cooldown pool".into());
            (String::new(), f64::NAN, None, f64::NAN, String::new())
        }
    };
    let mut on_rate = |rd: &mut Rd, a: ObjRef| rd.is_pool_property(a, &resource, "ConsumptionRate");
    let (manager_modifiers, _, names) = match rd.helper_skill(COOLDOWN_MANAGER, &mut on_rate) {
        Ok(x) => x,
        Err(e) => {
            missing.push(COOLDOWN_MANAGER.into());
            rd.lines.push(format!("phaselock data: {COOLDOWN_MANAGER} not read ({e})"));
            (Vec::new(), 0.0, Vec::new())
        }
    };
    rd.lines.push(format!("phaselock data: cooldown manager effects: {}", names.join("; ")));
    // The target's time scale attribute: `LockDurationScaleFormula`'s.
    let scale_attribute = rd
        .value(arch, "LockDurationScaleFormula")
        .ok()
        .flatten()
        .and_then(|v| ow_attr::eval::init_data(&rd.vm.space, &v).ok())
        .and_then(|d| d.base_value_attribute);
    let mut on_scale = |_: &mut Rd, a: ObjRef| Some(a) == scale_attribute;
    let (diminishing_modifiers, diminishing_seconds, names) = match rd.helper_skill(DIMINISHING_RETURNS, &mut on_scale) {
        Ok(x) => x,
        Err(e) => {
            missing.push(DIMINISHING_RETURNS.into());
            rd.lines.push(format!("phaselock data: {DIMINISHING_RETURNS} not read ({e})"));
            (Vec::new(), f64::NAN, Vec::new())
        }
    };
    rd.lines.push(format!(
        "phaselock data: diminishing returns: {} for {} s",
        names.join("; "),
        ow_core::fmt::fmt_py_repr(diminishing_seconds)
    ));
    // The auto-aim definition.
    let auto_aim = match rd.find(AUTO_AIM).and_then(|o| {
        Ok(AutoAim::new(
            rd.float(o, "MaxTargetDistance")?,
            rd.float(o, "MinTargetDistance")?,
            rd.float(o, "RadiusMultiplier")?,
            rd.float(o, "MaxSnapAngle")?,
            rd.float(o, "DistanceOffset")?,
        ))
    }) {
        Ok(a) => {
            rd.lines.push(format!(
                "phaselock data: auto-aim ({AUTO_AIM}): MaxTargetDistance {}, MinTargetDistance {}, RadiusMultiplier {}, MaxSnapAngle {}, DistanceOffset {}",
                a.max_target_distance, a.min_target_distance, a.radius_multiplier, a.max_snap_angle, a.distance_offset
            ));
            a
        }
        Err(e) => {
            rd.lines.push(format!("phaselock data: auto-aim not read ({e})"));
            missing.push(AUTO_AIM.into());
            AutoAim::new(f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN)
        }
    };
    // Maya's allegiance.
    let player_allegiance = match player_allegiance(&mut rd) {
        Ok(a) => {
            rd.lines.push(format!("phaselock data: Maya's allegiance {} (default opinion {})", a.path, a.default_opinion));
            Some(a)
        }
        Err(e) => {
            rd.lines.push(format!("phaselock data: Maya's allegiance not read ({e}); every target counts as not friendly only if read"));
            missing.push("Maya's allegiance".into());
            None
        }
    };
    let lift_needs_false = match rd.object(arch, "CanLiftTargetIf") {
        Ok(None) => Some(Vec::new()),
        Ok(Some(e)) => match rd.required_false(e, 0) {
            Ok(f) => {
                rd.lines.push(format!("phaselock data: CanLiftTargetIf needs false: {}", f.join(", ")));
                Some(f)
            }
            Err(e) => {
                rd.lines.push(format!("phaselock data: CanLiftTargetIf not followed ({e}): every valid target is lifted"));
                None
            }
        },
        Err(e) => {
            rd.lines.push(format!("phaselock data: CanLiftTargetIf not read ({e})"));
            None
        }
    };
    if !missing.is_empty() {
        rd.lines.push(format!("phaselock data: not castable: {} did not read", missing.join(", ")));
        return Ok((None, rd.lines));
    }
    let mut data = PhaselockData {
        action_name,
        skill: SKILL.to_string(),
        subject_to_grade_rules: skill_def.subject_to_grade_rules,
        can_be_toggled_off: skill_def.can_be_toggled_off,
        constraints,
        lift_duration,
        lock_fade_out,
        release_buffer,
        bob_amplitude,
        bob_frequency,
        snap_height_pct,
        snap_time_pct,
        lock_attribute,
        lock_base,
        default_lock_def,
        lock_defs,
        body_map,
        hit_move,
        miss_move,
        pool_definition,
        pool_max_attribute,
        pool_max,
        consumption_rate,
        manager_modifiers,
        diminishing_modifiers,
        diminishing_seconds,
        auto_aim,
        player_allegiance,
        lift_needs_false,
        pawns: BTreeMap::new(),
    };
    let mut seen = std::collections::BTreeSet::new();
    for a in pawn_archetypes {
        if !seen.insert(a.clone()) {
            continue;
        }
        let info = rd.pawn(a, &data);
        let friendly = data.player_allegiance.as_ref().map(|p| opinion(p, info.allegiance.as_ref()));
        rd.lines.push(format!(
            "phaselock pawn: {a}: allegiance {}, Maya's opinion {}, auto-aim target {}, collision height {}, eye height {}, lock definition {}, class flags {}{}",
            info.allegiance.as_ref().map_or("none", |x| x.path.as_str()),
            friendly.as_deref().unwrap_or("not read"),
            info.auto_aim_target,
            info.collision_height,
            info.base_eye_height,
            info.lock_def.as_deref().unwrap_or("none"),
            match info.can_lift {
                Some(true) => "allow the lift",
                Some(false) => "disable the lift",
                None => "not read",
            },
            if info.notes.is_empty() { String::new() } else { format!("; {}", info.notes.join("; ")) }
        ));
        data.pawns.insert(a.clone(), info);
    }
    Ok((Some(data), rd.lines))
}

fn lock_def_line(d: &LockDef, which: &str) -> String {
    let m = |m: &Option<TargetMove>| m.as_ref().map_or_else(|| "none".to_string(), |m| format!("{} on {}", m.clip, if m.node.is_empty() { "no node" } else { &m.node }));
    format!(
        "phaselock data: lock definition ({which}) {}: HeightFromGround {}, DropTime {}, lift {}, hold {}, drop {}",
        d.path,
        d.height_from_ground,
        d.drop_time,
        m(&d.lift),
        m(&d.hold),
        m(&d.drop)
    )
}

/// The class's cooldown pool: its definition, maximum (and the attribute behind it), and consumption rate.
fn pool(rd: &mut Rd) -> Result<(String, f64, Option<String>, f64, String), String> {
    let class = rd.find(ow_assets::movement::pawn_data::MAYA_CLASS)?;
    let def = rd.object(class, "SkillCooldownPoolDefinition")?.ok_or("the class names no SkillCooldownPoolDefinition")?;
    let path = rd.path(def);
    let base = rd.value(def, "BaseMaxValue")?.ok_or("no BaseMaxValue")?;
    let (max, attribute) = rd.init_value(&base, "BaseMaxValue")?;
    let rate = rd.float_or_init(def, "BaseConsumptionRate")?;
    rd.lines.push(format!(
        "phaselock data: cooldown pool {path}: BaseMaxValue {}{}, BaseConsumptionRate {} (named by {}'s SkillCooldownPoolDefinition)",
        ow_core::fmt::fmt_py_repr(max),
        attribute.as_ref().map_or(String::new(), |a| format!(" ({a})")),
        ow_core::fmt::fmt_py_repr(rate),
        ow_assets::movement::pawn_data::MAYA_CLASS
    ));
    let resource = rd.object(def, "Resource")?.map(|r| rd.path(r)).ok_or("the pool names no Resource")?;
    Ok((path, max, attribute, rate, resource))
}

/// Maya's pawn archetype's `Allegiance` (the class's `PawnArchetypePath`).
fn player_allegiance(rd: &mut Rd) -> Result<AllegianceDef, String> {
    let class = rd.find(ow_assets::movement::pawn_data::MAYA_CLASS)?;
    let arch = match rd.value(class, "PawnArchetypePath")? {
        Some(Value::Str(s)) => s.to_string(),
        _ => return Err("no PawnArchetypePath".into()),
    };
    let o = rd.find(&arch)?;
    let a = rd.object(o, "Allegiance")?.ok_or_else(|| format!("{arch} has no Allegiance"))?;
    rd.allegiance(a)
}

// ------------------------------------------------------------------------------------------------- the save

/// Phaselock's grade and the other skills' grades from the save the loadout reads (`crate::loadout::choose_save_file`;
/// `ow_save::model::SKILL_DATA` entries: path, grade), then [`GRADE_ENV`] for Phaselock's when the save gives none.
pub fn saved_grades() -> (Vec<(String, i32)>, Vec<String>) {
    let mut lines = Vec::new();
    let mut grades = Vec::new();
    match crate::loadout::choose_save_file() {
        Some(f) => match std::fs::read(&f)
            .map_err(|e| e.to_string())
            .and_then(|b| ow_save::sav::read(&b).map_err(|e| e.to_string()))
            .and_then(|m| ow_save::proto::Message::parse(&m).map_err(|e| e.to_string()))
        {
            Ok(m) => {
                for w in m.all(ow_save::model::SKILL_DATA) {
                    let ow_save::proto::Wire::Bytes(b) = w else { continue };
                    let Ok(e) = ow_save::proto::Message::parse(b) else { continue };
                    if let Some(p) = e.text(1) {
                        grades.push((p, e.varint(2).map_or(0, |v| v as i64 as i32)));
                    }
                }
                lines.push(format!("phaselock save: {} ({} skill entries)", f.display(), grades.len()));
            }
            Err(e) => lines.push(format!("phaselock save: {} not read ({e})", f.display())),
        },
        None => lines.push("phaselock save: none found (OW_SAVE_FILE, OW_SAVE_DIR or the game's save folder)".into()),
    }
    (grades, lines)
}

/// Phaselock's grade: the save's entry, else [`GRADE_ENV`] (a labelled test input), else 0.
pub fn phaselock_grade(grades: &[(String, i32)], lines: &mut Vec<String>) -> i32 {
    if let Some((_, g)) = grades.iter().find(|(p, _)| p == SKILL) {
        lines.push(format!("phaselock grade {g} (the save)"));
        return *g;
    }
    if let Some(g) = std::env::var(GRADE_ENV).ok().and_then(|v| v.trim().parse::<i32>().ok()) {
        lines.push(format!("phaselock grade {g} ({GRADE_ENV}, a test input: the save gives none)"));
        return g;
    }
    lines.push(format!("phaselock grade 0 (the save gives none and {GRADE_ENV} is not set): the cast is refused by the grade test"));
    0
}

/// The skill-tree effects on Phaselock's lock duration and on the cooldown pool's maximum, from the saved grades: every
/// effect of a skill with grade above 0 whose `AttributeToModify` is the lock duration's or the pool maximum's
/// attribute, its value at the grade (`ow_skills::skills::modifier_value`). Effects on other attributes are not
/// Phaselock's and are counted only.
pub fn skill_tree_modifiers(cooked: &Path, data: &PhaselockData, grades: &[(String, i32)]) -> Result<(Vec<(ModifierType, f32)>, Vec<(ModifierType, f32)>, Vec<String>), String> {
    let mut rd = Rd::open(cooked)?;
    let (mut lock, mut cooldown, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let sys = Rc::clone(&rd.sys);
    for (path, grade) in grades {
        if *grade <= 0 || path == SKILL {
            continue;
        }
        let Ok(o) = rd.find(path) else {
            lines.push(format!("phaselock skills: {path} not found"));
            continue;
        };
        let def = match ow_skills::skills::read_skill(&mut EvalCx::new(&mut rd.vm), o) {
            Ok(d) => d,
            Err(e) => {
                lines.push(format!("phaselock skills: {path} not read ({e})"));
                continue;
            }
        };
        for e in &def.effects {
            let Some(a) = e.attribute else { continue };
            let a = rd.path(a);
            let into = if data.lock_attribute.as_deref() == Some(a.as_str()) {
                &mut lock
            } else if data.pool_max_attribute.as_deref() == Some(a.as_str()) {
                &mut cooldown
            } else {
                continue;
            };
            let mut reader = ow_skills::skills::Reader::new(&sys);
            let base = reader.value(&mut EvalCx::new(&mut rd.vm), &e.base).map_err(|x| x.to_string())?;
            let per = reader.value(&mut EvalCx::new(&mut rd.vm), &e.per_grade).map_err(|x| x.to_string())?;
            let (Some(base), Some(per)) = (base, per) else {
                lines.push(format!("phaselock skills: {path}'s effect on {a} needs run-time state; not applied"));
                continue;
            };
            let v = ow_skills::skills::modifier_value(e, *grade, base, per);
            lines.push(format!(
                "phaselock skills: {path} grade {grade}: {a} {} {}",
                ow_skills::skills::modifier_type_label(e.modifier_type),
                ow_core::fmt::fmt_py_repr(f64::from(v))
            ));
            into.push((e.modifier_type, v));
        }
    }
    Ok((lock, cooldown, lines))
}

/// Reads everything and builds the play mode's action skill (the hook `main.rs` calls): the data with
/// `pawn_archetypes`, the saved grades and the skill tree's modifiers. `None` with the reason in the lines when it is
/// not castable.
pub fn build(cooked: &Path, pawn_archetypes: &[String]) -> (Option<ActionSkill>, Vec<String>) {
    // BL2_MMO fork (decision 2026-12-15-13): Phaselock is Maya's action skill; another class's is not ported yet, so
    // that character has no action skill here (rather than Maya's).
    if !crate::player_class::is_maya() {
        return (None, vec![format!("action skill: the class {} has an action skill this host does not port yet", crate::player_class::class_path())]);
    }
    let (data, mut lines) = match read(cooked, pawn_archetypes) {
        Ok(x) => x,
        Err(e) => return (None, vec![format!("phaselock: the store did not open ({e}): not castable")]),
    };
    let Some(data) = data else { return (None, lines) };
    let (grades, more) = saved_grades();
    lines.extend(more);
    let grade = phaselock_grade(&grades, &mut lines);
    let (lock, cooldown) = match skill_tree_modifiers(cooked, &data, &grades) {
        Ok((l, c, more)) => {
            lines.extend(more);
            (l, c)
        }
        Err(e) => {
            lines.push(format!("phaselock skills: not read ({e}); no skill-tree effect applied"));
            (Vec::new(), Vec::new())
        }
    };
    set_shared(&data);
    let skill = ActionSkill::new(data, grade, lock, cooldown);
    lines.push(skill.summary());
    (Some(skill), lines)
}

// ------------------------------------------------------------------------------------------------- targeting

/// One pawn as the strategy sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub path: String,
    pub archetype: Option<String>,
    pub location: V3,
}

/// The auto-aim candidate of a pawn at `location` (the records' "no mesh" centre and radius, module documentation)
/// from the eye `eye` looking along `view`, with `tan_half` the tangent of half the vertical field of view, and the
/// line of sight to `aim` (`Location + BaseEyeHeight`) through `world`.
pub fn candidate(eye: V3, view: Rotator, location: V3, aim: V3, world: Option<&CollisionWorld>) -> Candidate {
    let axes = ow_assets::placement::rotator_axes(view);
    let d = [location[0] - eye[0], location[1] - eye[1], location[2] - eye[2]];
    let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let depth = dot(axes[0]);
    let in_front = depth > 0.0;
    let (x, y) = if in_front { (dot(axes[1]) / depth, dot(axes[2]) / depth) } else { (0.0, 0.0) };
    let los = world.is_none_or(|w| !w.trace(&Shape::Cylinder { radius: 0.0, half_height: 0.0 }, eye, aim).blocked());
    Candidate::new(in_front, x, y, depth, 0.0, los)
}

/// [`candidate`] with the screen position divided by `tan_half` (fractions of the half-screen height).
pub fn scaled(c: Candidate, tan_half: f64) -> Candidate {
    Candidate::new(c.in_front, c.x / tan_half, c.y / tan_half, c.depth, c.radius, c.line_of_sight)
}

// ------------------------------------------------------------------------------------------------- the lift

/// `LiftActionSkill.GetLiftLocation(LiftTime)` (script): the snap point is `LiftSnapHeightPct` of the way from the
/// start to the end; before `LiftDuration x LiftSnapTimePct` the pawn eases in (`a^2`) to it, after that it eases out
/// (`1 - (1 - a)^2`) to the end. `since_start` is `LiftTime` (seconds since `LiftStartTime`).
pub fn lift_location(start: V3, end: V3, since_start: f64, lift: f64, snap_height: f64, snap_time: f64) -> V3 {
    let lerp = |a: V3, b: V3, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    let snap = lerp(start, end, snap_height);
    let first = lift * snap_time;
    if since_start < first {
        let a = if first > 0.0 { since_start / first } else { 1.0 };
        lerp(start, snap, a * a)
    } else {
        let rest = lift * (1.0 - snap_time);
        let a = if rest > 0.0 { (since_start - first) / rest } else { 1.0 };
        lerp(snap, end, 1.0 - (1.0 - a) * (1.0 - a))
    }
}

/// `GetBobLocation(DeltaTime)`: the end point with `Z += LiftBobAmplitude x sin((now - SkillStartTime) x
/// LiftBobFrequency x pi)`, then `VInterpTo(PrevBobLocation, that, DeltaTime, 1)`; returns the new point (also the
/// next `PrevBobLocation`). The script's pi constant is the float nearest pi (`ow_skills::phaselock`).
pub fn bob_location(end: V3, prev: V3, since_cast: f64, dt: f64, amplitude: f64, frequency: f64) -> V3 {
    let angle = since_cast * frequency * f64::from(std::f32::consts::PI);
    let target = [end[0], end[1], end[2] + amplitude * ow_core::num::sin_f64(angle)];
    vinterp_to(prev, target, dt, 1.0)
}

/// `Object.VInterpTo` as NATIVE_PHASELOCK_TARGETING.md section 5 reads it: the target when `speed <= 0` or the squared
/// distance is below 0.0001; else the current point moved by `clamp(dt x speed, 0, 1)` of the difference.
pub fn vinterp_to(current: V3, target: V3, dt: f64, speed: f64) -> V3 {
    let d = [target[0] - current[0], target[1] - current[1], target[2] - current[2]];
    if speed <= 0.0 || d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 0.0001 {
        return target;
    }
    let a = (dt * speed).clamp(0.0, 1.0);
    [current[0] + d[0] * a, current[1] + d[1] * a, current[2] + d[2] * a]
}

/// `BeginLifting`'s end point: a trace from the target's location down `HeightFromGround`; on a hit, the hit point
/// raised by the target's collision height plus `HeightFromGround`, then a trace from the location up to that point
/// and, on a hit, that hit point lowered by the collision height. No floor within the height: the location itself.
/// The script's traces use a 1 uu box extent; the host's collision has no box, so a 1 uu cylinder sweeps (UNVERIFIED).
pub fn lift_end(world: Option<&CollisionWorld>, location: V3, collision_height: f64, height: f64) -> V3 {
    let Some(w) = world else { return location };
    let shape = Shape::Cylinder { radius: 1.0, half_height: 1.0 };
    let down = w.trace(&shape, location, [location[0], location[1], location[2] - height]);
    if !down.blocked() {
        return location;
    }
    let mut end = down.end;
    end[2] += collision_height + height;
    let up = w.trace(&shape, location, end);
    if up.blocked() {
        end = up.end;
        end[2] -= collision_height;
    }
    end
}

// ------------------------------------------------------------------------------------------------- the runtime

/// Where the cast is (`LiftActionSkill.CurrentState` 1 lifting, 3 locked, 2 outro; 0 after the release).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiftStage {
    Lifting,
    Locked,
    Outro,
    Dropping,
}

/// What the drawer needs of a lifted pawn: which, where, and the stage with the sim time it started.
#[derive(Debug, Clone, PartialEq)]
pub struct LiftView {
    pub path: String,
    pub location: [f32; 3],
    pub stage: LiftStage,
    pub stage_started: f64,
    /// The pawn's Phaselock definition (its moves).
    pub lock_def: Option<LockDef>,
}

#[derive(Debug, Clone, PartialEq)]
struct Lifted {
    path: String,
    start: V3,
    end: V3,
    prev_bob: V3,
    now_at: V3,
    collision_height: f64,
    lock_def: Option<LockDef>,
    stage: LiftStage,
    stage_started: f64,
    /// The falling speed after the release (uu/s, Z) and the ground Z it lands on.
    fall: Option<(f64, f64)>,
}

/// How a press ended (for the log and the tests).
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Dropped before the skill: why (ladder, no action skill, on cooldown, active, grade, a constraint, not read).
    Refused(String),
    /// Started on a target that is lifted.
    Lifted { target: String, skill_duration: f64 },
    /// Started on a valid target that `CanLiftTargetIf` blocks.
    Blocked { target: String },
    /// Started with no target or an invalid one (why).
    Fizzled(String),
}

/// One event of the run.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Pressed(Outcome),
    Locked,
    Outro,
    Released,
    Ended,
    FizzleEnded,
    Landed,
    Ready,
    /// The cast move aborted a reload.
    ReloadAborted,
}

/// What play gives a step.
pub struct StepIn<'a> {
    pub pressed: bool,
    pub now: f64,
    pub dt: f64,
    pub step: u64,
    pub eye: V3,
    pub view: Rotator,
    /// Tangent of half the vertical field of view.
    pub tan_half_fov: f64,
    pub pawns: &'a [Seen],
    pub world: Option<&'a CollisionWorld>,
    /// `CanPerformWeaponAction(0)` apart from the skill's own shared weapon action (the play mode's weapon state).
    pub weapon_action_available: bool,
    /// `IsAliveAndWell` of Maya's pawn (`None`: not read; taken as healthy, said in the report).
    pub healthy: Option<bool>,
    pub on_ladder: bool,
    pub in_vehicle: bool,
}

/// What a step gives back to play.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StepOut {
    /// The trigger may reach the weapon (the cast move's shared weapon action is not running).
    pub weapons_free: bool,
    /// The cast started this step: abort a reload in progress.
    pub abort_reload: bool,
}

/// Counts for the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub presses: u64,
    pub refused: u64,
    pub lifted: u64,
    pub blocked: u64,
    pub fizzled: u64,
    pub casts: u64,
    /// Cast special moves played (casts with a target).
    pub moves: u64,
}

/// Lane R7-POLISH: the action skill's state a level travel carries over (decision 2026-12-09 "menu, figure, travel
/// and HUD polish"). The cooldown pool is the player controller's (`WillowPlayerController.SkillCooldownPool`, a
/// `ResourcePoolReference`; the script reads and refills it there, never on the pawn), and public UE3 keeps the player
/// controller across a seamless travel such as the one through the loader map; so the pool's value is taken to
/// survive the travel. UNVERIFIED: not seen in the running game, and the pool's own native lifetime is not read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Carried {
    /// The pool's value (seconds of cooldown left) and its maximum when the old level was dropped.
    pub pool: f64,
    pub pool_max: f64,
}

/// The action skill in play (module documentation).
#[derive(Debug, Clone)]
pub struct ActionSkill {
    pub data: PhaselockData,
    pub grade: i32,
    pub lock_modifiers: Vec<(ModifierType, f32)>,
    pub cooldown_modifiers: Vec<(ModifierType, f32)>,
    /// The cooldown pool's current value (seconds left) and maximum.
    pub pool: f64,
    pub pool_max: f64,
    manager_active: bool,
    /// The skill is active (from the cast to `EndSkill`), and when it ends.
    active_until: Option<f64>,
    cast_at: f64,
    skill_duration: f64,
    timers: Vec<(f64, Timer)>,
    lifted: Option<Lifted>,
    /// Targets released, with when their diminishing returns end.
    diminished: Vec<(String, f64)>,
    /// The cast move's shared weapon action runs until this time.
    weapon_busy_until: f64,
    /// Casts so far (for the arms) and whether the last one played the hit move.
    pub last_cast_hit: bool,
    pub counts: Counts,
    events: Vec<(u64, f64, Event)>,
    was_ready: bool,
    /// The key line was logged (once the game's bindings are read).
    pub key_reported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timer {
    Lock,
    Outro,
    Release,
    End,
    Fizzled,
    BlockedEnd,
}

impl ActionSkill {
    pub fn new(data: PhaselockData, grade: i32, lock_modifiers: Vec<(ModifierType, f32)>, cooldown_modifiers: Vec<(ModifierType, f32)>) -> ActionSkill {
        let pool_max = f64::from(ow_skills::phaselock::lock_duration(data.pool_max as f32, &cooldown_modifiers));
        ActionSkill {
            data,
            grade,
            lock_modifiers,
            cooldown_modifiers,
            // The pool's creation native was not read: it is taken to start at 0, ready (NATIVE_ACTION_SKILL.md
            // section 5, UNVERIFIED).
            pool: 0.0,
            pool_max,
            manager_active: false,
            active_until: None,
            cast_at: 0.0,
            skill_duration: 0.0,
            timers: Vec::new(),
            lifted: None,
            diminished: Vec::new(),
            weapon_busy_until: f64::NEG_INFINITY,
            last_cast_hit: false,
            counts: Counts::default(),
            events: Vec::new(),
            was_ready: true,
            key_reported: false,
        }
    }

    /// Lane R7-POLISH: what of the skill a level travel keeps ([`Carried`]).
    pub fn carried(&self) -> Carried {
        Carried { pool: self.pool, pool_max: self.pool_max }
    }

    /// Lane R7-POLISH: takes the cooldown left before a travel into the next level's skill: the pool's value, kept
    /// within this skill's maximum. A skill still active when the old level was dropped ends with it (its target
    /// belonged to that level), so its timers are not carried; the cooldown it had started is.
    pub fn carry_in(&mut self, c: &Carried) {
        self.pool = c.pool.clamp(0.0, self.pool_max.max(0.0));
        self.was_ready = self.pool <= 0.0;
    }

    fn event(&mut self, step: u64, now: f64, e: Event) {
        self.events.push((step, now, e));
    }

    /// The events since the last call: (step, sim seconds, event).
    pub fn take_events(&mut self) -> Vec<(u64, f64, Event)> {
        std::mem::take(&mut self.events)
    }

    /// The skill is active (`IsSkillActive`).
    pub fn active(&self, now: f64) -> bool {
        self.active_until.is_some_and(|t| now < t)
    }

    /// The lock duration with the skill tree's modifiers (`ow_skills::phaselock::lock_duration`).
    pub fn lock_duration(&self) -> f64 {
        f64::from(ow_skills::phaselock::lock_duration(self.data.lock_base as f32, &self.lock_modifiers))
    }

    /// The target's time scale: 1, or the diminishing-returns scale while it lasts (the attribute stack rule; see
    /// `ow_skills::phaselock::repeat_target_scale` for the record's disagreement).
    pub fn time_scale(&self, path: &str, now: f64) -> f64 {
        if self.diminished.iter().any(|(p, until)| p == path && now < *until) {
            f64::from(ow_skills::phaselock::lock_duration(1.0, &self.data.diminishing_modifiers))
        } else {
            1.0
        }
    }

    /// The best target of this frame among `pawns` (sections 2-3): auto-aim targets of a known archetype, scored.
    fn prefer(&self, i: &StepIn<'_>) -> Option<usize> {
        let mut cands = Vec::new();
        let mut index = Vec::new();
        for (k, p) in i.pawns.iter().enumerate() {
            let Some(info) = p.archetype.as_ref().and_then(|a| self.data.pawns.get(a)) else { continue };
            if !info.auto_aim_target {
                continue;
            }
            let aim = [p.location[0], p.location[1], p.location[2] + info.base_eye_height];
            cands.push(scaled(candidate(i.eye, i.view, p.location, aim, i.world), i.tan_half_fov));
            index.push(k);
        }
        ow_skills::phaselock::pick_target(&self.data.auto_aim, &cands, i.tan_half_fov).map(|c| index[c])
    }

    /// `CanPhaseLockTarget` and `CanLiftTargetIf` for `p`: `Ok(true)` lift, `Ok(false)` blocked, `Err(why)` invalid.
    fn judge(&self, p: &Seen, now: f64) -> Result<bool, String> {
        let info = p.archetype.as_ref().and_then(|a| self.data.pawns.get(a)).ok_or("its archetype was not read")?;
        let o = self.data.player_allegiance.as_ref().map(|a| opinion(a, info.allegiance.as_ref()));
        if o.as_deref() == Some("OPINION_Friendly") {
            return Err("friendly to Maya".into());
        }
        if self.lifted.as_ref().is_some_and(|l| l.path == p.path && l.stage != LiftStage::Dropping) {
            return Err("already phaselocked".into());
        }
        let _ = now;
        Ok(info.can_lift != Some(false))
    }

    /// One play step (module documentation).
    pub fn step(&mut self, i: &StepIn<'_>) -> StepOut {
        let mut out = StepOut { weapons_free: i.now >= self.weapon_busy_until, abort_reload: false };
        self.run_timers(i);
        self.update_lift(i);
        self.drain(i);
        if i.pressed {
            self.counts.presses += 1;
            let o = self.press(i);
            if !matches!(o, Outcome::Refused(_)) {
                self.counts.casts += 1;
            }
            // The cast move is played only with a target (`OnActionSkillStarted`: authority and a target); it blocks
            // weapon actions for its length (12b): aborts a reload, holds the trigger. With no target no move plays
            // (whether anything else does is open, NATIVE_ACTION_SKILL.md "Open").
            if !matches!(o, Outcome::Refused(_) | Outcome::Fizzled(_)) || matches!(&o, Outcome::Fizzled(w) if w != "no target") {
                self.counts.moves += 1;
                let m = if self.last_cast_hit { self.data.hit_move.as_ref() } else { self.data.miss_move.as_ref() };
                if let Some(m) = m.filter(|m| m.blocks_weapons) {
                    self.weapon_busy_until = i.now + m.duration();
                    out.abort_reload = true;
                    out.weapons_free = false;
                }
            }
            match &o {
                Outcome::Refused(_) => self.counts.refused += 1,
                Outcome::Lifted { .. } => self.counts.lifted += 1,
                Outcome::Blocked { .. } => self.counts.blocked += 1,
                Outcome::Fizzled(_) => self.counts.fizzled += 1,
            }
            self.event(i.step, i.now, Event::Pressed(o));
        }
        let ready = self.pool <= 0.0;
        if ready && !self.was_ready {
            self.event(i.step, i.now, Event::Ready);
        }
        self.was_ready = ready;
        out
    }

    /// `StartActionSkill` and `ServerStartActionSkill` (sections 1-2), then the activation and the cast.
    fn press(&mut self, i: &StepIn<'_>) -> Outcome {
        let target = self.prefer(i);
        if i.on_ladder {
            return Outcome::Refused("on a ladder".into());
        }
        let on_cooldown = self.pool > 0.0;
        if on_cooldown || self.active(i.now) {
            // Not toggled off (bCanBeToggledOff false), no active or cooldown ability for Phaselock.
            if self.data.can_be_toggled_off && self.active(i.now) {
                return Outcome::Refused("the skill can be toggled off, which play does not model".into());
            }
            return Outcome::Refused(if self.active(i.now) { "already active".into() } else { format!("on cooldown ({} s left)", ow_core::fmt::fmt_f(self.pool, 2)) });
        }
        if i.in_vehicle {
            return Outcome::Refused("in a vehicle seat".into());
        }
        if !ow_skills::skills::passes_min_grade_test(self.data.subject_to_grade_rules, self.grade) {
            return Outcome::Refused(format!("grade {} fails the grade test (bSubjectToGradeRules)", self.grade));
        }
        // The activation constraints (NATIVE_PHASELOCK_TARGETING.md section 4).
        if !(i.weapon_action_available && i.now >= self.weapon_busy_until) {
            return Outcome::Refused("the weapon action is not available (WeaponActionAvailableExpressionEvaluator)".into());
        }
        if i.healthy == Some(false) {
            return Outcome::Refused("Maya is not alive and well (HealthStateExpressionEvaluator)".into());
        }
        // Activated: OnActionSkillStarted.
        self.cast_at = i.now;
        let outcome = match target.map(|k| &i.pawns[k]) {
            None => {
                self.last_cast_hit = false;
                self.fizzle(i);
                Outcome::Fizzled("no target".into())
            }
            Some(p) => {
                let scale = self.time_scale(&p.path, i.now);
                self.skill_duration = self.data.lift_duration + self.lock_duration() * scale;
                match self.judge(p, i.now) {
                    Ok(true) => {
                        self.last_cast_hit = true;
                        self.lift(i, p);
                        Outcome::Lifted { target: p.path.clone(), skill_duration: self.skill_duration }
                    }
                    Ok(false) => {
                        self.last_cast_hit = false;
                        // TargetBlocked: no lift, no cooldown manager; the provider's delays end the skill.
                        self.active_until = Some(i.now + BLOCKED_END);
                        self.timers.push((i.now + BLOCKED_END, Timer::BlockedEnd));
                        Outcome::Blocked { target: p.path.clone() }
                    }
                    Err(why) => {
                        self.last_cast_hit = false;
                        self.fizzle(i);
                        Outcome::Fizzled(format!("{}: {why}", p.path))
                    }
                }
            }
        };
        // The delegate: StartActiveSkillCooldown refills the pool.
        self.pool = self.pool_max;
        outcome
    }

    fn fizzle(&mut self, i: &StepIn<'_>) {
        self.active_until = Some(i.now + self.data.release_buffer);
        self.timers.push((i.now + self.data.release_buffer, Timer::Fizzled));
    }

    fn lift(&mut self, i: &StepIn<'_>, p: &Seen) {
        let info = p.archetype.as_ref().and_then(|a| self.data.pawns.get(a));
        let lock_def = info.and_then(|x| x.lock_def.as_ref()).and_then(|d| self.data.lock_defs.get(d)).cloned();
        let height = lock_def.as_ref().map_or(0.0, |d| d.height_from_ground);
        let ch = info.map_or(0.0, |x| x.collision_height);
        let end = lift_end(i.world, p.location, ch, height);
        self.lifted = Some(Lifted {
            path: p.path.clone(),
            start: p.location,
            end,
            prev_bob: end,
            now_at: p.location,
            collision_height: ch,
            lock_def,
            stage: LiftStage::Lifting,
            stage_started: i.now,
            fall: None,
        });
        // OnSelectedTarget switches the cooldown manager on.
        self.manager_active = true;
        let d = self.skill_duration;
        self.timers.push((i.now + self.data.lift_duration, Timer::Lock));
        self.timers.push((i.now + d - self.data.lock_fade_out, Timer::Outro));
        self.timers.push((i.now + d, Timer::Release));
        self.timers.push((i.now + d + self.data.release_buffer, Timer::End));
        self.active_until = Some(i.now + d + self.data.release_buffer);
    }

    fn run_timers(&mut self, i: &StepIn<'_>) {
        // Due timers in time order (equal times in the order they were set).
        loop {
            let Some(k) = (0..self.timers.len()).filter(|&k| self.timers[k].0 <= i.now + 1e-9).min_by(|&a, &b| self.timers[a].0.total_cmp(&self.timers[b].0)) else { break };
            let (_, t) = self.timers.remove(k);
            match t {
                Timer::Lock => {
                    if let Some(l) = self.lifted.as_mut() {
                        l.stage = LiftStage::Locked;
                        l.stage_started = i.now;
                    }
                    self.event(i.step, i.now, Event::Locked);
                }
                Timer::Outro => {
                    if let Some(l) = self.lifted.as_mut() {
                        l.stage = LiftStage::Outro;
                        l.stage_started = i.now;
                    }
                    self.event(i.step, i.now, Event::Outro);
                }
                Timer::Release => {
                    // ReleaseTarget: the cooldown manager off (the drain starts), diminishing returns on the target,
                    // the drop (DropTarget: default physics, the pawn falls).
                    self.manager_active = false;
                    if let Some(l) = self.lifted.as_mut() {
                        l.stage = LiftStage::Dropping;
                        l.stage_started = i.now;
                        l.fall = Some((0.0, l.start[2]));
                        let until = i.now + self.data.diminishing_seconds;
                        let path = l.path.clone();
                        self.diminished.retain(|(p, _)| *p != path);
                        self.diminished.push((path, until));
                    }
                    self.event(i.step, i.now, Event::Released);
                }
                Timer::End => {
                    self.active_until = None;
                    self.event(i.step, i.now, Event::Ended);
                }
                Timer::Fizzled => {
                    // Fizzled: ResetSkillCooldown (pool to 0), then deactivate.
                    self.pool = 0.0;
                    self.active_until = None;
                    self.event(i.step, i.now, Event::FizzleEnded);
                }
                Timer::BlockedEnd => {
                    self.active_until = None;
                    self.event(i.step, i.now, Event::Ended);
                }
            }
        }
    }

    fn update_lift(&mut self, i: &StepIn<'_>) {
        let (lift, snap_h, snap_t, amp, freq, cast) = (
            self.data.lift_duration,
            self.data.snap_height_pct,
            self.data.snap_time_pct,
            self.data.bob_amplitude,
            self.data.bob_frequency,
            self.cast_at,
        );
        let mut landed = false;
        if let Some(l) = self.lifted.as_mut() {
            match l.stage {
                LiftStage::Lifting | LiftStage::Locked | LiftStage::Outro => {
                    let since = i.now - cast;
                    l.now_at = if since < lift {
                        lift_location(l.start, l.end, since, lift, snap_h, snap_t)
                    } else {
                        let b = bob_location(l.end, l.prev_bob, since, i.dt, amp, freq);
                        l.prev_bob = b;
                        b
                    };
                }
                LiftStage::Dropping => {
                    // Default physics: the pawn falls under the play mover's gravity (the AI pawn's own gravity is not
                    // read, UNVERIFIED) to where it stood.
                    if let Some((v, ground)) = l.fall {
                        let v = v + GRAVITY_Z * i.dt;
                        let z = l.now_at[2] + v * i.dt;
                        if z <= ground {
                            l.now_at[2] = ground;
                            landed = true;
                        } else {
                            l.now_at[2] = z;
                            l.fall = Some((v, ground));
                        }
                    }
                }
            }
            let _ = l.collision_height;
        }
        if landed {
            self.lifted = None;
            self.event(i.step, i.now, Event::Landed);
        }
    }

    fn drain(&mut self, i: &StepIn<'_>) {
        if self.pool <= 0.0 {
            return;
        }
        let mods: &[(ModifierType, f32)] = if self.manager_active { &self.data.manager_modifiers } else { &[] };
        let rate = f64::from(ow_skills::phaselock::lock_duration(self.data.consumption_rate as f32, mods));
        self.pool = (self.pool - rate * i.dt).max(0.0);
    }

    /// The lifted pawn for the drawer.
    pub fn lift_view(&self) -> Option<LiftView> {
        self.lifted.as_ref().map(|l| LiftView {
            path: l.path.clone(),
            location: [l.now_at[0] as f32, l.now_at[1] as f32, l.now_at[2] as f32],
            stage: l.stage,
            stage_started: l.stage_started,
            lock_def: l.lock_def.clone(),
        })
    }

    /// Moves the lifted pawn in `pawns` to where the lift holds it.
    pub fn lift_pawns(&self, pawns: &mut [crate::world::PawnActor]) {
        if let Some(l) = &self.lifted
            && let Some(p) = pawns.iter_mut().find(|p| p.path == l.path)
        {
            p.location = [l.now_at[0] as f32, l.now_at[1] as f32, l.now_at[2] as f32];
        }
    }

    /// What the HUD shows (NATIVE_ACTION_SKILL.md section 13 and ACTION_SKILL_HUD.md, read live 2026-10-22): the
    /// cooldown icon's frame `floor(2 + 98 x (1 - pool / max))` (100 when ready), and the lock bar's value
    /// `(now - SkillStartTime - LiftDuration) / (SkillDuration - LiftDuration)` while a target is held (state not 0),
    /// else none.
    pub fn hud(&self, now: f64) -> ActionSkillHud {
        let frac = if self.pool_max > 0.0 { (1.0 - self.pool / self.pool_max).clamp(0.0, 1.0) } else { 1.0 };
        let cooldown_frame = (2.0 + 98.0 * frac).floor().min(100.0);
        let bar = self.lifted.as_ref().filter(|l| l.stage != LiftStage::Dropping).and_then(|_| {
            let span = self.skill_duration - self.data.lift_duration;
            let v = (now - self.cast_at - self.data.lift_duration) / span;
            (span > 0.0 && v >= 0.0).then(|| v.min(1.0))
        });
        ActionSkillHud { cooldown_frame, bar }
    }

    pub fn event_text(&self, e: &Event) -> String {
        match e {
            Event::Pressed(o) => match o {
                Outcome::Refused(why) => format!("press refused: {why}"),
                Outcome::Lifted { target, skill_duration } => format!(
                    "cast: lifting {target} (SkillDuration {} s, release at {} s, end at {} s); pool {}",
                    ow_core::fmt::fmt_f(*skill_duration, 3),
                    ow_core::fmt::fmt_f(*skill_duration, 3),
                    ow_core::fmt::fmt_f(*skill_duration + self.data.release_buffer, 3),
                    ow_core::fmt::fmt_f(self.pool, 2)
                ),
                Outcome::Blocked { target } => format!("cast: {target} blocked by CanLiftTargetIf (no lift); pool {}", ow_core::fmt::fmt_f(self.pool, 2)),
                Outcome::Fizzled(why) => format!("cast: fizzle ({why}); pool {}, zeroed after {} s", ow_core::fmt::fmt_f(self.pool, 2), self.data.release_buffer),
            },
            Event::Locked => "locked (LockTarget)".into(),
            Event::Outro => "outro (StartOutro)".into(),
            Event::Released => format!("released (ReleaseTarget): the cooldown drains from {} s", ow_core::fmt::fmt_f(self.pool, 2)),
            Event::Ended => "skill ended (EndSkill)".into(),
            Event::FizzleEnded => "fizzle ended: pool zeroed, skill deactivated".into(),
            Event::Landed => "the target landed".into(),
            Event::Ready => "cooldown ready".into(),
            Event::ReloadAborted => "the cast move aborted the reload".into(),
        }
    }

    /// The binding line, once the game's bindings are read (`crate::settings::bindings`): the action's default key and
    /// the key it has now. `None` before.
    pub fn key_line(&mut self) -> Option<String> {
        if self.key_reported || !crate::settings::bindings::have_bindings() {
            return None;
        }
        self.key_reported = true;
        let a = &self.data.action_name;
        let b = crate::settings::bindings::bindings().unwrap_or_default();
        let keys: Vec<String> = b
            .defaults
            .iter()
            .filter(|d| d.action.eq_ignore_ascii_case(a))
            .map(|d| match b.moved.get(&d.key) {
                Some(to) => format!("{} (moved to {to})", d.key),
                None => d.key.clone(),
            })
            .collect();
        Some(format!("phaselock key: the devices bind the action {a} to {}", if keys.is_empty() { "no key".to_string() } else { keys.join(", ") }))
    }

    /// The summary line.
    pub fn summary(&self) -> String {
        let c = self.counts;
        format!(
            "phaselock: grade {}, lock duration {} s, cooldown {} s; presses {}, refused {}, casts {} (lifted {}, blocked {}, fizzled {}); pool {}",
            self.grade,
            ow_core::fmt::fmt_f(self.lock_duration(), 3),
            ow_core::fmt::fmt_f(self.pool_max, 3),
            c.presses,
            c.refused,
            c.casts,
            c.lifted,
            c.blocked,
            c.fizzled,
            ow_core::fmt::fmt_f(self.pool, 2)
        )
    }
}

/// The blocked target's skill end: the last of the provider's delays (0.95, 1.45, 3.2 s; PHASELOCK_STOCK_DATA.md, event
/// table) that lead to its `DeactivateSkill`. Which chain ends it is not read: taken as the longest, UNVERIFIED.
pub const BLOCKED_END: f64 = 3.2;

/// The fall's gravity, uu/s^2: the play mover's (`ow_assets::movement::mover::MovementParams::maya`), taken for the
/// AI pawn (its own is not read, UNVERIFIED).
pub const GRAVITY_Z: f64 = -500.0;

/// The HUD's action skill inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionSkillHud {
    /// `p1.character.cooldown`'s frame (2 just after a cast, 100 ready).
    pub cooldown_frame: f64,
    /// The lock bar's value in 0..=1 while a target is held, else `None` (the emblem off).
    pub bar: Option<f64>,
}

// ------------------------------------------------------------------------------------------------- the target's moves

/// The lifted pawn's special moves in the drawer (`LiftTarget`: the lift move, the loop queued after it; `DropTarget`:
/// the drop move stretched to `DropTime`), on the pawn's own AnimTree when it has the clips. A pawn whose sets lack a
/// clip keeps its pose (the record expects the same of the game, UNVERIFIED).
#[derive(Debug, Default)]
pub struct TargetAnimator {
    seen: Option<(String, LiftStage)>,
    /// The loop move to start at this sim time.
    queued: Option<(f64, String, TargetMove)>,
    pub lines: Vec<String>,
}

fn target_play(m: &TargetMove, rate: f32) -> crate::anim::tree::Play {
    use crate::anim::tree::Ending;
    let ending = match m.ending.as_deref().unwrap_or("") {
        e if e.ends_with("Loop") => Ending::Loop,
        e if e.ends_with("StopOnLastFrame") => Ending::StopOnLastFrame,
        e if e.ends_with("OnAnimEnd") => Ending::OnAnimEnd,
        _ => Ending::OnBlendOut,
    };
    let mut p = crate::anim::tree::Play::once(m.clip.clone(), m.blend_in, m.blend_out).with_ending(ending);
    p.rate = rate.max(1e-3);
    p
}

impl TargetAnimator {
    fn start(&mut self, layer: &mut crate::anim::pawns::PawnLayer, path: &str, m: &TargetMove, rate: f32) {
        match layer.play_world(path, &m.node, target_play(m, rate)) {
            Ok(node) => self.lines.push(format!("phaselock target {path}: {} on {node}", m.clip)),
            Err(e) => self.lines.push(format!("phaselock target {path}: {} not played ({e})", m.clip)),
        }
    }

    /// Follows `lifted` at sim time `now` (seconds).
    pub fn update(&mut self, lifted: Option<&LiftView>, now: f64, layer: &mut crate::anim::pawns::PawnLayer) {
        if let Some((at, path, m)) = self.queued.clone()
            && now >= at
        {
            self.queued = None;
            self.start(layer, &path, &m, m.rate);
        }
        let Some(l) = lifted else {
            self.seen = None;
            return;
        };
        let key = (l.path.clone(), l.stage);
        if self.seen.as_ref() == Some(&key) {
            return;
        }
        let first = self.seen.as_ref().is_none_or(|(p, _)| *p != l.path);
        self.seen = Some(key);
        let Some(def) = &l.lock_def else { return };
        match l.stage {
            LiftStage::Lifting if first => {
                if let Some(m) = &def.lift {
                    self.start(layer, &l.path, m, m.rate);
                    let len = layer.clip_seconds_world(&l.path, &m.clip).unwrap_or(0.0) / f64::from(m.rate.max(1e-3));
                    if let Some(h) = &def.hold {
                        self.queued = Some((now + len, l.path.clone(), h.clone()));
                    }
                } else if let Some(h) = &def.hold {
                    self.start(layer, &l.path, h, h.rate);
                }
            }
            LiftStage::Dropping => {
                self.queued = None;
                if let Some(m) = &def.drop {
                    let len = layer.clip_seconds_world(&l.path, &m.clip).unwrap_or(0.0);
                    let rate = if def.drop_time > 0.0 && len > 0.0 { (len / def.drop_time) as f32 } else { m.rate };
                    self.start(layer, &l.path, m, rate);
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------------------------------------- shared state

static HUD: Mutex<Option<ActionSkillHud>> = Mutex::new(None);
static MOVES: Mutex<(Option<FirstPersonMove>, Option<FirstPersonMove>)> = Mutex::new((None, None));
static ACTION: Mutex<Option<String>> = Mutex::new(None);

/// Sets what the HUD shows (play's thread); `None` hides nothing and drives nothing.
pub fn set_hud(h: Option<ActionSkillHud>) {
    if let Ok(mut s) = HUD.lock() {
        *s = h;
    }
}

/// What the HUD shows (the world thread's HUD tick).
pub fn hud_state() -> Option<ActionSkillHud> {
    HUD.lock().ok().and_then(|s| *s)
}

/// Sets the cast moves and the action's name from the data.
pub fn set_shared(data: &PhaselockData) {
    if let Ok(mut m) = MOVES.lock() {
        *m = (data.hit_move.clone(), data.miss_move.clone());
    }
    if let Ok(mut a) = ACTION.lock() {
        *a = Some(data.action_name.clone());
    }
}

/// The first-person cast move: the hit move or the miss move.
pub fn first_person_move(hit: bool) -> Option<FirstPersonMove> {
    MOVES.lock().ok().and_then(|m| if hit { m.0.clone() } else { m.1.clone() })
}

/// Whether `action` is the action skill's input action (the name read from the data, else the record's).
pub fn is_action_skill_action(action: &str) -> bool {
    let name = ACTION.lock().ok().and_then(|a| a.clone()).unwrap_or_else(|| RECORD_ACTION_NAME.to_string());
    action.eq_ignore_ascii_case(&name)
}

/// Whether a play-script segment presses the key on its first tick (its first word is [`SEGMENT`]).
pub fn segment_asks_cast(name: &str) -> bool {
    name.split_whitespace().next() == Some(SEGMENT)
}

#[cfg(test)]
mod tests;
