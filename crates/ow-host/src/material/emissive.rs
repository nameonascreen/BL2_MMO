//! Owner: lane V1-EMISSIVE (BL2_MMO fork, visual parity plan). Emissive light: which materials glow, with what
//! texture and colour, and the shader term that adds it after lighting (`render.rs` `fs_main`).
//!
//! AI-assisted (Claude Code). Written from the wgpu 30 API, the project's own package readers and its recovered
//! static-parameter layout (`tools/material_static_parameters.py`), not from any listing. Decision:
//! `docs/decisions/2026-12/2026-12-06-*-v1-emissive-*`.
//!
//! **What the packages show** ([`EmissiveInput`], read from the base `Material`'s own tag stream):
//! - A base with no `EmissiveColor` tag has an unconnected input with the class default (black): no emissive.
//! - A tag whose `Expression` names a surviving parameter expression is read through it: a
//!   `MaterialExpressionVectorParameter` feeds the input directly ([`EmissiveSource::Vector`], the chain's value of
//!   that parameter); a `MaterialExpressionStaticSwitchParameter` feeds it through two inputs that are both stripped
//!   ([`Skip::SwitchInputsStripped`]).
//! - A tag whose `Expression` is an explicit null object (`Object(0)`) is read as **connected to a stripped
//!   expression**, not as unconnected: the surviving static switches' own `A`/`B` inputs carry the same explicit null,
//!   and a switch is only ever authored with inputs, so the cooker writes that null where it removed a
//!   non-parameter expression. A structural reading, UNVERIFIED. The input's constant then says nothing.
//! - A tag with no `Expression` field at all is an unconnected input; its `Constant` (if any) would be the emissive
//!   ([`EmissiveSource::Constant`], bytes through [`crate::lighting::linear_color`] as the diffuse constant is).
//!
//! **Stripped inputs** ([`emissive_source`]) take their source from the chain's named parameters:
//! - The texture: the chain's texture parameters that map to the emissive channel by `tools/prepare_level.py`'s
//!   `CHANNELS` and `ALIASES` (`p_emissive`, `emissive`, `emissive_gp`, `emissiveopacityinput`), picked by the tool's
//!   channel loop ([`crate::draw::pick_from`]). A `Common_Textures.Stub.*` texture is not drawn
//!   ([`Skip::StubTexture`]): the masters bind a white stub by default, so a stub with the switch on would light the
//!   whole surface, which the stripped graph may not do.
//! - The gate: a static switch named in [`EMISSIVE_SWITCHES`] (`sw_Emissive`) must resolve true ([`StaticSet`]: the
//!   nearest instance with a static permutation resource gives the value when it overrides the parameter, else the
//!   base expression's `DefaultValue`). The masters default it off, and the stub default above is consistent with
//!   that.
//! - The channel: a `MaterialExpressionStaticComponentMaskParameter` whose name contains "emissive" (resolved the same
//!   way) selects one channel of the texture (drawn grey times the colour) or R, G and B (drawn as is); no such
//!   parameter draws the texture's RGB.
//! - The colour and strength: the vector parameters named in [`EMISSIVE_COLOURS`] (RGB) and the scalars named in
//!   [`EMISSIVE_SCALARS`], each the chain's value (nearest instance, else the base's default), multiplied in. These
//!   name lists are readings of parameter names, **UNVERIFIED** as the graphs' wiring (stripped).
//! - The cooked-list rule ([`EmissiveSource::CookedTexture`]), lane V1-NORMAL's rule 3 for emissive: when the chain
//!   names no emissive texture, no emissive colour and no `sw_Emissive`, the base's cooked texture list's sole
//!   `Texture2D` whose name ends `_Emis` or `_Emissive` ([`EMISSIVE_SUFFIXES`]) is drawn RGB with colour 1. On
//!   Sanctuary these are plain `Material`s (signs, lamps) whose sample expressions were all stripped. **UNVERIFIED**
//!   that the stripped graph wires that texture to `EmissiveColor`, and with what colour or channel; `_Mask`/`_Msk`
//!   textures are not taken (they also serve as opacity or blend masks).
//! - Otherwise with no texture the material is skipped ([`Skip::NoTexture`] when a colour parameter exists, else
//!   [`Skip::NoNamedSource`]): a uniform glow over the surface is not what the names show.
//!
//! **Not emissive here:** unlit materials (their colour is already their whole output, drawn by the colour path), the
//! sky dome, and colour/luminosity (HLS) masters: Sanctuary's HLS master serializes no `EmissiveColor`, so its
//! luminosity atlas feeds the base colour, not emission (the reading lane V0-GREY's note left open).
//!
//! **Drawing.** The texture is uploaded in its own package's colour space (lane V0-COLOUR's rule, `crate::colour`,
//! counted); the term `texture x colour` is added to the lit colour in `fs_main` after the light maps and the sun, so
//! light maps and shadows do not dim it. UE3's tone mapping and bloom are not reproduced: values above 1 clip. The
//! terrain pass (`fs_terrain`) binds no emissive (terrain layer materials name none on Sanctuary), and pawns draw
//! through the skin shader, whose materials name no emissive source on Sanctuary (the census counts them); neither
//! is mirrored.
//!
//! Status: UNVERIFIED as the game's look ("the host drew this").

