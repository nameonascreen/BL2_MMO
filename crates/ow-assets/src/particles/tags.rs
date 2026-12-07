//! Owner: lane V4-PSYSREAD. Effective tagged properties of particle exports: each export's own tags (found at the
//! prefix whose stream ends exactly at the export's end), converted to [`Value`]s with object references kept
//! with the package they were read in, and merged over the archetype chain (module notes in `particles.rs`).

use std::collections::HashMap;
use std::rc::Rc;

use ow_package::PackageId;
use ow_package::PackageStore;
use ow_package::package::Package;
use ow_package::props::{self, ArrayScope, ArrayTyper, ElementType, PropEntry, PropValue};

use super::ParticleError;

/// The prefixes tried, in order, before an export's tag stream: 4 for an ordinary object, 8 and 16 for the
/// distribution subobjects and components research/particle_system.py found, 12 as it also tries, and 26 for an actor
/// placed in a level. The first whose stream ends exactly at the export's end wins (the structural oracle); with
/// none, the first that parses is kept and its trailing byte count reported. What the extra prefix words hold is not
/// known (UNVERIFIED).
pub const PREFIXES: [usize; 5] = [4, 8, 16, 12, 26];

/// The array element types this reader gives, by property name (an array not listed with elements stays
/// [`Value::Raw`] and is counted, never guessed). Struct element names only matter for the fixed layouts
/// (`ow_package::props`); every struct listed here is a tagged struct.
pub fn array_element(property: &str) -> Option<ElementType> {
    Some(match property {
        "LookupTable" | "LODDistances" => ElementType::Float,
        "Emitters" | "LODLevels" | "Modules" | "SpawnModules" | "UpdateModules" | "OrbitModules"
        | "EventReceiverModules" | "SpawningModules" | "MeshMaterials" | "DefaultMaterials" | "Materials" | "DecalMaterials"
        | "ReferencedObjects" => ElementType::Object,
        "MaterialParameters" | "ValidAssociatedBones" | "BoneNames" => ElementType::Name,
        "SourceOffsetDefaults" => ElementType::Struct("Vector".into()),
        "BurstList" => ElementType::Struct("ParticleBurst".into()),
        "DynamicParams" => ElementType::Struct("EmitterDynamicParameter".into()),
        "LODSettings" => ElementType::Struct("ParticleSystemLOD".into()),
        "Points" => ElementType::Struct("InterpCurvePoint".into()),
        "InstanceParameters" => ElementType::Struct("ParticleSysParam".into()),
        "SourceLocations" => ElementType::Struct("LocationBoneSocketInfo".into()),
        "Events" => ElementType::Struct("ParticleEvent_GenerateInfo".into()),
        "ParticleModuleEventsToSendToGame" => ElementType::Object,
        _ => return None,
    })
}

struct Typer;

impl ArrayTyper for Typer {
    fn element(&self, _scope: &ArrayScope<'_>, property: &str) -> Option<ElementType> {
        array_element(property)
    }
}

/// A reference as read: the package it was read in and the package-relative index (never 0), with its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjRef {
    pub package: PackageId,
    pub index: i32,
    pub path: String,
}

/// One effective value.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    Bool(bool),
    Byte(u8),
    Enum(String),
    Name(String),
    Str(String),
    Object(Option<ObjRef>),
    Struct { ty: String, fields: Fields },
    Array(Vec<Value>),
    /// The byte count of a value the tag walker kept undecoded (an untyped array with elements, an unknown tag).
    Raw(usize),
    /// A `RawDistributionFloat` / `RawDistributionVector`, typed ([`super::distribution`]).
    Distribution(Box<super::distribution::RawDistribution>),
}

