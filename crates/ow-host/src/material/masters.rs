//! Owner: lane V1-MASTERS (BL2_MMO fork, visual parity plan). Per-master material rules: which base (master)
//! material each scene material's chain ends in, what the packages show of that master's permutations, and a small
//! rule table the slot builder consults where that evidence goes beyond names.
//!
//! AI-assisted (Claude Code).
//!
//! **What is read** (per scene material, after the library and the parameters):
//! - the base (master) of the chain ([`MaterialInfo::base`]);
//! - the drawn permutation's texture list: the nearest instance with `bHasStaticPermutationResource` holds its own
//!   compiled resource in its untagged tail, whose prefix is the same as a base material's (two empty arrays, a
//!   resource int, a GUID, a resource int, then the texture-reference array: [`crate::material::cooked_texture_references`],
//!   whose layout `material/params.rs`'s static switch reader also walks before the static parameter set). Without such
//!   an instance the base's own cooked list is the drawn permutation's. The list names the textures that permutation's
//!   compiled shader references; which parameter feeds which sampler is not in it.
//! - the master's surviving expressions (class, parameter name, texture) and each `StaticSwitchParameter`'s `A`/`B`
//!   inputs, walked as far as they survive (`params::walk`).
//!
//! **Census** ([`census_lines`]): per master, the plan's slots, instances and triangles, the chains' switches with on
//! and off counts, texture parameter names with whether their texture is in the drawn permutation's list (split by
//! switch value), and scalar and vector parameters with their ranges.
//! `ow-host --game DIR --masters-census MAP [MAP]... [--top N]` prints it (with each map's placed pawns' materials);
//! `OW_MASTERS_EXAMPLES=N` adds N example chains per master with every parameter naming each list texture.
//!
//! **What the lists show** (decision `2026-12-07-02-*`): an instance permutation's list holds the base defaults of the
//! texture parameters its compiled shader samples (stubs where the default is a stub), then the holder's own texture
//! values. On Sanctuary, Glacial and Frost every Master_World chain has `p_Normal`'s texture in its list exactly when
//! `sw_Normal` is on, `p_emissive`'s exactly when `sw_Emissive` is on, `p_Masks`'s exactly when `sw_Colorize` is on,
//! and `p_SnowDiffuse` with `p_VertexPaintNoise` exactly when `sw_EnableSnowOnTop` is on. The lookups record a
//! constant coordinate scale per sampled texture (index into the list); a parameter-driven scale is not in them.
//!
//! **Rules** ([`SlotMaster::of`], applied in `fs_main` by [`SHADER`]'s `master_rule` and `master_uv`):
//! 1. *Permutation gate* ([`gate_normals`], every master): a normal map whose parameters are all unsampled by the drawn
//!    permutation ([`sampled`]) is not drawn. Evidence: the lists (above). On the three maps every map it dropped
//!    was a `Common_Textures.Stub` (the census says so), so it changes no pixel there.
//! 2. *Diffuse lookup scale* (every master): the drawn diffuse is sampled at its lookup's constant U and V scale when
//!    the lookups on texture coordinate 0 at its list index agree. Evidence: the lookups; that the index is the list
//!    index fits Mat_SancBuild_Colorized (its `_Mask` at index 1 has U scale 4) and is UNVERIFIED beyond that.
//! 3. *Snow on top* (any master with `sw_EnableSnowOnTop` on whose permutation samples `p_SnowDiffuse` and
//!    `p_VertexPaintNoise`; Master_World and Master_Rocks on the three maps): binding 9 the snow texture at
//!    `UV x p_SnowUVScale`, binding 10 the noise at `UV x p_SnowNoiseUVScale`, read through the permutation's
//!    `p_VertexPaintNoiseChan` component mask (averaged over its set channels). The evidence for the textures and the
//!    channel is structural; the blend is a host choice, **UNVERIFIED** (the switch's A branch is stripped): weight
//!    `saturate(max(N.z, 0) x p_SnowAmount.z x noise x p_VertexPaintNoiseMod.x + p_VertexPaintNoiseMod.y)` with the
//!    geometric world normal, colour `snow x p_SnowColor` mixed over the tinted diffuse.
//! 4. *Mask colour* (a base whose surviving static switch takes a `StaticComponentMaskParameter` on its `A` input, with
//!    vectors `Base_Color` and `mask_color`, and one cooked list texture that is neither the diffuse nor a parameter's;
//!    Mat_SancBuild_Colorized on Sanctuary): binding 10 that texture at its lookup scale, through the mask parameter's
//!    channels; the switch on takes the channel as is (its surviving `A` input, the public UE3 rule that a true switch
//!    takes `A`), off takes `1 - channel` (UNVERIFIED: the `B` branch is stripped, and the switch's name, `invert_mask`,
//!    reads the other way round). The diffuse is multiplied by `Base_Color` blended to `mask_color` by it (**UNVERIFIED**:
//!    names only).
//!
//! Every other slot keeps the generic rule. A rule whose texture does not decode is drawn generic. The pawns' skin
//! shader and the terrain pass are not changed (their masters are only counted).
//!
//! Not applied, counted only: `sw_Colorize` (its formula is in the stripped branch; Master_Gun's compiled model is a
//! different master), `p_Diff_UVMod` (a vector by name only: no lookup records it), Mat_Glacier's
//! `P_TexScalar_RGMain_BASnow`, `COLOR_ADJUSTMENT`. The shader cache (`RefShaderCache-PC-D3D-SM3.upk`, one
//! `Engine.ShaderCache` export) holds 126 copies of Master_World's name and 33 of Master_Rocks' (per-permutation shader
//! maps, by the earlier rounds' reading); a reader of their uniform expression sets is not in the tree, so they were
//! only counted. No shader bytecode was read.

use std::collections::{BTreeMap, BTreeSet};

use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;
use ow_package::PackageId;

use crate::draw::DrawPlan;
use crate::material::params::{GraphNode, walk};
use crate::material::MaterialLibrary;
use crate::scene::{self, Scene};

