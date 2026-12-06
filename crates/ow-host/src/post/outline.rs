//! Owner: lane V5-OUTLINE (BL2_MMO fork, visual parity plan). BL2's black ink outlines: the edge-detection entry of
//! the game's post-process chain, read from the packages, and the host's pass that draws it over the scene depth.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them and from the wgpu 30 API,
//! not from any listing or shader dump. Decision: `docs/decisions/2026-12/2026-12-06-10-ink-outlines-*`.
//!
//! **What the packages say** (read with `ow-package --exports`, `--properties` and `--payload` on the installed
//! game, 2026-12-06; every object below consumed its bytes exactly, no trailing bytes):
//! - `Startup.upk` holds the post-process chain [`CHAIN`] (`Engine.PostProcessChain`). Its `Effects` array names
//!   four entries, in order: an `AmbientOcclusionEffect`, an `EdgeDetectionPostProcessEffect`, an `FXAAEffect` and
//!   an `UberPostProcessEffect`. The two other Willow chains (`RyanScenePostProcess`,
//!   `WillowScenePostProcess_Cinematic`) hold no edge-detection entry.
//! - `Engine.EdgeDetectionPostProcessEffect` declares eight floats: `HFilterAxisCoeff`, `HFilterDiagCoeff`,
//!   `VFilterAxisCoeff`, `VFilterDiagCoeff`, `TexelOffset`, `SobelPower`, `NearDist`, `FarDist`. Its default object
//!   sets 2, 1, 2, 1, 1, 1, (0), 65000 and the scene depth priority group `SDPG_WorldPreAlphaPostProcess`; the
//!   chain's entry overrides `HFilterDiagCoeff` 5, `VFilterAxisCoeff` 1.2, `VFilterDiagCoeff` 1.2, `TexelOffset` 2.
//!   [`EdgeSettings::read`] reads them at run time through the definition store (class defaults applied);
//!   [`EdgeSettings::RECORDED`] keeps the values seen on 2026-12-06, used only when nothing was read.
//! - `Engine.Material` declares `bDisableEdgeDetection`. In the Sanctuary packages 41 base materials set it, nearly
//!   all of them translucent, additive or masked effects; the opaque or masked ones drawn before translucency
//!   include foliage (`Prop_Plants.Materials.Mat_LichenGrass`, `Mat_Shrub_01`). [`OutlineInputs::read`] reads it for
//!   every scene material through its parent chain.
//!
//! **What the pass does** (the host's reading; **UNVERIFIED** against the game, whose edge shader is native and
//! compiled into the shader cache, not read here: no bl-sdk live read and no REA decode were available to this
//! lane, and the shader cache was not disassembled):
//! - It runs where the depth priority group puts it: after the opaque and masked batches and the caller's world
//!   objects, before every translucent, additive and modulate instance. So translucency is never outlined, as no
//!   translucent material writes depth.
//! - It reads the scene depth only (reverse-Z, `near / z`; no normal target is added, so the scene pipelines and the
//!   other lanes' pipelines that draw into the scene pass keep their single colour target). Creases, where a normal
//!   target would help, are found from the depth's second differences: on any plane `near / z` is affine in screen
//!   space, so a planar run of three samples has a zero second difference whatever its slope or distance, and a
//!   crease or silhouette has one. For three samples `a`, `c`, `b` the measure is
//!   `|(b - c) - (c - a)| / (|b - c| + |c - a| + eps)`, in 0..1 and scale-free ([`crease`]).
//! - The samples sit `TexelOffset` pixels apart on a 3x3 grid. The four coefficients weigh the measure in the
//!   places a Sobel kernel's weights sit: the horizontal sum takes each row's measure along the row, the centre row
//!   by `HFilterAxisCoeff` and the rows above and below by `HFilterDiagCoeff`; the vertical sum takes the columns
//!   with the V coefficients. Each sum is divided by its own weights (`axis + 2 diag`), so the coefficients shape
//!   the kernel and one threshold serves both directions: taken as raw gains, the packages' values (12 against 3.6)
//!   dropped nearly every horizontal line in the host's capture. That a coefficient is a row weight of that kind,
//!   and the division, are readings of the names, UNVERIFIED.
//! - The magnitude `sqrt(h^2 + v^2)` goes through a host threshold ([`EDGE_THRESHOLD`], [`EDGE_SOFTNESS`]), then
//!   `pow(.., SobelPower)`; ink fades linearly from full at `NearDist` to none at `FarDist`, by the nearest of the
//!   nine samples (UNVERIFIED: the game may cut off, or fade otherwise).
//! - No ink is drawn where any of the nine samples shows a material with `bDisableEdgeDetection` (a mask drawn by
//!   the scene renderer before this pass). UNVERIFIED: how the game masks it is not read.
//! - The ink is [`INK`], blended over the scene by its edge strength.
//!
//! Status: the host drew this; it is not claimed to look like the game until a real-game reference capture
//! (lane V0) is compared.

