//! Owner: lane V2-WATER (BL2_MMO fork, visual parity plan). Water and fluid surfaces: a census of what a map holds
//! (water and fluid actors, water materials and their placed instances), and a water pass for the water materials the
//! packages support: two scrolling normal-map layers on the renderer's clock, a reflection (the cube map the material
//! names, decoded by `ow_assets::texture::texture_cube_faces`, else the scene's sky colour), fresnel blending, and a
//! fade by the scene depth behind the surface.
//!
//! AI-assisted (Claude Code). Written from the packages as this repository's readers decode them, from UE3's public
//! material and texture descriptions (UDK documentation) and from the wgpu 30 API; not from any listing or shader
//! dump. Decision: `docs/decisions/2026-12/2026-12-07-*-v2-water-*`. **All of it is UNVERIFIED against the running
//! game** ("the host drew this"): no bl-sdk live read and no REA decode were available (neither is installed here),
//! and every cooked water graph is stripped to its parameter expressions, so what each parameter does is read from its
//! name.
//!
//! **What the packages hold** (the eight test maps, `ow-host --water-census`): no `FluidSurfaceActor`,
//! `FluidSurfaceComponent` or water volume is placed (the level census counts every export whose class name holds
//! `Water` or `Fluid`); the water is static meshes with translucent water materials. Three master families occur,
//! told apart by their parameter sets ([`kind_of`]):
//! - [`Kind::Puddle`] (`Mat_SanctuaryWater`, `Mat_DamWaterPuddle`): `Mask`, `p_WaterColorB`, `CubeMap` (a
//!   `TextureSampleParameterCube`), `CubeLerpAlpha`, `Desaturation`, `wavescale`, `Speed`, `Opacity`, and
//!   `DepthBias` behind the static switch `DepthBiasSwitch`; the cooked list adds `Water_Nrm`.
//! - [`Kind::OpenWater`] (`Master_Water`: `Mati_GlacialWater_DNC`, `Mati_DistantWater`; `Master_WaterShallow`, which
//!   lacks the colour and fog parameters): `WaterA_NRM` sampled three
//!   times, `p_WaveScale`, `p_WaveSpeed`, `p_WaterFlowing`, `p_WaterDirection`, `s_DepthBiasScale`, `Opacity`,
//!   `p_DeepWaterColor`, `p_SkyColor`, `P_SimpleReflect` (a 2D texture), `Transition_Track` / `Time_of_Day`,
//!   `p_HorizonShift`, `p_ReflectDesat`, and `p_FogColor` / `p_FogOpacity` / `p_FogHeight`.
//! - [`Kind::River`] (`Mat_RiverSmall`): `p_WaterNormal` sampled twice, `p_RiverSpeed`, `p_TexCoordScale`,
//!   `WaveB_Intensity`, `p_ShadowColor`, `p_SpecColor`, `p_FoamColor_ReflScale`, `P_SimpleReflect`,
//!   `P_SimpleReflectSpec`, foam parameters and a cooked `FoamWater`.
//!
//! **The rules** ([`WaterMaterial::read`], drawn by [`WATER_SHADER`]'s `fs_water`), each a reading of names, so
//! **UNVERIFIED**:
//! 1. *Waves*: two samples of the normal map, scrolled at the speed parameter in texture units per second on the
//!    renderer's clock, in opposite diagonal directions for still water ([`STILL_DIRECTIONS`], a host choice) and
//!    along the texture's V for a river. Their tangent-space X and Y are averaged (weighted by each layer's strength)
//!    and tilt the geometric normal along world X and Y. Coordinates: a puddle's `wavescale` X and Y as world-space
//!    scales (per uu) of the two layers and its Z as their strength; open water's `p_WaveScale` as the mesh UV's tiling
//!    ([`OPEN_WATER_SECOND_LAYER`] for the second layer, a host choice); a river's mesh UV times `p_TexCoordScale`, its
//!    second layer weighted by `WaveB_Intensity`.
//! 2. *Reflection*: the material's cube map sampled with the reflected view vector in world space (UE3's world axes
//!    taken as the cube's, the faces in the D3D order; UNVERIFIED), desaturated by `Desaturation` /
//!    `p_ReflectDesat`. With no cube (open water, rivers: their `P_SimpleReflect` is a 2D texture whose mapping is in
//!    the stripped graph, not sampled) the host sky's colour at the reflected direction's height.
//! 3. *Fresnel*: Schlick's approximation with water's normal-incidence reflectance [`WATER_F0`] (public optics, a
//!    host choice). The reflection's weight goes from the material's own weight at normal incidence (`CubeLerpAlpha`;
//!    a river's `p_FoamColor_ReflScale` W; [`WATER_F0`] otherwise) to 1 at grazing, and the alpha from the opacity to 1.
//! 4. *Body colour*: a puddle keeps lane V1-TRANSLUCENT's mask-and-colour source (`p_WaterColorB`, the mask's R times
//!    `Opacity` as alpha); open water draws `p_SkyColor` (else the host sky's horizon colour) times
//!    `p_DeepWaterColor`, at `Opacity`; a river draws `p_ShadowColor` at full opacity. The body is lit by the host's
//!    sun-and-sky rule and the slot's baked light (as `fs_main`), plus a sun glint ([`GLINT_POWER`], a host choice).
//! 5. *Depth fade*: `s_DepthBiasScale` read as UE3's public `DepthBiasedAlpha` bias scale: the alpha times
//!    `saturate(thickness / scale)`, the thickness being the distance along the view ray from the surface to the
//!    scene depth behind it (read from the opaque pass's depth, as `crate::decals` reads it). A puddle's `DepthBias`
//!    is behind `DepthBiasSwitch`, off in every chain on the test maps, so it draws no fade.
//! 6. *Fog parameters*: `p_FogColor` mixed over the surface by `p_FogOpacity`, with lane V1-ANIM's day-night drivers
//!    of those parameters evaluated at the frame's clock where they exist; `p_FogHeight` is counted, not applied.
//!
//! The scene's height fog (lane V3-FOG) is applied after, as on every translucent draw. Water instances stay in the
//! translucent pass's back-to-front order; only their pipeline and an extra bind group (group 3) differ.

use std::collections::BTreeMap;