use std::collections::BTreeMap;

use ow_assets::texture::TextureAsset;
use ow_core::{ObjectPath, OrderedMap};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;
use ow_package::package::Package;
use ow_package::props::{self, NoArrayTypes, PropEntry, PropValue};

use crate::draw::{Channel, DiffuseCandidate, MaterialSlot, channel_candidates, pick_from};
use crate::material::{MaterialInfo, MaterialLibrary};
use crate::scene::{self, Scene, SceneMaterial};

/// Static switches that turn the stripped emissive branch on (folded names).
pub const EMISSIVE_SWITCHES: &[&str] = &["sw_emissive"];
/// Vector parameters read as the emissive colour (folded names; UNVERIFIED readings of names).
pub const EMISSIVE_COLOURS: &[&str] = &["p_emissivescale", "emissivecolor", "emissive_color"];
/// Scalar parameters read as the emissive strength (folded names; UNVERIFIED readings of names).
pub const EMISSIVE_SCALARS: &[&str] = &["p_emissivebrightness", "p_emissive", "emissive_mult"];
/// Texture name endings the cooked-list rule takes as an emissive map (an optional `_<digits>` after them).
pub const EMISSIVE_SUFFIXES: &[&str] = &["_emis", "_emissive"];
/// How many parents a chain may have (as `crate::material`).
const MAX_CHAIN: usize = 32;

/// What the base material's `EmissiveColor` input holds (module documentation).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum EmissiveInput {
    /// No base material, or the base could not be read.
    #[default]
    Unread,
    /// The base serializes no `EmissiveColor` tag.
    Absent,
    /// A tag with no `Expression` field: its `Constant` bytes (R, G, B), when serialized.
    Unconnected(Option<[u8; 3]>),
    /// A tag whose `Expression` is an explicit null: connected to a stripped expression.
    Stripped,
    /// A tag whose `Expression` is a surviving expression: its class (`Package.Class`) and `ParameterName`.
    Connected { class: String, parameter: Option<String> },
}

impl EmissiveInput {
    pub fn label(&self) -> &'static str {
        match self {
            EmissiveInput::Unread => "base unread",
            EmissiveInput::Absent => "no EmissiveColor tag",
            EmissiveInput::Unconnected(_) => "unconnected",
            EmissiveInput::Stripped => "connected to a stripped expression",
            EmissiveInput::Connected { .. } => "connected to a parameter expression",
        }
    }
}

/// One static switch or component mask entry of a static parameter set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticEntry {
    pub name: String,
    /// A switch's value in `[0]`; a mask's R, G, B, A.
    pub value: [bool; 4],
    pub overrides: bool,
}

/// A cooked `MaterialInstanceConstant`'s static parameter set (switches and component masks; normal and terrain
/// layer entries are read for the size oracle and dropped).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StaticSet {
    pub switches: Vec<StaticEntry>,
    pub masks: Vec<StaticEntry>,
}

/// A little-endian cursor that refuses to read past its bytes (`tools/material_static_parameters.py` `Cursor`).
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len());
        let Some(end) = end else {
            return Err(format!("truncated at {} (+{n} of {})", self.pos, self.data.len()));
        };
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }
    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// A count whose records (each `record` bytes) fit in what is left, at most 4096.
    fn count(&mut self, record: usize) -> Result<usize, String> {
        let at = self.pos;
        let v = self.i32()?;
        let n = usize::try_from(v).ok().filter(|&n| n <= 4096 && n * record <= self.data.len() - self.pos);
        n.ok_or_else(|| format!("implausible count {v} at {at}"))
    }
    fn boolean(&mut self) -> Result<bool, String> {
        let at = self.pos;
        match self.i32()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(format!("non-boolean {v} at {at}")),
        }
    }
    fn name(&mut self, names: &[String]) -> Result<String, String> {
        let at = self.pos;
        let (index, number) = (self.i32()?, self.i32()?);
        let base = usize::try_from(index).ok().and_then(|i| names.get(i)).filter(|_| number >= 0);
        let base = base.ok_or_else(|| format!("bad name ({index}, {number}) at {at}"))?;
        Ok(if number > 0 { format!("{base}_{}", number - 1) } else { base.clone() })
    }
}

