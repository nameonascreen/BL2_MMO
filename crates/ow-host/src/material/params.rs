//! Owner: lane V1-PARAMS (BL2_MMO fork, visual parity plan). Material instance scalar and vector parameters, read
//! along each material's chain, and the diffuse colour multiplier ("tint") the renderer draws them with.
//!
//! AI-assisted (Claude Code).
//!
//! **What is read.** For each scene material, its chain from the material up to its base `Material`:
//! - each instance's `ScalarParameterValues` and `VectorParameterValues` (`ParameterName`, `ParameterValue`), the
//!   material's own nearest, a nearer level replacing a farther one's entry of the same name (case folded);
//! - the base's surviving parameter expressions (`Expressions`, each with `ParameterName` and `DefaultValue`: a float
//!   for a scalar parameter, a `LinearColor` for a vector one), which give the defaults a name takes when no instance
//!   sets it. The scalars are the library's ([`MaterialInfo::scalars`], the same merge); the vectors are read here.
//! - the base's `DiffuseColor` input: the expression it is wired to, if any, and that expression's own inputs, walked
//!   down (any struct property with an `Expression` field is an input). This is the evidence a parameter feeds the
//!   diffuse.
//!
//! **What is applied.** A tint, multiplied into the diffuse texel in `fs_main` (the material uniform's `tint`, after
//! lane V2-FOLIAGE's wind), in `fs_terrain` (the layer's colour multiplier) and in the pawn skin shader (the section
//! tint), only for a textured diffuse:
//! 1. **By the graph** (verified as the packages' wiring, UNVERIFIED as the game's look): where the walk from
//!    `DiffuseColor` reaches only `Multiply` nodes over one texture sample and vector, scalar or constant terms, the
//!    tint is the product of those terms with the chain's values.
//! 2. **By name** (UNVERIFIED: the cooked graphs on Sanctuary are stripped, so no wiring backs it): a vector parameter
//!    whose name is in [`NAMED_DIFFUSE_TINTS`], where the static switch the table pairs it with is not off. Only names that
//!    the census showed on Sanctuary's chains are in the table.
//!
//! **Static switches.** The drawn permutation's switch values: the nearest instance with
//! `bHasStaticPermutationResource` gives them from its static parameter set (the layout `tools/material_static_parameters.py`
//! recovered from `Startup.upk`, accepted only when it consumes the export's trailing bytes exactly), else the base's
//! `StaticSwitchParameter` defaults. That the nearest permutation is the one drawn is public UE3 behaviour, UNVERIFIED
//! for BL2. The walk does not follow a switch's value: on Sanctuary each switch's unchosen and chosen branches alike are
//! mostly stripped.
//!
//! Everything else is counted, by name, with why it is not applied ([`ParamCensus`]).

use std::collections::BTreeMap;

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::value::Value;

use crate::material::{DiffuseSource, MaterialInfo, MaterialLibrary};
use crate::scene::{self, Scene};

/// No tint: the diffuse as it is.
pub const NO_TINT: [f32; 3] = [1.0; 3];
/// Where the tint's `vec4` starts in the material uniform (after lane V2-FOLIAGE's wind), and its size.
pub const TINT_OFFSET: usize = 64 + crate::foliage::WIND_BYTES;
pub const TINT_BYTES: usize = 16;
/// How deep the `DiffuseColor` walk goes, and how many parents a chain may have.
const MAX_DEPTH: usize = 16;
const MAX_CHAIN: usize = 32;

/// Vector parameters applied by name as a diffuse multiplier (UNVERIFIED: names only), case folded, each with a
/// static switch that, where the chain has it, must be on (the switch-to-parameter link is by name too). From the
/// Sanctuary census (decision file): `p_DiffMod` is in 223 chains, 31 of them setting it; in the master that also has
/// `sw_ScaleDiffuse` (whose surviving `B` input on Sanctuary is the plain diffuse sample) it waits for that switch, and
/// in the main environment master, which has no such switch, it is applied as is. `global_tint` names itself.
pub const NAMED_DIFFUSE_TINTS: &[(&str, Option<&str>)] = &[("p_diffmod", Some("sw_scalediffuse")), ("global_tint", None)];
/// The colourize switch and the parameters counted as its terms (by name; never applied).
pub const COLORIZE_SWITCH: &str = "sw_colorize";
pub const COLORIZE_PARAMETERS: &[&str] = &[
    "p_acolorhilight",
    "p_acolormidtone",
    "p_acolorshadow",
    "p_bcolorhilight",
    "p_bcolormidtone",
    "p_bcolorshadow",
    "p_ccolorhilight",
    "p_ccolormidtone",
    "p_ccolorshadow",
    "p_highlightsintensity",
    "p_shadowsintensity",
];

