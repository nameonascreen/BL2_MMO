//! Owner: lane V1-SPEC (BL2_MMO fork, visual parity plan). Specular highlights: each material's specular source (a
//! specular texture, a colour and a power), read from its chain and its base material's inputs, and the Blinn-Phong
//! term `fs_main` and the pawn skin shader add from the dominant directional light.
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API and public UE3 conventions, not from any listing.
//! Decision: `docs/decisions/2026-12/2026-12-06-*-specular-highlights-*`.
//!
//! **What is read** ([`SpecularInputs::read`]), for each scene material:
//! - the base material's `SpecularColor` and `SpecularPower` inputs, walked as lane V1-PARAMS walks `DiffuseColor`
//!   (`crate::material::params`): the expression each names and that expression's connected inputs;
//! - the chain's specular-named parameters (texture parameters whose name maps to the specular channel by
//!   `tools/prepare_level.py`'s `CHANNELS`/`ALIASES`, and vector and scalar parameters whose name holds `spec`), the
//!   static switches whose name holds `spec`, and the base's cooked texture list;
//! - the base's lighting model and blend mode (`crate::material::MaterialInfo`).
//!
//! **Which rule decides** ([`decide`]), first match:
//! 1. **No specular:** the sky dome; `MLM_Unlit`; `MLM_NonDirectional` (public UE3: no specular, UNVERIFIED for BL2);
//!    `MLM_Custom` (its lighting is in a custom graph, stripped); an additive or modulate blend (a host choice: they add
//!    to or darken what is behind, no surface to highlight); the static switch [`SPEC_SWITCH`] off in the drawn
//!    permutation (by name, UNVERIFIED).
//! 2. **By the graph** (the packages' wiring; UNVERIFIED as the game's look): the `SpecularColor` walk is a `Multiply`
//!    chain over at most one texture sample and vector, scalar or constant terms. The sample's parameter gives the
//!    texture (the chain's texture of that name), the terms the colour. `SpecularPower` likewise: a scalar parameter
//!    or a constant, else [`DEFAULT_POWER`].
//! 3. **By name** (UNVERIFIED: the cooked graphs are stripped below their `StaticSwitchParameter` nodes, so no wiring
//!    backs it), for what the walk could not reach. An input that names no expression is not taken as unconnected:
//!    on Sanctuary an input's link survives only to a parameter node (`Master_WorldTranslucent`'s `SpecularColor`
//!    names its `sw_specular` switch, and `Master_World`'s `DiffuseColor` walk ends at a switch whose texture-sample
//!    input, a parameter, is gone), so an empty input reads the same as one wired to a stripped node. `Master_World`
//!    names no expression on `SpecularColor` yet carries `sw_specular` and [`SPEC_COLOR_POWER`].
//!    - the texture: the chain's specular-channel parameters (the tool's channel loop, [`crate::draw::pick_from`]);
//!      else a sole unnamed `MaterialExpressionTextureSampleParameter2D_<n>` sample whose texture name ends in one of
//!      [`SPEC_SUFFIXES`]; else the base's cooked list's sole `Texture2D` ending so (the `_Nrm` rules of lane
//!      V1-NORMAL, with the specular suffix). The shorter `_S` ending is not taken: no Sanctuary cooked list holds
//!      one, so there is no evidence for it (the census counts both);
//!    - the colour: the vector [`SPEC_COLOR_POWER`] (`p_SpecColor_SpecPow`) RGB, else one of [`SPEC_COLOURS`]; the
//!      power: [`SPEC_COLOR_POWER`]'s A when it is in [`POWER_RANGE`], else the scalar [`SPEC_POWER_SCALAR`], else
//!      [`DEFAULT_POWER`]. That A packs the power is the name's reading; its most common value on Sanctuary, the
//!      base default, is 15, UE3's default `SpecularPower` (supporting, not proof: UNVERIFIED).
//!    - With a texture and no colour, the colour is white; with a colour and no texture, the mask is white; with
//!      neither, or a black colour, no specular.
//!
//! **Drawn** (`render.rs` `fs_main`, `anim/gpu.rs`): `spec = colour x mask.rgb x sun x visibility x
//! pow(max(N.H, 0), power)` where `N.L > 0`, `H` the half vector of the light and view directions, `N` the
//! normal-mapped normal (lane V1-NORMAL), times the exposure, added after the diffuse. The dominant directional light
//! only: UE3's sky light is a non-directional ambient term with no specular (public UE3, UNVERIFIED for BL2). On a
//! light-mapped surface the dominant light is not in the light map (it keeps its own shadow map, which the host
//! already multiplies the sun by), so the specular takes the dominant light's direction and the shadow map's
//! visibility, and the light map's baked light gives none: the host's light-map fit reads no direction. UE3's
//! `MLM_Phong` uses the reflection vector (Phong); the brief asks for Blinn-Phong, which this is: with the same power
//! the lobe is wider. UNVERIFIED as the game's look ("the host drew this").
//!
//! The specular texture is uploaded in its own package's colour space (lane V0-COLOUR), as the diffuse is.