/// The list entry of a reference that resolves to no installed object.
pub const UNRESOLVED: &str = "<unresolved>";
/// How many parents a chain may have.
const MAX_CHAIN: usize = 32;

/// One surviving expression of a master.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseExpression {
    /// The class without its package (`MaterialExpressionStaticSwitchParameter`).
    pub class: String,
    pub parameter: Option<String>,
    /// A texture sample's `Texture`, by object path.
    pub texture: Option<String>,
    /// The connected inputs, walked (a switch's `A` and `B`, say).
    pub inputs: Vec<(String, GraphNode)>,
    /// A `StaticComponentMaskParameter`'s `DefaultR`..`DefaultA`.
    pub mask_default: Option<[bool; 4]>,
}

/// What the packages hold of one master.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BaseMaster {
    pub expressions: Vec<BaseExpression>,
    /// The base's own cooked texture list (its default permutation's).
    pub cooked: Vec<String>,
    pub error: Option<String>,
}

/// Where a chain's drawn permutation texture list was read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PermutationSource {
    #[default]
    Unread,
    /// The nearest instance with a static permutation resource, by path.
    Instance(String),
    /// The base's cooked list (no instance of the chain has a static permutation).
    Base,
    /// The nearest static permutation's resource did not read.
    Refused(String),
}

/// One scene material's master and permutation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChainMaster {
    pub base: Option<String>,
    pub source: PermutationSource,
    /// The drawn permutation's texture list, by object path, in cooked order.
    pub textures: Vec<String>,
    /// The drawn permutation's compiled-resource id (the 16 bytes after the two empty arrays and a resource int).
    pub resource_id: Option<[u8; 16]>,
    /// The drawn permutation's texture lookups and component masks (empty for a base's own permutation).
    pub lookups: Vec<Lookup>,
    pub masks: Vec<(String, [bool; 4])>,
    /// Where in the chain the permutation's holder sits (0: the material itself), the base's depth for
    /// [`PermutationSource::Base`].
    pub holder_depth: u32,
}

/// Every scene material's [`ChainMaster`] and every master's [`BaseMaster`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MasterInputs {
    pub materials: OrderedMap<String, ChainMaster>,
    pub bases: OrderedMap<String, BaseMaster>,
}

impl MasterInputs {
    /// Reads every material of `library` through `defs` and `space`.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, library: &MaterialLibrary) -> MasterInputs {
        let mut out = MasterInputs::default();
        for (path, info) in library.materials.iter() {
            let mut chain = ChainMaster { base: info.base.clone(), ..Default::default() };
            match permutation(defs, space, path) {
                Ok(Some((holder, textures, decoded, depth))) => {
                    chain.holder_depth = depth;
                    chain.source = PermutationSource::Instance(holder);
                    chain.textures = textures;
                    chain.resource_id = Some(decoded.id);
                    chain.lookups = decoded.lookups;
                    chain.masks = decoded.masks;
                }
                Ok(None) => {
                    chain.holder_depth = u32::MAX;
                    chain.source = PermutationSource::Base;
                    chain.textures = info.cooked_textures.clone();
                }
                Err(e) => chain.source = PermutationSource::Refused(e),
            }
            if let Some(base) = &info.base
                && !out.bases.contains_key(base.as_str())
            {
                let mut master = BaseMaster { cooked: info.cooked_textures.clone(), ..Default::default() };
                if let Err(e) = read_base(defs, space, base, &mut master) {
                    master.error = Some(e);
                }
                out.bases.insert(base.clone(), master);
            }
            out.materials.insert(path.clone(), chain);
        }
        out
    }
}