/// Decodes a cooked MIC's tail after its tags when it has a static permutation resource: the compiled resource's
/// prefix (two empty arrays, a word, a GUID, a word, the texture references, six flag words, the lookups of 16 bytes,
/// a trailing word), then the static parameter set (base GUID; switches of 32 bytes; component masks of 44; normals
/// of 29; terrain layers of 32). The layout is `tools/material_static_parameters.py`'s, recovered from `Startup.upk`
/// (631 of 631 MICs consume their bytes exactly); refused here too unless the bytes are consumed exactly.
pub fn static_parameters(tail: &[u8], names: &[String]) -> Result<StaticSet, String> {
    let mut c = Cursor { data: tail, pos: 0 };
    if c.count(4)? != 0 {
        return Err("compile error strings present; not decoded".into());
    }
    if c.count(8)? != 0 {
        return Err("texture dependency entries present; not decoded".into());
    }
    c.take(4 + 16 + 4)?;
    let textures = c.count(4)?;
    c.take(textures * 4 + 6 * 4)?;
    let lookups = c.count(16)?;
    c.take(lookups * 16 + 4)?;
    c.take(16)?;
    let mut set = StaticSet::default();
    for _ in 0..c.count(32)? {
        let name = c.name(names)?;
        let value = c.boolean()?;
        let overrides = c.boolean()?;
        c.take(16)?;
        set.switches.push(StaticEntry { name, value: [value, false, false, false], overrides });
    }
    for _ in 0..c.count(44)? {
        let name = c.name(names)?;
        let value = [c.boolean()?, c.boolean()?, c.boolean()?, c.boolean()?];
        let overrides = c.boolean()?;
        c.take(16)?;
        set.masks.push(StaticEntry { name, value, overrides });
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
    if c.pos != tail.len() {
        return Err(format!("{} bytes left over", tail.len() - c.pos));
    }
    Ok(set)
}

/// What the packages say about one material's emissive (module documentation).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EmissiveMaterial {
    pub input: EmissiveInput,
    /// The chain's vector parameters, nearest level winning a name, then the base's defaults: name and RGBA.
    pub vectors: Vec<(String, [f32; 4])>,
    /// Static switches and component masks resolved over the chain (name, value).
    pub switches: Vec<(String, bool)>,
    pub masks: Vec<(String, [bool; 4])>,
    /// Whether the nearest static permutation set in the chain was decoded (`None`: the chain has none).
    pub static_set: Option<Result<(), String>>,
}

/// Every scene material's [`EmissiveMaterial`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EmissiveInputs {
    pub materials: OrderedMap<String, EmissiveMaterial>,
}

fn own_tags(package: &Package, index: i32) -> Option<Vec<PropEntry>> {
    props::read_tagged(package, index, PropertyPrefix::Ordinary.bytes(), &NoArrayTypes).ok().map(|t| t.entries)
}

fn class_of(package: &Package, index: i32) -> String {
    match package.object(index).map(|e| e.class) {
        Ok(0) => String::from("Core.Class"),
        Ok(c) if c < 0 => package.path_of(c).unwrap_or_default(),
        Ok(c) => format!("{}.{}", package.name, package.path_of(c).unwrap_or_default()),
        Err(_) => String::new(),
    }
}

fn name_of(space: &ObjectSpace, o: ObjRef, property: &str) -> Option<String> {
    match scene::read(space, o, property) {
        Ok(Some(Value::Name(n))) => scene::parameter_name(&space.names.text(*n)),
        _ => None,
    }
}

fn colour_of(space: &ObjectSpace, v: &Value) -> Option<[f32; 4]> {
    let mut c = [0f32; 4];
    for (slot, f) in c.iter_mut().zip(["R", "G", "B", "A"]) {
        *slot = match scene::struct_field(space, v, f)? {
            Value::Float(x) => *x,
            _ => return None,
        };
    }
    Some(c)
}

fn bool_of(space: &ObjectSpace, o: ObjRef, property: &str) -> bool {
    matches!(scene::read(space, o, property), Ok(Some(Value::Bool(true))))
}

impl EmissiveInputs {
    /// Reads every material of `library` through `defs` and `space` (the store the scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, library: &MaterialLibrary) -> EmissiveInputs {
        let mut out = EmissiveInputs::default();
        for (path, info) in library.materials.iter() {
            out.materials.insert(path.clone(), read_material(defs, space, path, info));
        }
        out
    }
}

fn read_material(defs: &mut DefStore, space: &mut ObjectSpace, path: &str, info: &MaterialInfo) -> EmissiveMaterial {
    let mut m = EmissiveMaterial::default();
    let Ok(object) = ObjectPath::parse(path) else { return m };
    let Ok(mut cursor) = defs.find(space, &object) else { return m };
    let mut set: Option<StaticSet> = None;
    for _ in 0..MAX_CHAIN {
        let Some(o) = cursor else { break };
        if defs.ensure_loaded(space, o).is_err() {
            break;
        }
        let is_base = info.base.as_deref().is_some_and(|b| {
            matches!(space.heap.get(o).map(|h| h.origin), Ok(Origin::Export { package, index })
                if scene::full_path(defs.packages().get(package), index).ok().as_deref() == Some(b))
        });
        if is_base {
            base_material(defs, space, o, &mut m, set.as_ref());
            break;
        }
        if let Ok(Some(Value::Array(items))) = scene::read(space, o, "VectorParameterValues") {
            for item in items.iter() {
                let name = match scene::struct_field(space, item, "ParameterName") {
                    Some(Value::Name(n)) => space.names.text(*n).to_string(),
                    _ => continue,
                };
                let Some(c) = scene::struct_field(space, item, "ParameterValue").and_then(|v| colour_of(space, v)) else {
                    continue;
                };
                if !m.vectors.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                    m.vectors.push((name, c));
                }
            }
        }
        if m.static_set.is_none() && bool_of(space, o, "bHasStaticPermutationResource") {
            let decoded = match defs.raw_tail(o) {
                Some(tail) => static_parameters(&tail.data.data[tail.range.clone()], &tail.data.names),
                None => Err("no untagged tail".to_string()),
            };
            m.static_set = Some(decoded.as_ref().map(|_| ()).map_err(Clone::clone));
            set = decoded.ok();
        }
        cursor = scene::read_object(space, o, "Parent").ok().flatten();
    }
    m
}

