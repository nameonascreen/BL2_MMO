//! Owner: lane V5-CHAIN (BL2_MMO fork, visual parity plan). The post-process framework: the game's gameplay chain
//! and the levels' post-process settings read from the packages, the settings blended for the camera each frame, and
//! the host's ordered chain of passes on an offscreen HDR target that the other post lanes plug into.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, from public UE3 behaviour
//! (named below, UNVERIFIED for BL2) and from the wgpu 30 API; not from any listing or shader dump. Decision:
//! `docs/decisions/2026-12/2026-12-06-*-post-process-chain-and-volumes*`.
//!
//! **What is read** ([`PostInputs::read`], through the definition store, class defaults applied):
//! - The chain [`outline::CHAIN`]'s `Effects` in order ([`ChainEffect`]): each entry's class, object path,
//!   `bShowInGame`, `SceneDPG` and every property its class declares below `Engine.PostProcessEffect`.
//! - The persistent level's `Engine.WorldInfo` (or subclass) and its `DefaultPostProcessSettings`; each level's
//!   WorldInfo is counted.
//! - Every `Engine.PostProcessVolume` (or subclass) actor of every loaded level ([`PostVolume`]): `Settings`,
//!   `Priority`, `bEnabled`, and where the class declares them `bUnbound`, `BlendInTime`, `BlendOutTime`; its
//!   `BrushComponent`'s convex hulls (`ow_assets::collision::read_brush_aggregate`, the reader the streaming and
//!   trigger volumes use), placed by the actor's `PrePivot`, `DrawScale`, `DrawScale3D`, `Rotation` and `Location`
//!   (public UE3 brush transform; UNVERIFIED for BL2, and the census counts the volumes it is not the identity for).
//! - The settings struct is read generically, field by field as its layout declares it ([`Settings`]): no field
//!   name is assumed to exist. The census prints what the packages declare.
//!
//! **The blending** ([`Blend`], public UE3 behaviour, UNVERIFIED for BL2: no bl-sdk live read and no REA decode were
//! available to this lane):
//! 1. The volume in effect is the highest-`Priority` enabled volume that contains the camera (or is unbound, where
//!    the class declares `bUnbound`); ties go to the earlier volume in level and export order. With none, the
//!    WorldInfo's `DefaultPostProcessSettings`. A volume's `Settings` replace the defaults whole, as UE3's
//!    `WorldInfo::GetPostProcessSettings` does. The `bOverride_*` flags (42 in the installed struct, mixed true and
//!    false in the WorldInfo defaults) decide per field whether an effect that takes the world settings
//!    (`bUseWorldSettings`) draws the resolved value or its own property ([`effective`]); UNVERIFIED.
//! 2. When the volume in effect changes, a blend starts. Each frame every float (and float inside a struct: colours,
//!    vectors) moves toward the target by UE3's `CalcBlendFactor(duration, elapsed, dt)`: 1 when
//!    `duration <= elapsed + dt`, else `dt / (duration - elapsed)`. The duration of a field `Cat_X` is the target's
//!    `Cat_InterpolationDuration` where the struct declares one; otherwise the entered volume's `BlendInTime` (or
//!    the left one's `BlendOutTime` when returning to the defaults) where the class declares those; otherwise 0.
//!    Bools, bytes and references take the target's value at once.
//! 3. The clock is the renderer's (`SceneRenderer::set_time` / `advance_time`). A clock that goes back, the first
//!    frame, and a capture view's first frame (its clock restarts at 0) snap to the target, so captures are
//!    deterministic and show the settled settings of their position.
//!
//! **The passes** ([`PostChain`]): the scene draws into [`SCENE_FORMAT`] (linear, half float, values above 1 kept),
//! the chain's entries run in the packages' order, each at its stage ([`Stage`], from its `SceneDPG`): the edge
//! detection (lane V5-OUTLINE's [`OutlinePass`], the one ported entry) before translucency, as its
//! `SDPG_WorldPreAlphaPostProcess` says; the others after the scene. An entry with no port passes the image through
//! untouched and is labelled `not ported`; a post lane installs its pass in its slot ([`PostChain::install`];
//! several passes may share a slot, run in [`PassOrder`]: the Uber slot holds bloom, then the grade). The
//! last pass ([`OUTPUT_SHADER`]) writes the swapchain or capture target through lane V0-COLOUR's output transform
//! (`crate::colour::shader_prelude`: sRGB encode in the shader on a plain target, by the hardware on an sRGB one).
//! First-person arms and the overlay are drawn after it, onto the output target, as before.
//!
//! **For the post lanes**: the settings in effect are [`PostChain::settings`] (every field of the struct by name,
//! [`Settings::float`], [`Settings::floats`] and the rest), with typed views of what the Uber entry draws with:
//! [`PostChain::scene_colour`] ([`SceneColour`], colour grading) and [`PostChain::bloom`] ([`BloomSettings`]). A
//! lane's pass implements [`PostPass`] and goes in its entry's slot with [`PostChain::install`] (the renderer's chain
//! is `SceneRenderer::post`); it reads the HDR image and writes the next one, the chain alternating two targets.

use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::{ClassId, ObjRef, PropAddr};
use ow_object::layout::PropKind;
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;

use crate::frame::Mat4;
use crate::post::outline::{self, OutlineInputs, OutlinePass};
use crate::scene::{Scene, read, read_objects};
use crate::streaming::{Hull, hull_planes};

/// The scene target's format: linear half floats, blendable and filterable on every wgpu backend, so values above 1
/// survive until the output pass (bloom and tone mapping need them).
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The base class of the chain's entries.
pub const EFFECT_BASE: &str = "Engine.PostProcessEffect";
/// The level's settings holder.
pub const WORLD_INFO_CLASS: &str = "Engine.WorldInfo";
/// The volume class.
pub const VOLUME_CLASS: &str = "Engine.PostProcessVolume";
/// The WorldInfo's settings property.
pub const WORLD_SETTINGS: &str = "DefaultPostProcessSettings";
/// The volume's settings property.
pub const VOLUME_SETTINGS: &str = "Settings";
/// The settings fields the per-view census line prints when the struct declares them (names from the census of the
/// installed packages; one absent is skipped).
pub const KEY_FIELDS: &[&str] = &[
    "bEnableBloom",
    "Bloom_Scale",
    "Bloom_Threshold",
    "bEnableDOF",
    "DOF_FocusDistance",
    "bEnableMotionBlur",
    "MotionBlur_Amount",
    "bEnableSceneEffect",
    "Scene_Desaturation",
    "Scene_HighLights",
    "Scene_MidTones",
    "Scene_Shadows",
    "Scene_Colorize",
    "Scene_TonemapperScale",
    "bAllowAmbientOcclusion",
];

// ---------------------------------------------------------------------------------------------- settings values

/// One settings value, as the struct layout declares it.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    Bool(bool),
    Int(i32),
    Float(f32),
    /// A byte and, for an enum, its value name.
    Byte(u8, Option<String>),
    /// A name, string or object reference (an object's full path, `None` for null).
    Text(String),
    /// A struct (colours, vectors, nested settings), field by field.
    Struct(Settings),
    /// Anything else (arrays, delegates), described.
    Other(String),
}