/// One node of the walk from the base's `DiffuseColor`.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    /// The expression's class name, without its package (`MaterialExpressionMultiply`).
    pub class: String,
    pub parameter: Option<String>,
    /// A `Constant`/`Constant3Vector`/`Constant4Vector` expression's value.
    pub constant: Option<[f32; 3]>,
    /// The connected inputs, by property name.
    pub inputs: Vec<(String, GraphNode)>,
}

/// What the base's `DiffuseColor` input shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum DiffuseGraph {
    /// No base material was reached, or it could not be read.
    #[default]
    Unread,
    /// The input names no expression (unserialized, so the class default, or stripped).
    NoExpression,
    /// The input names an expression; its walk.
    Walked(GraphNode),
}

/// Why a parameter is or is not applied.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Use {
    /// A term of the diffuse's `Multiply` chain in the base's graph.
    Graph,
    /// Applied by its name ([`NAMED_DIFFUSE_TINTS`]); UNVERIFIED.
    Name,
    /// Not applied, with the reason.
    Skipped(String),
}

/// A chain's parameters and the tint they give.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainParams {
    /// The chain's vector parameters as linear RGBA, base defaults first, nearer levels replacing a name in place.
    pub vectors: Vec<(String, [f32; 4])>,
    /// The names an instance of the chain sets (scalar or vector), case folded.
    pub overridden: Vec<String>,
    pub graph: DiffuseGraph,
    /// The drawn permutation's static switches, case folded, and where they were read.
    pub switches: Vec<(String, bool)>,
    pub switch_source: SwitchSource,
    /// The tint drawn ([`NO_TINT`] for none), and each parameter name's use.
    pub tint: [f32; 3],
    pub uses: Vec<(String, Use)>,
    /// Why the chain could not be read in full.
    pub error: Option<String>,
}

impl Default for ChainParams {
    fn default() -> Self {
        ChainParams {
            vectors: Vec::new(),
            overridden: Vec::new(),
            graph: DiffuseGraph::Unread,
            switches: Vec::new(),
            switch_source: SwitchSource::Unread,
            tint: NO_TINT,
            uses: Vec::new(),
            error: None,
        }
    }
}

/// Where a chain's static switches were read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SwitchSource {
    #[default]
    Unread,
    /// The nearest instance's static parameter set.
    Instance,
    /// The base's switch expressions' defaults (no instance has a static permutation).
    BaseDefaults,
    /// The nearest instance's static parameter set did not decode; the switches are unknown.
    Refused(String),
}

impl ChainParams {
    /// A static switch of the drawn permutation, `None` when the chain has no such switch.
    pub fn switch(&self, name: &str) -> Option<bool> {
        self.switches.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|&(_, v)| v)
    }

    /// A named vector of the chain.
    pub fn vector(&self, name: &str) -> Option<[f32; 4]> {
        self.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|&(_, v)| v)
    }
}

/// Every scene material's [`ChainParams`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParamInputs {
    pub materials: OrderedMap<String, ChainParams>,
}