/// The nearest static permutation of the chain at `path`: its holder's path and its resolved texture list; `None`
/// when the chain reaches its base with none.
fn permutation(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Result<Option<(String, Vec<String>, Permutation, u32)>, String> {
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let mut cursor = defs.find(space, &object).map_err(|e| e.to_string())?;
    for depth in 0..MAX_CHAIN as u32 {
        let Some(m) = cursor else { return Ok(None) };
        defs.ensure_loaded(space, m).map_err(|e| e.to_string())?;
        if let Some(Value::Array(_)) = scene::read(space, m, "Expressions")? {
            return Ok(None);
        }
        if matches!(scene::read(space, m, "bHasStaticPermutationResource")?, Some(Value::Bool(true))) {
            let tail = defs.raw_tail(m).ok_or("no untagged tail")?;
            let package = tail.package;
            let decoded = decode_permutation(tail.bytes(), &defs.packages().get(package).names)?;
            let holder = object_path(defs, space, m)?;
            let textures = resolve(defs, package, &decoded.textures)?;
            return Ok(Some((holder, textures, decoded, depth)));
        }
        cursor = scene::read_object(space, m, "Parent")?;
    }
    Err(format!("a chain longer than {MAX_CHAIN} parents"))
}

/// The object paths of package references `refs` of `package` ([`UNRESOLVED`] for one that resolves to nothing).
fn resolve(defs: &mut DefStore, package: PackageId, refs: &[i32]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for &r in refs {
        // An unresolved reference keeps its place, so lookups' texture indices stay aligned with the list.
        let Some((p, index)) = defs.code_mut().1.resolve(package, r).map_err(|e| e.to_string())? else {
            out.push(UNRESOLVED.to_string());
            continue;
        };
        let pkg = defs.packages().get(p);
        out.push(scene::full_path(pkg, index).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn object_path(defs: &DefStore, space: &ObjectSpace, o: ObjRef) -> Result<String, String> {
    use ow_object::heap::Origin;
    let object = space.heap.get(o).map_err(|e| e.to_string())?;
    match object.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } => {
            scene::full_path(defs.packages().get(package), index).map_err(|e| e.to_string())
        }
        other => Err(format!("not a package object: {other:?}")),
    }
}

fn class_name(space: &ObjectSpace, o: ObjRef) -> Result<String, String> {
    let class = space.heap.get(o).map_err(|e| e.to_string())?.class;
    let path = space.classes.get_layout(class).map(|l| l.path().as_str().to_string()).unwrap_or_default();
    Ok(path.rsplit('.').next().unwrap_or(&path).to_string())
}

/// The base at `path`: its surviving expressions, each with its parameter, texture and walked inputs.
fn read_base(defs: &mut DefStore, space: &mut ObjectSpace, path: &str, master: &mut BaseMaster) -> Result<(), String> {
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let base = defs.find(space, &object).map_err(|e| e.to_string())?.ok_or("the base is not found")?;
    defs.ensure_loaded(space, base).map_err(|e| e.to_string())?;
    for e in scene::read_objects(space, base, "Expressions")?.into_iter().flatten() {
        defs.ensure_loaded(space, e).map_err(|e| e.to_string())?;
        let class = class_name(space, e)?;
        let parameter = match scene::read(space, e, "ParameterName")? {
            Some(Value::Name(n)) => scene::parameter_name(&space.names.text(*n)),
            _ => None,
        };
        let texture = match scene::read_object(space, e, "Texture") {
            Ok(Some(t)) => object_path(defs, space, t).ok(),
            _ => None,
        };
        // The walk of each connected input (its own depth limit; a refused walk is kept as a note).
        let node = walk(defs, space, e, 0).unwrap_or_else(|err| GraphNode {
            class: format!("<{err}>"),
            parameter: None,
            constant: None,
            inputs: Vec::new(),
        });
        let mut mask = [false; 4];
        let mut read_mask = true;
        for (slot, f) in mask.iter_mut().zip(["DefaultR", "DefaultG", "DefaultB", "DefaultA"]) {
            match scene::read(space, e, f) {
                Ok(Some(Value::Bool(b))) => *slot = *b,
                _ => read_mask = false,
            }
        }
        let mask_default = (read_mask && class == "MaterialExpressionStaticComponentMaskParameter").then_some(mask);
        master.expressions.push(BaseExpression { class, parameter, texture, inputs: node.inputs, mask_default });
    }
    Ok(())
}

/// The short name of an object path (after its last dot).
pub fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Per master: slots, instances and triangles the plan draws with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Share {
    pub slots: usize,
    pub instances: usize,
    pub triangles: u64,
}

/// The plan's share per master (`None` key: slots with no master read).
pub fn shares(plan: &DrawPlan, inputs: &MasterInputs) -> BTreeMap<String, Share> {
    let mut out: BTreeMap<String, Share> = BTreeMap::new();
    let master_of = |slot: usize| -> String {
        plan.slots
            .get(slot)
            .and_then(|s| inputs.materials.get(s.path.as_str()))
            .and_then(|c| c.base.clone())
            .unwrap_or_else(|| "<no master>".into())
    };
    for (i, _) in plan.slots.iter().enumerate() {
        out.entry(master_of(i)).or_default().slots += 1;
    }
    for b in &plan.batches {
        let key = match b.key.material {
            Some(m) => master_of(m as usize),
            None => "<untextured batch>".into(),
        };
        let tris = plan
            .meshes
            .get(b.key.mesh as usize)
            .and_then(|m| m.sections.get(b.key.section as usize))
            .map_or(0, |s| u64::from(s.index_count / 3));
        let e = out.entry(key).or_default();
        e.instances += b.instances.len();
        e.triangles += tris * b.instances.len() as u64;
    }
    out
}

/// The census lines of `map` (module documentation), the top `top` masters by instances in detail.
pub fn census_lines(
    map: &str,
    scene: &Scene,
    library: &MaterialLibrary,
    inputs: &MasterInputs,
    plan: &DrawPlan,
    top: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let shares = shares(plan, inputs);
    let (all_i, all_t): (usize, u64) = shares.values().fold((0, 0), |(i, t), s| (i + s.instances, t + s.triangles));
    let mut ranked: Vec<(&String, &Share)> = shares.iter().collect();
    ranked.sort_by(|a, b| b.1.instances.cmp(&a.1.instances).then(a.0.cmp(b.0)));
    lines.push(format!(
        "masters {map}: {} masters, {} slots, {all_i} instances, {all_t} triangles",
        shares.len(),
        plan.slots.len()
    ));
    for (m, s) in &ranked {
        lines.push(format!(
            "masters {map} share: {m}: {} slots, {} instances ({:.1}%), {} triangles ({:.1}%)",
            s.slots,
            s.instances,
            100.0 * s.instances as f64 / all_i.max(1) as f64,
            s.triangles,
            100.0 * s.triangles as f64 / all_t.max(1) as f64,
        ));
    }
    let slot_paths: BTreeSet<&str> = plan.slots.iter().map(|s| s.path.as_str()).collect();
    for (master, _) in ranked.iter().take(top) {
        let Some(base) = inputs.bases.get(master.as_str()) else { continue };
        let chains: Vec<&str> = inputs
            .materials
            .iter()
            .filter(|(p, c)| c.base.as_deref() == Some(master.as_str()) && slot_paths.contains(p.as_str()))
            .map(|(p, _)| p.as_str())
            .collect();
        lines.push(format!("masters {map} detail {master}: {} slot chains", chains.len()));
        if let Some(e) = &base.error {
            lines.push(format!("  error: {e}"));
        }
        // Surviving expressions.
        for e in &base.expressions {
            let mut text = format!("  expression {}", e.class);
            if let Some(p) = &e.parameter {
                text.push_str(&format!(" {p}"));
            }
            if let Some(t) = &e.texture {
                text.push_str(&format!(" texture {}", short(t)));
            }
            for (n, g) in &e.inputs {
                text.push_str(&format!(" {n}: {}", g.shape()));
            }
            lines.push(text);
        }
        lines.push(format!("  base cooked list: {}", base.cooked.iter().map(|t| short(t)).collect::<Vec<_>>().join(", ")));
        // Permutation sources.
        let mut sources: BTreeMap<String, usize> = BTreeMap::new();
        for p in &chains {
            let c = &inputs.materials.get(*p).cloned().unwrap_or_default();
            let k = match &c.source {
                PermutationSource::Instance(_) => "instance".to_string(),
                PermutationSource::Base => "base".to_string(),
                PermutationSource::Refused(e) => format!("refused ({e})"),
                PermutationSource::Unread => "unread".to_string(),
            };
            *sources.entry(k).or_default() += 1;
        }
        lines.push(format!("  permutation sources: {sources:?}"));
        // Switches.
        let mut switches: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for p in &chains {
            if let Some(cp) = library.params.materials.get(*p) {
                for (s, v) in &cp.switches {
                    let e = switches.entry(s.clone()).or_default();
                    if *v { e.0 += 1 } else { e.1 += 1 }
                }
            }
        }
        for (s, (on, off)) in &switches {
            lines.push(format!("  switch {s}: on {on}, off {off}"));
        }
        // Texture parameters: per name, chains naming it, and whether its nearest texture is in the permutation list,
        // by each switch's value.
        let mut tex: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut by_switch: BTreeMap<(String, String, bool), (usize, usize)> = BTreeMap::new();
        for p in &chains {
            let Some(material) = scene.materials.get(*p) else { continue };
            let chain = &inputs.materials.get(*p).cloned().unwrap_or_default();
            let mut nearest: BTreeMap<String, (u32, &str)> = BTreeMap::new();
            for t in &material.textures {
                let Some(n) = &t.parameter else { continue };
                let k = n.to_lowercase();
                match nearest.get(&k) {
                    Some((d, _)) if *d <= t.depth => {}
                    _ => {
                        nearest.insert(k, (t.depth, t.path.as_str()));
                    }
                }
            }
            let switches = library.params.materials.get(*p).map(|c| c.switches.clone()).unwrap_or_default();
            for (name, (_, path)) in nearest {
                let used = chain.textures.iter().any(|t| t == path);
                let e = tex.entry(name.clone()).or_default();
                e.0 += 1;
                e.1 += usize::from(used);
                for (s, v) in &switches {
                    let e = by_switch.entry((name.clone(), s.clone(), *v)).or_default();
                    e.0 += 1;
                    e.1 += usize::from(used);
                }
            }
        }
        for (name, (n, used)) in &tex {
            let mut text = format!("  texture {name}: {n} chains, in the permutation list {used}");
            // Switches that split it: in the list only (or never) for one value.
            for (s, _) in &switches {
                let on = by_switch.get(&(name.clone(), s.clone(), true)).copied().unwrap_or_default();
                let off = by_switch.get(&(name.clone(), s.clone(), false)).copied().unwrap_or_default();
                let splits = on.0 > 0 && off.0 > 0 && ((on.1 == on.0 && off.1 == 0) || (on.1 == 0 && off.1 == off.0));
                if splits {
                    text.push_str(&format!("; {s} on {}/{} off {}/{}", on.1, on.0, off.1, off.0));
                }
            }
            lines.push(text);
        }
        // Scalars and vectors with their ranges.
        let mut scalars: BTreeMap<String, (usize, f32, f32)> = BTreeMap::new();
        let mut vectors: BTreeMap<String, (usize, [f32; 4], [f32; 4])> = BTreeMap::new();
        for p in &chains {
            if let Some(info) = library.materials.get(*p) {
                for (n, v) in &info.scalars {
                    let e = scalars.entry(n.to_lowercase()).or_insert((0, f32::INFINITY, f32::NEG_INFINITY));
                    e.0 += 1;
                    e.1 = e.1.min(*v);
                    e.2 = e.2.max(*v);
                }
            }
            if let Some(cp) = library.params.materials.get(*p) {
                for (n, v) in &cp.vectors {
                    let e = vectors.entry(n.to_lowercase()).or_insert((0, [f32::INFINITY; 4], [f32::NEG_INFINITY; 4]));
                    e.0 += 1;
                    for k in 0..4 {
                        e.1[k] = e.1[k].min(v[k]);
                        e.2[k] = e.2[k].max(v[k]);
                    }
                }
            }
        }
        for (n, (c, lo, hi)) in &scalars {
            lines.push(format!("  scalar {n}: {c} chains, {lo} to {hi}"));
        }
        for (n, (c, lo, hi)) in &vectors {
            lines.push(format!("  vector {n}: {c} chains, {lo:?} to {hi:?}"));
        }
        // Distinct permutation texture-list shapes: the list's short names with each texture's parameter.
        let mut shapes: BTreeMap<String, usize> = BTreeMap::new();
        for p in &chains {
            let chain = &inputs.materials.get(*p).cloned().unwrap_or_default();
            let material = scene.materials.get(*p);
            let names: Vec<String> = chain
                .textures
                .iter()
                .map(|t| {
                    let param = material.and_then(|m| {
                        let mut ts: Vec<_> = m.textures.iter().filter(|x| &x.path == t && x.parameter.is_some()).collect();
                        ts.sort_by_key(|x| x.depth);
                        ts.first().and_then(|x| x.parameter.clone())
                    });
                    param.unwrap_or_else(|| "?".into())
                })
                .collect();
            let sw = library
                .params
                .materials
                .get(*p)
                .map(|c| c.switches.iter().filter(|(_, v)| *v).map(|(n, _)| n.clone()).collect::<Vec<_>>().join("+"))
                .unwrap_or_default();
            *shapes.entry(format!("[{}] on: {sw}", names.join(", "))).or_default() += 1;
        }
        // Examples (OW_MASTERS_EXAMPLES=N): each list texture with every parameter of the chain naming it.
        let examples: usize = std::env::var("OW_MASTERS_EXAMPLES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        for p in chains.iter().take(examples) {
            let chain = inputs.materials.get(*p).cloned().unwrap_or_default();
            let Some(material) = scene.materials.get(*p) else { continue };
            let sw = library
                .params
                .materials
                .get(*p)
                .map(|c| c.switches.iter().filter(|(_, v)| *v).map(|(n, _)| n.clone()).collect::<Vec<_>>().join("+"))
                .unwrap_or_default();
            let items: Vec<String> = chain
                .textures
                .iter()
                .map(|t| {
                    let names: Vec<String> = material
                        .textures
                        .iter()
                        .filter(|x| &x.path == t)
                        .map(|x| format!("{}@{}", x.parameter.as_deref().unwrap_or("-"), x.depth))
                        .collect();
                    format!("{} <{}>", short(t), names.join(" "))
                })
                .collect();
            let id: String = chain.resource_id.map(|b| b.iter().map(|x| format!("{x:02x}")).collect()).unwrap_or_default();
            lines.push(format!("  example {} (on: {sw}; {:?}; id {id}): {}", short(p), chain.source, items.join(", ")));
            lines.push(format!("    lookups {:?}; masks {:?}", chain.lookups, chain.masks));
        }
        let mut shapes: Vec<_> = shapes.into_iter().collect();
        shapes.sort_by(|a, b| b.1.cmp(&a.1));
        for (s, n) in shapes.iter().take(12) {
            lines.push(format!("  permutation x{n}: {s}"));
        }
    }
    lines
}

/// `--masters-census`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
    /// How many masters to show in detail.
    pub top: usize,
}

/// Parses `--game DIR --masters-census MAP [MAP]... [--top N]`.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let (mut game, mut maps, mut top, mut on) = (None, Vec::new(), 8usize, false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let v = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(v)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--top" => {
                top = it.next().and_then(|v| v.to_str()).and_then(|v| v.parse().ok()).ok_or("--top needs a count")?;
            }
            "--masters-census" => on = true,
            flag if flag.starts_with("--") => return Err(format!("--masters-census takes --game, --top and maps, not {flag}")),
            map if on => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--masters-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps, top })
}