impl Field {
    fn show(&self) -> String {
        match self {
            Field::Bool(b) => b.to_string(),
            Field::Int(i) => i.to_string(),
            Field::Float(f) => format!("{f}"),
            Field::Byte(b, Some(n)) => format!("{n}({b})"),
            Field::Byte(b, None) => b.to_string(),
            Field::Text(t) | Field::Other(t) => t.clone(),
            Field::Struct(s) => {
                let parts: Vec<String> = s.fields.iter().map(|(n, f)| format!("{n}={}", f.show())).collect();
                format!("({})", parts.join(","))
            }
        }
    }

    /// `self` moved toward `to` by `t` (0..=1): floats linearly, structs field by field, everything else takes `to`.
    pub fn lerp(&self, to: &Field, t: f32) -> Field {
        match (self, to) {
            (Field::Float(a), Field::Float(b)) => Field::Float(if t >= 1.0 { *b } else { a + (b - a) * t }),
            (Field::Struct(a), Field::Struct(b)) => Field::Struct(a.lerp(b, &|_| t)),
            _ => to.clone(),
        }
    }
}

/// A post-process settings struct, its fields in declaration order (inherited first).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub fields: Vec<(String, Field)>,
}

impl Settings {
    /// Field `name` (ASCII case ignored, as UnrealScript names are).
    pub fn get(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, f)| f)
    }

    pub fn float(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            Field::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            Field::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// An enum field's value name.
    pub fn enum_name(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Field::Byte(_, Some(n)) => Some(n),
            _ => None,
        }
    }

    /// A reference or name field's text.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Field::Text(t) => Some(t),
            _ => None,
        }
    }

    /// A struct field's floats by the names given (`["R", "G", "B", "A"]`, `["X", "Y", "Z"]`): `None` unless every
    /// one is a float.
    pub fn floats<const N: usize>(&self, name: &str, parts: [&str; N]) -> Option<[f32; N]> {
        let Field::Struct(s) = self.get(name)? else { return None };
        let mut out = [0.0; N];
        for (slot, part) in out.iter_mut().zip(parts) {
            *slot = s.float(part)?;
        }
        Some(out)
    }

    /// `self` moved toward `to`, each field by the factor `factor` gives for its name; a field only one side has
    /// takes `to`'s list.
    pub fn lerp(&self, to: &Settings, factor: &dyn Fn(&str) -> f32) -> Settings {
        Settings {
            fields: to
                .fields
                .iter()
                .map(|(name, target)| {
                    let blended = match self.get(name) {
                        Some(from) => from.lerp(target, factor(name)),
                        None => target.clone(),
                    };
                    (name.clone(), blended)
                })
                .collect(),
        }
    }

    /// `name=value` for each field of `names` the struct declares.
    pub fn show_fields(&self, names: &[&str]) -> String {
        let parts: Vec<String> = names
            .iter()
            .filter_map(|n| self.get(n).map(|f| format!("{n}={}", f.show())))
            .collect();
        parts.join(" ")
    }

    /// Every field as `name=value`.
    pub fn show_all(&self) -> String {
        let parts: Vec<String> = self.fields.iter().map(|(n, f)| format!("{n}={}", f.show())).collect();
        parts.join(" ")
    }

    /// The names of the fields whose value differs from `other`'s (or that `other` lacks).
    pub fn differing(&self, other: &Settings) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|(n, f)| other.get(n) != Some(f))
            .map(|(n, _)| n.as_str())
            .collect()
    }

    /// The duration field of `name`'s category: `Cat_InterpolationDuration` for `Cat_X`.
    pub fn category_duration(&self, name: &str) -> Option<f32> {
        let (cat, rest) = name.split_once('_')?;
        if rest.eq_ignore_ascii_case("InterpolationDuration") {
            return None;
        }
        self.float(&format!("{cat}_InterpolationDuration"))
    }
}

// ---------------------------------------------------------------------------------------------- reading

/// Lane V5-SCREENFX hook: a post-process settings struct value read field by field, as the chain reads the levels'
/// (for the overlays' `DestPostProcessOverlay`, `crate::post::screen`).
pub fn settings_of(defs: &DefStore, space: &ObjectSpace, v: &Value) -> Settings {
    Reader { defs, space }.settings(v)
}

/// Lane V5-SCREENFX hook: property `name` of `o` as a [`Field`] (enum bytes named, objects by path); `None` when the
/// class declares no such property.
pub fn field_of(defs: &DefStore, space: &ObjectSpace, o: ObjRef, name: &str) -> Option<Field> {
    Reader { defs, space }.prop(o, name)
}

/// Reads values out of the object space, naming objects through the store's packages.
struct Reader<'a> {
    defs: &'a DefStore,
    space: &'a ObjectSpace,
}

impl Reader<'_> {
    fn object_path(&self, o: ObjRef) -> String {
        match self.space.heap.get(o).map(|x| x.origin) {
            Ok(Origin::Export { package, index } | Origin::Resource { package, index }) => {
                let pkg = self.defs.packages().shared(package);
                crate::scene::full_path(&pkg, index).unwrap_or_else(|_| format!("export {index}"))
            }
            Ok(Origin::Default { class }) => format!("Default__{}", self.space.classes.layout(class).path()),
            _ => "a run-time object".into(),
        }
    }

    fn field(&self, kind: &PropKind, v: &Value) -> Field {
        let space = self.space;
        match (kind, v) {
            (_, Value::Bool(b)) => Field::Bool(*b),
            (_, Value::Int(i)) => Field::Int(*i),
            (_, Value::Float(f)) => Field::Float(*f),
            (PropKind::Byte { enum_ } | PropKind::ByteAttribute { enum_ }, Value::Byte(b)) => {
                let name = enum_
                    .and_then(|e| space.classes.enum_layout(e))
                    .and_then(|l| l.values().get(usize::from(*b)).map(|n| space.names.text(*n).into_owned()));
                Field::Byte(*b, name)
            }
            (_, Value::Byte(b)) => Field::Byte(*b, None),
            (_, Value::Name(n)) => Field::Text(space.names.text(*n).into_owned()),
            (_, Value::Str(s)) => Field::Text(s.to_string()),
            (_, Value::Object(None) | Value::Class(None) | Value::Interface(None)) => Field::Text("None".into()),
            (_, Value::Object(Some(o)) | Value::Interface(Some(o))) => Field::Text(self.object_path(*o)),
            (_, Value::Class(Some(c))) => Field::Text(space.classes.layout(*c).path().to_string()),
            (_, Value::Struct(_)) => Field::Struct(self.settings(v)),
            (_, Value::Array(items)) => Field::Other(format!("[{} items]", items.len())),
            (_, other) => Field::Other(other.kind_name().into()),
        }
    }

    /// A struct value's fields in declaration order; a static-array field gives `Name[i]` entries.
    fn settings(&self, v: &Value) -> Settings {
        let mut out = Settings::default();
        let Some(s) = v.as_struct() else { return out };
        let Some(layout) = self.space.classes.struct_layout(s.ty) else { return out };
        for (entry, decl) in layout.fields() {
            let name = self.space.names.text(decl.name).into_owned();
            let dim = u32::try_from(decl.array_dim.max(1)).unwrap_or(1);
            for k in 0..dim {
                let Some(value) = usize::try_from(entry + k).ok().and_then(|i| s.fields.get(i)) else { continue };
                let label = if dim > 1 { format!("{name}[{k}]") } else { name.clone() };
                out.fields.push((label, self.field(&decl.kind, value)));
            }
        }
        out
    }

    /// The struct defaults of the struct type of value `v` (`None` when it is not a struct).
    fn struct_defaults(&self, v: &Value) -> Option<Settings> {
        let s = v.as_struct()?;
        let d = self.space.classes.struct_defaults(s.ty).ok()?;
        Some(self.settings(&d))
    }

    /// Property `name` of `o` as a field; `None` when the class declares no such property.
    fn prop(&self, o: ObjRef, name: &str) -> Option<Field> {
        let class = self.space.heap.get(o).ok()?.class;
        let p = self.space.prop(class, name)?;
        let kind = self.space.classes.decl(p)?.kind.clone();
        let v = self.space.read(o, PropAddr::scalar(p)).ok()?;
        Some(self.field(&kind, v))
    }

    /// The properties of `o` declared in classes below `base` (not in `base` or above), in slot order.
    fn own_props(&self, o: ObjRef, base: ClassId) -> Vec<(String, Field)> {
        let Ok(class) = self.space.heap.get(o).map(|x| x.class) else { return Vec::new() };
        let Ok(props) = self.space.classes.props(class) else { return Vec::new() };
        let mut out = Vec::new();
        for (id, decl) in props {
            if id.declared_in == base || !self.space.classes.is_child_of(id.declared_in, base) {
                continue;
            }
            let name = self.space.names.text(decl.name).into_owned();
            let dim = u32::try_from(decl.array_dim.max(1)).unwrap_or(1);
            for k in 0..dim {
                let Ok(v) = self.space.read(o, PropAddr::element(id, k)) else { continue };
                let label = if dim > 1 { format!("{name}[{k}]") } else { name.clone() };
                out.push((label, self.field(&decl.kind, v)));
            }
        }
        out
    }
}