impl ParamInputs {
    /// Reads every material of `library` (read from `scene` through `defs` and `space`).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> ParamInputs {
        let mut out = ParamInputs::default();
        for (path, info) in library.materials.iter() {
            let mut chain = ChainParams::default();
            if let Err(e) = read_chain(defs, space, path, &mut chain) {
                chain.error = Some(e);
            }
            let textured = scene.materials.get(path.as_str()).is_some()
                && !matches!(info.diffuse, DiffuseSource::None | DiffuseSource::Constant(_));
            decide(info, &mut chain, textured);
            out.materials.insert(path.clone(), chain);
        }
        out
    }

    /// The tint of the material at `path` ([`NO_TINT`] when it has none).
    pub fn tint(&self, path: &str) -> [f32; 3] {
        self.materials.get(path).map_or(NO_TINT, |c| c.tint)
    }

    /// One line per tinted chain: its path, tint and the names that gave it.
    pub fn details(&self) -> Vec<String> {
        self.materials
            .iter()
            .filter(|(_, c)| c.tint != NO_TINT)
            .map(|(path, c)| {
                let from: Vec<String> = c
                    .uses
                    .iter()
                    .filter(|(_, u)| matches!(u, Use::Graph | Use::Name))
                    .map(|(n, u)| format!("{n} ({})", if *u == Use::Graph { "graph" } else { "name, UNVERIFIED" }))
                    .collect();
                format!("{path}: tint {:?} from {}", c.tint, from.join(", "))
            })
            .collect()
    }

    /// The census over every chain (`library` for the scalar names).
    pub fn census(&self, library: &MaterialLibrary) -> ParamCensus {
        let mut c = ParamCensus::default();
        for (path, chain) in self.materials.iter() {
            c.materials += 1;
            if chain.tint != NO_TINT {
                c.tinted += 1;
            }
            if chain.error.is_some() {
                c.errors += 1;
            }
            let source = match &chain.switch_source {
                SwitchSource::Refused(e) => format!("refused ({e})"),
                other => format!("{other:?}"),
            };
            *c.switch_sources.entry(source).or_insert(0) += 1;
            for (s, v) in &chain.switches {
                *c.switch_values.entry(format!("{s} {}", if *v { "on" } else { "off" })).or_insert(0) += 1;
            }
            match &chain.graph {
                DiffuseGraph::Unread => c.graph_unread += 1,
                DiffuseGraph::NoExpression => c.graph_none += 1,
                DiffuseGraph::Walked(node) => {
                    c.graph_walked += 1;
                    *c.graph_shapes.entry(node.shape()).or_insert(0) += 1;
                    let mut classes = Vec::new();
                    node.classes(&mut classes);
                    for class in classes {
                        *c.graph_classes.entry(class).or_insert(0) += 1;
                    }
                }
            }
            let scalars = library.materials.get(path.as_str()).map(|i| i.scalars.as_slice()).unwrap_or_default();
            let names = scalars.iter().map(|(n, _)| (n, "scalar")).chain(chain.vectors.iter().map(|(n, _)| (n, "vector")));
            let values = scalars.iter().map(|(_, v)| [*v, 0.0, 0.0, 0.0]).chain(chain.vectors.iter().map(|(_, v)| *v));
            for ((name, kind), value) in names.zip(values) {
                let folded = name.to_lowercase();
                let entry = c.names.entry(format!("{kind} {folded}")).or_default();
                let shown = if kind == "scalar" { format!("{}", value[0]) } else { format!("{:?}", value) };
                *entry.values.entry(shown).or_insert(0) += 1;
                entry.chains += 1;
                entry.overridden += usize::from(chain.overridden.contains(&folded));
                let used = chain.uses.iter().find(|(n, _)| *n == folded).map(|(_, u)| u.clone());
                let used = used.unwrap_or_else(|| Use::Skipped("no colour role known".into()));
                *entry.uses.entry(used).or_insert(0) += 1;
            }
        }
        c
    }
}

impl GraphNode {
    /// The walk as one line: each class without its `MaterialExpression` prefix, its parameter name, and its
    /// connected inputs in brackets.
    pub fn shape(&self) -> String {
        let class = self.class.strip_prefix("MaterialExpression").unwrap_or(&self.class);
        let mut out = match &self.parameter {
            Some(p) => format!("{class}({p})"),
            None => class.to_string(),
        };
        if !self.inputs.is_empty() {
            let inputs: Vec<String> = self.inputs.iter().map(|(n, g)| format!("{n}: {}", g.shape())).collect();
            out.push_str(&format!("[{}]", inputs.join(", ")));
        }
        out
    }

    fn classes(&self, out: &mut Vec<String>) {
        out.push(self.class.clone());
        for (_, n) in &self.inputs {
            n.classes(out);
        }
    }

    fn input(&self, name: &str) -> Option<&GraphNode> {
        self.inputs.iter().find(|(n, _)| n == name).map(|(_, n)| n)
    }