impl Value {
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f32),
            _ => None,
        }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Byte(b) => Some(i32::from(*b)),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_object(&self) -> Option<&ObjRef> {
        match self {
            Value::Object(Some(o)) => Some(o),
            _ => None,
        }
    }
    pub fn as_fields(&self) -> Option<&Fields> {
        match self {
            Value::Struct { fields, .. } => Some(fields),
            _ => None,
        }
    }
    /// `[X, Y, Z]` of a `Vector` struct.
    pub fn as_vector(&self) -> Option<[f32; 3]> {
        let f = self.as_fields()?;
        Some([f.f32("X")?, f.f32("Y")?, f.f32("Z")?])
    }
}

/// Named values in serialized order; a static-array element past index 0 is named `Name[i]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields(pub Vec<(String, Value)>);

impl Fields {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }
    pub fn f32(&self, name: &str) -> Option<f32> {
        self.get(name)?.as_f32()
    }
    pub fn i32(&self, name: &str) -> Option<i32> {
        self.get(name)?.as_i32()
    }
    pub fn bool(&self, name: &str) -> Option<bool> {
        self.get(name)?.as_bool()
    }
    pub fn object(&self, name: &str) -> Option<&ObjRef> {
        self.get(name)?.as_object()
    }
    pub fn objects(&self, name: &str) -> Vec<&ObjRef> {
        match self.get(name) {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_object).collect(),
            _ => Vec::new(),
        }
    }
    /// A name, enum or string value as text.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Name(s) | Value::Enum(s) | Value::Str(s) => Some(s),
            _ => None,
        }
    }
    fn set(&mut self, name: &str, value: Value) {
        match self.0.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some(slot) => slot.1 = value,
            None => self.0.push((name.to_string(), value)),
        }
    }
}

/// `own` over `base`: tagged structs merge field by field, everything else (arrays included) is replaced whole
/// (research/particle_system.py `merge`; UE3's delta serialization against the archetype, UNVERIFIED for BL2 beyond
/// the table oracles).
pub fn merge(base: &Fields, own: &Fields) -> Fields {
    let mut out = base.clone();
    for (name, value) in &own.0 {
        let merged = match (out.get(name), value) {
            (Some(Value::Struct { ty: bt, fields: bf }), Value::Struct { ty, fields }) if bt == ty => {
                Value::Struct { ty: ty.clone(), fields: merge(bf, fields) }
            }
            _ => value.clone(),
        };
        out.set(name, merged);
    }
    out
}

/// An export's own tags and where they were found.
#[derive(Debug, Clone)]
pub struct OwnTags {
    pub prefix: usize,
    /// Bytes left between the `None` tag and the export's end (0 for an exact fit).
    pub trailing: usize,
    pub fields: Fields,
}

fn convert(pkg: &Package, id: PackageId, value: &PropValue) -> Value {
    match value {
        PropValue::Int(i) => Value::Int(*i),
        PropValue::Float(f) => Value::Float(*f),
        PropValue::Bool(b) => Value::Bool(*b),
        PropValue::Byte(b) => Value::Byte(*b),
        PropValue::Enum(s) => Value::Enum(s.clone()),
        PropValue::Name(s) => Value::Name(s.clone()),
        PropValue::Str(s) => Value::Str(s.clone()),
        PropValue::Object(0) => Value::Object(None),
        PropValue::Object(r) => Value::Object(Some(ObjRef {
            package: id,
            index: *r,
            path: pkg.path_of(*r).unwrap_or_else(|_| format!("<ref {r}>")),
        })),
        PropValue::Struct { ty, fields, .. } => Value::Struct { ty: ty.clone(), fields: convert_entries(pkg, id, fields) },
        PropValue::Array(items) => Value::Array(items.iter().map(|v| convert(pkg, id, v)).collect()),
        PropValue::Raw(bytes) => Value::Raw(bytes.len()),
        PropValue::Delegate { .. } => Value::Raw(0),
        _ => Value::Raw(0),
    }
}

fn convert_entries(pkg: &Package, id: PackageId, entries: &[PropEntry]) -> Fields {
    Fields(
        entries
            .iter()
            .map(|e| {
                let name = if e.index == 0 { e.name.clone() } else { format!("{}[{}]", e.name, e.index) };
                (name, convert(pkg, id, &e.value))
            })
            .collect(),
    )
}