/// Where an entry runs ([`Stage::of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// After the opaque and masked scene, before translucency.
    BeforeTranslucency,
    /// Lane V5-DOF: after the world group (translucency included), before the first-person view model.
    AfterWorld,
    /// After the whole scene.
    AfterScene,
}

impl Stage {
    /// The stage of an entry whose `SceneDPG` is `dpg`: a pre-alpha group runs before translucency, any other group
    /// (and an unread one) after the scene. UNVERIFIED: the game's handling of each group is native and not read;
    /// a group past the world (`SDPG_Foreground`) would run after the first-person arms in UE3, which the host
    /// draws after the chain.
    pub fn of(dpg: Option<&str>) -> Stage {
        match dpg {
            Some(d) if d.to_ascii_lowercase().contains("prealpha") => Stage::BeforeTranslucency,
            // Lane V5-DOF: the world group itself (the ambient occlusion entry's), before the view model's group.
            Some(d) if d.eq_ignore_ascii_case("SDPG_World") => Stage::AfterWorld,
            _ => Stage::AfterScene,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Stage::BeforeTranslucency => "before translucency",
            Stage::AfterWorld => "after the world group, before the view model", // Lane V5-DOF
            Stage::AfterScene => "after the scene",
        }
    }
}

/// What an entry of the chain is, by class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    AmbientOcclusion,
    EdgeDetection,
    Fxaa,
    Uber,
    /// Any other `PostProcessEffect` class.
    Other,
}

impl EntryKind {
    /// By class path (the class itself; a subclass is matched by its own path's last part).
    pub fn of(class: &str) -> EntryKind {
        let short = class.rsplit('.').next().unwrap_or(class);
        match short {
            "AmbientOcclusionEffect" => EntryKind::AmbientOcclusion,
            "EdgeDetectionPostProcessEffect" => EntryKind::EdgeDetection,
            "FXAAEffect" => EntryKind::Fxaa,
            "UberPostProcessEffect" => EntryKind::Uber,
            _ => EntryKind::Other,
        }
    }
}

/// One entry of the chain's `Effects`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainEffect {
    pub class: String,
    pub kind: EntryKind,
    pub path: String,
    pub show_in_game: Option<bool>,
    pub scene_dpg: Option<String>,
    /// `bUseWorldSettings` (declared on `Engine.PostProcessEffect`).
    pub use_world_settings: Option<bool>,
    pub stage: Stage,
    /// Every property its class declares below `Engine.PostProcessEffect`, class defaults applied.
    pub values: Vec<(String, Field)>,
}

impl ChainEffect {
    /// The entries the chain held on 2026-12-06, used only when it was not read (the tests' plans): the order and
    /// stages, no values.
    pub fn recorded() -> Vec<ChainEffect> {
        [
            ("Engine.AmbientOcclusionEffect", None),
            ("Engine.EdgeDetectionPostProcessEffect", Some("SDPG_WorldPreAlphaPostProcess")),
            ("Engine.FXAAEffect", None),
            ("Engine.UberPostProcessEffect", None),
        ]
        .into_iter()
        .map(|(class, dpg)| ChainEffect {
            class: class.into(),
            kind: EntryKind::of(class),
            path: "recorded".into(),
            show_in_game: Some(true),
            scene_dpg: dpg.map(String::from),
            use_world_settings: None,
            stage: Stage::of(dpg),
            values: Vec::new(),
        })
        .collect()
    }
}

/// One post-process volume.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PostVolume {
    /// Level package name, then the actor's path.
    pub path: String,
    pub priority: f32,
    pub enabled: bool,
    /// `bUnbound`, where the class declares it.
    pub unbound: Option<bool>,
    pub blend_in: Option<f32>,
    pub blend_out: Option<f32>,
    pub settings: Settings,
    /// The settings fields that differ from the struct's defaults.
    pub set_fields: Vec<String>,
    pub hulls: Vec<Hull>,
    /// The brush transform is not the identity plus a translation (rotated, scaled or pre-pivoted).
    pub transformed: bool,
    /// Why the brush did not read, when it did not (the volume then contains nothing).
    pub unread: Option<String>,
}

impl PostVolume {
    /// Whether the volume applies at `p` (uu): unbound, or inside one of its hulls.
    pub fn contains(&self, p: [f64; 3]) -> bool {
        if self.unbound == Some(true) {
            return true;
        }
        self.hulls
            .iter()
            .any(|h| !h.is_empty() && h.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d <= 1e-6))
    }
}

/// Everything the chain reads from the packages for one map.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PostInputs {
    /// The chain's entries, or why they were not read (`None`: not read at all; the recorded order is used).
    pub chain: Option<Result<Vec<ChainEffect>, String>>,
    /// The persistent level's WorldInfo path and its default settings.
    pub world: Option<(String, Settings)>,
    /// WorldInfo actors per level (level name, count).
    pub world_infos: Vec<(String, usize)>,
    /// The settings struct's defaults (from the struct type of the world settings).
    pub struct_defaults: Option<Settings>,
    pub volumes: Vec<PostVolume>,
    /// Volumes per level (level name, count), every level listed.
    pub volumes_per_level: Vec<(String, usize)>,
    /// Whether the volume class declares `bUnbound`, `BlendInTime`, `BlendOutTime`.
    pub declares: [bool; 3],
    pub errors: Vec<String>,
    /// Lane V5-DOF hook: the game's `[SystemSettings]` switches for depth of field and ambient occlusion.
    pub system: crate::post::dof::SystemSettings,
}