    /// Whether the node is a texture sample, and its colour multiplier, for a `Multiply` chain over at most one sample
    /// and vector, scalar and constant terms (with `values` resolving parameters); the parameter names it used.
    /// `Err` names the first node outside that form.
    pub fn factor(&self, values: &dyn Fn(&str) -> Option<[f32; 3]>, used: &mut Vec<String>) -> Result<(bool, [f32; 3]), String> {
        let class = self.class.as_str();
        if class.starts_with("MaterialExpressionTextureSample") {
            return Ok((true, NO_TINT));
        }
        match class {
            "MaterialExpressionVectorParameter" | "MaterialExpressionScalarParameter" => {
                let name = self.parameter.clone().ok_or_else(|| format!("{class} without a name"))?;
                let v = values(&name).ok_or_else(|| format!("{name} has no value"))?;
                used.push(name.to_lowercase());
                Ok((false, v))
            }
            "MaterialExpressionConstant" | "MaterialExpressionConstant3Vector" | "MaterialExpressionConstant4Vector" => {
                Ok((false, self.constant.ok_or_else(|| format!("{class} without a value"))?))
            }
            "MaterialExpressionMultiply" => {
                let (a, b) = (self.input("A").ok_or("Multiply without A")?, self.input("B").ok_or("Multiply without B")?);
                let (ta, va) = a.factor(values, used)?;
                let (tb, vb) = b.factor(values, used)?;
                if ta && tb {
                    return Err("Multiply of two samples".into());
                }
                Ok((ta || tb, [va[0] * vb[0], va[1] * vb[1], va[2] * vb[2]]))
            }
            other => Err(other.to_string()),
        }
    }
}

/// The parameter use and tint of one chain (module documentation).
pub fn decide(info: &MaterialInfo, chain: &mut ChainParams, textured: bool) {
    let mut uses: Vec<(String, Use)> = Vec::new();
    let mut tint = NO_TINT;
    if info.sky.is_some() {
        let names = info.scalars.iter().map(|(n, _)| n).chain(chain.vectors.iter().map(|(n, _)| n));
        for n in names {
            uses.push((n.to_lowercase(), Use::Skipped("a sky dome's (crate::material::SkyInputs)".into())));
        }
    }
    // 1. By the graph.
    let mut by_graph = false;
    if let DiffuseGraph::Walked(node) = &chain.graph {
        let values = |name: &str| -> Option<[f32; 3]> {
            chain.vector(name).map(|v| [v[0], v[1], v[2]]).or_else(|| info.scalar(name).map(|s| [s; 3]))
        };
        let mut used = Vec::new();
        match node.factor(&values, &mut used) {
            Ok((true, v)) if textured && v.iter().all(|x| x.is_finite()) => {
                tint = v;
                by_graph = true;
                for n in used {
                    uses.push((n, Use::Graph));
                }
            }
            Ok((true, _)) => {
                for n in used {
                    uses.push((n, Use::Skipped("feeds the diffuse, but the slot draws no texture".into())));
                }
            }
            Ok((false, _)) => {
                for n in used {
                    uses.push((n, Use::Skipped("feeds a diffuse with no texture sample".into())));
                }
            }
            // The walk's parameters other than switches (a switch is a static choice, not a colour).
            Err(_) => {}
        }
    }
    // 2. By name, where the graph gave nothing.
    if !by_graph && info.sky.is_none() {
        for &(name, switch) in NAMED_DIFFUSE_TINTS {
            let Some(v) = chain.vector(name) else { continue };
            let why = match switch.map(|s| (s, chain.switch(s))) {
                Some((s, Some(false))) => Some(format!("not in the drawn permutation: {s} is off")),
                _ if !v[..3].iter().all(|x| x.is_finite() && *x >= 0.0) => Some("not a finite colour".into()),
                _ if !textured => Some("named as a diffuse tint, but the slot draws no texture".into()),
                _ => None,
            };
            match why {
                Some(why) => uses.push((name.to_string(), Use::Skipped(why))),
                None => {
                    tint = [tint[0] * v[0], tint[1] * v[1], tint[2] * v[2]];
                    uses.push((name.to_string(), Use::Name));
                }
            }
        }
        // The colourize family: never applied (its formula is in the switch's stripped branch).
        let colourize = chain.switch(COLORIZE_SWITCH);
        let names = info.scalars.iter().map(|(n, _)| n).chain(chain.vectors.iter().map(|(n, _)| n));
        for n in names {
            let folded = n.to_lowercase();
            if !COLORIZE_PARAMETERS.contains(&folded.as_str()) || uses.iter().any(|(u, _)| *u == folded) {
                continue;
            }
            let why = match colourize {
                Some(false) => format!("not in the drawn permutation: {COLORIZE_SWITCH} is off"),
                Some(true) => format!("{COLORIZE_SWITCH} is on, but its formula is in the switch's stripped branch"),
                None => format!("colourize term; {COLORIZE_SWITCH} is not in the chain"),
            };
            uses.push((folded, Use::Skipped(why)));
        }
    }
    let stripped = match &chain.graph {
        DiffuseGraph::NoExpression => "no colour role known; the base's DiffuseColor names no expression",
        DiffuseGraph::Walked(_) => "no colour role known; not reached by the DiffuseColor walk (its branches are stripped)",
        DiffuseGraph::Unread => "no colour role known; the base was not read",
    };
    let names = info.scalars.iter().map(|(n, _)| n).chain(chain.vectors.iter().map(|(n, _)| n));
    for n in names {
        let folded = n.to_lowercase();
        if !uses.iter().any(|(u, _)| *u == folded) {
            uses.push((folded, Use::Skipped(stripped.into())));
        }
    }
    chain.tint = tint;
    chain.uses = uses;
}