use std::collections::BTreeMap;

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::value::Value;

use crate::draw::{Channel, DiffuseCandidate, channel_candidates};
use crate::material::params::{ChainParams, GraphNode};
use crate::material::{Blend, MaterialInfo, MaterialLibrary, ends_with_suffix, is_unnamed_sample};
use crate::scene::{self, Scene, SceneMaterial};

/// Texture name endings rule 4 takes as a specular map (module documentation).
pub const SPEC_SUFFIXES: &[&str] = &["_spec", "_specular"];
/// The vector rule 4 reads the colour (RGB) and power (A) from, case folded.
pub const SPEC_COLOR_POWER: &str = "p_speccolor_specpow";
/// Other vectors rule 4 reads a colour (RGB) from, in order after [`SPEC_COLOR_POWER`], and the scalar it reads a
/// power from (each seen in one Sanctuary chain).
pub const SPEC_COLOURS: &[&str] = &["p_speccolor", "speccolor"];
pub const SPEC_POWER_SCALAR: &str = "spec_power";
/// The static switch whose off value removes the specular (by name; UNVERIFIED). Other switches with `spec` in
/// their name (`BreakupSpec`) are counted, not applied.
pub const SPEC_SWITCH: &str = "sw_specular";
/// UE3's default for an unconnected `SpecularPower` (public UE3, UNVERIFIED for BL2), and the power where none is read.
pub const DEFAULT_POWER: f32 = 15.0;
/// The powers rule 4 accepts from [`SPEC_COLOR_POWER`]'s A (a host bound: outside it the value is not a power).
pub const POWER_RANGE: (f32, f32) = (1.0, 512.0);
/// Most nodes a walk evaluates (a guard; the walks themselves are depth-limited by `params`).
const MAX_TERMS: usize = 64;

/// Whether `path` names a specular map by rule 4.
pub fn is_spec_name(path: &str) -> bool {
    ends_with_suffix(path, SPEC_SUFFIXES)
}

/// What a base material's input shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum InputGraph {
    /// No base was reached, or it could not be read.
    #[default]
    Unread,
    /// The input names no expression.
    NoExpression,
    /// The walk from the expression it names.
    Walked(GraphNode),
}

impl InputGraph {
    fn shape(&self) -> String {
        match self {
            InputGraph::Unread => "unread".into(),
            InputGraph::NoExpression => "no expression".into(),
            InputGraph::Walked(n) => n.shape(),
        }
    }
}

/// Where the specular texture comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TextureSource {
    /// The `SpecularColor` walk's sample parameter (rule 2).
    Graph(String),
    /// Specular-channel parameters (rule 4).
    Named,
    /// A sole unnamed sample whose texture is named as a specular map (rule 4).
    Unnamed(String),
    /// The base's sole cooked `Texture2D` named as a specular map (rule 4).
    Cooked(String),
    #[default]
    None,
}