impl PostInputs {
    /// Reads the chain, the WorldInfo defaults and the volumes of `scene`'s levels through `defs` and `space` (the
    /// store and space the scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) -> PostInputs {
        let mut out = PostInputs { chain: Some(read_chain(defs, space)), ..PostInputs::default() };
        let world_class = defs.class_id(space, WORLD_INFO_CLASS).ok();
        let volume_class = defs.class_id(space, VOLUME_CLASS).ok();
        if world_class.is_none() {
            out.errors.push(format!("{WORLD_INFO_CLASS} does not resolve"));
        }
        if volume_class.is_none() {
            out.errors.push(format!("{VOLUME_CLASS} does not resolve"));
        }
        if let Some(v) = volume_class {
            let declares = |name: &str| space.prop(v, name).is_some();
            out.declares = [declares("bUnbound"), declares("BlendInTime"), declares("BlendOutTime")];
        }
        // Class ids by class path, so each export's class is resolved once.
        let mut classes: DetMap<String, Option<ClassId>> = DetMap::new();
        for (level_index, level) in scene.levels.iter().enumerate() {
            let package = level.package;
            let count = defs.packages().get(package).exports.len();
            let (mut worlds, mut volumes) = (0usize, 0usize);
            for index in 1..=i32::try_from(count).unwrap_or(i32::MAX) {
                let class_path = {
                    let pkg = defs.packages().get(package);
                    let Ok(entry) = pkg.object(index) else { continue };
                    if entry.class == 0 {
                        continue;
                    }
                    pkg.path_of(entry.class).unwrap_or_default()
                };
                let class = match classes.get(&class_path) {
                    Some(c) => *c,
                    None => {
                        let c = defs.class_id(space, &class_path).ok();
                        classes.insert(class_path.clone(), c);
                        c
                    }
                };
                let Some(class) = class else { continue };
                let is = |base: Option<ClassId>| base.is_some_and(|b| space.classes.is_child_of(class, b));
                let (is_world, is_volume) = (is(world_class), is(volume_class));
                if !is_world && !is_volume {
                    continue;
                }
                let path = format!(
                    "{}.{}",
                    level.name,
                    defs.packages().get(package).path_of(index).unwrap_or_default()
                );
                let actor = match defs.load_export(space, package, index, PropertyPrefix::PlacedActor) {
                    Ok(a) => a,
                    Err(e) => {
                        out.errors.push(format!("{path}: {e}"));
                        continue;
                    }
                };
                if is_world {
                    worlds += 1;
                    if level_index == 0 && out.world.is_none() {
                        let r = Reader { defs, space };
                        match read(space, actor, WORLD_SETTINGS) {
                            Ok(Some(v)) => {
                                out.struct_defaults = r.struct_defaults(v);
                                out.world = Some((path.clone(), r.settings(v)));
                            }
                            Ok(None) => out.errors.push(format!("{path}: no {WORLD_SETTINGS}")),
                            Err(e) => out.errors.push(format!("{path}: {e}")),
                        }
                    }
                } else {
                    volumes += 1;
                    out.volumes.push(read_volume(defs, space, actor, path));
                }
            }
            out.world_infos.push((level.name.clone(), worlds));
            out.volumes_per_level.push((level.name.clone(), volumes));
        }
        if let Some(defaults) = &out.struct_defaults {
            for v in &mut out.volumes {
                v.set_fields = v.settings.differing(defaults).into_iter().map(String::from).collect();
            }
        }
        out
    }

    /// The chain's entries: as read, or the recorded order when not read.
    pub fn effects(&self) -> Vec<ChainEffect> {
        match &self.chain {
            Some(Ok(e)) => e.clone(),
            _ => ChainEffect::recorded(),
        }
    }

    /// The census, one line each (module documentation).
    pub fn census(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match &self.chain {
            None => lines.push("chain: not read, the recorded order is used".into()),
            Some(Err(e)) => lines.push(format!("chain: {} not read ({e}), the recorded order is used", outline::CHAIN)),
            Some(Ok(effects)) => {
                lines.push(format!("chain: {} holds {} effects", outline::CHAIN, effects.len()));
                for (i, e) in effects.iter().enumerate() {
                    let values: Vec<String> = e.values.iter().map(|(n, f)| format!("{n}={}", f.show())).collect();
                    lines.push(format!(
                        "chain effect {i}: {} ({}), bShowInGame {}, bUseWorldSettings {}, SceneDPG {}, runs {}, {}; {}",
                        e.class,
                        e.path,
                        e.show_in_game.map_or("unread".into(), |b| b.to_string()),
                        e.use_world_settings.map_or("unread".into(), |b| b.to_string()),
                        e.scene_dpg.as_deref().unwrap_or("unread"),
                        e.stage.label(),
                        match e.kind {
                            EntryKind::EdgeDetection => "ported (post::outline)",
                            // Lane V5-DOF: ambient occlusion and the Uber entry's depth of field.
                            EntryKind::AmbientOcclusion => "ported (post::dof, when the settings enable it)",
                            // Lanes V5-BLOOM and V5-GRADE: the parts ported; the slot lines say what is installed.
                            EntryKind::Uber => {
                                "depth of field (post::dof), bloom (post::bloom) and scene colour (post::grade, when read) ported, the rest passes through"
                            }
                            EntryKind::Fxaa => "ported (post::aa), drawn when the FXAA option is on", // Lane V5-AA
                            _ => "not ported, passes through",
                        },
                        values.join(" ")
                    ));
                }
            }
        }
        match &self.world {
            Some((path, s)) => {
                lines.push(format!("world defaults: {path}: {} fields", s.fields.len()));
                lines.push(format!("world defaults values: {}", s.show_all()));
                if let Some(d) = &self.struct_defaults {
                    lines.push(format!("world defaults differ from the struct defaults in: {}", s.differing(d).join(" ")));
                }
                let overrides = s.fields.iter().filter(|(n, _)| n.starts_with("bOverride_")).count();
                let durations: Vec<&str> = s
                    .fields
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .filter(|n| n.ends_with("_InterpolationDuration"))
                    .collect();
                lines.push(format!(
                    "settings struct: {overrides} bOverride_ flags; interpolation durations: {}",
                    if durations.is_empty() { "none".to_string() } else { durations.join(" ") }
                ));
            }
            None => lines.push("world defaults: not read".into()),
        }
        let worlds: Vec<String> = self.world_infos.iter().map(|(l, n)| format!("{l} {n}")).collect();
        lines.push(format!("world infos per level: {}", worlds.join(", ")));
        let [unbound, blend_in, blend_out] = self.declares;
        lines.push(format!(
            "volumes: {} in {} levels ({} levels with any); {VOLUME_CLASS} declares bUnbound {unbound}, BlendInTime {blend_in}, BlendOutTime {blend_out}",
            self.volumes.len(),
            self.volumes_per_level.len(),
            self.volumes_per_level.iter().filter(|(_, n)| *n > 0).count()
        ));
        let per: Vec<String> =
            self.volumes_per_level.iter().filter(|(_, n)| *n > 0).map(|(l, n)| format!("{l} {n}")).collect();
        if !per.is_empty() {
            lines.push(format!("volumes per level: {}", per.join(", ")));
        }
        for v in &self.volumes {
            lines.push(format!(
                "volume {}: Priority {}, bEnabled {}, bUnbound {}, BlendIn {}, BlendOut {}, {} hulls{}{}; {} fields set: {}",
                v.path,
                v.priority,
                v.enabled,
                v.unbound.map_or("undeclared".into(), |b| b.to_string()),
                v.blend_in.map_or("undeclared".into(), |b| b.to_string()),
                v.blend_out.map_or("undeclared".into(), |b| b.to_string()),
                v.hulls.len(),
                if v.transformed { ", transformed brush" } else { "" },
                v.unread.as_ref().map_or(String::new(), |u| format!(", unread: {u}")),
                v.set_fields.len(),
                v.settings.show_fields(&v.set_fields.iter().map(String::as_str).collect::<Vec<_>>())
            ));
        }
        for e in self.errors.iter().take(10) {
            lines.push(format!("not read: {e}"));
        }
        lines
    }
}