/// `--masters-census`: each map's master census (with its placed pawns' materials, as `--capture` loads them).
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match run_map(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                eprintln!("ow-host --masters-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn run_map(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, map_file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let mut scene = Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref())
        .map_err(|e| format!("loading {map}: {e}"))?;
    let before: BTreeSet<String> = scene.materials.keys().cloned().collect();
    let _pawns = crate::capture::capture_pawns(&mut defs, &mut space, &mut scene);
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let plan = DrawPlan::build_with(&scene, Some(&library));
    let mut lines = census_lines(&map, &scene, &library, &library.masters, &plan, args.top);
    lines.extend(plan_census(&plan).into_iter().map(|l| format!("{l} ({map})")));
    // The pawns' materials (drawn by the skin shader, not the plan's slots): their masters.
    let mut pawn_masters: BTreeMap<String, usize> = BTreeMap::new();
    for p in scene.materials.keys().filter(|p| !before.contains(p.as_str())) {
        let m = library.masters.materials.get(p.as_str()).and_then(|c| c.base.clone()).unwrap_or_else(|| "<no master>".into());
        *pawn_masters.entry(m).or_default() += 1;
    }
    for (m, n) in &pawn_masters {
        lines.push(format!("masters {map} pawn materials: {m}: {n}"));
    }
    Ok(lines)
}

/// A texture lookup of a compiled material resource: texture coordinate index, index into the texture list, U and V
/// scales (the record `tools/material_static_parameters.py` reads as `lookups`; meanings by its field names,
/// UNVERIFIED beyond the record's size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lookup {
    pub texcoord: i32,
    pub texture: i32,
    pub u_scale: f32,
    pub v_scale: f32,
}