/// The own tags of export `index` of `pkg` (see [`PREFIXES`]).
pub fn own_tags(pkg: &Package, id: PackageId, index: i32) -> Result<OwnTags, ParticleError> {
    let object = pkg.object(index).map_err(|e| ParticleError::Read(e.to_string()))?;
    let size = usize::try_from(object.size).unwrap_or(0);
    let mut first: Option<OwnTags> = None;
    let mut last_error = String::from("the export is shorter than every prefix");
    for prefix in PREFIXES {
        if prefix + 8 > size {
            continue;
        }
        match props::read_tagged(pkg, index, prefix, &Typer) {
            Ok(walked) => {
                let trailing = size.saturating_sub(walked.end);
                let tags = OwnTags { prefix, trailing, fields: convert_entries(pkg, id, &walked.entries) };
                if trailing == 0 {
                    return Ok(tags);
                }
                if first.is_none() {
                    first = Some(tags);
                }
            }
            Err(e) => last_error = e.to_string(),
        }
    }
    first.ok_or_else(|| ParticleError::Tags { path: pkg.path_of(index).unwrap_or_default(), reason: last_error })
}

/// The class name of an export ("" for a class).
pub fn class_name(pkg: &Package, index: i32) -> String {
    match pkg.object(index) {
        Ok(o) if o.class != 0 => pkg.object(o.class).map(|c| c.name.clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Effective values over a package store, with caches. Archetype of an export (research/particle_system.py
/// `Resolver.archetype`, FITTED there): its `ArchetypeIndex` when set (an import resolved through the store);
/// otherwise, for a subobject whose outer has an archetype, the same-named child of that archetype; otherwise the
/// class default object `Default__<Class>` of the class's package. A `Default__` object with no archetype is a root.
pub struct Resolver<'s> {
    pub store: &'s mut PackageStore,
    own: HashMap<(PackageId, i32), Rc<OwnTags>>,
    effective: HashMap<(PackageId, i32), Rc<Fields>>,
    children: HashMap<PackageId, HashMap<(i32, String), i32>>,
    cdo: HashMap<String, Option<(PackageId, i32)>>,
    imports: HashMap<(PackageId, i32), Option<(PackageId, i32)>>,
    /// Exports read, by the prefix their tags were found at.
    pub prefixes: HashMap<usize, usize>,
    /// Exports whose tags parse only with bytes left over, by class.
    pub trailing: HashMap<String, usize>,
    /// Archetypes that could not be found (the import's path), with counts.
    pub missing_archetypes: HashMap<String, usize>,
}

impl<'s> Resolver<'s> {
    pub fn new(store: &'s mut PackageStore) -> Self {
        Resolver {
            store,
            own: HashMap::new(),
            effective: HashMap::new(),
            children: HashMap::new(),
            cdo: HashMap::new(),
            imports: HashMap::new(),
            prefixes: HashMap::new(),
            trailing: HashMap::new(),
            missing_archetypes: HashMap::new(),
        }
    }

    pub fn package(&self, id: PackageId) -> &Package {
        self.store.get(id)
    }

    /// The export a reference names: an export is itself, an import goes through the store. `None` when the import
    /// is found nowhere.
    pub fn resolve(&mut self, r: &ObjRef) -> Option<(PackageId, i32)> {
        self.resolve_index(r.package, r.index)
    }

    pub fn resolve_index(&mut self, package: PackageId, index: i32) -> Option<(PackageId, i32)> {
        if index > 0 {
            return Some((package, index));
        }
        if index == 0 {
            return None;
        }
        if let Some(hit) = self.imports.get(&(package, index)) {
            return *hit;
        }
        let hit = self.store.resolve(package, index).ok().flatten();
        self.imports.insert((package, index), hit);
        hit
    }

    pub fn own(&mut self, package: PackageId, index: i32) -> Result<Rc<OwnTags>, ParticleError> {
        if let Some(t) = self.own.get(&(package, index)) {
            return Ok(t.clone());
        }
        let pkg = self.store.shared(package);
        let tags = Rc::new(own_tags(&pkg, package, index)?);
        *self.prefixes.entry(tags.prefix).or_default() += 1;
        if tags.trailing != 0 {
            *self.trailing.entry(class_name(&pkg, index)).or_default() += 1;
        }
        self.own.insert((package, index), tags.clone());
        Ok(tags)
    }

    fn child(&mut self, package: PackageId, outer: i32, name: &str) -> Option<i32> {
        let pkg = self.store.shared(package);
        let map = self.children.entry(package).or_insert_with(|| {
            let mut m = HashMap::new();
            for (k, e) in pkg.exports.iter().enumerate() {
                m.entry((e.outer, e.name.to_ascii_lowercase())).or_insert(k as i32 + 1);
            }
            m
        });
        map.get(&(outer, name.to_ascii_lowercase())).copied()
    }

    fn class_default(&mut self, package: PackageId, index: i32) -> Option<(PackageId, i32)> {
        let pkg = self.store.shared(package);
        let entry = pkg.object(index).ok()?;
        if entry.class == 0 {
            return None;
        }
        let class_path = pkg.path_of(entry.class).ok()?;
        if entry.class > 0 {
            let class = pkg.object(entry.class).ok()?;
            let (outer, name) = (class.outer, format!("Default__{}", class.name));
            return self.child(package, outer, &name).map(|i| (package, i));
        }
        if let Some(hit) = self.cdo.get(&class_path) {
            return *hit;
        }
        let hit = class_path.split_once('.').and_then(|(pkg_name, class)| {
            let name = ow_core::PackageName::parse(pkg_name).ok()?;
            let id = self.store.load(&name).ok()?;
            let cdo = format!("Default__{class}");
            self.child(id, 0, &cdo).map(|i| (id, i))
        });
        self.cdo.insert(class_path, hit);
        hit
    }

    /// The archetype of an export (see the type's notes); `None` for a root.
    pub fn archetype(&mut self, package: PackageId, index: i32) -> Option<(PackageId, i32)> {
        let pkg = self.store.shared(package);
        let entry = pkg.object(index).ok()?.clone();
        if entry.archetype != 0 {
            let hit = self.resolve_index(package, entry.archetype);
            if hit.is_none() {
                let path = pkg.path_of(entry.archetype).unwrap_or_default();
                *self.missing_archetypes.entry(path).or_default() += 1;
            }
            return hit;
        }
        if entry.name.starts_with("Default__") {
            return None;
        }
        if entry.outer > 0 {
            if let Some((q, qi)) = self.archetype(package, entry.outer) {
                if let Some(c) = self.child(q, qi, &entry.name) {
                    return Some((q, c));
                }
            }
        }
        self.class_default(package, index)
    }

    /// The effective values of an export: its own tags merged over its archetype's effective values.
    pub fn effective(&mut self, package: PackageId, index: i32) -> Result<Rc<Fields>, ParticleError> {
        self.effective_at(package, index, 0)
    }

    fn effective_at(&mut self, package: PackageId, index: i32, depth: u32) -> Result<Rc<Fields>, ParticleError> {
        if let Some(f) = self.effective.get(&(package, index)) {
            return Ok(f.clone());
        }
        if depth > 32 {
            return Err(ParticleError::Read("archetype chain deeper than 32".into()));
        }
        let base = match self.archetype(package, index) {
            Some((q, qi)) if (q, qi) != (package, index) => match self.effective_at(q, qi, depth + 1) {
                Ok(f) => f,
                // A default object that does not read leaves the export's own values (reported by the caller's
                // census through `own`'s error on that object).
                Err(_) => Rc::new(Fields::default()),
            },
            _ => Rc::new(Fields::default()),
        };
        let own = self.own(package, index)?;
        let merged = Rc::new(merge(&base, &own.fields));
        self.effective.insert((package, index), merged.clone());
        Ok(merged)
    }
}