impl TextureSource {
    pub fn label(&self) -> &'static str {
        match self {
            TextureSource::Graph(_) => "graph sample",
            TextureSource::Named => "named parameter",
            TextureSource::Unnamed(_) => "unnamed sample parameter",
            TextureSource::Cooked(_) => "sole cooked _Spec texture",
            TextureSource::None => "none",
        }
    }
}

/// Where the colour and power come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ValueSource {
    /// The `SpecularColor`/`SpecularPower` walk (rule 2).
    Graph,
    /// [`SPEC_COLOR_POWER`] (rule 4).
    Name,
    /// White, for a texture with no colour (rule 4); [`DEFAULT_POWER`] for the power.
    #[default]
    Default,
}

/// One chain's specular.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainSpecular {
    pub colour_graph: InputGraph,
    pub power_graph: InputGraph,
    /// The chain's specular-named texture, vector and scalar parameters (`kind name`), case folded.
    pub names: Vec<String>,
    /// The drawn permutation's specular-named static switches.
    pub switches: Vec<(String, bool)>,
    pub texture: TextureSource,
    /// The texture candidates in the tool's order (empty: no texture).
    pub candidates: Vec<DiffuseCandidate>,
    pub colour: [f32; 3],
    pub colour_source: ValueSource,
    pub power: f32,
    pub power_source: ValueSource,
    /// Which rule gave the specular (`graph`, `name`), or why there is none.
    pub rule: Rule,
    /// Why the base could not be read in full.
    pub error: Option<String>,
}

impl Default for ChainSpecular {
    fn default() -> Self {
        ChainSpecular {
            colour_graph: InputGraph::Unread,
            power_graph: InputGraph::Unread,
            names: Vec::new(),
            switches: Vec::new(),
            texture: TextureSource::None,
            candidates: Vec::new(),
            colour: [0.0; 3],
            colour_source: ValueSource::Default,
            power: DEFAULT_POWER,
            power_source: ValueSource::Default,
            rule: Rule::None("not decided".into()),
            error: None,
        }
    }
}

/// The rule that decided a chain.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// Rule 2: the base's wiring.
    Graph,
    /// Rule 4: names only (UNVERIFIED).
    Name,
    /// No specular, and why.
    None(String),
}

impl ChainSpecular {
    /// Whether the chain draws a specular term.
    pub fn lit(&self) -> bool {
        matches!(self.rule, Rule::Graph | Rule::Name)
    }
}

/// Every scene material's [`ChainSpecular`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpecularInputs {
    pub materials: OrderedMap<String, ChainSpecular>,
}