/// The chain's entries (module documentation).
fn read_chain(defs: &mut DefStore, space: &mut ObjectSpace) -> Result<Vec<ChainEffect>, String> {
    let base = defs.class_id(space, EFFECT_BASE).map_err(|e| e.to_string())?;
    let path = ObjectPath::parse(outline::CHAIN).map_err(|e| e.to_string())?;
    let chain = defs
        .find(space, &path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{} is not in the packages", outline::CHAIN))?;
    defs.ensure_loaded(space, chain).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for effect in read_objects(space, chain, "Effects")? {
        let Some(effect) = effect else {
            out.push(ChainEffect {
                class: "None".into(),
                kind: EntryKind::Other,
                path: "None".into(),
                show_in_game: None,
                scene_dpg: None,
                use_world_settings: None,
                stage: Stage::AfterScene,
                values: Vec::new(),
            });
            continue;
        };
        defs.ensure_loaded(space, effect).map_err(|e| e.to_string())?;
        let class = space.heap.get(effect).map_err(|e| e.to_string())?.class;
        let class_path = space.classes.layout(class).path().to_string();
        let r = Reader { defs, space };
        let show_in_game = match r.prop(effect, "bShowInGame") {
            Some(Field::Bool(b)) => Some(b),
            _ => None,
        };
        let scene_dpg = match r.prop(effect, "SceneDPG") {
            Some(Field::Byte(_, Some(n))) => Some(n),
            _ => None,
        };
        let use_world_settings = match r.prop(effect, "bUseWorldSettings") {
            Some(Field::Bool(b)) => Some(b),
            _ => None,
        };
        out.push(ChainEffect {
            use_world_settings,
            kind: EntryKind::of(&class_path),
            class: class_path,
            path: r.object_path(effect),
            show_in_game,
            stage: Stage::of(scene_dpg.as_deref()),
            scene_dpg,
            values: r.own_props(effect, base),
        });
    }
    Ok(out)
}

/// One volume actor (module documentation).
fn read_volume(defs: &DefStore, space: &ObjectSpace, actor: ObjRef, path: String) -> PostVolume {
    let r = Reader { defs, space };
    let float = |name: &str| match r.prop(actor, name) {
        Some(Field::Float(f)) => Some(f),
        _ => None,
    };
    let boolean = |name: &str| match r.prop(actor, name) {
        Some(Field::Bool(b)) => Some(b),
        _ => None,
    };
    let mut v = PostVolume {
        path,
        priority: float("Priority").unwrap_or(0.0),
        enabled: boolean("bEnabled").unwrap_or(true),
        unbound: boolean("bUnbound"),
        blend_in: float("BlendInTime"),
        blend_out: float("BlendOutTime"),
        ..PostVolume::default()
    };
    match read(space, actor, VOLUME_SETTINGS) {
        Ok(Some(s)) => v.settings = r.settings(s),
        Ok(None) => v.unread = Some(format!("no {VOLUME_SETTINGS}")),
        Err(e) => v.unread = Some(e),
    }
    let vec3 = |name: &str, parts: [&str; 3], default: [f64; 3]| match r.prop(actor, name) {
        Some(Field::Struct(s)) => {
            let mut out = default;
            for (slot, p) in out.iter_mut().zip(parts) {
                match s.get(p) {
                    Some(Field::Float(f)) => *slot = f64::from(*f),
                    Some(Field::Int(i)) => *slot = f64::from(*i),
                    _ => {}
                }
            }
            out
        }
        _ => default,
    };
    let location = vec3("Location", ["X", "Y", "Z"], [0.0; 3]);
    let pre_pivot = vec3("PrePivot", ["X", "Y", "Z"], [0.0; 3]);
    let rotation = vec3("Rotation", ["Pitch", "Yaw", "Roll"], [0.0; 3]);
    let scale3d = vec3("DrawScale3D", ["X", "Y", "Z"], [1.0; 3]);
    let scale = f64::from(float("DrawScale").unwrap_or(1.0));
    let scale3d = scale3d.map(|s| s * scale);
    v.transformed = pre_pivot != [0.0; 3] || rotation != [0.0; 3] || scale3d != [1.0; 3];
    let axes = ow_assets::placement::rotator_axes(ow_core::units::Rotator::new(
        rotation[0] as i32,
        rotation[1] as i32,
        rotation[2] as i32,
    ));
    let place = |p: &[f64; 3]| {
        // UE3's brush transform: minus the pre-pivot, scaled, rotated (rows: forward, right, up), then moved.
        let local = [(p[0] - pre_pivot[0]) * scale3d[0], (p[1] - pre_pivot[1]) * scale3d[1], (p[2] - pre_pivot[2]) * scale3d[2]];
        let mut out = location;
        for (k, o) in out.iter_mut().enumerate() {
            *o += local[0] * axes[0][k] + local[1] * axes[1][k] + local[2] * axes[2][k];
        }
        out
    };
    let brush = match read(space, actor, "BrushComponent") {
        Ok(Some(Value::Object(Some(b)))) => *b,
        _ => {
            v.unread = Some("no BrushComponent".into());
            return v;
        }
    };
    let Ok(Origin::Export { package, index } | Origin::Resource { package, index }) = space.heap.get(brush).map(|b| b.origin)
    else {
        v.unread = Some("the BrushComponent is no export".into());
        return v;
    };
    match ow_assets::collision::read_brush_aggregate(&defs.packages().shared(package), index) {
        Ok(body) => {
            for h in &body.hulls {
                let placed: Vec<[f64; 3]> = h.vertices.iter().map(place).collect();
                v.hulls.push(hull_planes(&placed, &h.triangles));
            }
            if v.hulls.iter().all(Vec::is_empty) {
                v.unread = Some("the brush has no hull".into());
            }
        }
        Err(e) => v.unread = Some(format!("the brush does not read ({e:?})")),
    }
    v
}

// ---------------------------------------------------------------------------------------------- blending

/// The settings in effect at the camera this frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resolved {
    pub settings: Settings,
    /// The volume in effect (index into [`PostInputs::volumes`]), `None` for the world defaults.
    pub volume: Option<usize>,
    /// Whether the blend toward it is complete.
    pub settled: bool,
}

/// UE3's `CalcBlendFactor`: the fraction of the remaining way to move this frame.
pub fn blend_factor(duration: f32, elapsed: f32, dt: f32) -> f32 {
    if duration <= elapsed + dt {
        1.0
    } else {
        (dt / (duration - elapsed)).clamp(0.0, 1.0)
    }
}

/// The volume in effect at `p`: the highest priority enabled volume containing it, the earlier one on a tie.
pub fn volume_at(volumes: &[PostVolume], p: [f64; 3]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, v) in volumes.iter().enumerate() {
        if !v.enabled || !v.contains(p) {
            continue;
        }
        if best.is_none_or(|b| v.priority > volumes[b].priority) {
            best = Some(i);
        }
    }
    best
}