use ow_core::ObjectPath;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use crate::frame::Mat4;
use crate::scene::{Scene, read, read_bool, read_float, read_object, read_objects};

/// The post-process chain the edge settings come from: the one Willow chain holding an edge-detection entry. That
/// it is the chain the game draws gameplay with is taken from its name and contents (the engine's default chain is
/// named by an ini file the installed overlay does not hold); UNVERIFIED.
pub const CHAIN: &str = "WillowEngineMaterials.WillowScenePostProcess";
/// The edge-detection effect class.
pub const EFFECT_CLASS: &str = "Engine.EdgeDetectionPostProcessEffect";
/// The base material class, whose `bDisableEdgeDetection` opts a material out.
const MATERIAL_CLASS: &str = "Engine.Material";
/// The material instance class (a chain link: `Parent`).
const INSTANCE_CLASS: &str = "Engine.MaterialInstance";
/// The longest parent chain followed.
const MAX_CHAIN: usize = 16;

/// The format of the mask the scene renderer draws the opted-out materials into.
pub const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Host choice: the edge magnitude at which ink starts (a full silhouette or sharp crease across the kernel scores
/// about 1 in its direction). Picked on the host's Sanctuary captures, where it inks silhouettes and sharp creases
/// and leaves a tessellated dome's facets clean. UNVERIFIED (the game's threshold, if any, is in its native shader,
/// not read).
pub const EDGE_THRESHOLD: f32 = 0.3;
/// Host choice: the magnitude range over which ink goes from none to full, above [`EDGE_THRESHOLD`]. UNVERIFIED.
pub const EDGE_SOFTNESS: f32 = 0.3;
/// Host choice: the crease measure's noise floor, relative to the largest of its three depths; at 1e-3 the host's
/// captures inked coplanar, overlapping floor meshes as dotted seams. UNVERIFIED.
pub const DEPTH_EPSILON: f32 = 4.0e-3;
/// Host choice: the ink, linear RGB and opacity: black, fully opaque at full strength. UNVERIFIED (the game's edge
/// colour and how it combines with the scene are not read).
pub const INK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Bytes of the pass's uniform: four `vec4`s.
const PARAMS_BYTES: u64 = 64;

/// The edge-detection entry's values (module documentation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeSettings {
    pub h_axis: f32,
    pub h_diag: f32,
    pub v_axis: f32,
    pub v_diag: f32,
    /// Pixels between samples.
    pub texel_offset: f32,
    pub sobel_power: f32,
    /// uu.
    pub near_dist: f32,
    pub far_dist: f32,
    /// `bShowInGame`: false draws no ink.
    pub show_in_game: bool,
}

impl EdgeSettings {
    /// The values the installed game's chain entry gave on 2026-12-06 (class defaults applied), used only when the
    /// packages were not read (a plan built without a material library, the tests' plans).
    pub const RECORDED: EdgeSettings = EdgeSettings {
        h_axis: 2.0,
        h_diag: 5.0,
        v_axis: 1.2,
        v_diag: 1.2,
        texel_offset: 2.0,
        sobel_power: 1.0,
        near_dist: 0.0,
        far_dist: 65000.0,
        show_in_game: true,
    };