/// Walks the chain of the material at `path`: the instances' vectors and overridden names, then the base's vector
/// defaults and `DiffuseColor` graph.
fn read_chain(defs: &mut DefStore, space: &mut ObjectSpace, path: &str, chain: &mut ChainParams) -> Result<(), String> {
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let mut cursor = defs.find(space, &object).map_err(|e| e.to_string())?;
    let mut levels: Vec<Vec<(String, [f32; 4])>> = Vec::new();
    for _ in 0..MAX_CHAIN {
        let Some(m) = cursor else { return Err("the chain ends before a base material".into()) };
        defs.ensure_loaded(space, m).map_err(|e| e.to_string())?;
        if let Some(Value::Array(items)) = scene::read(space, m, "Expressions")? {
            // A base material (only `Material` declares `Expressions`).
            let _ = items;
            let (mut vectors, defaults) = base_vectors(defs, space, m)?;
            if chain.switch_source == SwitchSource::Unread {
                chain.switches = defaults;
                chain.switch_source = SwitchSource::BaseDefaults;
            }
            for level in levels.iter().rev() {
                for (name, value) in level {
                    match vectors.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                        Some(slot) => slot.1 = *value,
                        None => vectors.push((name.clone(), *value)),
                    }
                }
            }
            chain.vectors = vectors;
            chain.graph = diffuse_graph(defs, space, m)?;
            return Ok(());
        }
        if chain.switch_source == SwitchSource::Unread
            && matches!(scene::read(space, m, "bHasStaticPermutationResource")?, Some(Value::Bool(true)))
        {
            let decoded = match defs.raw_tail(m) {
                Some(tail) => static_switches(tail.bytes(), &defs.packages().get(tail.package).names),
                None => Err("no untagged tail".into()),
            };
            match decoded {
                Ok(switches) => {
                    chain.switches = switches.into_iter().map(|(n, v)| (n.to_lowercase(), v)).collect();
                    chain.switch_source = SwitchSource::Instance;
                }
                Err(e) => chain.switch_source = SwitchSource::Refused(e),
            }
        }
        let mut level = Vec::new();
        for (property, vector) in [("ScalarParameterValues", false), ("VectorParameterValues", true)] {
            let items = match scene::read(space, m, property)? {
                Some(Value::Array(items)) => items.clone(),
                Some(_) => return Err(format!("{property} is not an array")),
                None => continue,
            };
            for item in items.iter() {
                let Some(name) = (match scene::struct_field(space, item, "ParameterName") {
                    Some(Value::Name(n)) => scene::parameter_name(&space.names.text(*n)),
                    _ => None,
                }) else {
                    continue;
                };
                let folded = name.to_lowercase();
                if !chain.overridden.contains(&folded) {
                    chain.overridden.push(folded);
                }
                if vector && let Some(c) = scene::struct_field(space, item, "ParameterValue").and_then(|v| linear_color(space, v)) {
                    level.push((name, c));
                }
            }
        }
        levels.push(level);
        cursor = scene::read_object(space, m, "Parent")?;
    }
    Err(format!("a chain longer than {MAX_CHAIN} parents"))
}