/// What a static permutation's trailing bytes hold: its compiled resource's texture references and lookups, then its
/// static parameter set's switches and component masks (`tools/material_static_parameters.py` `decode_tail`, the layout
/// recovered from `Startup.upk`). Refused unless the bytes are consumed exactly.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Permutation {
    pub id: [u8; 16],
    pub textures: Vec<i32>,
    pub lookups: Vec<Lookup>,
    pub switches: Vec<(String, bool)>,
    /// Each component mask's name and its R, G, B, A flags.
    pub masks: Vec<(String, [bool; 4])>,
}

/// Decodes a static permutation's trailing bytes (`names`: the holding package's name table).
pub fn decode_permutation(tail: &[u8], names: &[String]) -> Result<Permutation, String> {
    let mut c = Cursor { bytes: tail, at: 0 };
    let mut out = Permutation::default();
    if c.count(4)? != 0 {
        return Err("compile error strings present".into());
    }
    if c.count(8)? != 0 {
        return Err("texture dependency map entries present".into());
    }
    c.i32()?;
    out.id.copy_from_slice(c.take(16)?);
    c.i32()?;
    for _ in 0..c.count(4)? {
        out.textures.push(c.i32()?);
    }
    c.take(6 * 4)?;
    for _ in 0..c.count(16)? {
        let (texcoord, texture) = (c.i32()?, c.i32()?);
        let (u_scale, v_scale) = (c.f32()?, c.f32()?);
        out.lookups.push(Lookup { texcoord, texture, u_scale, v_scale });
    }
    c.i32()?;
    c.take(16)?;
    for _ in 0..c.count(32)? {
        let name = c.name(names)?;
        let value = c.boolean()?;
        c.boolean()?;
        c.take(16)?;
        out.switches.push((name.to_lowercase(), value));
    }
    for _ in 0..c.count(44)? {
        let name = c.name(names)?;
        let mut rgba = [false; 4];
        for v in rgba.iter_mut() {
            *v = c.boolean()?;
        }
        c.boolean()?;
        c.take(16)?;
        out.masks.push((name.to_lowercase(), rgba));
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
    Ok(out)
}

/// A reader over trailing bytes (as `material/params.rs`'s, which is private to that lane's module).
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

    fn f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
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

// ------------------------------------------------------------------------------------------------- the rule table

/// The switch, textures and parameters of the snow-on-top rule (module documentation, "Rules").
pub const SNOW_SWITCH: &str = "sw_enablesnowontop";
pub const SNOW_TEXTURE: &str = "p_snowdiffuse";
pub const SNOW_NOISE: &str = "p_vertexpaintnoise";
pub const SNOW_NOISE_CHANNEL: &str = "p_vertexpaintnoisechan";
pub const SNOW_NOISE_MOD: &str = "p_vertexpaintnoisemod";
pub const SNOW_UV: &str = "p_snowuvscale";
pub const SNOW_NOISE_UV: &str = "p_snownoiseuvscale";
pub const SNOW_COLOUR: &str = "p_snowcolor";
pub const SNOW_AMOUNT: &str = "p_snowamount";
/// The two colours of the mask-colour rule.
pub const MASK_BASE_COLOUR: &str = "base_color";
pub const MASK_COLOUR: &str = "mask_color";

/// Where the masters' uniform starts (after lane V1-VCOLOR's paint `vec4`) and its size: five `vec4`s.
pub const MASTER_OFFSET: usize = crate::draw::vertex_colour::PAINT_OFFSET + crate::draw::vertex_colour::PAINT_BYTES;
pub const MASTER_BYTES: usize = 80;

/// The rule a slot is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Rule {
    /// The generic rule (diffuse x tint x light and the other lanes' terms).
    #[default]
    Generic,
    /// A snow layer over up-facing surfaces (binding 9 the snow, binding 10 the noise).
    Snow,
    /// The diffuse times a colour blended between two by a mask texture's channel (binding 10 the mask).
    MaskColour,
}

