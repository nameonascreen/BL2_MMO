//! Owner: lane V4-PSYSREAD (BL2_MMO fork, visual parity plan). The particle system reader: UE3 `ParticleSystem`
//! templates read from the player's own 832/46 packages into a typed model ([`ParticleSystemDef`]) for the particle
//! lanes after it (simulation and sprites, mesh/beam/trail types, placed map effects, combat effects). Nothing here
//! draws.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-06-*-particle-system-reader*`. A port of the
//! project's own research reader `research/particle_system.py` (its notes and oracle counts are in
//! `docs/verification/PHASELOCK_STOCK_DATA.md`, "Particle template reader"), widened to every module class and to the
//! test maps' census. No listing, decompiler output or third-party code was used. **All of it is UNVERIFIED against
//! the running game** (no bl-sdk live read and no REA were available to this lane; neither is installed here).
//!
//! **The object graph** (as the packages hold it): `ParticleSystem.Emitters[]` → a `ParticleEmitter` subclass
//! (`EmitterName`, `LODLevels[]`, flags) → `ParticleLODLevel` (`Level`, `bEnabled`, `RequiredModule`,
//! `SpawnModule`, `TypeDataModule`, `Modules[]`) → modules, each an export of a `ParticleModule*` class. Every one is
//! an export whose tags follow a short prefix ([`tags::PREFIXES`]: the first whose stream ends exactly at the export's
//! end; the counts per prefix are in the census).
//!
//! **Effective values** ([`tags::Resolver`]). Cooked exports are delta-serialized: a property equal to the
//! archetype's is not written. A value is the export's own tag, else its archetype's effective value (the
//! `ArchetypeIndex`, else the same-named child of the outer's archetype, else the class's `Default__` object), else
//! absent (a consumer takes zero/false). Tagged structs merge field by field, arrays are replaced whole. FITTED by
//! the research reader (its baked tables match the kept distribution objects only with this chain); UNVERIFIED as
//! the engine's rule. Script struct defaults (`structdefaultproperties`) are not applied.
//!
//! **Raw distributions** ([`distribution`]). A `RawDistributionFloat` / `RawDistributionVector` struct holds
//! `Distribution` (an object; usually None once cooked), `Type`, `Op`, `LookupTableNumElements`,
//! `LookupTableChunkSize`, `LookupTable` (floats), `LookupTableTimeScale`, `LookupTableStartTime`. The table layout
//! (FITTED by the research reader, checked here on every table by [`distribution::check_table`]): two range floats,
//! then entries of `ChunkSize = NumElements x width` floats (width 1 or 3; `NumElements` 2 is a low/high pair),
//! spaced `1 / TimeScale` from `StartTime`; constants and pairs are two entries with time scale 0. The evaluator
//! reads the table when it passes the check, else the distribution object when one is kept and modelled
//! (`Distribution{Float,Vector}{Constant,Uniform,ConstantCurve,UniformCurve}`, the particle parameters' `Constant`).
//! Entry lerp, the pair's random lerp (`Op` 2) or pick (`Op` 3), curve modes and axis locks are public UE3 behaviour,
//! UNVERIFIED for BL2.
//!
//! **Census** ([`census`]): the levels of a map (the persistent package and every `LevelStreaming*` `PackageName`,
//! breadth first), the placed `ParticleSystemComponent`s and their `Template`s, every `ParticleSystem` export of those
//! packages, read; emitter, module, type-data and distribution kinds counted; failures listed with their reason.

pub mod census;
pub mod distribution;
pub mod tags;

#[cfg(test)]
mod tests;

use std::fmt;

use ow_package::PackageId;

pub use distribution::{DistributionObject, RawDistribution, Width};
pub use tags::{Fields, ObjRef, Resolver, Value};

/// Why something did not read.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum ParticleError {
    Read(String),
    /// No prefix gives a tag stream that parses.
    Tags { path: String, reason: String },
    WrongClass { path: String, class: String },
}