impl SpecularInputs {
    /// Reads every material of `library` (after its parameters, `library.params`).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> SpecularInputs {
        let mut out = SpecularInputs::default();
        for (path, info) in library.materials.iter() {
            let mut chain = ChainSpecular::default();
            if let Some(base) = &info.base {
                match read_inputs(defs, space, base) {
                    Ok((c, p)) => {
                        chain.colour_graph = c;
                        chain.power_graph = p;
                    }
                    Err(e) => chain.error = Some(e),
                }
            }
            let params = library.params.materials.get(path.as_str());
            match scene.materials.get(path.as_str()) {
                Some(material) => {
                    let class_of = |t: &str| library.texture(scene, t).map(|t| t.class);
                    decide(material, info, params, &class_of, &mut chain);
                }
                None => chain.rule = Rule::None("material not in the scene".into()),
            }
            out.materials.insert(path.clone(), chain);
        }
        out
    }

    /// The chain of the material at `path`.
    pub fn get(&self, path: &str) -> Option<&ChainSpecular> {
        self.materials.get(path)
    }

    /// The census lines (module documentation): materials by rule, texture source, colour and power source, the
    /// inputs' shapes, the specular names and switches, and the reasons for none.
    pub fn census(&self) -> Vec<String> {
        let mut rules: BTreeMap<String, usize> = BTreeMap::new();
        let mut textures: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut values: BTreeMap<String, usize> = BTreeMap::new();
        let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        let mut switches: BTreeMap<String, usize> = BTreeMap::new();
        let mut powers: BTreeMap<String, usize> = BTreeMap::new();
        let mut errors = 0;
        for chain in self.materials.values() {
            let rule = match &chain.rule {
                Rule::Graph => "graph".to_string(),
                Rule::Name => "name (UNVERIFIED)".to_string(),
                Rule::None(why) => format!("none: {why}"),
            };
            *rules.entry(rule).or_default() += 1;
            if chain.lit() {
                *textures.entry(chain.texture.label()).or_default() += 1;
                *values.entry(format!("colour {:?} / power {:?}", chain.colour_source, chain.power_source)).or_default() +=
                    1;
                *powers.entry(format!("{}", chain.power)).or_default() += 1;
            }
            *shapes.entry(format!("SpecularColor {}", chain.colour_graph.shape())).or_default() += 1;
            *shapes.entry(format!("SpecularPower {}", chain.power_graph.shape())).or_default() += 1;
            for n in &chain.names {
                *names.entry(n.clone()).or_default() += 1;
            }
            for (s, v) in &chain.switches {
                *switches.entry(format!("{s} {}", if *v { "on" } else { "off" })).or_default() += 1;
            }
            errors += usize::from(chain.error.is_some());
        }
        let join = |m: &BTreeMap<String, usize>| m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join("; ");
        let lit = self.materials.values().filter(|c| c.lit()).count();
        vec![
            format!("specular census: {} materials, {lit} with specular, {errors} bases unread in part", self.materials.len()),
            format!("specular by rule: {}", join(&rules)),
            format!(
                "specular texture source: {}",
                textures.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join("; ")
            ),
            format!("specular value source: {}", join(&values)),
            format!("specular powers drawn: {}", join(&powers)),
            format!("specular inputs: {}", join(&shapes)),
            format!("specular names in chains: {}", join(&names)),
            format!("specular switches: {}", join(&switches)),
        ]
    }

    /// One line per chain drawn with specular.
    pub fn details(&self) -> Vec<String> {
        self.materials
            .iter()
            .filter(|(_, c)| c.lit())
            .map(|(path, c)| {
                format!(
                    "{path}: {:?}, texture {} {:?}, colour {:?} ({:?}), power {} ({:?})",
                    c.rule,
                    c.texture.label(),
                    c.candidates.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
                    c.colour,
                    c.colour_source,
                    c.power,
                    c.power_source
                )
            })
            .collect()
    }
}

/// The base's `SpecularColor` and `SpecularPower` inputs and the walks from them.
fn read_inputs(defs: &mut DefStore, space: &mut ObjectSpace, base: &str) -> Result<(InputGraph, InputGraph), String> {
    let object = ObjectPath::parse(base).map_err(|e| e.to_string())?;
    let Some(b) = defs.find(space, &object).map_err(|e| e.to_string())? else {
        return Err(format!("{base} not found"));
    };
    defs.ensure_loaded(space, b).map_err(|e| e.to_string())?;
    let mut out = [InputGraph::NoExpression, InputGraph::NoExpression];
    for (slot, property) in out.iter_mut().zip(["SpecularColor", "SpecularPower"]) {
        let Some(input) = scene::read(space, b, property)? else { continue };
        if let Some(Value::Object(Some(e))) = scene::struct_field(space, input, "Expression") {
            let e = *e;
            *slot = InputGraph::Walked(crate::material::params::walk(defs, space, e, 0)?);
        }
    }
    let [c, p] = out;
    Ok((c, p))
}