impl Rule {
    fn mode(self) -> f32 {
        match self {
            Rule::Generic => 0.0,
            Rule::Snow => 1.0,
            Rule::MaskColour => 2.0,
        }
    }
}

/// What the rule table gives one slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotMaster {
    pub master: Option<String>,
    pub rule: Rule,
    /// The diffuse's texture coordinate scale from the permutation's lookups ([1, 1] for none).
    pub uv_scale: [f32; 2],
    /// Binding 9's texture (the snow) and binding 10's (the snow noise or the colour mask), by object path.
    pub layer: Option<String>,
    pub mask: Option<String>,
    /// The rule's values, as the uniform's `master_a`.. `master_chan` (module documentation).
    pub values: [[f32; 4]; 4],
    /// Each static switch the rule read, with its value.
    pub switches: Vec<(String, bool)>,
    /// Why a rule that could apply did not.
    pub refused: Option<String>,
}

impl Default for SlotMaster {
    fn default() -> Self {
        SlotMaster {
            master: None,
            rule: Rule::Generic,
            uv_scale: [1.0, 1.0],
            layer: None,
            mask: None,
            values: [[0.0; 4]; 4],
            switches: Vec::new(),
            refused: None,
        }
    }
}

/// Whether texture parameter `param` of the chain at `path` is sampled by the drawn permutation: `Some(false)` when
/// neither its value at or above the permutation's holder nor its base default is in the permutation's texture list,
/// `Some(true)` when one is, `None` when the list was not read or the chain names no such parameter.
pub fn sampled(chain: &ChainMaster, material: &crate::scene::SceneMaterial, param: &str) -> Option<bool> {
    if chain.textures.is_empty() || !matches!(chain.source, PermutationSource::Instance(_) | PermutationSource::Base) {
        return None;
    }
    let mut seen = false;
    for t in &material.textures {
        let Some(name) = &t.parameter else { continue };
        if !name.eq_ignore_ascii_case(param) {
            continue;
        }
        if t.depth >= chain.holder_depth || t.from == crate::scene::TextureSource::Expression {
            seen = true;
            if chain.textures.iter().any(|x| *x == t.path) {
                return Some(true);
            }
        }
    }
    seen.then_some(false)
}

/// The nearest texture of parameter `param` in `material`'s chain.
fn nearest_texture(material: &crate::scene::SceneMaterial, param: &str) -> Option<String> {
    let mut best: Option<(u32, &str)> = None;
    for t in &material.textures {
        if t.parameter.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(param)) && best.is_none_or(|(d, _)| t.depth < d) {
            best = Some((t.depth, t.path.as_str()));
        }
    }
    best.map(|(_, p)| p.to_string())
}

/// Channel weights of a component mask (1 per set channel).
fn channel_weights(mask: [bool; 4]) -> [f32; 4] {
    mask.map(|b| f32::from(u8::from(b)))
}