/// The blend state across frames (module documentation, "The blending").
#[derive(Debug, Clone, Default)]
pub struct Blend {
    resolved: Option<Resolved>,
    /// The clock at the last update and at the start of the current blend.
    last: f64,
    start: f64,
    /// The volume left when the current blend started.
    left: Option<usize>,
}

impl Blend {
    /// The settings at `eye` (uu) at clock `time` (seconds).
    pub fn update(&mut self, inputs: &PostInputs, eye: [f64; 3], time: f64) -> &Resolved {
        let volume = volume_at(&inputs.volumes, eye);
        let target = match volume.and_then(|i| inputs.volumes.get(i)) {
            Some(v) => v.settings.clone(),
            None => inputs.world.as_ref().map(|(_, s)| s.clone()).unwrap_or_default(),
        };
        let snap = self.resolved.is_none() || !time.is_finite() || time < self.last;
        let previous = if snap { None } else { self.resolved.take() };
        let resolved = match previous {
            None => {
                self.start = time;
                self.left = None;
                Resolved { settings: target, volume, settled: true }
            }
            Some(current) => {
                if current.volume != volume {
                    self.start = self.last;
                    self.left = current.volume;
                }
                let dt = (time - self.last).max(0.0) as f32;
                let elapsed = (self.last - self.start).max(0.0) as f32;
                // The volume-level duration where the class declares one: the entered volume's blend in, or the
                // left volume's blend out when returning to the defaults.
                let volume_duration = match volume {
                    Some(i) => inputs.volumes.get(i).and_then(|v| v.blend_in),
                    None => self.left.and_then(|i| inputs.volumes.get(i)).and_then(|v| v.blend_out),
                };
                let factor = |name: &str| {
                    let duration = target.category_duration(name).or(volume_duration).unwrap_or(0.0);
                    blend_factor(duration, elapsed, dt)
                };
                let settings = current.settings.lerp(&target, &factor);
                let settled = settings == target;
                Resolved { settings, volume, settled }
            }
        };
        self.last = if time.is_finite() { time } else { 0.0 };
        self.resolved.insert(resolved)
    }

    pub fn resolved(&self) -> Option<&Resolved> {
        self.resolved.as_ref()
    }
}

// ---------------------------------------------------------------------------------------------- typed views

/// The floats of a struct field by part names; byte parts (a `Color`) are taken over 255. `None` unless every part
/// reads.
fn parts_of<const N: usize>(f: &Field, parts: [&str; N]) -> Option<[f32; N]> {
    let Field::Struct(s) = f else { return None };
    let mut out = [0.0; N];
    for (slot, p) in out.iter_mut().zip(parts) {
        *slot = match s.get(p)? {
            Field::Float(x) => *x,
            Field::Byte(b, _) => f32::from(*b) / 255.0,
            _ => return None,
        };
    }
    Some(out)
}

/// The value an effect draws with for settings field `field`: the resolved setting when the effect takes the world
/// settings (`bUseWorldSettings`, true when unread) and the settings' `bOverride_<field>` is set (or not declared);
/// otherwise the effect's own property `effect_prop`. This is UE3's documented use of the override flags for the
/// world settings, read from the names; UNVERIFIED for BL2 (the effects' proxies are native and not read).
pub fn effective(settings: &Settings, field: &str, effect: Option<&ChainEffect>, effect_prop: &str) -> Option<Field> {
    let own = effect.and_then(|e| e.values.iter().find(|(n, _)| n.eq_ignore_ascii_case(effect_prop)).map(|(_, f)| f.clone()));
    let world = effect.is_none_or(|e| e.use_world_settings != Some(false));
    let overridden = settings.bool(&format!("bOverride_{field}")).unwrap_or(true);
    match settings.get(field) {
        Some(f) if world && overridden => Some(f.clone()),
        _ => own.or_else(|| settings.get(field).cloned()),
    }
}

/// The scene colour values the Uber entry draws with (lane V5-GRADE's input). Vectors are `[X, Y, Z]` as the
/// packages store them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneColour {
    /// `bEnableSceneEffect` of the settings.
    pub enabled: bool,
    pub desaturation: f32,
    pub colorize: [f32; 3],
    pub highlights: [f32; 3],
    pub midtones: [f32; 3],
    pub shadows: [f32; 3],
    pub tonemapper_scale: f32,
}

/// The bloom values the Uber entry draws with (lane V5-BLOOM's input). The tint is a `Color`, bytes over 255, as
/// `[R, G, B, A]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloomSettings {
    pub enabled: bool,
    pub scale: f32,
    pub threshold: f32,
    pub tint: [f32; 4],
    pub screen_blend_threshold: f32,
}

/// Settings fields and the Uber entry's properties they pair with, by name (census of 2026-12-06; the pairing is a
/// reading of the names, UNVERIFIED).
pub const SCENE_PAIRS: [(&str, &str); 6] = [
    ("Scene_Desaturation", "SceneDesaturation"),
    ("Scene_Colorize", "SceneColorize"),
    ("Scene_HighLights", "SceneHighLights"),
    ("Scene_MidTones", "SceneMidTones"),
    ("Scene_Shadows", "SceneShadows"),
    ("Scene_TonemapperScale", "TonemapperScale"),
];
pub const BLOOM_PAIRS: [(&str, &str); 4] = [
    ("Bloom_Scale", "BloomScale"),
    ("Bloom_Threshold", "BloomThreshold"),
    ("Bloom_Tint", "BloomTint"),
    ("Bloom_ScreenBlendThreshold", "BloomScreenBlendThreshold"),
];

impl SceneColour {
    /// From resolved `settings` and the Uber entry `uber` ([`effective`]). `None` when a value does not read.
    pub fn of(settings: &Settings, uber: Option<&ChainEffect>) -> Option<SceneColour> {
        let get = |i: usize| effective(settings, SCENE_PAIRS[i].0, uber, SCENE_PAIRS[i].1);
        let float = |i: usize| match get(i)? {
            Field::Float(f) => Some(f),
            _ => None,
        };
        let xyz = |i: usize| parts_of(&get(i)?, ["X", "Y", "Z"]);
        Some(SceneColour {
            enabled: settings.bool("bEnableSceneEffect").unwrap_or(true),
            desaturation: float(0)?,
            colorize: xyz(1)?,
            highlights: xyz(2)?,
            midtones: xyz(3)?,
            shadows: xyz(4)?,
            tonemapper_scale: float(5)?,
        })
    }
}

impl BloomSettings {
    /// From resolved `settings` and the Uber entry `uber` ([`effective`]). `None` when a value does not read.
    pub fn of(settings: &Settings, uber: Option<&ChainEffect>) -> Option<BloomSettings> {
        let get = |i: usize| effective(settings, BLOOM_PAIRS[i].0, uber, BLOOM_PAIRS[i].1);
        let float = |i: usize| match get(i)? {
            Field::Float(f) => Some(f),
            _ => None,
        };
        Some(BloomSettings {
            enabled: settings.bool("bEnableBloom").unwrap_or(true),
            scale: float(0)?,
            threshold: float(1)?,
            tint: parts_of(&get(2)?, ["R", "G", "B", "A"])?,
            screen_blend_threshold: float(3)?,
        })
    }
}

// ---------------------------------------------------------------------------------------------- passes