/// The base's input, its vector defaults, and its static parameters resolved against `set`.
fn base_material(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    base: ObjRef,
    m: &mut EmissiveMaterial,
    set: Option<&StaticSet>,
) {
    m.input = base_input(defs, space, base);
    for e in scene::read_objects(space, base, "Expressions").unwrap_or_default().into_iter().flatten() {
        if defs.ensure_loaded(space, e).is_err() {
            continue;
        }
        let Some(name) = name_of(space, e, "ParameterName") else { continue };
        let class = space.heap.get(e).map(|h| h.class).ok();
        let class = class.and_then(|c| space.classes.get_layout(c).map(|l| l.path().as_str().to_string()));
        let class = class.unwrap_or_default();
        let folded = name.to_lowercase();
        let from_set = |list: &[StaticEntry]| {
            list.iter().find(|s| s.overrides && s.name.eq_ignore_ascii_case(&name)).map(|s| s.value)
        };
        match class.rsplit('.').next().unwrap_or("") {
            "MaterialExpressionVectorParameter" => {
                if let Ok(Some(v)) = scene::read(space, e, "DefaultValue")
                    && let Some(c) = colour_of(space, v)
                    && !m.vectors.iter().any(|(n, _)| n.to_lowercase() == folded)
                {
                    m.vectors.push((name, c));
                }
            }
            "MaterialExpressionStaticSwitchParameter" => {
                let value = set
                    .and_then(|s| from_set(&s.switches))
                    .map_or_else(|| bool_of(space, e, "DefaultValue"), |v| v[0]);
                m.switches.push((name, value));
            }
            "MaterialExpressionStaticComponentMaskParameter" => {
                let value = set.and_then(|s| from_set(&s.masks)).unwrap_or_else(|| {
                    ["DefaultR", "DefaultG", "DefaultB", "DefaultA"].map(|p| bool_of(space, e, p))
                });
                m.masks.push((name, value));
            }
            _ => {}
        }
    }
}

fn base_input(defs: &DefStore, space: &ObjectSpace, base: ObjRef) -> EmissiveInput {
    let (package, index) = match space.heap.get(base).map(|h| h.origin) {
        Ok(Origin::Export { package, index }) => (package, index),
        _ => return EmissiveInput::Unread,
    };
    let pkg = defs.packages().get(package);
    let Some(tags) = own_tags(pkg, index) else { return EmissiveInput::Unread };
    let Some(entry) = tags.iter().find(|e| e.name == "EmissiveColor") else { return EmissiveInput::Absent };
    let PropValue::Struct { fields, .. } = &entry.value else { return EmissiveInput::Unread };
    input_of(fields, &|r| {
        let parameter = (r > 0)
            .then(|| own_tags(pkg, r))
            .flatten()
            .and_then(|t| t.into_iter().find(|e| e.name == "ParameterName"))
            .and_then(|e| match e.value {
                PropValue::Name(n) => scene::parameter_name(&n),
                _ => None,
            });
        (class_of(pkg, r), parameter)
    })
}

/// The input of an `EmissiveColor` struct's fields; `expression` gives a nonzero reference's class and parameter name.
pub fn input_of(fields: &[PropEntry], expression: &dyn Fn(i32) -> (String, Option<String>)) -> EmissiveInput {
    match fields.iter().find(|f| f.name == "Expression").map(|f| &f.value) {
        Some(PropValue::Object(0)) => EmissiveInput::Stripped,
        Some(PropValue::Object(r)) => {
            let (class, parameter) = expression(*r);
            EmissiveInput::Connected { class, parameter }
        }
        Some(_) => EmissiveInput::Unread,
        None => {
            let constant = fields.iter().find(|f| f.name == "Constant").and_then(|f| match &f.value {
                PropValue::Struct { fields: c, .. } => {
                    let ch = |n: &str| {
                        c.iter().find(|x| x.name == n).and_then(|x| match x.value {
                            PropValue::Byte(b) => Some(b),
                            _ => None,
                        })
                    };
                    Some([ch("R")?, ch("G")?, ch("B")?])
                }
                _ => None,
            });
            EmissiveInput::Unconnected(constant)
        }
    }
}

/// Which channels of the emissive texture are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    /// R, G and B as they are.
    Rgb,
    /// One channel (0 R .. 3 A), drawn grey.
    One(usize),
}