impl SlotMaster {
    /// The rule of the slot at `path` drawing diffuse `diffuse` (its best candidate), from `library`.
    pub fn of(path: &str, material: &crate::scene::SceneMaterial, library: &MaterialLibrary, diffuse: Option<&str>) -> SlotMaster {
        let mut out = SlotMaster::default();
        let Some(chain) = library.masters.materials.get(path) else { return out };
        out.master = chain.base.clone();
        // The diffuse's coordinate scale: the lookups on texture coordinate 0 whose texture index is the diffuse's
        // place in the permutation list, when they agree.
        if let Some(d) = diffuse {
            let places: Vec<usize> = chain.textures.iter().enumerate().filter(|(_, t)| *t == d).map(|(i, _)| i).collect();
            let scales: Vec<[f32; 2]> = chain
                .lookups
                .iter()
                .filter(|l| l.texcoord == 0 && usize::try_from(l.texture).is_ok_and(|i| places.contains(&i)))
                .map(|l| [l.u_scale, l.v_scale])
                .collect();
            if let Some(first) = scales.first()
                && scales.iter().all(|s| s == first)
                && first.iter().all(|v| v.is_finite() && *v > 0.0)
            {
                out.uv_scale = *first;
            }
        }
        let params = library.params.materials.get(path);
        let info = library.materials.get(path);
        let switch = |name: &str| params.and_then(|p| p.switch(name));
        let vector = |name: &str| params.and_then(|p| p.vector(name));
        let scalar = |name: &str| info.and_then(|i| i.scalar(name));
        let mask_of = |name: &str| -> Option<[bool; 4]> {
            chain.masks.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, m)| *m).or_else(|| {
                let base = chain.base.as_deref().and_then(|b| library.masters.bases.get(b))?;
                base.expressions
                    .iter()
                    .find(|e| e.parameter.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(name)))
                    .and_then(|e| e.mask_default)
            })
        };
        // Snow on top: the switch on and both its textures sampled by the drawn permutation.
        if let Some(on) = switch(SNOW_SWITCH) {
            out.switches.push((SNOW_SWITCH.to_string(), on));
            if on {
                let snow = (sampled(chain, material, SNOW_TEXTURE), sampled(chain, material, SNOW_NOISE));
                let textures = (nearest_texture(material, SNOW_TEXTURE), nearest_texture(material, SNOW_NOISE));
                let channel = mask_of(SNOW_NOISE_CHANNEL);
                match (snow, textures, channel) {
                    ((Some(true), Some(true)), (Some(layer), Some(noise)), Some(channel)) if channel.iter().any(|b| *b) => {
                        let colour = vector(SNOW_COLOUR).unwrap_or([1.0; 4]);
                        let amount = vector(SNOW_AMOUNT).unwrap_or([1.0; 4]);
                        let modulation = vector(SNOW_NOISE_MOD).unwrap_or([1.0, 0.0, 0.0, 0.0]);
                        let uv = scalar(SNOW_UV).unwrap_or(1.0);
                        let noise_uv = scalar(SNOW_NOISE_UV).unwrap_or(1.0);
                        out.rule = Rule::Snow;
                        out.layer = Some(layer);
                        out.mask = Some(noise);
                        out.values = [
                            [uv, uv, noise_uv, noise_uv],
                            [colour[0], colour[1], colour[2], amount[2]],
                            [modulation[0], modulation[1], 0.0, 0.0],
                            channel_weights(channel),
                        ];
                        return out;
                    }
                    ((s, n), _, c) => {
                        out.refused = Some(format!(
                            "snow switch on, but snow sampled {s:?}, noise sampled {n:?}, noise channel {c:?}"
                        ));
                    }
                }
            }
        }
        // Mask colour: a base whose surviving switch takes a component mask parameter on its A input, with the two
        // colour vectors, and a sole cooked texture in the permutation list that is neither the diffuse nor a
        // parameter's.
        let Some(base) = chain.base.as_deref().and_then(|b| library.masters.bases.get(b)) else { return out };
        let mask_switch = base.expressions.iter().find_map(|e| {
            let a = e.inputs.iter().find(|(n, _)| n == "A").map(|(_, g)| g)?;
            (e.class == "MaterialExpressionStaticSwitchParameter" && a.class == "MaterialExpressionStaticComponentMaskParameter")
                .then(|| (e.parameter.clone(), a.parameter.clone()))
        });
        let (Some((Some(switch_name), Some(mask_name))), Some(base_colour), Some(mask_colour)) =
            (mask_switch, vector(MASK_BASE_COLOUR), vector(MASK_COLOUR))
        else {
            return out;
        };
        let named: BTreeSet<&str> = material.textures.iter().filter(|t| t.parameter.is_some()).map(|t| t.path.as_str()).collect();
        let others: Vec<(usize, &String)> = chain
            .textures
            .iter()
            .enumerate()
            .filter(|(_, t)| t.as_str() != UNRESOLVED && Some(t.as_str()) != diffuse && !named.contains(t.as_str()))
            .collect();
        let value = switch(&switch_name);
        if let Some(v) = value {
            out.switches.push((switch_name.to_lowercase(), v));
        }
        let channel = mask_of(&mask_name);
        match (others.as_slice(), value, channel) {
            ([(place, texture)], Some(on), Some(channel)) if channel.iter().any(|b| *b) => {
                let scale = chain
                    .lookups
                    .iter()
                    .find(|l| l.texcoord == 0 && usize::try_from(l.texture) == Ok(*place))
                    .map_or([1.0, 1.0], |l| [l.u_scale, l.v_scale]);
                out.rule = Rule::MaskColour;
                out.mask = Some((*texture).clone());
                out.values = [
                    [0.0, 0.0, scale[0], scale[1]],
                    [base_colour[0], base_colour[1], base_colour[2], f32::from(u8::from(!on))],
                    [mask_colour[0], mask_colour[1], mask_colour[2], 0.0],
                    channel_weights(channel),
                ];
            }
            (o, v, c) => {
                out.refused = Some(format!("mask colour: {} candidate masks, switch {v:?}, channel {c:?}", o.len()));
            }
        }
        out
    }
}

/// Writes `slot`'s masters uniform (the defaults where `None`): `master` (mode, diffuse U and V scale, 0), then the
/// rule's four `vec4`s. `layer` and `mask` say whether bindings 9 and 10 hold the rule's textures; a rule missing one
/// is drawn generic.
pub fn set_uniform(params: &mut [u8], slot: Option<&SlotMaster>, layer: bool, mask: bool) {
    let default = SlotMaster::default();
    let s = slot.unwrap_or(&default);
    let complete = match s.rule {
        Rule::Generic => true,
        Rule::Snow => layer && mask,
        Rule::MaskColour => mask,
    };
    let mode = if complete { s.rule.mode() } else { 0.0 };
    let mut v = vec![mode, s.uv_scale[0], s.uv_scale[1], 0.0];
    for row in &s.values {
        v.extend_from_slice(row);
    }
    if let Some(bytes) = params.get_mut(MASTER_OFFSET..MASTER_OFFSET + MASTER_BYTES) {
        for (chunk, x) in bytes.chunks_exact_mut(4).zip(v) {
            chunk.copy_from_slice(&x.to_le_bytes());
        }
    }
}