use ow_assets::texture::TextureAsset;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::prefix::PropertyPrefix;

use crate::draw::{DrawPlan, MaterialSlot};
use crate::frame::Mat4;
use crate::material::{Blend, MaterialLibrary};
use crate::scene::{self, Holder, Scene, SceneTexture};

/// Water's reflectance at normal incidence (index of refraction 1.33; public optics, a host choice).
pub const WATER_F0: f32 = 0.02;
/// The sun glint's specular power (a host choice).
pub const GLINT_POWER: f32 = 256.0;
/// The second open-water layer's tiling relative to `p_WaveScale` (a host choice: the graph samples `WaterA_NRM`
/// three times at scales the stripped graph held).
pub const OPEN_WATER_SECOND_LAYER: f32 = 0.37;
/// The scroll directions of the two layers of still water (unit vectors in texture space; a host choice).
pub const STILL_DIRECTIONS: [[f32; 2]; 2] = [[0.894, 0.447], [-0.514, 0.857]];

/// A water master family (module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Puddle,
    OpenWater,
    River,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Puddle => "puddle (mask, colour, cube map)",
            Kind::OpenWater => "open water (deep colour, waves, depth fade)",
            Kind::River => "river (flowing normal, shadow colour)",
        }
    }
}

/// The family of a chain from its parameter names (folded), or `None` for a chain that is not water by them.
pub fn kind_of(names: &dyn Fn(&str) -> bool) -> Option<Kind> {
    if names("p_watercolorb") || names("p_watercolor") {
        if names("cubemap") || names("wavescale") {
            return Some(Kind::Puddle);
        }
    }
    if names("p_wavespeed") && names("s_depthbiasscale") {
        return Some(Kind::OpenWater);
    }
    if names("p_riverspeed") && names("p_waternormal") {
        return Some(Kind::River);
    }
    None
}

/// A decoded cube map's face paths (in [`ow_assets::texture::CUBE_FACES`] order), or why it is not drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct CubeRef {
    pub path: String,
    pub faces: Result<Vec<String>, String>,
    /// Bytes after the cube's tags (census).
    pub trailing: usize,
}

/// What a water material draws (module documentation, "The rules").
#[derive(Debug, Clone, PartialEq)]
pub struct WaterMaterial {
    pub kind: Kind,
    /// The body colour (linear), where the water pass gives it (open water, river); a puddle's comes from lane
    /// V1-TRANSLUCENT's source.
    pub colour: [f32; 3],
    /// The normal map's texture path.
    pub normal: Option<String>,
    /// The two layers' coordinate scales: per uu in world X and Y ([`WaterMaterial::world`]) or times the mesh UV.
    pub scales: [f32; 2],
    pub world: bool,
    /// Scroll speed (texture units per second) and the layers' strengths.
    pub speed: f32,
    pub strengths: [f32; 2],
    /// Flowing along the texture's V (a river) instead of [`STILL_DIRECTIONS`].
    pub flowing: bool,
    pub cube: Option<CubeRef>,
    /// The reflection's weight at normal incidence, and its desaturation.
    pub reflect: f32,
    pub desaturation: f32,
    /// The alpha where the pass gives it (open water, river); a puddle's is lane V1-TRANSLUCENT's.
    pub opacity: f32,
    /// The depth fade's bias scale in uu.
    pub depth_fade: Option<f32>,
    /// `p_FogColor` (rgb) and `p_FogOpacity`, static values.
    pub fog: Option<([f32; 3], f32)>,
    /// The glint's colour (a river's `p_SpecColor` rgb times its W; the sun's colour otherwise).
    pub glint: Option<[f32; 3]>,
    /// Parameters of the family that are read but not drawn, with why (census).
    pub unused: Vec<String>,
    /// Lane V1-ANIM's day-night drivers of `p_FogColor` / `p_FogOpacity` ([`WaterInputs::attach_drivers`]).
    pub fog_drivers: Vec<crate::material::animated::Driver>,
}

fn rgb(v: [f32; 4]) -> [f32; 3] {
    [v[0], v[1], v[2]]
}