/// A colour walk's value: the sample's parameter name (if any) and the product of the other terms; `Err` names the
/// first node outside the `Multiply` form.
pub fn eval_colour(
    node: &GraphNode,
    values: &dyn Fn(&str) -> Option<[f32; 3]>,
    budget: &mut usize,
) -> Result<(Option<String>, [f32; 3]), String> {
    if *budget == 0 {
        return Err("too many terms".into());
    }
    *budget -= 1;
    let class = node.class.as_str();
    if class.starts_with("MaterialExpressionTextureSample") {
        return match &node.parameter {
            Some(p) => Ok((Some(p.clone()), [1.0; 3])),
            None => Err(format!("{class} without a parameter name")),
        };
    }
    match class {
        "MaterialExpressionVectorParameter" | "MaterialExpressionScalarParameter" => {
            let name = node.parameter.clone().ok_or_else(|| format!("{class} without a name"))?;
            Ok((None, values(&name).ok_or_else(|| format!("{name} has no value"))?))
        }
        "MaterialExpressionConstant" | "MaterialExpressionConstant3Vector" | "MaterialExpressionConstant4Vector" => {
            Ok((None, node.constant.ok_or_else(|| format!("{class} without a value"))?))
        }
        "MaterialExpressionMultiply" => {
            let input = |n: &str| node.inputs.iter().find(|(k, _)| k == n).map(|(_, g)| g);
            let (a, b) = (input("A").ok_or("Multiply without A")?, input("B").ok_or("Multiply without B")?);
            let (sa, va) = eval_colour(a, values, budget)?;
            let (sb, vb) = eval_colour(b, values, budget)?;
            if sa.is_some() && sb.is_some() {
                return Err("Multiply of two samples".into());
            }
            Ok((sa.or(sb), [va[0] * vb[0], va[1] * vb[1], va[2] * vb[2]]))
        }
        other => Err(other.to_string()),
    }
}

/// The candidates of a texture parameter `name` of `material`: the nearest level's texture of that name.
fn parameter_texture(material: &SceneMaterial, name: &str) -> Option<String> {
    material
        .textures
        .iter()
        .filter(|t| t.parameter.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(name)))
        .min_by_key(|t| t.depth)
        .map(|t| t.path.clone())
}

fn candidate(path: &str) -> DiffuseCandidate {
    DiffuseCandidate { path: path.to_string(), priority: 0, stub: path.to_lowercase().contains("common_textures.stub.") }
}

/// Rule 4's texture: named, unnamed sample, sole cooked (module documentation).
pub fn named_texture(
    material: &SceneMaterial,
    cooked: &[String],
    class_of: &dyn Fn(&str) -> Option<String>,
) -> (TextureSource, Vec<DiffuseCandidate>) {
    let named = channel_candidates(material, Channel::Specular);
    if !named.is_empty() {
        return (TextureSource::Named, named);
    }
    let mut entries: Vec<_> = material.textures.iter().filter(|t| t.parameter.is_some()).collect();
    entries.sort_by_key(|t| std::cmp::Reverse(t.depth));
    let mut parameters: Vec<(String, &str)> = Vec::new();
    for t in entries {
        let Some(name) = t.parameter.as_deref() else { continue };
        if !is_unnamed_sample(name) {
            continue;
        }
        let folded = name.to_lowercase();
        match parameters.iter_mut().find(|(n, _)| *n == folded) {
            Some(slot) => slot.1 = t.path.as_str(),
            None => parameters.push((folded, t.path.as_str())),
        }
    }
    let mut unnamed: Vec<&str> = parameters.iter().map(|&(_, t)| t).filter(|t| is_spec_name(t)).collect();
    unnamed.sort_unstable();
    unnamed.dedup();
    if let [only] = unnamed.as_slice() {
        return (TextureSource::Unnamed((*only).to_string()), vec![candidate(only)]);
    }
    let mut listed: Vec<&str> = cooked
        .iter()
        .map(String::as_str)
        .filter(|t| class_of(t).as_deref() == Some("Engine.Texture2D") && is_spec_name(t))
        .collect();
    listed.sort_unstable();
    listed.dedup();
    if let [only] = listed.as_slice() {
        return (TextureSource::Cooked((*only).to_string()), vec![candidate(only)]);
    }
    (TextureSource::None, Vec::new())
}