impl fmt::Display for ParticleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParticleError::Read(e) => write!(f, "{e}"),
            ParticleError::Tags { path, reason } => write!(f, "{path}: no prefix gives a tag stream that parses ({reason})"),
            ParticleError::WrongClass { path, class } => write!(f, "{path} is a {class}, not a ParticleSystem"),
        }
    }
}

impl std::error::Error for ParticleError {}

/// One module: its class and effective values, with every raw distribution typed ([`Value::Distribution`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleDef {
    pub path: String,
    pub class: String,
    pub fields: Fields,
    /// Why the module's tags did not read (its fields are then empty).
    pub error: Option<String>,
}

impl ModuleDef {
    /// The raw distribution of top-level property `name`.
    pub fn distribution(&self, name: &str) -> Option<&RawDistribution> {
        match self.fields.get(name)? {
            Value::Distribution(d) => Some(d),
            _ => None,
        }
    }

    /// Every raw distribution, with its property path (`Rate`, `DynamicParams[0].ParamValue`).
    pub fn distributions(&self) -> Vec<(String, &RawDistribution)> {
        let mut out = Vec::new();
        collect(&self.fields, "", &mut out);
        out
    }

    /// The class without its `ParticleModule` prefix.
    pub fn short_class(&self) -> &str {
        self.class.strip_prefix("ParticleModule").unwrap_or(&self.class)
    }
}

fn collect<'a>(fields: &'a Fields, prefix: &str, out: &mut Vec<(String, &'a RawDistribution)>) {
    for (name, value) in &fields.0 {
        let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}.{name}") };
        collect_value(value, &path, out);
    }
}

fn collect_value<'a>(value: &'a Value, path: &str, out: &mut Vec<(String, &'a RawDistribution)>) {
    match value {
        Value::Distribution(d) => out.push((path.to_string(), d)),
        Value::Struct { fields, .. } => collect(fields, path, out),
        Value::Array(items) => {
            for (k, v) in items.iter().enumerate() {
                collect_value(v, &format!("{path}[{k}]"), out);
            }
        }
        _ => {}
    }
}

/// One LOD level of an emitter.
#[derive(Debug, Clone, PartialEq)]
pub struct LodDef {
    pub path: String,
    pub level: i32,
    pub enabled: bool,
    pub required: Option<ModuleDef>,
    pub spawn: Option<ModuleDef>,
    pub type_data: Option<ModuleDef>,
    pub modules: Vec<ModuleDef>,
}

/// One emitter.
#[derive(Debug, Clone, PartialEq)]
pub struct EmitterDef {
    pub path: String,
    pub class: String,
    pub name: String,
    /// `bCookedOut`.
    pub cooked_out: bool,
    /// Every effective value except `LODLevels` (flags such as `bDisabledLODsKeepEmitterAlive`, render mode).
    pub fields: Fields,
    /// In `Level` order.
    pub lods: Vec<LodDef>,
}

/// One particle system template.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleSystemDef {
    pub path: String,
    pub package: PackageId,
    pub class: String,
    /// Every effective value except `Emitters` (`UpdateTime_FPS`, `LODDistances`, `SystemUpdateMode`, ...).
    pub fields: Fields,
    pub emitters: Vec<EmitterDef>,
    /// Everything that did not read or failed a check, one line each.
    pub issues: Vec<String>,
}

impl ParticleSystemDef {
    /// Every module of every LOD (required, spawn, type data, then the list), with its emitter and LOD indices.
    pub fn modules(&self) -> impl Iterator<Item = (usize, usize, &ModuleDef)> {
        self.emitters.iter().enumerate().flat_map(|(e, em)| {
            em.lods.iter().enumerate().flat_map(move |(l, lod)| {
                lod.required
                    .iter()
                    .chain(lod.spawn.iter())
                    .chain(lod.type_data.iter())
                    .chain(lod.modules.iter())
                    .map(move |m| (e, l, m))
            })
        })
    }
}