impl WaterMaterial {
    /// The water rules of library material `path`, or `None` when it is not a blended water material.
    pub fn read(scene: &Scene, library: &MaterialLibrary, path: &str) -> Option<WaterMaterial> {
        let info = library.materials.get(path)?;
        if info.blend != Blend::Translucent {
            return None;
        }
        let chain = library.params.materials.get(path);
        let material = scene.materials.get(path);
        let vector = |n: &str| chain.and_then(|c| c.vector(n));
        let scalar = |n: &str| info.scalar(n);
        let texture_param = |n: &str| {
            material.and_then(|m| {
                m.textures
                    .iter()
                    .filter(|t| t.parameter.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(n)))
                    .min_by_key(|t| t.depth)
                    .map(|t| t.path.clone())
            })
        };
        let names = |n: &str| {
            vector(n).is_some()
                || scalar(n).is_some()
                || material.is_some_and(|m| m.textures.iter().any(|t| t.parameter.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(n))))
        };
        let kind = kind_of(&names)?;
        let short = |p: &str| p.rsplit('.').next().unwrap_or(p).to_lowercase();
        let cooked_normal = || {
            info.cooked_textures
                .iter()
                .find(|t| {
                    let s = short(t);
                    (s.ends_with("_nrm") || s.ends_with("_nm")) && !s.starts_with("stub")
                })
                .cloned()
        };
        let mut unused = Vec::new();
        let mut m = WaterMaterial {
            kind,
            colour: [0.0; 3],
            normal: None,
            scales: [1.0, 1.0],
            world: false,
            speed: 0.0,
            strengths: [1.0, 1.0],
            flowing: false,
            cube: None,
            reflect: WATER_F0,
            desaturation: 0.0,
            opacity: 1.0,
            depth_fade: None,
            fog: None,
            glint: None,
            unused: Vec::new(),
            fog_drivers: Vec::new(),
        };
        match kind {
            Kind::Puddle => {
                m.colour = vector("p_WaterColorB").or_else(|| vector("p_WaterColor")).map_or([0.0; 3], rgb);
                m.normal = cooked_normal();
                if let Some(w) = vector("wavescale") {
                    m.scales = [w[0], w[1]];
                    m.strengths = [w[2], w[2]];
                }
                m.world = true;
                m.speed = scalar("Speed").unwrap_or(0.0);
                m.reflect = scalar("CubeLerpAlpha").unwrap_or(1.0).clamp(0.0, 1.0);
                m.desaturation = scalar("Desaturation").unwrap_or(0.0).clamp(0.0, 1.0);
                m.opacity = scalar("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
                match chain.and_then(|c| c.switch("DepthBiasSwitch")) {
                    Some(true) => unused.push("DepthBias (DepthBiasSwitch on: its use is in the stripped graph)".into()),
                    _ => unused.push("DepthBias (DepthBiasSwitch off)".into()),
                }
            }
            Kind::OpenWater => {
                let deep = vector("p_DeepWaterColor").map_or([1.0; 3], rgb);
                let sky = vector("p_SkyColor").map(rgb);
                // No sky colour parameter: the host sky's horizon colour is used at draw time (a negative marker).
                m.colour = match sky {
                    Some(s) => [s[0] * deep[0], s[1] * deep[1], s[2] * deep[2]],
                    None => [-deep[0], -deep[1], -deep[2]],
                };
                m.normal = texture_param("WaterA_NRM").or_else(cooked_normal);
                let scale = scalar("p_WaveScale").unwrap_or(1.0);
                m.scales = [scale, scale * OPEN_WATER_SECOND_LAYER];
                m.speed = scalar("p_WaveSpeed").unwrap_or(0.0);
                m.flowing = scalar("p_WaterFlowing").unwrap_or(0.0) > 0.5;
                if m.flowing {
                    unused.push("p_WaterDirection (flowing: drawn along V)".into());
                }
                m.depth_fade = scalar("s_DepthBiasScale").filter(|s| *s > 0.0);
                m.opacity = scalar("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
                m.desaturation = scalar("p_ReflectDesat").unwrap_or(0.0).clamp(0.0, 1.0);
                m.fog = vector("p_FogColor").map(|c| (rgb(c), scalar("p_FogOpacity").unwrap_or(0.0)));
                unused.push("P_SimpleReflect (a 2D texture; its mapping is in the stripped graph)".into());
                unused.push("Transition_Track / Time_of_Day / p_HorizonShift (the reflection is the host sky)".into());
                unused.push("p_FogHeight (no rule)".into());
            }
            Kind::River => {
                m.colour = vector("p_ShadowColor").map_or([0.1, 0.15, 0.2], rgb);
                m.normal = texture_param("p_WaterNormal").or_else(cooked_normal);
                m.scales = vector("p_TexCoordScale").map_or([1.0, 1.0], |v| [v[0], v[1]]);
                m.speed = scalar("p_RiverSpeed").unwrap_or(0.0);
                m.flowing = true;
                m.strengths = [1.0, scalar("WaveB_Intensity").unwrap_or(1.0)];
                m.reflect = vector("p_FoamColor_ReflScale").map_or(WATER_F0, |v| v[3].clamp(0.0, 1.0));
                m.opacity = scalar("Opacity").unwrap_or(1.0).clamp(0.0, 1.0);
                m.glint = vector("p_SpecColor").map(|v| [v[0] * v[3], v[1] * v[3], v[2] * v[3]]);
                unused.push("foam (FoamWater, p_FoamOpacity, p_FoamDensity: the foam mask's use is stripped)".into());
                unused.push("P_SimpleReflect / P_SimpleReflectSpec (2D textures; mapping stripped)".into());
                unused.push("p_Inshadow (no rule)".into());
            }
        }
        // The cube map a puddle names (a TextureSampleParameterCube's texture, or a TextureCube in the chain).
        let cube = texture_param("CubeMap").or_else(|| {
            material.and_then(|mm| {
                mm.textures
                    .iter()
                    .find(|t| library.texture(scene, &t.path).is_some_and(|x| x.class == "Engine.TextureCube"))
                    .map(|t| t.path.clone())
            })
        });
        m.cube = cube.map(|path| CubeRef { path, faces: Err("not read".into()), trailing: 0 });
        m.unused = unused;
        Some(m)
    }
}

/// One water material's evidence for the census.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterEntry {
    pub material: WaterMaterial,
    pub base: Option<String>,
}

/// The map's water: actor and component classes, water materials, and the cube faces the library must decode.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WaterInputs {
    /// Level exports whose class name holds `Water` or `Fluid`, by class.
    pub classes: BTreeMap<String, usize>,
    /// By material path.
    pub materials: BTreeMap<String, WaterEntry>,
    /// Translucent materials whose base name holds `Water` but whose parameters fit no family, with their base.
    pub unmatched: BTreeMap<String, String>,
    /// The cube faces read, to be added to the library's textures (path, texture).
    pub faces: Vec<(String, SceneTexture)>,
}

impl WaterInputs {
    /// Reads the levels' water classes and every water material of `library` (the store and space `scene` was loaded
    /// with). The cube faces it finds are returned in [`WaterInputs::faces`]; `crate::material` adds them to the
    /// library's textures so [`crate::material::decode_texture`] decodes them.
    pub fn read(defs: &mut DefStore, _space: &mut ObjectSpace, scene: &Scene, library: &MaterialLibrary) -> WaterInputs {
        let mut out = WaterInputs::default();
        for level in &scene.levels {
            let pkg = defs.packages().get(level.package);
            for index in 1..=i32::try_from(pkg.exports.len()).unwrap_or(i32::MAX) {
                let Ok(entry) = pkg.object(index) else { continue };
                if entry.class == 0 {
                    continue;
                }
                let class = pkg.path_of(entry.class).unwrap_or_default();
                let short = class.rsplit('.').next().unwrap_or(&class);
                if short.contains("Water") || short.contains("Fluid") {
                    *out.classes.entry(class.clone()).or_default() += 1;
                }
            }
        }
        let mut cubes: BTreeMap<String, CubeRef> = BTreeMap::new();
        for (path, info) in library.materials.iter() {
            match WaterMaterial::read(scene, library, path) {
                Some(mut m) => {
                    if let Some(c) = m.cube.take() {
                        let read = cubes.entry(c.path.clone()).or_insert_with(|| read_cube(defs, scene, library, &c.path, &mut out.faces));
                        m.cube = Some(read.clone());
                    }
                    out.materials.insert(path.clone(), WaterEntry { material: m, base: info.base.clone() });
                }
                None => {
                    let base = info.base.clone().unwrap_or_default();
                    if !info.blend.writes_depth() && base.to_lowercase().contains("water") {
                        out.unmatched.insert(path.clone(), base);
                    }
                }
            }
        }
        out
    }