/// Why a material with an emissive input is not drawn with one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    Unlit,
    Sky,
    SwitchInputsStripped,
    UnknownExpression,
    SwitchOff,
    StubTexture,
    NoTexture,
    NoNamedSource,
    ZeroStrength,
    MaskChannels,
}

impl Skip {
    pub fn label(self) -> &'static str {
        match self {
            Skip::Unlit => "skipped: unlit (its colour is its output)",
            Skip::Sky => "skipped: sky dome",
            Skip::SwitchInputsStripped => "skipped: static switch whose inputs are stripped",
            Skip::UnknownExpression => "skipped: expression class with no rule",
            Skip::SwitchOff => "skipped: sw_Emissive off",
            Skip::StubTexture => "skipped: emissive texture is a stub",
            Skip::NoTexture => "skipped: emissive colour parameter but no texture",
            Skip::NoNamedSource => "skipped: stripped input, no named emissive parameter",
            Skip::ZeroStrength => "skipped: colour or strength zero",
            Skip::MaskChannels => "skipped: component mask of two channels or none",
        }
    }
}

/// A material's emissive source (module documentation).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum EmissiveSource {
    /// No emissive: the base has no `EmissiveColor` tag, or an unconnected one with a black or no constant.
    #[default]
    None,
    /// An unconnected input's constant, linear.
    Constant([f32; 3]),
    /// A vector parameter feeding the input directly: its name and the chain's value (RGB).
    Vector(String, [f32; 3]),
    /// A named texture, its channels and the colour multiplied in.
    Texture { candidates: Vec<DiffuseCandidate>, channels: Channels, colour: [f32; 3] },
    /// With no emissive name in the chain, the base's sole cooked `Texture2D` named as an emissive map
    /// ([`EMISSIVE_SUFFIXES`]), drawn RGB with colour 1 (UNVERIFIED wiring).
    CookedTexture(Vec<DiffuseCandidate>),
    Skipped(Skip),
}

impl EmissiveSource {
    pub fn label(&self) -> &'static str {
        match self {
            EmissiveSource::None => "none",
            EmissiveSource::Constant(_) => "unconnected constant",
            EmissiveSource::Vector(..) => "vector parameter on EmissiveColor",
            EmissiveSource::Texture { .. } => "named emissive texture",
            EmissiveSource::CookedTexture(_) => "sole cooked _Emis texture",
            EmissiveSource::Skipped(s) => s.label(),
        }
    }

    /// Whether this source draws.
    pub fn draws(&self) -> bool {
        matches!(
            self,
            EmissiveSource::Constant(_)
                | EmissiveSource::Vector(..)
                | EmissiveSource::Texture { .. }
                | EmissiveSource::CookedTexture(_)
        )
    }

    /// A texture source's candidates (empty for any other source).
    pub fn candidates(&self) -> &[DiffuseCandidate] {
        match self {
            EmissiveSource::Texture { candidates, .. } | EmissiveSource::CookedTexture(candidates) => candidates,
            _ => &[],
        }
    }
}

fn find<'a, T>(list: &'a [(String, T)], names: &[&str]) -> Option<&'a T> {
    names.iter().find_map(|n| list.iter().find(|(k, _)| k.to_lowercase() == *n).map(|(_, v)| v))
}

/// The emissive source of `material` (module documentation), from its library `info` and emissive evidence `ev`,
/// with no texture classes known (so the cooked-list rule never applies).
pub fn emissive_source(material: &SceneMaterial, info: &MaterialInfo, ev: &EmissiveMaterial) -> EmissiveSource {
    emissive_source_with(material, info, ev, &|_| None)
}

/// [`emissive_source`], `class_of` giving a texture's class path for the cooked-list rule.
pub fn emissive_source_with(
    material: &SceneMaterial,
    info: &MaterialInfo,
    ev: &EmissiveMaterial,
    class_of: &dyn Fn(&str) -> Option<String>,
) -> EmissiveSource {
    if info.sky.is_some() {
        return EmissiveSource::Skipped(Skip::Sky);
    }
    match &ev.input {
        EmissiveInput::Unread | EmissiveInput::Absent | EmissiveInput::Unconnected(None) => EmissiveSource::None,
        EmissiveInput::Unconnected(Some(c)) if *c == [0, 0, 0] => EmissiveSource::None,
        _ if info.unlit() => EmissiveSource::Skipped(Skip::Unlit),
        EmissiveInput::Unconnected(Some(c)) => EmissiveSource::Constant(crate::lighting::linear_color(*c)),
        EmissiveInput::Connected { class, parameter } => match (class.rsplit('.').next(), parameter) {
            (Some("MaterialExpressionVectorParameter"), Some(name)) => {
                let folded = name.to_lowercase();
                match ev.vectors.iter().find(|(n, _)| n.to_lowercase() == folded) {
                    Some((_, c)) if c[..3].iter().any(|v| *v > 0.0) => {
                        EmissiveSource::Vector(name.clone(), [c[0], c[1], c[2]])
                    }
                    _ => EmissiveSource::Skipped(Skip::ZeroStrength),
                }
            }
            (Some("MaterialExpressionStaticSwitchParameter"), _) => {
                EmissiveSource::Skipped(Skip::SwitchInputsStripped)
            }
            _ => EmissiveSource::Skipped(Skip::UnknownExpression),
        },
        EmissiveInput::Stripped => stripped_source(material, info, ev, class_of),
    }
}