/// Whether a class name is a particle system's. Only `ParticleSystem` itself: no subclass occurs in the census maps
/// (other classes whose names end so, such as `Behavior_SpawnParticleSystem`, are not templates).
pub fn is_system_class(class: &str) -> bool {
    class == "ParticleSystem"
}

/// Reads the particle system at export `index` of package `package` (an import is followed first).
pub fn read_system(r: &mut Resolver<'_>, package: PackageId, index: i32) -> Result<ParticleSystemDef, ParticleError> {
    let (package, index) = r
        .resolve_index(package, index)
        .ok_or_else(|| ParticleError::Read(format!("reference {index} resolves nowhere")))?;
    let pkg = r.store.shared(package);
    let path = pkg.path_of(index).map_err(|e| ParticleError::Read(e.to_string()))?;
    let class = tags::class_name(&pkg, index);
    if !is_system_class(&class) {
        return Err(ParticleError::WrongClass { path, class });
    }
    let fields = r.effective(package, index)?;
    let mut issues = Vec::new();
    let mut emitters = Vec::new();
    for e in fields.objects("Emitters") {
        match read_emitter(r, e, &mut issues) {
            Some(em) => emitters.push(em),
            None => continue,
        }
    }
    let fields = Fields(fields.0.iter().filter(|(n, _)| n != "Emitters").cloned().collect());
    let fields = typed(r, &fields, &path, &mut issues);
    Ok(ParticleSystemDef { path, package, class, fields, emitters, issues })
}

fn read_emitter(r: &mut Resolver<'_>, e: &ObjRef, issues: &mut Vec<String>) -> Option<EmitterDef> {
    let Some((p, i)) = r.resolve(e) else {
        issues.push(format!("emitter {} resolves nowhere", e.path));
        return None;
    };
    let class = tags::class_name(&r.store.shared(p), i);
    let fields = match r.effective(p, i) {
        Ok(f) => f,
        Err(err) => {
            issues.push(format!("emitter {}: {err}", e.path));
            return None;
        }
    };
    let mut lods = Vec::new();
    for l in fields.objects("LODLevels") {
        if let Some(lod) = read_lod(r, l, issues) {
            lods.push(lod);
        }
    }
    lods.sort_by_key(|l| l.level);
    let rest = Fields(fields.0.iter().filter(|(n, _)| n != "LODLevels").cloned().collect());
    Some(EmitterDef {
        path: e.path.clone(),
        class,
        name: fields.text("EmitterName").unwrap_or("None").to_string(),
        cooked_out: fields.bool("bCookedOut").unwrap_or(false),
        fields: typed(r, &rest, &e.path, issues),
        lods,
    })
}

fn read_lod(r: &mut Resolver<'_>, l: &ObjRef, issues: &mut Vec<String>) -> Option<LodDef> {
    let Some((p, i)) = r.resolve(l) else {
        issues.push(format!("LOD {} resolves nowhere", l.path));
        return None;
    };
    let fields = match r.effective(p, i) {
        Ok(f) => f,
        Err(err) => {
            issues.push(format!("LOD {}: {err}", l.path));
            return None;
        }
    };
    let mut one = |name: &str| fields.object(name).cloned().map(|m| read_module(r, &m, issues));
    let required = one("RequiredModule");
    let spawn = one("SpawnModule");
    let type_data = one("TypeDataModule");
    let modules = fields.objects("Modules").into_iter().cloned().collect::<Vec<_>>();
    let modules = modules.iter().map(|m| read_module(r, m, issues)).collect();
    Some(LodDef {
        path: l.path.clone(),
        level: fields.i32("Level").unwrap_or(0),
        enabled: fields.bool("bEnabled").unwrap_or(false),
        required,
        spawn,
        type_data,
        modules,
    })
}