/// Decides one chain's specular (module documentation); `params` is lane V1-PARAMS's reading of the chain.
pub fn decide(
    material: &SceneMaterial,
    info: &MaterialInfo,
    params: Option<&ChainParams>,
    class_of: &dyn Fn(&str) -> Option<String>,
    chain: &mut ChainSpecular,
) {
    // What the chain names.
    let mut names: Vec<String> = Vec::new();
    for t in &material.textures {
        if let Some(p) = &t.parameter
            && crate::draw::channel_for_parameter(p) == Some(Channel::Specular)
        {
            names.push(format!("texture {}", p.to_lowercase()));
        }
    }
    for (n, _) in &info.scalars {
        if n.to_lowercase().contains("spec") {
            names.push(format!("scalar {}", n.to_lowercase()));
        }
    }
    if let Some(p) = params {
        for (n, _) in &p.vectors {
            if n.to_lowercase().contains("spec") {
                names.push(format!("vector {}", n.to_lowercase()));
            }
        }
        chain.switches = p.switches.iter().filter(|(n, _)| n.contains("spec")).cloned().collect();
    }
    // Evidence for the suffix rule: cooked textures ending `_S` (not taken) and `_Spec` (taken).
    for t in &info.cooked_textures {
        if ends_with_suffix(t, &["_s"]) {
            names.push("cooked texture ending _s (not taken)".into());
        } else if is_spec_name(t) {
            names.push("cooked texture ending _spec".into());
        }
    }
    names.sort();
    names.dedup();
    chain.names = names;

    // 1. No specular.
    let model = info.lighting_model.as_deref();
    let none = if info.sky.is_some() {
        Some("the sky dome".to_string())
    } else if info.unlit() {
        Some("MLM_Unlit".to_string())
    } else if model == Some("MLM_NonDirectional") {
        Some("MLM_NonDirectional (no specular in UE3)".to_string())
    } else if model == Some("MLM_Custom") {
        Some("MLM_Custom (its lighting graph is stripped)".to_string())
    } else if matches!(info.blend, Blend::Additive | Blend::Modulate) {
        Some(format!("{:?} blend (host: no surface to highlight)", info.blend))
    } else if params.and_then(|p| p.switch(SPEC_SWITCH)) == Some(false) {
        Some(format!("not in the drawn permutation: {SPEC_SWITCH} is off"))
    } else {
        None
    };
    if let Some(why) = none {
        chain.rule = Rule::None(why);
        return;
    }
    let vector = |name: &str| params.and_then(|p| p.vector(name));
    let values = |name: &str| -> Option<[f32; 3]> {
        vector(name).map(|v| [v[0], v[1], v[2]]).or_else(|| info.scalar(name).map(|s| [s; 3]))
    };
    let power_of_graph = |g: &InputGraph| -> Option<f32> {
        match g {
            InputGraph::Walked(n) => match n.class.as_str() {
                "MaterialExpressionScalarParameter" => n.parameter.as_deref().and_then(|p| info.scalar(p)),
                "MaterialExpressionConstant" => n.constant.map(|c| c[0]),
                _ => None,
            },
            _ => None,
        }
        .filter(|p| p.is_finite() && *p > 0.0)
    };

    // 2. By the graph.
    if let InputGraph::Walked(node) = &chain.colour_graph {
        let mut budget = MAX_TERMS;
        if let Ok((sample, colour)) = eval_colour(node, &values, &mut budget)
            && colour.iter().all(|c| c.is_finite())
        {
            if let Some(p) = &sample {
                if let Some(t) = parameter_texture(material, p) {
                    chain.candidates = vec![candidate(&t)];
                    chain.texture = TextureSource::Graph(p.clone());
                }
            }
            if sample.is_some() && chain.candidates.is_empty() {
                chain.rule = Rule::None(format!("the SpecularColor sample's parameter {sample:?} names no texture"));
                return;
            }
            chain.colour = colour;
            chain.colour_source = ValueSource::Graph;
            match power_of_graph(&chain.power_graph) {
                Some(p) => {
                    chain.power = p;
                    chain.power_source = ValueSource::Graph;
                }
                None => chain.power = DEFAULT_POWER,
            }
            chain.rule = if colour.iter().all(|c| *c <= 0.0) {
                Rule::None("the SpecularColor graph gives black".into())
            } else {
                Rule::Graph
            };
            return;
        }
    }
    // 3. By name (an input that names no expression may be wired to a stripped node: module documentation).
    let (source, candidates) = named_texture(material, &info.cooked_textures, class_of);
    chain.texture = source;
    chain.candidates = candidates;
    let finite = |v: &[f32; 4]| v.iter().all(|x| x.is_finite());
    let packed = vector(SPEC_COLOR_POWER).filter(finite);
    let colour = packed.or_else(|| SPEC_COLOURS.iter().find_map(|n| vector(n).filter(finite)));
    if let Some(v) = colour {
        chain.colour = [v[0].max(0.0), v[1].max(0.0), v[2].max(0.0)];
        chain.colour_source = ValueSource::Name;
    } else if !chain.candidates.is_empty() {
        chain.colour = [1.0; 3];
    }
    let in_range = |p: f32| p >= POWER_RANGE.0 && p <= POWER_RANGE.1;
    if let Some(p) = packed.map(|v| v[3]).filter(|p| in_range(*p)).or_else(|| info.scalar(SPEC_POWER_SCALAR).filter(|p| in_range(*p))) {
        chain.power = p;
        chain.power_source = ValueSource::Name;
    }
    if let Some(p) = power_of_graph(&chain.power_graph)
        && chain.power_source == ValueSource::Default
    {
        chain.power = p;
        chain.power_source = ValueSource::Graph;
    }
    let walked = match &chain.colour_graph {
        InputGraph::Walked(n) => format!("SpecularColor stripped below {}", n.class.trim_start_matches("MaterialExpression")),
        InputGraph::NoExpression => "SpecularColor names no expression".into(),
        InputGraph::Unread => "base unread".into(),
    };
    chain.rule = if chain.candidates.is_empty() && colour.is_none() {
        Rule::None(format!("{walked}; no specular name"))
    } else if chain.colour.iter().all(|c| *c <= 0.0) {
        Rule::None(format!("{walked}; {SPEC_COLOR_POWER} is black"))
    } else {
        Rule::Name
    };
}