/// Whether `path` names an emissive map by the cooked-list rule.
pub fn is_emissive_name(path: &str) -> bool {
    crate::material::ends_with_suffix(path, EMISSIVE_SUFFIXES)
}

fn stripped_source(
    material: &SceneMaterial,
    info: &MaterialInfo,
    ev: &EmissiveMaterial,
    class_of: &dyn Fn(&str) -> Option<String>,
) -> EmissiveSource {
    let candidates = channel_candidates(material, Channel::Emissive);
    let vector = find(&ev.vectors, EMISSIVE_COLOURS);
    let switch_off = find(&ev.switches, EMISSIVE_SWITCHES) == Some(&false);
    if candidates.is_empty() {
        // The cooked-list rule: no emissive name anywhere in the chain (no colour parameter, no switch either way)
        // and exactly one cooked `Texture2D` named as an emissive map.
        if vector.is_none() && find(&ev.switches, EMISSIVE_SWITCHES).is_none() {
            let mut named: Vec<&str> = info
                .cooked_textures
                .iter()
                .map(String::as_str)
                .filter(|t| class_of(t).as_deref() == Some("Engine.Texture2D") && is_emissive_name(t))
                .collect();
            named.sort_unstable();
            named.dedup();
            if let [only] = named.as_slice() {
                let stub = only.to_lowercase().contains("common_textures.stub.");
                if !stub {
                    let c = DiffuseCandidate { path: (*only).to_string(), priority: 0, stub };
                    return EmissiveSource::CookedTexture(vec![c]);
                }
            }
        }
        return EmissiveSource::Skipped(if vector.is_some() { Skip::NoTexture } else { Skip::NoNamedSource });
    }
    if switch_off {
        return EmissiveSource::Skipped(Skip::SwitchOff);
    }
    if pick_from(&candidates, &|_| true).is_none_or(|c| c.stub) {
        return EmissiveSource::Skipped(Skip::StubTexture);
    }
    let candidates: Vec<DiffuseCandidate> = candidates.into_iter().filter(|c| !c.stub).collect();
    let mask = ev.masks.iter().find(|(n, _)| n.to_lowercase().contains("emissive")).map(|(_, v)| *v);
    let channels = match mask {
        None => Channels::Rgb,
        Some(v) if v[0] && v[1] && v[2] => Channels::Rgb,
        Some(v) if v.iter().filter(|b| **b).count() == 1 => Channels::One(v.iter().position(|b| *b).unwrap_or(0)),
        Some(_) => return EmissiveSource::Skipped(Skip::MaskChannels),
    };
    let mut colour = vector.map_or([1.0; 3], |c| [c[0], c[1], c[2]]);
    for name in EMISSIVE_SCALARS {
        if let Some(s) = info.scalar(name) {
            colour = colour.map(|c| c * s);
        }
    }
    if !colour.iter().any(|c| *c > 0.0) {
        return EmissiveSource::Skipped(Skip::ZeroStrength);
    }
    EmissiveSource::Texture { candidates, channels, colour }
}

/// One slot's emissive, aligned with `DrawPlan::slots`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlotEmissive {
    pub source: EmissiveSource,
}

/// Lane V1-EMISSIVE's part of the draw plan: each slot's emissive, and the slots counted by source label.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanEmissive {
    pub slots: Vec<SlotEmissive>,
    pub sources: BTreeMap<&'static str, usize>,
}

impl PlanEmissive {
    /// Each slot's source, read with `library` (none without one).
    pub fn build(scene: &Scene, library: Option<&MaterialLibrary>, slots: &[MaterialSlot]) -> PlanEmissive {
        let mut out = PlanEmissive::default();
        for slot in slots {
            let source = slot_source(scene, library, &slot.path);
            *out.sources.entry(source.label()).or_default() += 1;
            out.slots.push(SlotEmissive { source });
        }
        out
    }
}

/// The emissive source of material `path` of `scene` read with `library`.
pub fn slot_source(scene: &Scene, library: Option<&MaterialLibrary>, path: &str) -> EmissiveSource {
    let (Some(material), Some(library)) = (scene.materials.get(path), library) else {
        return EmissiveSource::None;
    };
    let class_of = |t: &str| library.texture(scene, t).map(|t| t.class);
    match (library.materials.get(path), library.emissive.materials.get(path)) {
        (Some(info), Some(ev)) => emissive_source_with(material, info, ev, &class_of),
        _ => EmissiveSource::None,
    }
}