    /// Keeps lane V1-ANIM's drivers of each water material's fog parameters (read after this module's inputs).
    pub fn attach_drivers(&mut self, animated: &crate::material::animated::AnimatedInputs) {
        for (path, e) in self.materials.iter_mut() {
            if let Some(a) = animated.materials.get(path.as_str()) {
                e.material.fog_drivers = a
                    .drivers
                    .iter()
                    .filter(|d| d.parameter.eq_ignore_ascii_case("p_FogColor") || d.parameter.eq_ignore_ascii_case("p_FogOpacity"))
                    .cloned()
                    .collect();
            }
        }
    }

    /// The water rules of material `path`.
    pub fn get(&self, path: &str) -> Option<&WaterMaterial> {
        self.materials.get(path).map(|e| &e.material)
    }
}

/// Reads cube `path`'s faces through `ow_assets::texture::texture_cube_faces`, resolving each face reference to its
/// holder and recording it in `faces`.
fn read_cube(defs: &mut DefStore, scene: &Scene, library: &MaterialLibrary, path: &str, faces: &mut Vec<(String, SceneTexture)>) -> CubeRef {
    let mut out = CubeRef { path: path.to_string(), faces: Err(String::new()), trailing: 0 };
    let Some(texture) = library.texture(scene, path) else {
        out.faces = Err("not in the scene or the library".into());
        return out;
    };
    let Some(holder) = texture.holder else {
        out.faces = Err("no installed package holds it".into());
        return out;
    };
    let read = {
        let pkg = defs.packages().get(holder.package);
        ow_assets::texture::texture_cube_faces(pkg, holder.export, PropertyPrefix::Ordinary.bytes())
    };
    let read = match read {
        Ok(r) => r,
        Err(e) => {
            out.faces = Err(e.to_string());
            return out;
        }
    };
    out.trailing = read.trailing;
    let mut paths = Vec::new();
    for r in read.faces {
        let resolved = defs.code_mut().1.resolve(holder.package, r);
        let Ok(Some((package, index))) = resolved else {
            out.faces = Err(format!("face reference {r} does not resolve to an installed export"));
            return out;
        };
        let pkg = defs.packages().get(package);
        let class = pkg.object(index).ok().and_then(|e| pkg.path_of(e.class).ok()).unwrap_or_default();
        let Ok(face) = scene::full_path(pkg, index) else {
            out.faces = Err(format!("face reference {r} has no path"));
            return out;
        };
        if class.rsplit('.').next() != Some("Texture2D") {
            out.faces = Err(format!("face {face} is a {class}, not a Texture2D"));
            return out;
        }
        if !scene.textures.contains_key(face.as_str()) && !faces.iter().any(|(p, _)| *p == face) {
            faces.push((
                face.clone(),
                SceneTexture {
                    class: "Engine.Texture2D".into(),
                    holder: Some(Holder { package, file: pkg.name.clone(), export: index }),
                },
            ));
        }
        paths.push(face);
    }
    out.faces = Ok(paths);
    out
}

/// One slot's water rules, part of `crate::render::translucent::SlotTranslucent`.
pub type SlotWater = WaterMaterial;

/// The census lines before drawing: classes, materials by family, each material's rules, and the plan's water slots
/// (instances, world and UV extents).
pub fn census(map: &str, inputs: &WaterInputs, plan: Option<&DrawPlan>) -> Vec<String> {
    let mut lines = Vec::new();
    let classes: Vec<String> = inputs.classes.iter().map(|(c, n)| format!("{c} {n}")).collect();
    lines.push(format!(
        "water {map}: level exports named Water/Fluid by class: {}",
        if classes.is_empty() { "none".to_string() } else { classes.join(", ") }
    ));
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for e in inputs.materials.values() {
        *kinds.entry(e.material.kind.label()).or_default() += 1;
    }
    lines.push(format!(
        "water {map}: water materials by family: {}; translucent water-named with no family: {}",
        kinds.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "),
        inputs.unmatched.len()
    ));
    for (path, e) in &inputs.materials {
        let m = &e.material;
        let cube = match &m.cube {
            None => "no cube".to_string(),
            Some(c) => match &c.faces {
                Ok(f) => format!("cube {} ({} faces, {} trailing bytes)", short(&c.path), f.len(), c.trailing),
                Err(why) => format!("cube {} refused: {why}", short(&c.path)),
            },
        };
        lines.push(format!(
            "water {map}: material {path} (base {}): {:?}; colour [{:.3}, {:.3}, {:.3}], normal {}, scales [{}, {}] {}, \
             speed {}, strengths [{}, {}], {}, reflect {} desat {}, opacity {}, depth fade {}, fog {}; {cube}; unused: {}",
            e.base.as_deref().unwrap_or("-"),
            m.kind,
            m.colour[0],
            m.colour[1],
            m.colour[2],
            m.normal.as_deref().map_or("none", short),
            m.scales[0],
            m.scales[1],
            if m.world { "per uu" } else { "x UV" },
            m.speed,
            m.strengths[0],
            m.strengths[1],
            if m.flowing { "flowing" } else { "still" },
            m.reflect,
            m.desaturation,
            m.opacity,
            m.depth_fade.map_or("none".to_string(), |d| format!("{d} uu")),
            m.fog.map_or("none".to_string(), |(c, o)| format!("[{:.2}, {:.2}, {:.2}] x {o}", c[0], c[1], c[2]))
                + &if m.fog_drivers.is_empty() { String::new() } else { format!(" ({} day-night drivers)", m.fog_drivers.len()) },
            m.unused.join("; "),
        ));
    }
    for (path, base) in &inputs.unmatched {
        lines.push(format!("water {map}: not drawn as water: {path} (base {base}): no family's parameters"));
    }
    if let Some(plan) = plan {
        lines.extend(plan_census(map, plan));
    }
    lines
}