/// A slot's specular as the renderer draws it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotSpecular {
    /// Texture candidates in the tool's order (empty: the mask is white).
    pub candidates: Vec<DiffuseCandidate>,
    /// Linear colour; all zero for no specular.
    pub colour: [f32; 3],
    pub power: f32,
}

impl SlotSpecular {
    /// The slot's specular from the library's chain at `path` (none without a library or a lit chain).
    pub fn of(path: &str, library: Option<&MaterialLibrary>) -> SlotSpecular {
        match library.and_then(|l| l.specular.get(path)).filter(|c| c.lit()) {
            Some(c) => SlotSpecular { candidates: c.candidates.clone(), colour: c.colour, power: c.power },
            None => SlotSpecular::default(),
        }
    }

    pub fn lit(&self) -> bool {
        self.colour.iter().any(|c| *c > 0.0)
    }
}

/// Where the specular's two `vec4`s start in the material uniform (last: after lane V1-PARAMS's tint on this branch;
/// where lane V1-EMISSIVE's two `vec4`s are merged before it, the integration re-chains this offset after theirs, as
/// the shader's `Material` keeps `spec` last), and their size:
/// `spec` (RGB colour, A power) and `spec_flags` (X 1 where a specular texture is bound).
// Merged after V1-EMISSIVE: the specular vec4s follow the emissive's.
pub const SPEC_OFFSET: usize = crate::material::emissive::EMISSIVE_OFFSET + crate::material::emissive::EMISSIVE_BYTES;
pub const SPEC_BYTES: usize = 32;