/// The shader's two emissive `vec4`s for a source: (colour RGB, mode) and the channel weights. Mode 0 none, 1 texture
/// RGB, 2 one texture channel (`dot(texel, weights)`), 3 constant colour. `textured` false: the texture did not
/// decode, so a texture source draws nothing.
pub fn uniform(source: &EmissiveSource, textured: bool) -> [f32; 8] {
    match source {
        EmissiveSource::Constant(c) | EmissiveSource::Vector(_, c) => [c[0], c[1], c[2], 3.0, 0.0, 0.0, 0.0, 0.0],
        EmissiveSource::CookedTexture(_) if textured => [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        EmissiveSource::Texture { channels, colour: c, .. } if textured => match channels {
            Channels::Rgb => [c[0], c[1], c[2], 1.0, 0.0, 0.0, 0.0, 0.0],
            Channels::One(i) => {
                let mut v = [c[0], c[1], c[2], 2.0, 0.0, 0.0, 0.0, 0.0];
                v[4 + (*i).min(3)] = 1.0;
                v
            }
        },
        _ => [0.0; 8],
    }
}

/// Where the emissive `vec4`s start in the material uniform: after colour, params, sky, flags and the wind (lane
/// V2-FOLIAGE). Lane V1-PARAMS adds its own fields in parallel; the integration lane places them.
// Merged after V1-PARAMS: the emissive vec4s follow the parameters' tint.
pub const EMISSIVE_OFFSET: usize = crate::material::params::TINT_OFFSET + crate::material::params::TINT_BYTES;
/// Bytes the emissive adds to the material uniform.
pub const EMISSIVE_BYTES: usize = 32;

/// Writes the emissive `vec4`s into a material uniform's bytes.
pub fn set_uniform(params: &mut [u8], values: [f32; 8]) {
    if let Some(bytes) = params.get_mut(EMISSIVE_OFFSET..EMISSIVE_OFFSET + EMISSIVE_BYTES) {
        for (chunk, v) in bytes.chunks_exact_mut(4).zip(values) {
            chunk.copy_from_slice(&v.to_le_bytes());
        }
    }
}

/// What the upload counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmissiveUpload {
    /// Slots drawn with an emissive texture, with a constant colour, and textured slots none of whose candidates
    /// decoded.
    pub textured: usize,
    pub constant: usize,
    pub undecoded: usize,
    /// Emissive textures uploaded: in all, sRGB, linear, from a lower mip.
    pub textures: usize,
    pub srgb: usize,
    pub linear: usize,
    pub lower_mip: usize,
}

impl std::fmt::Display for EmissiveUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} slots textured, {} constant, {} with no candidate decoding; {} textures ({} sRGB, {} linear, {} lower \
             mip)",
            self.textured, self.constant, self.undecoded, self.textures, self.srgb, self.linear, self.lower_mip
        )
    }
}

/// The uploaded emissive textures, by slot.
pub struct EmissiveMaps {
    /// By slot: the texture view, `None` for a slot with no emissive texture.
    pub views: Vec<Option<wgpu::TextureView>>,
    /// The texture a slot with none binds (black, never read: its mode is 0 or 3).
    pub black: wgpu::TextureView,
    /// By slot: the uniform values ([`uniform`]).
    pub values: Vec<[f32; 8]>,
    pub upload: EmissiveUpload,
}

impl EmissiveMaps {
    /// Decodes each slot's emissive texture (the best candidate that decodes) through `textures` and uploads it with
    /// `upload_levels` (given whether its package says sRGB).
    pub fn new(
        plan: &crate::draw::DrawPlan,
        textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
        upload_levels: &mut dyn FnMut(&TextureAsset, bool) -> Option<wgpu::TextureView>,
        black: wgpu::TextureView,
    ) -> EmissiveMaps {
        let mut upload = EmissiveUpload::default();
        let mut cache: BTreeMap<String, Option<wgpu::TextureView>> = BTreeMap::new();
        let mut views = Vec::with_capacity(plan.slots.len());
        let mut values = Vec::with_capacity(plan.slots.len());
        for index in 0..plan.slots.len() {
            let source = plan.emissive.slots.get(index).map(|s| &s.source).unwrap_or(&EmissiveSource::None);
            let candidates = source.candidates();
            if candidates.is_empty() {
                upload.constant += usize::from(source.draws());
                views.push(None);
                values.push(uniform(source, false));
                continue;
            }
            let mut failed: Vec<String> = Vec::new();
            let chosen = loop {
                let Some(pick) = pick_from(candidates, &|p| !failed.iter().any(|f| f == p)) else { break None };
                let path = pick.path.clone();
                let entry = cache.entry(path.clone()).or_insert_with(|| {
                    let t = textures(&path).ok()?;
                    let srgb = crate::colour::space_of(&t).is_srgb();
                    let view = upload_levels(&t, srgb)?;
                    upload.textures += 1;
                    if srgb {
                        upload.srgb += 1;
                    } else {
                        upload.linear += 1;
                    }
                    upload.lower_mip += usize::from(!t.has_top_mip());
                    Some(view)
                });
                match entry {
                    Some(v) => break Some(v.clone()),
                    None => failed.push(path),
                }
            };
            upload.textured += usize::from(chosen.is_some());
            upload.undecoded += usize::from(chosen.is_none());
            values.push(uniform(source, chosen.is_some()));
            views.push(chosen);
        }
        EmissiveMaps { views, black, values, upload }
    }