fn read_module(r: &mut Resolver<'_>, m: &ObjRef, issues: &mut Vec<String>) -> ModuleDef {
    let Some((p, i)) = r.resolve(m) else {
        issues.push(format!("module {} resolves nowhere", m.path));
        return ModuleDef { path: m.path.clone(), class: String::new(), fields: Fields::default(), error: Some("resolves nowhere".into()) };
    };
    let class = tags::class_name(&r.store.shared(p), i);
    match r.effective(p, i) {
        Ok(f) => {
            let fields = typed(r, &f, &m.path, issues);
            ModuleDef { path: m.path.clone(), class, fields, error: None }
        }
        Err(err) => {
            issues.push(format!("module {}: {err}", m.path));
            ModuleDef { path: m.path.clone(), class, fields: Fields::default(), error: Some(err.to_string()) }
        }
    }
}

/// `fields` with every `RawDistribution*` struct typed and its object read.
fn typed(r: &mut Resolver<'_>, fields: &Fields, at: &str, issues: &mut Vec<String>) -> Fields {
    Fields(fields.0.iter().map(|(n, v)| (n.clone(), typed_value(r, v, &format!("{at}.{n}"), issues))).collect())
}

fn typed_value(r: &mut Resolver<'_>, value: &Value, at: &str, issues: &mut Vec<String>) -> Value {
    match value {
        Value::Struct { ty, fields } if ty == "RawDistributionFloat" || ty == "RawDistributionVector" => {
            let width = if ty == "RawDistributionFloat" { Width::Float } else { Width::Vector };
            let mut d = RawDistribution::from_fields(width, fields);
            if !d.table.values.is_empty() {
                let fails = distribution::check_table(&d.table, width);
                if !fails.is_empty() {
                    issues.push(format!("{at}: table {}", fails.join("; ")));
                }
            }
            if let Some(o) = fields.object("Distribution").cloned() {
                match r.resolve(&o) {
                    Some((p, i)) => {
                        let class = tags::class_name(&r.store.shared(p), i);
                        match r.effective(p, i) {
                            Ok(f) => d.object = Some(distribution::object_from(&class, &f)),
                            Err(e) => d.object_error = Some(e.to_string()),
                        }
                        d.object_class = Some(class);
                    }
                    None => d.object_error = Some("resolves nowhere".into()),
                }
                if let Some(e) = &d.object_error {
                    issues.push(format!("{at}: distribution {}: {e}", o.path));
                }
            }
            Value::Distribution(Box::new(d))
        }
        Value::Struct { ty, fields } => Value::Struct { ty: ty.clone(), fields: typed(r, fields, at, issues) },
        Value::Array(items) => Value::Array(
            items.iter().enumerate().map(|(k, v)| typed_value(r, v, &format!("{at}[{k}]"), issues)).collect(),
        ),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------------------------------------- dump

fn short(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f}"),
        Value::Bool(b) => b.to_string(),
        Value::Byte(b) => format!("{b}"),
        Value::Enum(s) | Value::Name(s) => s.clone(),
        Value::Str(s) => format!("{s:?}"),
        Value::Object(None) => "None".into(),
        Value::Object(Some(o)) => o.path.clone(),
        Value::Struct { ty, fields } => {
            let inner: Vec<String> = fields.0.iter().map(|(n, v)| format!("{n}={}", short(v))).collect();
            format!("{ty}({})", inner.join(", "))
        }
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().take(8).map(short).collect();
            let more = if items.len() > 8 { format!(", ... {} total", items.len()) } else { String::new() };
            format!("[{}{more}]", inner.join(", "))
        }
        Value::Raw(n) => format!("<{n} raw bytes>"),
        Value::Distribution(d) => describe_distribution(d),
    }
}

fn fmt3(v: [f32; 3], width: Width) -> String {
    match width {
        Width::Float => format!("{}", v[0]),
        Width::Vector => format!("({}, {}, {})", v[0], v[1], v[2]),
    }
}