/// A `LinearColor` struct's `R, G, B, A`.
fn linear_color(space: &ObjectSpace, v: &Value) -> Option<[f32; 4]> {
    let mut out = [0f32; 4];
    for (slot, field) in out.iter_mut().zip(["R", "G", "B", "A"]) {
        *slot = match scene::struct_field(space, v, field)? {
            Value::Float(f) => *f,
            _ => return None,
        };
    }
    Some(out)
}

/// The base's vector parameter expressions' defaults: each surviving expression with a `ParameterName` and a
/// `LinearColor` `DefaultValue`.
/// And its `StaticSwitchParameter` defaults (a bool `DefaultValue`), case folded.
#[allow(clippy::type_complexity)]
fn base_vectors(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    base: ObjRef,
) -> Result<(Vec<(String, [f32; 4])>, Vec<(String, bool)>), String> {
    let mut out: Vec<(String, [f32; 4])> = Vec::new();
    let mut switches: Vec<(String, bool)> = Vec::new();
    for e in scene::read_objects(space, base, "Expressions")?.into_iter().flatten() {
        defs.ensure_loaded(space, e).map_err(|e| e.to_string())?;
        let name = match scene::read(space, e, "ParameterName")? {
            Some(Value::Name(n)) => scene::parameter_name(&space.names.text(*n)),
            _ => None,
        };
        let Some(name) = name else { continue };
        if let Ok(Some(Value::Bool(b))) = scene::read(space, e, "DefaultValue") {
            let folded = name.to_lowercase();
            if !switches.iter().any(|(n, _)| *n == folded) {
                switches.push((folded, *b));
            }
            continue;
        }
        if let Ok(Some(v)) = scene::read(space, e, "DefaultValue")
            && let Some(c) = linear_color(space, v)
            && !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name))
        {
            out.push((name, c));
        }
    }
    Ok((out, switches))
}

/// The static switches of a material instance's trailing bytes: its compiled resource, then its static parameter set
/// (`tools/material_static_parameters.py` `decode_tail`, the layout recovered from `Startup.upk`). Refused unless the
/// bytes are consumed exactly. `names` is the holding package's name table.
pub fn static_switches(tail: &[u8], names: &[String]) -> Result<Vec<(String, bool)>, String> {
    static_parameter_set(tail, names).map(|(switches, _)| switches)
}

/// Lane V1-WEAPMAT hook: the static switches and the static component masks (name, R G B A) of a material
/// instance's trailing bytes, read as [`static_switches`] reads them (the same layout and exact-consumption check).
#[allow(clippy::type_complexity)]
pub fn static_parameter_set(tail: &[u8], names: &[String]) -> Result<(Vec<(String, bool)>, Vec<(String, [bool; 4])>), String> {
    let mut c = Cursor { bytes: tail, at: 0 };
    // The compiled resource: no error strings, no texture dependencies, then counts and references only.
    if c.count(4)? != 0 {
        return Err("compile error strings present".into());
    }
    if c.count(8)? != 0 {
        return Err("texture dependency map entries present".into());
    }
    c.take(4 + 16 + 4)?;
    let textures = c.count(4)?;
    c.take(textures * 4 + 6 * 4)?;
    let lookups = c.count(16)?;
    c.take(lookups * 16 + 4)?;
    // The static parameter set: the base material's GUID, then switches, component masks, normals, terrain layers.
    c.take(16)?;
    let mut switches = Vec::new();
    for _ in 0..c.count(32)? {
        let name = c.name(names)?;
        let value = c.boolean()?;
        c.boolean()?;
        c.take(16)?;
        switches.push((name, value));
    }
    let mut masks = Vec::new();
    for _ in 0..c.count(44)? {
        let name = c.name(names)?;
        let rgba = [c.boolean()?, c.boolean()?, c.boolean()?, c.boolean()?];
        c.boolean()?;
        c.take(16)?;
        masks.push((name, rgba));
    }
    for _ in 0..c.count(29)? {
        c.name(names)?;
        c.take(1)?;
        c.boolean()?;
        c.take(16)?;
    }
    for _ in 0..c.count(32)? {
        c.name(names)?;
        c.boolean()?;
        c.take(16 + 4)?;
    }
    if c.at != tail.len() {
        return Err(format!("{} bytes left over", tail.len() - c.at));
    }
    Ok((switches, masks))
}