fn short(p: &str) -> &str {
    p.rsplit('.').next().unwrap_or(p)
}

/// Per water slot of `plan`: its batched instances and their world and UV extents (the reading of a scale as per uu
/// or times UV is checked against these).
pub fn plan_census(map: &str, plan: &DrawPlan) -> Vec<String> {
    let mut lines = Vec::new();
    let mut total = 0usize;
    for (i, slot) in plan.slots.iter().enumerate() {
        let Some(w) = slot.translucent.water.as_ref() else { continue };
        let mut instances = 0usize;
        let mut world_lo = [f32::INFINITY; 3];
        let mut world_hi = [f32::NEG_INFINITY; 3];
        let mut uv_lo = [f32::INFINITY; 2];
        let mut uv_hi = [f32::NEG_INFINITY; 2];
        for b in plan.batches.iter().filter(|b| b.key.material == u32::try_from(i).ok()) {
            let Some(mesh) = plan.meshes.get(b.key.mesh as usize) else { continue };
            let Some(range) = mesh.sections.get(b.key.section as usize) else { continue };
            let start = range.first_index as usize;
            let end = (start + range.index_count as usize).min(mesh.indices.len());
            for inst in &b.instances {
                instances += 1;
                for &ix in mesh.indices.get(start..end).unwrap_or(&[]) {
                    let Some(v) = mesh.vertices.get(ix as usize) else { continue };
                    let p = crate::render::translucent::world_point(&inst.world, v.position);
                    for k in 0..3 {
                        world_lo[k] = world_lo[k].min(p[k]);
                        world_hi[k] = world_hi[k].max(p[k]);
                    }
                    for k in 0..2 {
                        uv_lo[k] = uv_lo[k].min(v.uv[k]);
                        uv_hi[k] = uv_hi[k].max(v.uv[k]);
                    }
                }
            }
        }
        total += instances;
        let span = |lo: &[f32], hi: &[f32]| {
            lo.iter().zip(hi).map(|(a, b)| if b >= a { format!("{:.1}", b - a) } else { "-".into() }).collect::<Vec<_>>().join(" x ")
        };
        lines.push(format!(
            "water {map}: slot {} ({:?}): {instances} instances; world span {} uu; UV span {}",
            slot.path,
            w.kind,
            span(&world_lo, &world_hi),
            span(&uv_lo, &uv_hi),
        ));
    }
    lines.push(format!("water {map}: plan water slots {} with {total} instances", plan.slots.iter().filter(|s| s.translucent.water.is_some()).count()));
    lines
}

// --------------------------------------------------------------------------------------------------------- GPU

/// Bytes of a water slot's uniform ([`WATER_SHADER`]'s `Water`).
pub const WATER_BYTES: usize = 64 + 8 * 16;

/// The water pass's WGSL, compiled after the scene shader (it uses `VertexOut`, the material, lighting and fog).
pub const WATER_SHADER: &str = r#"
// Lane V2-WATER (crate::water).
struct Water {
    // The inverse of the eye-relative view-projection (crate::decals::relative_view_proj).
    inv_view_proj: mat4x4<f32>,
    // rgb the body colour (negative: the host sky's horizon colour times its magnitude); w 1 for a puddle (the body is
    // lane V1-TRANSLUCENT's mask and colour).
    colour: vec4<f32>,
    // x, y the layers' coordinate scales; z the scroll speed; w 1 where the coordinates are world X and Y (per uu).
    waves: vec4<f32>,
    // x, y the layers' strengths; z 1 flowing (along V); w the normal map's form (0 none, 1 RG, 2 AG).
    flow: vec4<f32>,
    // x the reflection weight at normal incidence; y desaturation; z 1 with a cube map; w F0.
    reflect: vec4<f32>,
    // x the depth fade's bias scale in uu (0: none); y opacity; z the clock (s); w the glint power.
    fade: vec4<f32>,
    // rgb fog colour, a fog opacity.
    fog: vec4<f32>,
    // rgb the glint colour (negative r: the sun's), w 0.
    glint: vec4<f32>,
    // The target's width and height.
    screen: vec4<f32>,
};

@group(3) @binding(0) var water_depth: texture_depth_2d;
@group(3) @binding(1) var water_cube: texture_cube<f32>;
@group(3) @binding(2) var water_normal: texture_2d<f32>;
@group(3) @binding(3) var water_sampler: sampler;
@group(3) @binding(4) var<uniform> water: Water;

fn water_xy(texel: vec4<f32>) -> vec2<f32> {
    if (water.flow.w > 1.5) {
        return texel.ag * 2.0 - 1.0;
    }
    if (water.flow.w > 0.5) {
        return texel.rg * 2.0 - 1.0;
    }
    return vec2<f32>(0.0, 0.0);
}