/// What a pass of the chain gets each frame.
pub struct PostFrame<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub size: (u32, u32),
    /// The scene's depth (reverse-Z, `crate::render::DEPTH_FORMAT`), readable.
    pub depth: &'a wgpu::TextureView,
    pub view_proj: &'a Mat4,
    pub eye: [f32; 3],
    pub settings: &'a Resolved,
    /// Lane V5-DOF hook: the first-person view model's own depth (reverse-Z, infinite) and its near plane, where the
    /// caller drew one this frame ([`PostChain::foreground`]).
    pub foreground: Option<(&'a wgpu::TextureView, f32)>,
}

/// A post lane's pass in an after-the-scene slot: reads `input` and writes every pixel of `output` (both
/// [`SCENE_FORMAT`], the frame's size, linear colour).
pub trait PostPass {
    fn encode(
        &mut self,
        frame: &PostFrame<'_>,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::TextureView,
        output: &wgpu::TextureView,
    );

    /// Lane V5-DOF hook: whether the pass draws this frame. A pass that answers `false` is skipped (no draw, no
    /// target swap), so an effect the settings leave off costs nothing.
    fn active(&mut self, _frame: &PostFrame<'_>) -> bool {
        true
    }
}

/// Where a pass goes among the passes of one slot: lower runs first, equal keeps install order (lane V5-GRADE join).
/// [`PostChain::install`] uses [`ORDER_DEFAULT`].
pub type PassOrder = u32;
/// The order [`PostChain::install`] gives a pass.
pub const ORDER_DEFAULT: PassOrder = 0;
/// The Uber slot's bloom (lane V5-BLOOM): before the grade, which tone maps. [`ORDER_DEFAULT`] also runs before it.
pub const UBER_ORDER_BLOOM: PassOrder = 10;
/// The Uber slot's colour grade (lane V5-GRADE, `crate::post::grade`): last in the slot, after bloom, since it tone
/// maps the HDR image into display range (UDK's Uber effect: bloom is added before the tone curve; UNVERIFIED).
pub const UBER_ORDER_GRADE: PassOrder = 100;
/// Lane V5-DOF: the Uber slot's depth of field, before bloom (UE3's DOF-and-bloom gather adds bloom over the blurred
/// scene; UNVERIFIED for BL2).
pub const UBER_ORDER_DOF: PassOrder = 5;

/// What fills a slot.
pub enum SlotPass {
    /// No port: the image passes through untouched.
    NotPorted,
    /// The edge detection: lane V5-OUTLINE's pass, drawn by the scene renderer before translucency.
    Outline,
    /// Ported passes, run in [`PassOrder`] (lane V5-GRADE join: the Uber entry holds bloom and the grade).
    Passes(Vec<(PassOrder, Box<dyn PostPass>)>),
}

/// One entry of the host's chain.
pub struct Slot {
    pub effect: ChainEffect,
    pub pass: SlotPass,
}

impl Slot {
    pub fn label(&self) -> &'static str {
        match self.pass {
            SlotPass::NotPorted => "not ported",
            SlotPass::Outline => "ported (post::outline)",
            SlotPass::Passes(_) => "ported",
        }
    }
}

/// The output pass: the HDR image to the output target through lane V0-COLOUR's transform.
pub const OUTPUT_SHADER: &str = r#"
@group(0) @binding(0) var scene_tex: texture_2d<f32>;
// Lane R2-OPTIONS hook: x is the brightness option's exponent on linear colour (crate::settings::gamma_exponent).
@group(1) @binding(0) var<uniform> output_gamma: vec4<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(scene_tex, vec2<i32>(pos.xy), 0);
    // Negative values (none expected) are cut; above 1 is clamped by the encode or the 8-bit target.
    var rgb = max(c.rgb, vec3<f32>(0.0));
    // Lane R2-OPTIONS hook: the brightness option; exponent 1 (the default brightness) leaves the colour untouched.
    if (output_gamma.x != 1.0) {
        rgb = pow(rgb, vec3<f32>(output_gamma.x));
    }
    return colour_output(vec4<f32>(rgb, c.a));
}
"#;

/// The frame's HDR targets: the scene's, and a second one made when a ported pass after the scene needs it.
struct Targets {
    size: (u32, u32),
    views: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// The host's post-process chain (module documentation).
pub struct PostChain {
    pub inputs: PostInputs,
    blend: Blend,
    /// Lane V5-OUTLINE's edge pass, the chain's edge-detection slot.
    pub outline: OutlinePass,
    pub slots: Vec<Slot>,
    output_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// Lane R2-OPTIONS hook: the output pass's gamma uniform (group 1) and its last value.
    gamma: (wgpu::Buffer, wgpu::BindGroup, Option<f32>),
    targets: Option<Targets>,
    /// Which target holds the image after the passes run this frame.
    current: usize,
    /// Lane V5-DOF hook: the view model's depth and near plane for this frame, set by the caller before encoding
    /// (`None`: no view model drawn).
    pub foreground: Option<(wgpu::TextureView, f32)>,
    /// Lane V5-SCREENFX hook: a post-process overlay (its settings and weight 0..=1) laid over the resolved settings
    /// at each `begin` (`crate::post::screen::apply_overlay`); `None` costs nothing.
    pub overlay: Option<(Settings, f32)>,
    overlaid: Option<Resolved>,
}

fn hdr_target(device: &wgpu::Device, size: (u32, u32), layout: &wgpu::BindGroupLayout) -> (wgpu::TextureView, wgpu::BindGroup) {
    let view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("post hdr"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post output"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
    });
    (view, group)
}