/// A reader over trailing bytes, as `tools/material_static_parameters.py`'s `Cursor`.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let b = self.bytes.get(self.at..self.at + n).ok_or_else(|| format!("truncated at {} (+{n} of {})", self.at, self.bytes.len()))?;
        self.at += n;
        Ok(b)
    }

    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A count of `record`-byte records, refused when implausible or past the end.
    fn count(&mut self, record: usize) -> Result<usize, String> {
        let v = self.i32()?;
        usize::try_from(v)
            .ok()
            .filter(|&n| n <= 4096 && self.at + n * record <= self.bytes.len())
            .ok_or_else(|| format!("implausible count {v} at {}", self.at - 4))
    }

    fn boolean(&mut self) -> Result<bool, String> {
        match self.i32()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(format!("non-boolean {v} at {}", self.at - 4)),
        }
    }

    fn name(&mut self, names: &[String]) -> Result<String, String> {
        let (index, number) = (self.i32()?, self.i32()?);
        let text = usize::try_from(index).ok().and_then(|i| names.get(i)).filter(|_| number >= 0);
        let text = text.ok_or_else(|| format!("bad name ({index}, {number}) at {}", self.at - 8))?;
        Ok(if number > 0 { format!("{text}_{}", number - 1) } else { text.clone() })
    }
}

/// The base's `DiffuseColor` input and the walk from its expression.
fn diffuse_graph(defs: &mut DefStore, space: &mut ObjectSpace, base: ObjRef) -> Result<DiffuseGraph, String> {
    let Some(input) = scene::read(space, base, "DiffuseColor")? else { return Ok(DiffuseGraph::NoExpression) };
    match scene::struct_field(space, input, "Expression") {
        Some(Value::Object(Some(e))) => {
            let e = *e;
            Ok(DiffuseGraph::Walked(walk(defs, space, e, 0)?))
        }
        _ => Ok(DiffuseGraph::NoExpression),
    }
}

/// Lane V1-SPEC hook: `pub(crate)`, so `crate::material::specular` walks `SpecularColor` and `SpecularPower` alike.
pub(crate) fn walk(defs: &mut DefStore, space: &mut ObjectSpace, e: ObjRef, depth: usize) -> Result<GraphNode, String> {
    if depth > MAX_DEPTH {
        return Err(format!("a diffuse graph deeper than {MAX_DEPTH}"));
    }
    defs.ensure_loaded(space, e).map_err(|e| e.to_string())?;
    let class_id = space.heap.get(e).map_err(|e| e.to_string())?.class;
    let class = space.classes.get_layout(class_id).map(|l| l.path().as_str().to_string()).unwrap_or_default();
    let class = class.rsplit('.').next().unwrap_or(&class).to_string();
    let parameter = match scene::read(space, e, "ParameterName")? {
        Some(Value::Name(n)) => scene::parameter_name(&space.names.text(*n)),
        _ => None,
    };
    let constant = match class.as_str() {
        "MaterialExpressionConstant" => match scene::read(space, e, "R")? {
            Some(Value::Float(r)) => Some([*r; 3]),
            _ => None,
        },
        "MaterialExpressionConstant3Vector" | "MaterialExpressionConstant4Vector" => {
            let mut c = [0f32; 3];
            let mut ok = true;
            for (slot, f) in c.iter_mut().zip(["R", "G", "B"]) {
                match scene::read(space, e, f)? {
                    Some(Value::Float(v)) => *slot = *v,
                    _ => ok = false,
                }
            }
            ok.then_some(c)
        }
        _ => None,
    };
    // The connected inputs: struct properties with an `Expression` field naming an object.
    let mut children: Vec<(String, ObjRef)> = Vec::new();
    let props = space.classes.props(class_id).map_err(|e| e.to_string())?;
    let structs: Vec<_> = props
        .into_iter()
        .filter(|(_, d)| matches!(d.kind, PropKind::Struct(_)))
        .map(|(p, d)| (p, space.names.text(d.name).to_string()))
        .collect();
    for (p, name) in structs {
        let Ok(v) = space.read(e, PropAddr::scalar(p)) else { continue };
        if let Some(Value::Object(Some(x))) = scene::struct_field(space, v, "Expression") {
            children.push((name, *x));
        }
    }
    let mut inputs = Vec::new();
    for (name, x) in children {
        inputs.push((name, walk(defs, space, x, depth + 1)?));
    }
    Ok(GraphNode { class, parameter, constant, inputs })
}