/// Writes a slot's specular into a material uniform's bytes; `textured` whether its texture is bound.
pub fn set_specular(params: &mut [u8], spec: &SlotSpecular, textured: bool) {
    let values = [spec.colour[0], spec.colour[1], spec.colour[2], spec.power, f32::from(u8::from(textured)), 0.0, 0.0, 0.0];
    if let Some(bytes) = params.get_mut(SPEC_OFFSET..SPEC_OFFSET + SPEC_BYTES) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

/// The best of `spec`'s candidates that `fetch` uploads (the tool's channel loop, a failing candidate giving way to
/// the next), `None` when it names none or none uploads.
pub fn pick<V>(spec: &SlotSpecular, fetch: &mut dyn FnMut(&str) -> Option<V>) -> Option<V> {
    let mut failed: Vec<String> = Vec::new();
    loop {
        let path = crate::draw::pick_from(&spec.candidates, &|p| !failed.iter().any(|f| f == p))?.path.clone();
        match fetch(&path) {
            Some(v) => return Some(v),
            None => failed.push(path),
        }
    }
}

/// What the upload counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpecularUpload {
    /// Slots drawn with specular: with a texture, with the colour alone (no texture named), and with the colour alone
    /// because no candidate decoded.
    pub textured: usize,
    pub colour_only: usize,
    pub undecoded: usize,
    /// Lit slots with no specular, and sky or unlit slots.
    pub none: usize,
}

impl SpecularUpload {
    /// Counts one slot.
    pub fn count(&mut self, spec: &SlotSpecular, textured: bool) {
        match (spec.lit(), spec.candidates.is_empty(), textured) {
            (false, _, _) => self.none += 1,
            (true, _, true) => self.textured += 1,
            (true, true, false) => self.colour_only += 1,
            (true, false, false) => self.undecoded += 1,
        }
    }
}

impl std::fmt::Display for SpecularUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} slots with a specular texture, {} with the colour alone, {} with the colour alone because no candidate \
             decoded, {} without specular",
            self.textured, self.colour_only, self.undecoded, self.none
        )
    }
}

/// The specular term (appended to `render.rs`'s shader and the skin shader; module documentation). `n` the unit
/// (normal-mapped) normal, `to_light` and `to_eye` unit directions, `light` the light's colour times its visibility,
/// `spec` RGB colour and A power, `mask` the specular texture's RGB (white without one).
pub const SHADER: &str = r#"
// Lane V1-SPEC: Blinn-Phong from the dominant directional light (crate::material::specular).
fn specular_term(n: vec3<f32>, to_light: vec3<f32>, to_eye: vec3<f32>, light: vec3<f32>, spec: vec4<f32>, mask: vec3<f32>) -> vec3<f32> {
    if (max(spec.r, max(spec.g, spec.b)) <= 0.0 || dot(n, to_light) <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = to_light + to_eye;
    let lh = length(h);
    if (lh <= 0.0) {
        return vec3<f32>(0.0);
    }
    let nh = max(dot(n, h / lh), 0.0);
    return spec.rgb * mask * light * pow(nh, max(spec.a, 1.0));
}
"#;

/// The camera position of a perspective `view_proj` (column-major): the point whose clip X, Y and W are all zero,
/// solved from rows 0, 1 and 3 by Cramer's rule. `None` for a singular system.
pub fn camera_position(view_proj: &crate::frame::Mat4) -> Option<[f32; 3]> {
    let m = |r: usize, c: usize| f64::from(view_proj.cols[c][r]);
    let rows = [0usize, 1, 3];
    let a: Vec<[f64; 3]> = rows.iter().map(|&r| [m(r, 0), m(r, 1), m(r, 2)]).collect();
    let b: Vec<f64> = rows.iter().map(|&r| -m(r, 3)).collect();
    let det3 = |x: [[f64; 3]; 3]| {
        x[0][0] * (x[1][1] * x[2][2] - x[1][2] * x[2][1]) - x[0][1] * (x[1][0] * x[2][2] - x[1][2] * x[2][0])
            + x[0][2] * (x[1][0] * x[2][1] - x[1][1] * x[2][0])
    };
    let base = [a[0], a[1], a[2]];
    let d = det3(base);
    if d.abs() < 1e-18 || !d.is_finite() {
        return None;
    }
    let mut out = [0f32; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut x = base;
        for r in 0..3 {
            x[r][k] = b[r];
        }
        *o = (det3(x) / d) as f32;
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

#[cfg(test)]
mod tests;