@fragment
fn fs_water(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Every sample first, in uniform control flow.
    let texel = textureSample(colour, colour_sampler, in.uv);
    let t = water.fade.z;
    var coords = in.uv;
    if (water.waves.w > 0.5) {
        coords = in.world.xy;
    }
    var dir_a = vec2<f32>(0.894, 0.447);
    var dir_b = vec2<f32>(-0.514, 0.857);
    if (water.flow.z > 0.5) {
        dir_a = vec2<f32>(0.0, 1.0);
        dir_b = vec2<f32>(0.0, 1.0);
    }
    let uv_a = coords * water.waves.x + dir_a * water.waves.z * t;
    let uv_b = coords * water.waves.y + dir_b * water.waves.z * t;
    let na = textureSample(water_normal, water_sampler, uv_a);
    let nb = textureSample(water_normal, water_sampler, uv_b);
    let coefficient_0 = textureSample(light_map_0, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let coefficient_1 = textureSample(light_map_1, light_sampler, in.light_uv * in.l0.xy + in.l0.zw).rgb;
    let shadow_texel = textureSample(shadow_map, light_sampler, in.light_uv * in.l1.xy + in.l1.zw).r;
    // The geometric normal (toward the viewer's side), tilted by the layers along world X and Y.
    var n = in.normal;
    if (!front) {
        n = -n;
    }
    n = select(vec3<f32>(0.0, 0.0, 1.0), normalize(n), length(n) > 0.0);
    let weights = water.flow.xy;
    let xy = (water_xy(na) * weights.x + water_xy(nb) * weights.y) / max(weights.x + weights.y, 1e-4)
        * max(weights.x, weights.y);
    var tx = vec3<f32>(1.0, 0.0, 0.0) - n * n.x;
    if (length(tx) < 1e-3) {
        tx = vec3<f32>(0.0, 1.0, 0.0) - n * n.y;
    }
    tx = normalize(tx);
    let ty = cross(n, tx);
    let wn = normalize(n + tx * xy.x + ty * xy.y);
    let to_eye = globals.camera.xyz - in.world;
    let v = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_eye), length(to_eye) > 0.0);
    let r = reflect(-v, wn);
    let cube = textureSample(water_cube, water_sampler, r).rgb;
    // Schlick's fresnel.
    let cos_t = clamp(dot(wn, v), 0.0, 1.0);
    let fresnel = water.reflect.w + (1.0 - water.reflect.w) * pow(1.0 - cos_t, 5.0);
    // The reflection: the cube map, or the host sky's colour at the reflected direction's height.
    var refl = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, clamp(r.z * 0.5 + 0.5, 0.0, 1.0));
    if (water.reflect.z > 0.5) {
        refl = cube;
    }
    let grey = dot(refl, vec3<f32>(0.299, 0.587, 0.114));
    refl = mix(refl, vec3<f32>(grey), water.reflect.y);
    // The body: a puddle's colour and alpha from lane V1-TRANSLUCENT's rule; the pass's colour otherwise.
    let tinted = texel * material.color * vec4<f32>(material.tint.rgb, 1.0);
    let base = translucent_base(tinted, texel, material.translucent);
    var body = water.colour.rgb;
    var alpha = water.fade.y;
    var shape = 1.0;
    if (water.colour.w > 0.5) {
        body = base.rgb;
        alpha = base.a;
        shape = select(1.0, texel.r, material.translucent.x > 0.5);
    } else if (body.r < 0.0) {
        body = -body * globals.sky_lower.rgb;
    }
    // Lit as fs_main lights a surface: sun and sky, or the baked light where the instance has it.
    let sun_dir = normalize(globals.sun_dir.xyz);
    var indirect = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, wn.z * 0.5 + 0.5);
    if (in.l2.w > 1.5) {
        indirect = coefficient_0 * in.l2.xyz + coefficient_1 * in.l3.xyz;
    } else if (in.l2.w > 0.5) {
        indirect = in.s0 * in.l2.xyz + in.s1 * in.l3.xyz;
    }
    var visible = 1.0;
    if (in.l3.w > 1.5) {
        visible = smoothstep(0.5 - DISTANCE_FIELD_HALF_WIDTH, 0.5 + DISTANCE_FIELD_HALF_WIDTH, shadow_texel);
    } else if (in.l3.w > 0.5) {
        visible = shadow_texel;
    }
    let sun = globals.sun.rgb * max(dot(wn, sun_dir), 0.0) * visible;
    let lit = body * (indirect + sun) * globals.params.x;
    var glint_colour = water.glint.rgb;
    if (water.glint.r < 0.0) {
        glint_colour = globals.sun.rgb;
    }
    let glint = glint_colour * pow(max(dot(r, sun_dir), 0.0), water.fade.w) * visible * fresnel * globals.params.x;
    let w = mix(water.reflect.x, 1.0, fresnel);
    var rgb = mix(lit, refl, w) + glint;
    // The alpha: toward 1 at grazing inside the shape, then the depth fade.
    alpha = alpha + shape * (1.0 - water.fade.y) * fresnel;
    if (water.fade.x > 0.0) {
        let px = vec2<i32>(in.clip.xy);
        let depth = textureLoad(water_depth, px, 0);
        var thickness = 1e9;
        if (depth > 0.0) {
            let ndc = vec4<f32>(in.clip.x / water.screen.x * 2.0 - 1.0, 1.0 - in.clip.y / water.screen.y * 2.0, depth, 1.0);
            let h = water.inv_view_proj * ndc;
            let behind = h.xyz / h.w;
            thickness = max(length(behind) - length(in.world - globals.camera.xyz), 0.0);
        }
        alpha = alpha * clamp(thickness / water.fade.x, 0.0, 1.0);
    }
    // The material's fog parameters, then the scene's height fog (translucent mode).
    rgb = mix(rgb, water.fog.rgb, clamp(water.fog.a, 0.0, 1.0));
    let fogged = fog_apply(rgb, in.world, 1.0);
    return colour_output(vec4<f32>(fogged, clamp(alpha, 0.0, 1.0)));
}
"#;