    /// The edge-detection entry of [`CHAIN`]'s `Effects`, read through `defs`. `Ok(None)` when the chain holds no
    /// such entry; `Err` when the chain or a value cannot be read.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace) -> Result<Option<EdgeSettings>, String> {
        let effect_class = defs.class_id(space, EFFECT_CLASS).map_err(|e| e.to_string())?;
        let path = ObjectPath::parse(CHAIN).map_err(|e| e.to_string())?;
        let chain = defs
            .find(space, &path)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("{CHAIN} is not in the packages"))?;
        defs.ensure_loaded(space, chain).map_err(|e| e.to_string())?;
        for effect in read_objects(space, chain, "Effects")?.into_iter().flatten() {
            defs.ensure_loaded(space, effect).map_err(|e| e.to_string())?;
            let class = space.heap.get(effect).map_err(|e| e.to_string())?.class;
            if !space.classes.is_child_of(class, effect_class) {
                continue;
            }
            let f = |name| read_float(space, effect, name);
            return Ok(Some(EdgeSettings {
                h_axis: f("HFilterAxisCoeff")?,
                h_diag: f("HFilterDiagCoeff")?,
                v_axis: f("VFilterAxisCoeff")?,
                v_diag: f("VFilterDiagCoeff")?,
                texel_offset: f("TexelOffset")?,
                sobel_power: f("SobelPower")?,
                near_dist: f("NearDist")?,
                far_dist: f("FarDist")?,
                show_in_game: read_bool(space, effect, "bShowInGame")?,
            }));
        }
        Ok(None)
    }

    /// The sample spacing in whole pixels (at least one).
    pub fn spacing(&self) -> u32 {
        if self.texel_offset.is_finite() && self.texel_offset >= 1.0 {
            self.texel_offset.round().min(64.0) as u32
        } else {
            1
        }
    }
}

/// Where the settings came from.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum SettingsSource {
    /// Not read: [`EdgeSettings::RECORDED`] is drawn.
    #[default]
    NotRead,
    /// Read from [`CHAIN`].
    Read(EdgeSettings),
    /// The chain holds no edge-detection entry: no ink.
    NoEntry,
    /// The read failed (the reason): [`EdgeSettings::RECORDED`] is drawn.
    Failed(String),
}

/// What the scene renderer needs to draw the outlines: the settings, and the materials that opt out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OutlineInputs {
    pub source: SettingsSource,
    /// The scene materials whose base material sets `bDisableEdgeDetection`, by object path.
    pub disabled: Vec<String>,
    /// Scene materials whose chain was read to its base, and those whose chain could not be read.
    pub materials_read: usize,
    pub materials_failed: usize,
}

impl OutlineInputs {
    /// Reads the settings and every scene material's opt-out through `defs` and `space` (the store and space the
    /// scene was loaded with).
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &Scene) -> OutlineInputs {
        let source = match EdgeSettings::read(defs, space) {
            Ok(Some(s)) => SettingsSource::Read(s),
            Ok(None) => SettingsSource::NoEntry,
            Err(e) => SettingsSource::Failed(e),
        };
        let mut inputs = OutlineInputs {
            source,
            ..OutlineInputs::default()
        };
        for path in scene.materials.keys() {
            match disables_edges(defs, space, path) {
                Ok(disabled) => {
                    inputs.materials_read += 1;
                    if disabled {
                        inputs.disabled.push(path.clone());
                    }
                }
                Err(_) => inputs.materials_failed += 1,
            }
        }
        inputs
    }

    /// The settings to draw with: `None` for no ink (no entry in the chain, or `bShowInGame` false).
    pub fn settings(&self) -> Option<EdgeSettings> {
        let s = match &self.source {
            SettingsSource::Read(s) => *s,
            SettingsSource::NoEntry => return None,
            SettingsSource::NotRead | SettingsSource::Failed(_) => EdgeSettings::RECORDED,
        };
        s.show_in_game.then_some(s)
    }

    /// Whether material `path` opts out.
    pub fn is_disabled(&self, path: &str) -> bool {
        self.disabled.iter().any(|p| p == path)
    }

    /// One line for a run's log.
    pub fn summary(&self) -> String {
        let source = match &self.source {
            SettingsSource::NotRead => "settings not read, recorded values drawn".to_string(),
            SettingsSource::Read(s) => format!(
                "settings read from {CHAIN}: H {}/{}, V {}/{}, offset {}, power {}, {}..{} uu",
                s.h_axis, s.h_diag, s.v_axis, s.v_diag, s.texel_offset, s.sobel_power, s.near_dist, s.far_dist
            ),
            SettingsSource::NoEntry => format!("{CHAIN} has no edge-detection entry: no ink"),
            SettingsSource::Failed(e) => format!("settings not read ({e}), recorded values drawn"),
        };
        format!(
            "{source}; {} materials read, {} opt out of edge detection, {} unread",
            self.materials_read,
            self.disabled.len(),
            self.materials_failed
        )
    }
}