/// The permutation gate on normal maps: a slot's normal texture whose every normal-channel parameter is not sampled
/// by the drawn permutation ([`sampled`]) is not drawn; for a cooked-list normal, one not in an instance permutation's
/// list. Returns how many slots lost their normal map, and how many of those drew a texture that is not a stub.
pub fn gate_normals(
    scene: &Scene,
    library: Option<&MaterialLibrary>,
    slots: &[crate::draw::MaterialSlot],
    normals: &mut crate::material::normal::PlanNormals,
) -> (usize, usize) {
    use crate::draw::{Channel, channel_for_parameter};
    use crate::material::normal::NormalSource;
    let Some(library) = library else { return (0, 0) };
    let (mut dropped, mut real) = (0, 0);
    for (slot, normal) in slots.iter().zip(normals.slots.iter_mut()) {
        let (Some(chain), Some(material)) = (library.masters.materials.get(slot.path.as_str()), scene.materials.get(slot.path.as_str()))
        else {
            continue;
        };
        if chain.textures.is_empty() {
            continue;
        }
        // Whether the texture at `path` is not sampled: every parameter naming it (for the channel `keep`) unsampled.
        let unsampled = |path: &str, keep: &dyn Fn(&str) -> bool| -> bool {
            let names: BTreeSet<String> = material
                .textures
                .iter()
                .filter(|t| t.path == path)
                .filter_map(|t| t.parameter.clone())
                .filter(|n| keep(n))
                .map(|n| n.to_lowercase())
                .collect();
            !names.is_empty() && names.iter().all(|n| sampled(chain, material, n) == Some(false))
        };
        let had = !matches!(normal.source, NormalSource::None);
        // Whether what was drawn was a real texture (not a `Common_Textures.Stub`).
        let was_real = match &normal.source {
            NormalSource::Named => normal.candidates.iter().any(|c| !c.stub),
            NormalSource::Unnamed(p) | NormalSource::Cooked(p) => !crate::draw::is_stub(p),
            NormalSource::None => false,
        };
        match normal.source.clone() {
            NormalSource::Named => {
                normal.candidates.retain(|c| !unsampled(&c.path, &|n| channel_for_parameter(n) == Some(Channel::Normal)));
                if normal.candidates.is_empty() {
                    normal.source = NormalSource::None;
                }
            }
            NormalSource::Unnamed(path) => {
                if unsampled(&path, &|n| crate::material::is_unnamed_sample(n)) {
                    normal.source = NormalSource::None;
                }
            }
            NormalSource::Cooked(path) => {
                if matches!(chain.source, PermutationSource::Instance(_)) && !chain.textures.contains(&path) {
                    normal.source = NormalSource::None;
                }
            }
            NormalSource::None => {}
        }
        let gone = had && matches!(normal.source, NormalSource::None);
        dropped += usize::from(gone);
        real += usize::from(gone && was_real);
    }
    (dropped, real)
}

/// The plan's rule census: slots per master with the rule applied or generic, and the switches honoured.
pub fn plan_census(plan: &DrawPlan) -> Vec<String> {
    let mut per: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut switches: BTreeMap<String, usize> = BTreeMap::new();
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut scaled = 0;
    for slot in &plan.slots {
        let m = &slot.master;
        let key = m.master.clone().unwrap_or_else(|| "<no master>".into());
        *per.entry(key).or_default().entry(format!("{:?}", m.rule)).or_default() += 1;
        for (s, v) in &m.switches {
            *switches.entry(format!("{s} {}", if *v { "on" } else { "off" })).or_default() += 1;
        }
        if let Some(r) = &m.refused {
            *refused.entry(r.clone()).or_default() += 1;
        }
        scaled += usize::from(m.uv_scale != [1.0, 1.0]);
    }
    let mut lines = Vec::new();
    let count = |r: Rule| plan.slots.iter().filter(|s| s.master.rule == r).count();
    lines.push(format!(
        "masters rules: {} slots: snow {}, mask colour {}, generic {}; diffuse UV scaled by lookups {scaled}; normal maps dropped by the permutation gate {} ({} of them not stubs)",
        plan.slots.len(),
        count(Rule::Snow),
        count(Rule::MaskColour),
        count(Rule::Generic),
        plan.stats.masters_normal_gated.0,
        plan.stats.masters_normal_gated.1
    ));
    let mut ranked: Vec<_> = per.into_iter().collect();
    ranked.sort_by(|a, b| b.1.values().sum::<usize>().cmp(&a.1.values().sum::<usize>()).then(a.0.cmp(&b.0)));
    for (m, rules) in ranked.iter().take(16) {
        lines.push(format!("masters rules {m}: {rules:?}"));
    }
    for (s, n) in &switches {
        lines.push(format!("masters switch honoured: {s}: {n} slots"));
    }
    for (r, n) in &refused {
        lines.push(format!("masters rule refused ({n}): {r}"));
    }
    lines
}

/// WGSL: the masters' rule, applied to the tinted diffuse before vertex paint (`render.rs` `fs_main`).
pub const SHADER: &str = r#"
// Lane V1-MASTERS: the per-master rule (crate::material::masters). mode 1 snow on top, 2 mask colour; else as is.
fn master_rule(rgb: vec3<f32>, layer: vec4<f32>, mask: vec4<f32>, up: f32) -> vec3<f32> {
    let mode = material.master.x;
    let weights = material.master_chan;
    let channels = max(weights.x + weights.y + weights.z + weights.w, 1.0);
    let m = dot(mask, weights) / channels;
    if (mode > 0.5 && mode < 1.5) {
        // UNVERIFIED host choice: the snow's weight from how much the surface faces up, times the snow amount's z,
        // times the noise, through the noise modulation's scale and offset.
        let t = max(up, 0.0) * material.master_b.w * m;
        let w = clamp(t * material.master_c.x + material.master_c.y, 0.0, 1.0);
        return mix(rgb, layer.rgb * material.master_b.rgb, w);
    }
    if (mode > 1.5 && mode < 2.5) {
        // UNVERIFIED (names): base colour where the mask is 0, mask colour where it is 1, times the diffuse.
        let k = select(m, 1.0 - m, material.master_b.w > 0.5);
        return rgb * mix(material.master_b.rgb, material.master_c.rgb, k);
    }
    return rgb;
}

// The diffuse's texture coordinate scale (1 where unset).
fn master_uv(uv: vec2<f32>) -> vec2<f32> {
    let s = material.master.yz;
    return uv * select(vec2<f32>(1.0), s, s.x > 0.0 && s.y > 0.0);
}
"#;

#[cfg(test)]
mod tests;