/// The static part of a water slot's uniform, before the per-frame fields (`inv_view_proj`, clock, screen, fog).
pub fn uniform_bytes(m: &WaterMaterial, form: f32, cube: bool, puddle_mask: bool, fog: Option<([f32; 3], f32)>, frame: &FrameWater) -> Vec<u8> {
    let mut v: Vec<f32> = Vec::with_capacity(WATER_BYTES / 4);
    for col in &frame.inv_view_proj {
        v.extend(col.iter().map(|&x| x as f32));
    }
    let puddle = m.kind == Kind::Puddle;
    v.extend([m.colour[0], m.colour[1], m.colour[2], f32::from(u8::from(puddle && puddle_mask))]);
    v.extend([m.scales[0], m.scales[1], m.speed, f32::from(u8::from(m.world))]);
    v.extend([m.strengths[0], m.strengths[1], f32::from(u8::from(m.flowing)), form]);
    v.extend([m.reflect, m.desaturation, f32::from(u8::from(cube)), WATER_F0]);
    v.extend([m.depth_fade.unwrap_or(0.0), m.opacity, frame.time as f32, GLINT_POWER]);
    let (fc, fo) = fog.unwrap_or(([0.0; 3], 0.0));
    v.extend([fc[0], fc[1], fc[2], fo]);
    let g = m.glint.unwrap_or([-1.0, 0.0, 0.0]);
    v.extend([g[0], g[1], g[2], 0.0]);
    v.extend([frame.size.0 as f32, frame.size.1 as f32, 0.0, 0.0]);
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The per-frame inputs of the water uniforms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameWater {
    pub inv_view_proj: [[f64; 4]; 4],
    pub time: f64,
    pub size: (u32, u32),
}

impl FrameWater {
    pub fn new(view_proj: &Mat4, eye: [f32; 3], time: f64, size: (u32, u32)) -> FrameWater {
        let rel = crate::decals::relative_view_proj(view_proj, eye);
        let inv = crate::decals::invert(&rel).unwrap_or([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
        FrameWater { inv_view_proj: inv, time, size }
    }
}

/// A fog driver of a water slot: lane V1-ANIM's day-night drivers of `p_FogColor` / `p_FogOpacity`.
#[derive(Debug, Clone)]
struct FogDrivers {
    colour: Option<crate::material::animated::Driver>,
    opacity: Option<crate::material::animated::Driver>,
}

/// What the water pass uploaded (census).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaterUpload {
    /// Water slots in the plan, and those drawn by the water pass.
    pub slots: usize,
    pub drawn: usize,
    /// Slots by what their normal map and cube did: decoded, refused (with why).
    pub normals_decoded: usize,
    pub normals_missing: Vec<String>,
    pub cubes_decoded: usize,
    pub cubes_refused: Vec<String>,
    /// Slots whose fog parameters follow lane V1-ANIM's drivers.
    pub fog_driven: usize,
}

impl WaterUpload {
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "water drawn: {} of {} plan water slots by the water pass; normal maps decoded {}, cube maps decoded {}, \
             fog driven by the day-night Matinee {}",
            self.drawn, self.slots, self.normals_decoded, self.cubes_decoded, self.fog_driven
        )];
        for n in &self.normals_missing {
            out.push(format!("water no normal map: {n}"));
        }
        for c in &self.cubes_refused {
            out.push(format!("water cube refused (sky colour reflected): {c}"));
        }
        out
    }
}

struct WaterSlot {
    material: WaterMaterial,
    form: f32,
    normal: wgpu::TextureView,
    cube: Option<wgpu::TextureView>,
    puddle_mask: bool,
    buffer: wgpu::Buffer,
    fog: FogDrivers,
    group: Option<wgpu::BindGroup>,
}

/// The water pass's pipelines, per-slot textures and uniforms.
pub struct WaterGpu {
    pipelines: BTreeMap<(bool, bool), wgpu::RenderPipeline>,
    layout: Option<wgpu::BindGroupLayout>,
    sampler: Option<wgpu::Sampler>,
    black_cube: Option<wgpu::TextureView>,
    slots: BTreeMap<u32, WaterSlot>,
    pub upload: WaterUpload,
}

impl WaterGpu {
    /// The pass for `plan`'s water slots (none: an empty pass that binds nothing).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shared: &crate::terrain::layers::Shared<'_>,
        plan: &DrawPlan,
        textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
    ) -> WaterGpu {
        let mut out = WaterGpu {
            pipelines: BTreeMap::new(),
            layout: None,
            sampler: None,
            black_cube: None,
            slots: BTreeMap::new(),
            upload: WaterUpload::default(),
        };
        let water: Vec<(u32, &MaterialSlot, &WaterMaterial)> = plan
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((u32::try_from(i).ok()?, s, s.translucent.water.as_ref()?)))
            .collect();
        out.upload.slots = water.len();
        if water.is_empty() {
            return out;
        }
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(4, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water"),
            bind_group_layouts: &[Some(shared.layouts[0]), Some(shared.layouts[1]), Some(shared.layouts[2]), Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water"),
            source: wgpu::ShaderSource::Wgsl(format!("{}{WATER_SHADER}", shared.scene_source).into()),
        });
        for two_sided in [false, true] {
            for mirrored in [false, true] {
                let p = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("water"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: shared.buffers,
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: if mirrored { shared.front_face.1 } else { shared.front_face.0 },
                        cull_mode: (!two_sided).then_some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    // As the scene's translucent pipelines: the depth test, no depth write.
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: shared.depth_format,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Greater),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_water"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: shared.format,
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                out.pipelines.insert((two_sided, mirrored), p);
            }
        }
        out.sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: crate::settings::sampler_quality().anisotropy, // Lane R2-OPTIONS hook
            lod_min_clamp: crate::settings::sampler_quality().lod_min_clamp, // Lane R2-OPTIONS hook
            ..Default::default()
        }));
        let max_dimension = device.limits().max_texture_dimension_2d;
        let black = upload_cube(device, queue, 1, &[&[0, 0, 0, 255][..]; 6], false);
        out.black_cube = Some(black);
        let flat = crate::render::upload_rgba(device, queue, &[(1, 1, &[128, 128, 255, 255][..])], false).create_view(&Default::default());
        let mut cubes: BTreeMap<String, Result<wgpu::TextureView, String>> = BTreeMap::new();
        for (index, slot, m) in water {
            // The normal map, linear, with its form (lane V1-NORMAL's reading of the channels).
            let (normal, form) = match m.normal.as_deref().map(|p| (p, textures(p))) {
                Some((_, Ok(t))) => {
                    let chain = crate::render::mip_chain(&t, max_dimension);
                    let form = crate::material::normal::NormalForm::shader_value(crate::material::normal::form_of(&t));
                    if chain.is_empty() || form < 0.5 {
                        out.upload.normals_missing.push(format!("{}: {} has no usable mip or form", slot.path, t.path));
                        (flat.clone(), 0.0)
                    } else {
                        let levels: Vec<(u32, u32, &[u8])> =
                            chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                        out.upload.normals_decoded += 1;
                        (crate::render::upload_rgba(device, queue, &levels, false).create_view(&Default::default()), form)
                    }
                }
                Some((p, Err(e))) => {
                    out.upload.normals_missing.push(format!("{}: {p}: {e}", slot.path));
                    (flat.clone(), 0.0)
                }
                None => {
                    out.upload.normals_missing.push(format!("{}: no normal texture named", slot.path));
                    (flat.clone(), 0.0)
                }
            };
            let cube = match &m.cube {
                None => None,
                Some(c) => {
                    let decoded = cubes
                        .entry(c.path.clone())
                        .or_insert_with(|| decode_cube(device, queue, c, textures))
                        .clone();
                    match decoded {
                        Ok(v) => {
                            out.upload.cubes_decoded += 1;
                            Some(v)
                        }
                        Err(e) => {
                            out.upload.cubes_refused.push(format!("{}: {}: {e}", slot.path, c.path));
                            None
                        }
                    }
                }
            };
            let find = |n: &str| m.fog_drivers.iter().find(|d| d.parameter.eq_ignore_ascii_case(n)).cloned();
            let fog = FogDrivers { colour: find("p_FogColor"), opacity: find("p_FogOpacity") };
            if fog.colour.is_some() || fog.opacity.is_some() {
                out.upload.fog_driven += 1;
            }
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("water uniform"),
                size: WATER_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            out.upload.drawn += 1;
            out.slots.insert(
                index,
                WaterSlot {
                    material: m.clone(),
                    form,
                    normal,
                    cube,
                    puddle_mask: slot.translucent.masked(),
                    buffer,
                    fog,
                    group: None,
                },
            );
        }
        out.layout = Some(layout);
        out
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// This frame's uniforms and bind groups (the depth view is the opaque pass's, read in the translucent pass).
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, depth: &wgpu::TextureView, frame: &FrameWater) {
        let (Some(layout), Some(sampler), Some(black)) = (&self.layout, &self.sampler, &self.black_cube) else { return };
        for s in self.slots.values_mut() {
            let mut fog = s.material.fog;
            if let Some(d) = &s.fog.colour
                && let Some(v) = d.value(frame.time)
            {
                fog = Some((v, fog.map_or(0.0, |f| f.1)));
            }
            if let Some(d) = &s.fog.opacity
                && let Some(v) = d.value(frame.time)
            {
                fog = Some((fog.map_or([0.0; 3], |f| f.0), v[0]));
            }
            let bytes = uniform_bytes(&s.material, s.form, s.cube.is_some(), s.puddle_mask, fog, frame);
            queue.write_buffer(&s.buffer, 0, &bytes);
            s.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(s.cube.as_ref().unwrap_or(black)) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&s.normal) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: s.buffer.as_entire_binding() },
                ],
            }));
        }
    }

    /// The pipeline and group 3 of a water slot's draw, once [`WaterGpu::prepare`] ran this frame.
    pub fn binding(&self, material: Option<u32>, two_sided: bool, mirrored: bool) -> Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)> {
        let s = self.slots.get(&material?)?;
        Some((self.pipelines.get(&(two_sided, mirrored))?, s.group.as_ref()?))
    }

    /// Drops this frame's bind groups (they hold the depth view, which the next pass writes).
    pub fn finish_frame(&mut self) {
        for s in self.slots.values_mut() {
            s.group = None;
        }
    }
}