/// Whether the base material of the chain from `path` sets `bDisableEdgeDetection`.
fn disables_edges(defs: &mut DefStore, space: &mut ObjectSpace, path: &str) -> Result<bool, String> {
    let instance = defs.class_id(space, INSTANCE_CLASS).map_err(|e| e.to_string())?;
    let base = defs.class_id(space, MATERIAL_CLASS).map_err(|e| e.to_string())?;
    let object = ObjectPath::parse(path).map_err(|e| e.to_string())?;
    let mut cursor: Option<ObjRef> = defs.find(space, &object).map_err(|e| e.to_string())?;
    for _ in 0..MAX_CHAIN {
        let Some(m) = cursor else {
            return Err("the chain ends before a base material".into());
        };
        defs.ensure_loaded(space, m).map_err(|e| e.to_string())?;
        let class = space.heap.get(m).map_err(|e| e.to_string())?.class;
        if space.classes.is_child_of(class, base) {
            return match read(space, m, "bDisableEdgeDetection")? {
                Some(Value::Bool(b)) => Ok(*b),
                Some(v) => Err(format!("bDisableEdgeDetection is a {}", v.kind_name())),
                None => Err("the class declares no bDisableEdgeDetection".into()),
            };
        }
        if !space.classes.is_child_of(class, instance) {
            return Err("a material class outside Material and MaterialInstance".into());
        }
        cursor = read_object(space, m, "Parent")?;
    }
    Err(format!("a chain longer than {MAX_CHAIN} parents"))
}

/// The crease measure of three depths `a`, `c`, `b` in a row (module documentation): 0 on any plane, toward 1 at a
/// crease or silhouette. `eps` is the absolute noise floor.
pub fn crease(a: f32, c: f32, b: f32, eps: f32) -> f32 {
    let (d1, d2) = (c - a, b - c);
    let den = d1.abs() + d2.abs() + eps;
    if den > 0.0 { (d2 - d1).abs() / den } else { 0.0 }
}

/// The near plane of a reverse-Z infinite projection, read from `view_proj`: with clip z = near and clip w = view z,
/// the third row of `projection x view` is `(0, 0, 0, near)` for an affine view ([`crate::frame`]).
pub fn near_plane(view_proj: &Mat4) -> f32 {
    let near = view_proj.cols[3][2];
    if near.is_finite() && near > 0.0 {
        near
    } else {
        crate::camera::NEAR
    }
}