impl PostChain {
    /// The chain for `output` targets, from `inputs` (the map's) and `outline` (the edge settings).
    pub fn new(device: &wgpu::Device, output: wgpu::TextureFormat, inputs: PostInputs, outline: &OutlineInputs) -> PostChain {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post output shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{}{OUTPUT_SHADER}", crate::colour::shader_prelude(output)).into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post output"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        // Lane R2-OPTIONS hook: the brightness option's uniform, its own group so the targets' groups stay as they were.
        let gamma_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post output gamma"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let gamma_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post output gamma"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gamma_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post output gamma"),
            layout: &gamma_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: gamma_buffer.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post output"),
            bind_group_layouts: &[Some(&layout), Some(&gamma_layout)],
            immediate_size: 0,
        });
        let output_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post output"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: output, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let slots = inputs
            .effects()
            .into_iter()
            .map(|effect| {
                let pass = if effect.kind == EntryKind::EdgeDetection { SlotPass::Outline } else { SlotPass::NotPorted };
                Slot { effect, pass }
            })
            .collect();
        PostChain {
            inputs,
            blend: Blend::default(),
            outline: OutlinePass::new(device, SCENE_FORMAT, outline),
            slots,
            output_pipeline,
            layout,
            gamma: (gamma_buffer, gamma_group, None), // Lane R2-OPTIONS hook
            targets: None,
            current: 0,
            foreground: None, // Lane V5-DOF hook
            overlay: None,    // Lane V5-SCREENFX hook
            overlaid: None,
        }
    }

    /// Puts `pass` in the first slot of `kind` (a post lane's port), at [`ORDER_DEFAULT`]. `false` when the chain has
    /// no such slot.
    pub fn install(&mut self, kind: EntryKind, pass: Box<dyn PostPass>) -> bool {
        self.install_ordered(kind, ORDER_DEFAULT, pass)
    }

    /// Puts `pass` in the first slot of `kind` at `order` among the slot's passes (lane V5-GRADE join: several lanes
    /// port parts of the Uber entry). `false` when the chain has no such slot or the slot is the edge detection's.
    pub fn install_ordered(&mut self, kind: EntryKind, order: PassOrder, pass: Box<dyn PostPass>) -> bool {
        let Some(slot) = self.slots.iter_mut().find(|s| s.effect.kind == kind) else { return false };
        if matches!(slot.pass, SlotPass::NotPorted) {
            slot.pass = SlotPass::Passes(Vec::new());
        }
        let SlotPass::Passes(passes) = &mut slot.pass else { return false };
        let at = passes.iter().position(|(o, _)| *o > order).unwrap_or(passes.len());
        passes.insert(at, (order, pass));
        true
    }

    /// The settings in effect this frame (after [`PostChain::begin`]): every field of the struct, by name.
    pub fn settings(&self) -> Option<&Resolved> {
        self.overlaid.as_ref().or_else(|| self.blend.resolved()) // Lane V5-SCREENFX hook
    }

    /// The chain's first entry of `kind`.
    pub fn effect(&self, kind: EntryKind) -> Option<&ChainEffect> {
        self.slots.iter().map(|s| &s.effect).find(|e| e.kind == kind)
    }

    /// The scene colour the Uber entry draws with this frame (the colour grading lane's input).
    pub fn scene_colour(&self) -> Option<SceneColour> {
        SceneColour::of(&self.settings()?.settings, self.effect(EntryKind::Uber))
    }

    /// The bloom the Uber entry draws with this frame (the bloom lane's input).
    pub fn bloom(&self) -> Option<BloomSettings> {
        BloomSettings::of(&self.settings()?.settings, self.effect(EntryKind::Uber))
    }

    /// Starts a frame of `size` seen from `eye` (uu) at clock `time`: resolves the settings and returns the HDR
    /// target the scene draws into.
    pub fn begin(&mut self, device: &wgpu::Device, size: (u32, u32), eye: [f32; 3], time: f64) -> wgpu::TextureView {
        self.blend.update(&self.inputs, eye.map(f64::from), time);
        // Lane V5-SCREENFX hook: the overlay over the resolved settings.
        self.overlaid = match (&self.overlay, self.blend.resolved()) {
            (Some((o, w)), Some(r)) if *w > 0.0 => {
                Some(Resolved { settings: crate::post::screen::apply_overlay(&r.settings, o, *w), ..r.clone() })
            }
            _ => None,
        };
        // BL2_MMO fork (decision 2026-12-13-16): a cutscene camera's post-process override (its
        // `CamOverridePostProcess` and alpha), over the result while a Matinee director camera is the view. Public
        // UE3's camera rule; UNVERIFIED for BL2.
        if let Some((cam, alpha)) = crate::world::cinematic::post_override()
            && alpha > 0.0
            && let Some(base) = self.overlaid.clone().or_else(|| self.blend.resolved().cloned())
        {
            self.overlaid = Some(Resolved { settings: crate::post::screen::apply_overlay(&base.settings, &cam, alpha), ..base });
        }
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.targets = Some(Targets { size, views: vec![hdr_target(device, size, &self.layout)] });
        }
        self.current = 0;
        match &self.targets {
            Some(t) => t.views[0].0.clone(),
            None => unreachable!(),
        }
    }

    /// Lane V5-DOF hook: runs the world group's slots ([`Stage::AfterWorld`]: the ambient occlusion entry) over the
    /// image, and returns the HDR target that holds it, which the view model then draws into.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_world(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        view_proj: &Mat4,
        eye: [f32; 3],
    ) -> Option<wgpu::TextureView> {
        self.run_stage(Stage::AfterWorld, device, queue, encoder, depth, view_proj, eye);
        self.targets.as_ref().map(|t| t.views[self.current].0.clone())
    }

    /// Runs the ported passes of `stage`'s slots in order over the image (lane V5-DOF: shared by the world group and
    /// the after-the-scene slots; a pass that is not [`PostPass::active`] is skipped).
    #[allow(clippy::too_many_arguments)]
    fn run_stage(
        &mut self,
        stage: Stage,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        view_proj: &Mat4,
        eye: [f32; 3],
    ) {
        let Some(targets) = &mut self.targets else { return };
        let size = targets.size;
        let settings = self.overlaid.as_ref().or_else(|| self.blend.resolved()).cloned().unwrap_or_default(); // Lane V5-SCREENFX hook
        let foreground = self.foreground.as_ref().map(|(v, near)| (v, *near));
        for slot in &mut self.slots {
            if slot.effect.stage != stage {
                continue;
            }
            let SlotPass::Passes(passes) = &mut slot.pass else { continue };
            for (_, pass) in passes {
                let frame = PostFrame { device, queue, size, depth, view_proj, eye, settings: &settings, foreground };
                if !pass.active(&frame) {
                    continue;
                }
                if targets.views.len() < 2 {
                    targets.views.push(hdr_target(device, size, &self.layout));
                }
                let (input, output) = (self.current, 1 - self.current);
                pass.encode(&frame, encoder, &targets.views[input].0, &targets.views[output].0);
                self.current = output;
            }
        }
    }

    /// Runs the after-the-scene slots in order over the image, then writes `output` through the output transform.
    #[allow(clippy::too_many_arguments)]
    pub fn finish(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        output: &wgpu::TextureView,
        view_proj: &Mat4,
        eye: [f32; 3],
    ) {
        self.run_stage(Stage::AfterScene, device, queue, encoder, depth, view_proj, eye);
        // Lane R2-OPTIONS hook: the brightness option's exponent, written when it changed (live, as `gamma` is).
        let exponent = crate::settings::gamma_exponent();
        if self.gamma.2 != Some(exponent) {
            queue.write_buffer(&self.gamma.0, 0, bytemuck_vec4([exponent, 0.0, 0.0, 0.0]).as_slice());
            self.gamma.2 = Some(exponent);
        }
        let Some(targets) = &self.targets else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post output"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.output_pipeline);
        pass.set_bind_group(0, &targets.views[self.current].1, &[]);
        pass.set_bind_group(1, &self.gamma.1, &[]); // Lane R2-OPTIONS hook
        pass.draw(0..3, 0..1);
    }

    /// The chain's slots, one line each.
    pub fn slot_lines(&self) -> Vec<String> {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    "slot {i}: {} runs {}, {}",
                    s.effect.class.rsplit('.').next().unwrap_or(&s.effect.class),
                    s.effect.stage.label(),
                    s.label()
                )
            })
            .collect()
    }

    /// The settings in effect, one line: the volume (or the defaults), and [`KEY_FIELDS`].
    pub fn settings_line(&self) -> String {
        let Some(r) = self.blend.resolved() else { return "not resolved yet".into() };
        let source = match r.volume.and_then(|i| self.inputs.volumes.get(i)) {
            Some(v) => format!("volume {} (Priority {})", v.path, v.priority),
            None => "world defaults".into(),
        };
        format!(
            "{source}{}: {}; Uber draws scene colour {:?}, bloom {:?}",
            if r.settled { "" } else { ", blending" },
            r.settings.show_fields(KEY_FIELDS),
            self.scene_colour(),
            self.bloom()
        )
    }
}

/// Lane R2-OPTIONS hook: four floats as little-endian bytes (the uniform's layout).
fn bytemuck_vec4(v: [f32; 4]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests;