/// Decodes `cube`'s six faces through `textures`, checks them with `ow_assets::texture::check_cube_faces`, and
/// uploads them as one cube texture at their largest common size (one mip level), in the faces' colour space.
fn decode_cube(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cube: &CubeRef,
    textures: &mut dyn FnMut(&str) -> Result<TextureAsset, String>,
) -> Result<wgpu::TextureView, String> {
    let paths = cube.faces.as_ref().map_err(Clone::clone)?;
    let mut faces = Vec::with_capacity(6);
    for p in paths {
        faces.push(textures(p).map_err(|e| format!("face {p}: {e}"))?);
    }
    let (size, picks) = ow_assets::texture::check_cube_faces(&faces).map_err(|e| e.to_string())?;
    let srgb = crate::colour::space_of(&faces[0]).is_srgb();
    let data: Vec<&[u8]> = faces.iter().zip(picks).map(|(f, i)| f.mips[i].rgba.as_slice()).collect();
    Ok(upload_cube(device, queue, size, &data, srgb))
}

fn upload_cube(device: &wgpu::Device, queue: &wgpu::Queue, size: u32, faces: &[&[u8]], srgb: bool) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("water cube"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 6 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, rgba) in faces.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: u32::try_from(layer).unwrap_or(0) },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: Some(size) },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
    }
    texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() })
}

// ------------------------------------------------------------------------------------------------- the census run

/// `ow-host --game DIR --water-census MAP [MAP]...`.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--game DIR --water-census MAP [MAP]...`; any other flag is refused.
pub fn parse_args(args: &[std::ffi::OsString]) -> Result<CensusArgs, String> {
    let mut game = None;
    let mut maps = Vec::new();
    let mut census = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let value = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(std::path::PathBuf::from(value)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--water-census" => census = true,
            flag if flag.starts_with("--") => {
                return Err(format!("--water-census takes --game and map names only, not {flag}"));
            }
            map if census => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--water-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// Prints each map's census (module documentation); the exit code is 1 when a map fails to load.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match census_of(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                eprintln!("ow-host --water-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn census_of(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let scene =
        Scene::load_at(&mut defs, &mut space, &assets, &name, file.as_deref()).map_err(|e| format!("loading {map}: {e}"))?;
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let start = crate::draw::movers::read_start_visibility(&install.cooked, &scene);
    let visibility = crate::draw::movers::Visibility::new(start, false);
    let plan = DrawPlan::build_visible(&scene, Some(&library), None, Some(&visibility));
    let mut lines = census(&map, &library.water, Some(&plan));
    // Each cube's faces decoded and checked, as the renderer does.
    let mut seen = std::collections::BTreeSet::new();
    for e in library.water.materials.values() {
        let Some(c) = &e.material.cube else { continue };
        if !seen.insert(c.path.clone()) {
            continue;
        }
        let Ok(paths) = &c.faces else { continue };
        let faces: Result<Vec<TextureAsset>, String> =
            paths.iter().map(|p| crate::material::decode_texture(&defs, &scene, &library, p)).collect();
        let line = match faces {
            Ok(f) => match ow_assets::texture::check_cube_faces(&f) {
                Ok((size, _)) => format!(
                    "cube {}: faces decode, {size}x{size} common mip, format {}, top mip resident {}",
                    c.path,
                    f[0].format.name(),
                    f.iter().filter(|t| t.has_top_mip()).count()
                ),
                Err(e) => format!("cube {}: {e}", c.path),
            },
            Err(e) => format!("cube {}: {e}", c.path),
        };
        lines.push(format!("water {map}: {line}"));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests;