/// The pass's uniform bytes: coefficients; spacing, power, near and far distance; threshold, softness, epsilon,
/// near plane; ink.
pub fn params_bytes(s: &EdgeSettings, near: f32) -> Vec<u8> {
    let values = [
        s.h_axis,
        s.h_diag,
        s.v_axis,
        s.v_diag,
        s.spacing() as f32,
        s.sobel_power,
        s.near_dist,
        s.far_dist,
        EDGE_THRESHOLD,
        EDGE_SOFTNESS,
        DEPTH_EPSILON,
        near,
        INK[0],
        INK[1],
        INK[2],
        INK[3],
    ];
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

const SHADER: &str = r#"
struct Params {
    // HFilterAxisCoeff, HFilterDiagCoeff, VFilterAxisCoeff, VFilterDiagCoeff
    coeff: vec4<f32>,
    // spacing (pixels), SobelPower, NearDist, FarDist
    shape: vec4<f32>,
    // threshold, softness, epsilon, near plane
    host: vec4<f32>,
    ink: vec4<f32>,
};

@group(0) @binding(0) var depth_tex: texture_depth_2d;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var<uniform> p: Params;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole target.
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn depth_at(c: vec2<i32>, size: vec2<i32>) -> f32 {
    return textureLoad(depth_tex, clamp(c, vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0);
}

fn mask_at(c: vec2<i32>, size: vec2<i32>) -> f32 {
    return textureLoad(mask_tex, clamp(c, vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0).r;
}

fn crease(a: f32, c: f32, b: f32) -> f32 {
    let d1 = c - a;
    let d2 = b - c;
    let eps = max(p.host.z * max(max(a, b), c), 1.0e-20);
    return abs(d2 - d1) / (abs(d1) + abs(d2) + eps);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let c = vec2<i32>(pos.xy);
    let o = max(i32(p.shape.x), 1);
    var d: array<f32, 9>;
    var masked = 0.0;
    var nearest = 0.0;
    for (var j = 0; j < 3; j = j + 1) {
        for (var i = 0; i < 3; i = i + 1) {
            let at = c + vec2<i32>((i - 1) * o, (j - 1) * o);
            let v = depth_at(at, size);
            d[j * 3 + i] = v;
            nearest = max(nearest, v);
            masked = max(masked, mask_at(at, size));
        }
    }
    if (masked > 0.5 || nearest <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    // Rows (along x) for the horizontal sum, columns (along y) for the vertical sum, weighted where a Sobel
    // kernel's weights sit: the centre row or column by the axis coefficient, the outer ones by the diagonal one.
    // Each sum over its own weights, so the coefficients shape the kernel and the threshold applies to both.
    let h = (p.coeff.x * crease(d[3], d[4], d[5])
        + p.coeff.y * (crease(d[0], d[1], d[2]) + crease(d[6], d[7], d[8])))
        / max(p.coeff.x + 2.0 * p.coeff.y, 1.0e-6);
    let v = (p.coeff.z * crease(d[1], d[4], d[7])
        + p.coeff.w * (crease(d[0], d[3], d[6]) + crease(d[2], d[5], d[8])))
        / max(p.coeff.z + 2.0 * p.coeff.w, 1.0e-6);
    let magnitude = sqrt(h * h + v * v);
    var edge = clamp((magnitude - p.host.x) / max(p.host.y, 1.0e-6), 0.0, 1.0);
    edge = pow(edge, max(p.shape.y, 1.0e-3));
    // Linear fade by the nearest sample's distance, full at NearDist, none at FarDist.
    let z = p.host.w / nearest;
    let span = max(p.shape.w - p.shape.z, 1.0e-3);
    let fade = 1.0 - clamp((z - p.shape.z) / span, 0.0, 1.0);
    return vec4<f32>(p.ink.rgb, p.ink.a * edge * fade);
}
"#;

/// The GPU side: the pass's pipeline, its uniform, the mask target and the bind group over the scene depth.
pub struct OutlinePass {
    settings: Option<EdgeSettings>,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    /// The mask view and the bind group, with the size and the depth view they were made for.
    target: Option<(wgpu::TextureView, wgpu::BindGroup, (u32, u32), wgpu::TextureView)>,
}

impl OutlinePass {
    /// The pass for `format` targets drawing with `inputs`' settings.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, inputs: &OutlineInputs) -> OutlinePass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("outline shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline"),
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
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Ink over the scene by its strength; the target's alpha is kept.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline params"),
            size: PARAMS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        OutlinePass {
            settings: inputs.settings(),
            pipeline,
            layout,
            params,
            target: None,
        }
    }

    /// Whether the pass draws anything (module documentation: no entry or `bShowInGame` false draws none).
    pub fn active(&self) -> bool {
        self.settings.is_some()
    }

    /// Makes the mask target and the bind group for a `size` frame over `depth` (made again on a size change), and
    /// writes the uniform for `view_proj`. Returns the mask view to draw the opted-out materials into.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        depth: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
    ) -> Option<wgpu::TextureView> {
        let settings = self.settings?;
        queue.write_buffer(&self.params, 0, &params_bytes(&settings, near_plane(view_proj)));
        if let Some((mask, _, s, d)) = &self.target
            && *s == size
            && d == depth
        {
            return Some(mask.clone());
        }
        let mask = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("outline mask"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: MASK_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outline"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mask),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.params.as_entire_binding(),
                },
            ],
        });
        self.target = Some((mask.clone(), group, size, depth.clone()));
        Some(mask)
    }

    /// Draws the ink over `target` from the depth and mask [`OutlinePass::prepare`] bound.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let (Some(_), Some((_, group, _, _))) = (self.settings, &self.target) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("outline"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests;