    /// The emissive view and uniform values of slot `slot`.
    pub fn slot(&self, slot: usize) -> (&wgpu::TextureView, [f32; 8]) {
        let view = self.views.get(slot).and_then(Option::as_ref).unwrap_or(&self.black);
        (view, self.values.get(slot).copied().unwrap_or([0.0; 8]))
    }
}

/// The scene shader's emissive term (appended to `render.rs`'s shader; module documentation).
pub const SHADER: &str = r#"
// Lane V1-EMISSIVE: the emissive term added after lighting (crate::material::emissive). `e` is (colour, mode), `w` the
// channel weights of mode 2.
fn emissive_term(texel: vec4<f32>, e: vec4<f32>, w: vec4<f32>) -> vec3<f32> {
    if (e.w > 2.5) {
        return e.rgb;
    }
    if (e.w > 1.5) {
        return vec3<f32>(dot(texel, w)) * e.rgb;
    }
    if (e.w > 0.5) {
        return texel.rgb * e.rgb;
    }
    return vec3<f32>(0.0, 0.0, 0.0);
}
"#;

/// The emissive census of a loaded map (`ow-host --texture-census`): every library material by input and by source,
/// the plan's slots by source, and one line per material that draws (its texture as decoded, channels and colour) or
/// is skipped for a reason other than its switch being off or its being unlit.
pub fn census_report(
    map: &str,
    scene: &Scene,
    library: &MaterialLibrary,
    plan: &crate::draw::DrawPlan,
    decode: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let mut inputs: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut sources: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut sets: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows = Vec::new();
    for (path, ev) in library.emissive.materials.iter() {
        *inputs.entry(ev.input.label()).or_default() += 1;
        let key = match &ev.static_set {
            None => "no static permutation in the chain".to_string(),
            Some(Ok(())) => "static parameter set decoded exactly".to_string(),
            Some(Err(e)) => format!("static parameter set refused: {e}"),
        };
        *sets.entry(key).or_default() += 1;
        let source = slot_source(scene, Some(library), path);
        *sources.entry(source.label()).or_default() += 1;
        // Listed: what draws, and skips other than the two that are counted only (switch off, unlit).
        if !matches!(
            source,
            EmissiveSource::None | EmissiveSource::Skipped(Skip::SwitchOff | Skip::Unlit)
        ) {
            rows.push((path.clone(), source));
        }
    }
    let join = |m: &BTreeMap<&str, usize>| m.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ");
    let _ = writeln!(out, "emissive census {map}: {} materials", library.emissive.materials.len());
    let _ = writeln!(out, "  EmissiveColor input: {}", join(&inputs));
    for (k, v) in &sets {
        let _ = writeln!(out, "  {v:>5}  {k}");
    }
    let _ = writeln!(out, "  materials by source: {}", join(&sources));
    let _ = writeln!(out, "  plan slots by source: {}", join(&plan.emissive.sources));
    for (path, source) in rows {
        let detail = match &source {
            EmissiveSource::Texture { candidates, channels, colour } => {
                let pick = pick_from(candidates, &|_| true).map(|c| c.path.clone()).unwrap_or_default();
                let decoded = match decode(&pick) {
                    Ok(t) => format!(
                        "{} {}x{} {}",
                        t.format.name(),
                        t.mips.first().map_or(0, |m| m.width),
                        t.mips.first().map_or(0, |m| m.height),
                        if crate::colour::space_of(&t).is_srgb() { "sRGB" } else { "linear" }
                    ),
                    Err(e) => format!("failed: {e}"),
                };
                format!("{pick} [{decoded}] {channels:?} x {colour:?}")
            }
            EmissiveSource::Constant(c) => format!("{c:?}"),
            EmissiveSource::Vector(n, c) => format!("{n} {c:?}"),
            EmissiveSource::CookedTexture(c) => {
                let pick = c.first().map(|c| c.path.clone()).unwrap_or_default();
                match decode(&pick) {
                    Ok(t) => format!(
                        "{pick} [{} {}x{} {}]",
                        t.format.name(),
                        t.mips.first().map_or(0, |m| m.width),
                        t.mips.first().map_or(0, |m| m.height),
                        if crate::colour::space_of(&t).is_srgb() { "sRGB" } else { "linear" }
                    ),
                    Err(e) => format!("{pick} [failed: {e}]"),
                }
            }
            // The cooked list, to show why no rule applied.
            EmissiveSource::Skipped(Skip::NoNamedSource) => {
                let cooked = library.materials.get(path.as_str()).map(|i| i.cooked_textures.len()).unwrap_or(0);
                format!("({cooked} cooked textures)")
            }
            _ => String::new(),
        };
        let _ = writeln!(out, "    {path}: {} {detail}", source.label());
    }
    out
}

#[cfg(test)]
mod tests;