/// A one-line description of a raw distribution: kind, header, table size, and values at t = 0, 0.5, 1 with the
/// random fractions 0, 0.5 and 1.
pub fn describe_distribution(d: &RawDistribution) -> String {
    let t = &d.table;
    let mut s = format!(
        "{} [type {} op {:?} elements {} chunk {} timescale {} start {} floats {}]",
        d.kind(),
        t.type_,
        t.op,
        t.elements,
        t.chunk,
        t.time_scale,
        t.start_time,
        t.values.len()
    );
    if let Some(p) = &d.object_path {
        s.push_str(&format!(" object {p}"));
    }
    if d.source() != distribution::Source::Nothing {
        let mut parts = Vec::new();
        for time in [0.0f32, 0.5, 1.0] {
            let lo = d.eval(time, [0.0; 3]).map(|v| fmt3(v, d.width)).unwrap_or_default();
            let mid = d.eval(time, [0.5; 3]).map(|v| fmt3(v, d.width)).unwrap_or_default();
            let hi = d.eval(time, [1.0; 3]).map(|v| fmt3(v, d.width)).unwrap_or_default();
            if lo == hi {
                parts.push(format!("t{time}={mid}"));
            } else {
                parts.push(format!("t{time}={lo}..{hi}"));
            }
        }
        s.push_str(&format!(" = {}", parts.join(" ")));
    }
    s
}

/// Properties left out of the dump: editor-only values (research/particle_system.py `EDITOR_ONLY`).
pub const EDITOR_ONLY: [&str; 12] = [
    "ModuleEditorColor",
    "EmitterEditorColor",
    "bEditable",
    "ThumbnailAngle",
    "ThumbnailDistance",
    "ThumbnailWarmup",
    "ThumbnailImage",
    "ThumbnailImageOutOfDate",
    "CurveEdSetup",
    "PreviewLightRadius",
    "PreviewLightBrightness",
    "BackgroundColor",
];

fn dump_fields(out: &mut String, fields: &Fields, indent: &str) {
    use fmt::Write as _;
    for (n, v) in &fields.0 {
        if EDITOR_ONLY.iter().any(|e| e.eq_ignore_ascii_case(n)) {
            continue;
        }
        let _ = writeln!(out, "{indent}{n} = {}", short(v));
    }
}

fn dump_module(out: &mut String, role: &str, m: &ModuleDef, indent: &str) {
    use fmt::Write as _;
    let _ = writeln!(out, "{indent}{role} {} ({})", m.class, m.path);
    if let Some(e) = &m.error {
        let _ = writeln!(out, "{indent}  ERROR {e}");
    }
    dump_fields(out, &m.fields, &format!("{indent}  "));
}

/// The text dump of a system: every emitter, LOD and module with its effective values.
pub fn dump(def: &ParticleSystemDef) -> String {
    use fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "particle system {} ({}), {} emitters", def.path, def.class, def.emitters.len());
    dump_fields(&mut out, &def.fields, "  ");
    for (k, e) in def.emitters.iter().enumerate() {
        let _ = writeln!(out, "  emitter {k} {:?} {} ({}), {} LODs", e.name, e.class, e.path, e.lods.len());
        dump_fields(&mut out, &e.fields, "    ");
        for lod in &e.lods {
            let _ = writeln!(out, "    LOD {} enabled {} ({})", lod.level, lod.enabled, lod.path);
            if let Some(m) = &lod.required {
                dump_module(&mut out, "required", m, "      ");
            }
            if let Some(m) = &lod.spawn {
                dump_module(&mut out, "spawn", m, "      ");
            }
            if let Some(m) = &lod.type_data {
                dump_module(&mut out, "type data", m, "      ");
            }
            for (i, m) in lod.modules.iter().enumerate() {
                dump_module(&mut out, &format!("module {i}"), m, "      ");
            }
        }
    }
    for issue in &def.issues {
        let _ = writeln!(out, "  issue: {issue}");
    }
    out
}