/// Writes `tint` into a material uniform's tint `vec4` (w 1).
pub fn set_tint(params: &mut [u8], tint: [f32; 3]) {
    if let Some(bytes) = params.get_mut(TINT_OFFSET..TINT_OFFSET + TINT_BYTES) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip([tint[0], tint[1], tint[2], 1.0]) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

/// One parameter name's counts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NameCount {
    /// Chains that have it; of them, chains where an instance sets it.
    pub chains: usize,
    pub overridden: usize,
    pub uses: BTreeMap<Use, usize>,
    /// The chains' values, as text, by count.
    pub values: BTreeMap<String, usize>,
}

/// The census of [`ParamInputs::census`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParamCensus {
    pub materials: usize,
    pub tinted: usize,
    pub errors: usize,
    pub graph_unread: usize,
    pub graph_none: usize,
    pub graph_walked: usize,
    pub graph_classes: BTreeMap<String, usize>,
    /// Chains by where their static switches were read; each switch's values by count.
    pub switch_sources: BTreeMap<String, usize>,
    pub switch_values: BTreeMap<String, usize>,
    /// The walks' shapes ([`GraphNode::shape`]), by count.
    pub graph_shapes: BTreeMap<String, usize>,
    /// By `"<scalar|vector> <name>"`.
    pub names: BTreeMap<String, NameCount>,
}

impl ParamCensus {
    /// The report lines: a summary, the graph's classes, then each name by chain count (most first).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "params: {} materials, {} tinted, {} chains unread in part; base DiffuseColor: {} name no expression, {} \
             walked, {} unread",
            self.materials, self.tinted, self.errors, self.graph_none, self.graph_walked, self.graph_unread
        )];
        if !self.graph_classes.is_empty() {
            let classes: Vec<String> = self.graph_classes.iter().map(|(c, n)| format!("{c} {n}")).collect();
            out.push(format!("params graph classes: {}", classes.join(", ")));
        }
        let sources: Vec<String> = self.switch_sources.iter().map(|(s, n)| format!("{s} {n}")).collect();
        let values: Vec<String> = self.switch_values.iter().map(|(s, n)| format!("{s} {n}")).collect();
        out.push(format!("params static switches read from: {}; switches by value: {}", sources.join(", "), values.join(", ")));
        let mut shapes: Vec<(&String, &usize)> = self.graph_shapes.iter().collect();
        shapes.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (shape, n) in shapes {
            out.push(format!("params graph shape {n}x: DiffuseColor <- {shape}"));
        }
        let mut names: Vec<(&String, &NameCount)> = self.names.iter().collect();
        names.sort_by(|a, b| b.1.chains.cmp(&a.1.chains).then(a.0.cmp(b.0)));
        for (name, c) in names {
            let uses: Vec<String> = c
                .uses
                .iter()
                .map(|(u, n)| match u {
                    Use::Graph => format!("applied by graph {n}"),
                    Use::Name => format!("applied by name (UNVERIFIED) {n}"),
                    Use::Skipped(why) => format!("not applied {n} ({why})"),
                })
                .collect();
            let mut values: Vec<(&String, &usize)> = c.values.iter().collect();
            values.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let values: Vec<String> = values.iter().take(3).map(|(v, n)| format!("{v} x{n}")).collect();
            out.push(format!(
                "params {name}: {} chains, {} set by an instance; {}; {} distinct values, most common {}",
                c.chains,
                c.overridden,
                uses.join("; "),
                c.values.len(),
                values.join(", ")
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests;
