//! Owner: lane V4-DECALS (BL2_MMO fork, visual parity plan). Decals: the placed `DecalActor` decals of a map, read
//! from its levels with a census, and every decal (placed, or spawned by combat through [`Decals::spawn`]) projected
//! onto the scene's depth after the opaque pass.
//!
//! AI-assisted (Claude Code). Written from the packages as the repo's readers decode them, from UE3's public
//! description of decals (the UDK `DecalComponent` properties and decal pages) and from the wgpu 30 API; not from any
//! listing or shader dump. Decision: `docs/decisions/2026-12/2026-12-06-*-decals-*`. **All of it is UNVERIFIED
//! against the running game** ("the host drew this"; no bl-sdk live read and no REA were available, neither being
//! installed here).
//!
//! **What is read** ([`SceneDecals::read`]). Every export of the scene's levels whose class name holds `Decal` is
//! counted by class. Each `Engine.DecalComponent` under `TheWorld.PersistentLevel` is loaded with the component prefix
//! through the store (so what it does not serialize keeps the class default) and its owner actor (the export's outer)
//! with the placed-actor prefix: `Width`, `Height`, `NearPlane`, `FarPlane`, `TileX/Y`, `OffsetX/Y`,
//! `DecalRotation`, `BackfaceAngle`, the `bProjectOn*` receiver flags, `bProjectOnBackfaces`, `bStaticDecal`,
//! `bMovableDecal`, `DecalMaterial`, and the projection frame `HitLocation` / `HitNormal` / `HitTangent` /
//! `HitBinormal`. BL2's `DecalComponent` declares no `Thickness`; the box depth is `NearPlane..FarPlane`.
//!
//! **The frame** ([`DecalFrame`]). The serialized `HitLocation` / `HitNormal` / `HitTangent` frame is used. On every
//! placed decal of the three test maps (Sanctuary 293, Glacial 19, Frost 103) it equals the owner actor's own frame:
//! `HitLocation` = `Location`, `HitNormal` = -X, `HitTangent` = -Y and `HitBinormal` = +Z of the actor's rotation, so
//! `HitBinormal` = `HitNormal` x `HitTangent`. The actor's frame is the fallback when no usable `HitNormal` is
//! serialized (none on the test maps), and a decal whose serialized frame differs from its actor's is counted. Package
//! evidence, not a reading of the game's code: UNVERIFIED.
//!
//! **The box** ([`DecalShape`]): a point `p` is decaled when, with `d = p - HitLocation`, `|d.T| <= Width / 2`,
//! `|d.B| <= Height / 2` and `NearPlane <= -d.N <= FarPlane` (the decal projects along `-HitNormal`, into the surface
//! it was placed on). The baked vertices of receivers in world space fill exactly that rectangle (a structural oracle:
//! their extents meet `Width` and `Height`), so width runs along the tangent and height along the binormal, centred.
//! The depth range is UDK's description; a tolerance of [`DEPTH_TOLERANCE`] uu either side is a host choice (floors
//! are placed with the surface exactly at `NearPlane` 0).
//!
//! **Texture coordinates** ([`DecalShape::uv`]): `(0.5 - u, 0.5 - v)` from the box's centre, `u` along the tangent in
//! widths, `v` along the binormal in heights, turned by `DecalRotation` degrees, times `TileX/Y`, plus `OffsetX/Y`.
//! The baked receivers' float pair after the packed tangents is not a decal coordinate (fitted against the eight
//! axis-aligned orientations, none matched), so nothing in the packages pins the orientation; it was picked so that
//! lettering on the graffiti decals reads unmirrored in the host's capture. UNVERIFIED.
//!
//! **Baked receivers** ([`parse_static_receivers`]): a static decal serializes, after its tags, the receivers it was
//! cooked against: a count, then per receiver the receiver component's export index, the clipped vertices (element
//! size 28, a count, the bytes; a vertex's first 12 bytes its position), the indices (element size 2, a count, the
//! bytes), the triangle count, a light map as `crate::lightmap::parse_light_map` reads one, and three 32-bit words
//! not read. Fitted with structural oracles: every element size is 28 and 2, every index is below the vertex count,
//! the index count is three times the triangle count (or both buffers are empty), a per-vertex light map holds one
//! sample per vertex, and the bytes are consumed exactly. Fitted on the three test maps; UNVERIFIED as the format.
//! The renderer does not draw from them (they hold no decal texture coordinate, and spawned decals have none): they
//! are a census and an oracle for the box.
//!
//! **Drawing** ([`DecalGpu`]): screen-space projection over the depth buffer, chosen over clipping receiver geometry
//! because the same path draws spawned decals (which have no baked receivers), costs nothing per receiver mesh, and
//! needs no CPU clipping when a decal moves. Each decal is a screen rectangle (its box's projected bounds; the whole
//! screen when the box reaches behind the eye); the fragment reconstructs the world position from the depth (relative
//! to the eye, for precision), takes it into the decal's frame, discards it outside the box, and discards back-facing
//! receivers (the receiver's normal from the position's screen derivatives, against `BackfaceAngle`) unless
//! `bProjectOnBackfaces`. The pass runs after the opaque and masked batches and before the caller's world objects
//! (the skinned pawns), the ink outlines and translucency, so a pawn drawn over a decal hides it: skeletal receivers
//! are never decaled, which `bProjectOnSkeletalMeshes` (false on every placed decal of the three maps) asks for. BSP,
//! static mesh and terrain receivers cannot be told apart on the depth buffer: a decal whose flags leave one of them
//! out is still drawn on all three (counted as `receiver flags not honoured`).
//!
//! **Material** ([`DecalLayer::prepare`]): the decal material's look is picked exactly as an emitter's
//! (`crate::particles::render::LookSet`): the diffuse rules (lane V0-GREY), the parameter tint (V1-PARAMS), the mask
//! and opacity sources (V1-TRANSLUCENT), the emissive candidates (V1-EMISSIVE). The blend is the material's:
//! translucent alpha over, additive, modulate (`lerp(1, colour, alpha)` times what is behind), masked tested against
//! the clip value. Two kinds of look the emitter rules would draw are left out on decals ([`decal_refusal`]): a
//! texture from a channel-packed composite (`_Comp`, whose R, G and B are separate masks; which one a material reads
//! is in its stripped graph), and a translucent look whose only texture has no alpha. A lit decal material takes the host's sun-and-sky rule at the receiver's normal, times the scene
//! exposure (the rule lane V2-PAWNS's skin shader copies): no shadow map, light map or fog is applied to it, so a lit
//! decal in shade draws brighter than its wall (a host limit, listed). Modulate, additive and unlit decals take no
//! light.
//!
//! **Combat decals** ([`Decals::spawn`]): the entry point lane V4-COMBATFX will call: a material path, a frame, a
//! size and a lifetime. A spawned decal draws like a placed one until its lifetime runs out ([`Decals::step`]); at
//! most [`MAX_SPAWNED`] live at once, the oldest replaced first (the game's `DecalManager` pool size is not read).
//! Its material must have a look ([`DecalLayer::prepare`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ow_core::units::Rotator;
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::prefix::PropertyPrefix;
use ow_package::props::{self, NoArrayTypes};

use crate::draw::MaterialSlot;
use crate::frame::Mat4;
use crate::material::MaterialLibrary;
use crate::particles::render::{AlphaFrom, LookSet, Mode};
use crate::scene::{Scene, read_bool, read_float, read_object, read_rotator, read_vector};

/// The class of the placed decal's component.
pub const COMPONENT_CLASS: &str = "Engine.DecalComponent";
/// Spawned decals alive at once (a host choice: the game's `DecalManager` pool size is not read).
pub const MAX_SPAWNED: usize = 256;
/// uu either side of the box's depth range still decaled (a host choice; floors sit exactly at `NearPlane` 0).
pub const DEPTH_TOLERANCE: f32 = 1.0;
/// Bytes of one baked receiver vertex (the oracle's element size).
pub const RECEIVER_VERTEX_BYTES: usize = 28;

// ------------------------------------------------------------------------------------------------- small vectors

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn norm(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(a, a).sqrt();
    (l > 1e-6 && l.is_finite()).then(|| scale(a, 1.0 / l))
}

// ------------------------------------------------------------------------------------------------------ geometry

/// Where a decal projects from: its origin, the surface normal it was placed against (the decal projects along
/// `-normal`), and the tangent and binormal its width and height run along.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecalFrame {
    pub location: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub binormal: [f32; 3],
}

impl DecalFrame {
    /// The frame of a decal actor at `location` turned by `rotation`: normal -X, tangent -Y, binormal +Z (the
    /// relation the three test maps' serialized frames hold; module documentation).
    pub fn from_actor(location: [f32; 3], rotation: Rotator) -> DecalFrame {
        let [x, y, z] = ow_assets::placement::rotator_axes(rotation).map(|r| r.map(|v| v as f32));
        DecalFrame { location, normal: scale(x, -1.0), tangent: scale(y, -1.0), binormal: z }
    }

    /// A frame from a hit: the surface normal and a tangent (made perpendicular to the normal); the binormal is
    /// `normal x tangent`. `None` when either is zero or they are parallel.
    pub fn from_hit(location: [f32; 3], normal: [f32; 3], tangent: [f32; 3]) -> Option<DecalFrame> {
        let n = norm(normal)?;
        let t = norm(sub(tangent, scale(n, dot(tangent, n))))?;
        Some(DecalFrame { location, normal: n, tangent: t, binormal: cross(n, t) })
    }

    /// A frame from a hit with no preferred tangent (a bullet hole): a tangent perpendicular to `normal`, turned
    /// `roll_degrees` about it.
    pub fn facing(location: [f32; 3], normal: [f32; 3], roll_degrees: f32) -> Option<DecalFrame> {
        let n = norm(normal)?;
        let helper = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let t0 = norm(cross(helper, n))?;
        let b0 = cross(n, t0);
        let (s, c) = roll_degrees.to_radians().sin_cos();
        DecalFrame::from_hit(location, n, add(scale(t0, c), scale(b0, s)))
    }

    fn is_finite(&self) -> bool {
        [self.location, self.normal, self.tangent, self.binormal].iter().flatten().all(|v| v.is_finite())
    }
}

/// A decal's box size: width along the tangent, height along the binormal, and the depth range along `-normal`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecalSize {
    pub width: f32,
    pub height: f32,
    pub near: f32,
    pub far: f32,
}

/// Which receivers a decal's flags ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receivers {
    pub bsp: bool,
    pub static_meshes: bool,
    pub terrain: bool,
    pub skeletal: bool,
    pub backfaces: bool,
}

impl Default for Receivers {
    /// What a spawned decal projects on: the world's surfaces, front faces only.
    fn default() -> Receivers {
        Receivers { bsp: true, static_meshes: true, terrain: true, skeletal: false, backfaces: false }
    }
}

/// Everything the renderer needs of one decal but its material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecalShape {
    pub frame: DecalFrame,
    pub size: DecalSize,
    pub tile: [f32; 2],
    pub offset: [f32; 2],
    pub rotation_degrees: f32,
    /// A receiver whose normal's dot with the decal's normal is below this is back-facing (`BackfaceAngle`).
    pub backface_dot: f32,
    pub receivers: Receivers,
}

impl DecalShape {
    /// A plain shape: tile 1, no offset or rotation, the `BackfaceAngle` every placed decal of the test maps
    /// serializes (0.001).
    pub fn new(frame: DecalFrame, size: DecalSize) -> DecalShape {
        DecalShape {
            frame,
            size,
            tile: [1.0, 1.0],
            offset: [0.0, 0.0],
            rotation_degrees: 0.0,
            backface_dot: 0.001,
            receivers: Receivers::default(),
        }
    }

    /// Why the shape cannot be drawn: a non-finite value, a zero or negative extent, or an empty depth range.
    pub fn refusal(&self) -> Option<&'static str> {
        let s = &self.size;
        let numbers = [s.width, s.height, s.near, s.far, self.tile[0], self.tile[1], self.offset[0], self.offset[1]];
        if !self.frame.is_finite() || !numbers.iter().all(|v| v.is_finite()) || !self.rotation_degrees.is_finite() {
            Some("a non-finite frame or size")
        } else if s.width <= 0.0 || s.height <= 0.0 {
            Some("a zero width or height")
        } else if s.far <= s.near {
            Some("FarPlane not past NearPlane")
        } else {
            None
        }
    }

    /// `p` in the box's terms: `(u, v, depth)`, `u` and `v` in widths and heights from the centre, depth in uu
    /// along `-normal`.
    pub fn local(&self, p: [f32; 3]) -> [f32; 3] {
        let d = sub(p, self.frame.location);
        [dot(d, self.frame.tangent) / self.size.width, dot(d, self.frame.binormal) / self.size.height, -dot(d, self.frame.normal)]
    }

    /// Whether `p` is inside the box (with [`DEPTH_TOLERANCE`] on the depth).
    pub fn contains(&self, p: [f32; 3]) -> bool {
        let [u, v, z] = self.local(p);
        u.abs() <= 0.5 + 1e-4
            && v.abs() <= 0.5 + 1e-4
            && z >= self.size.near - DEPTH_TOLERANCE
            && z <= self.size.far + DEPTH_TOLERANCE
    }

    /// The texture coordinate at `p` (module documentation; the shader's fragment computes the same).
    pub fn uv(&self, p: [f32; 3]) -> [f32; 2] {
        let [u, v, _] = self.local(p);
        let (s, c) = self.rotation_degrees.to_radians().sin_cos();
        let (ru, rv) = (u * c - v * s, u * s + v * c);
        [(0.5 - ru) * self.tile[0] + self.offset[0], (0.5 - rv) * self.tile[1] + self.offset[1]]
    }

    /// The box's eight corners (depth range widened by [`DEPTH_TOLERANCE`]).
    pub fn corners(&self) -> [[f32; 3]; 8] {
        let f = &self.frame;
        let mut out = [[0.0; 3]; 8];
        for (i, c) in out.iter_mut().enumerate() {
            let u = if i & 1 == 0 { -0.5 } else { 0.5 } * self.size.width;
            let v = if i & 2 == 0 { -0.5 } else { 0.5 } * self.size.height;
            let z = if i & 4 == 0 { self.size.near - DEPTH_TOLERANCE } else { self.size.far + DEPTH_TOLERANCE };
            *c = add(add(add(f.location, scale(f.tangent, u)), scale(f.binormal, v)), scale(f.normal, -z));
        }
        out
    }

    /// The box's bounds on screen as NDC `(x0, y0, x1, y1)` through `view_proj`: the whole screen when a corner is
    /// at or behind the eye's plane, `None` when the box is wholly behind the eye or off screen.
    pub fn screen_rect(&self, view_proj: &Mat4) -> Option<[f32; 4]> {
        let mut rect = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut behind = 0;
        for c in self.corners() {
            let p = view_proj.apply([c[0], c[1], c[2], 1.0]);
            if p[3] <= 1e-3 {
                behind += 1;
                continue;
            }
            let (x, y) = (p[0] / p[3], p[1] / p[3]);
            rect = [rect[0].min(x), rect[1].min(y), rect[2].max(x), rect[3].max(y)];
        }
        if behind == 8 {
            return None;
        }
        if behind > 0 {
            return Some([-1.0, -1.0, 1.0, 1.0]);
        }
        let clipped = [rect[0].max(-1.0), rect[1].max(-1.0), rect[2].min(1.0), rect[3].min(1.0)];
        (clipped[0] < clipped[2] && clipped[1] < clipped[3]).then_some(clipped)
    }
}

// ----------------------------------------------------------------------------------------------- baked receivers

/// One baked receiver of a static decal (module documentation).
#[derive(Debug, Clone, PartialEq)]
pub struct RawReceiver {
    /// The receiver component's export index in the decal's file.
    pub component: i32,
    pub positions: Vec<[f32; 3]>,
    pub indices: usize,
    pub triangles: i32,
    /// "none", "vertex" or "texture".
    pub light_map: &'static str,
    /// The three words after the light map, not read.
    pub trailer: [i32; 3],
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| format!("{n} bytes wanted at byte {} of a {}-byte tail", self.at, self.bytes.len()))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn word(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// An element-size-prefixed array: the size must be `element`; returns the count, which must fit.
    fn sized(&mut self, element: usize, what: &str) -> Result<usize, String> {
        let size = self.word()?;
        if usize::try_from(size).ok() != Some(element) {
            return Err(format!("{what}: element size {size}, not {element}"));
        }
        let n = self.word()?;
        let n = usize::try_from(n).map_err(|_| format!("{what}: a negative count {n}"))?;
        if n.checked_mul(element).is_none_or(|b| b > self.bytes.len() - self.at) {
            return Err(format!("{what}: {n} elements past the tail"));
        }
        Ok(n)
    }
}

/// Parses a static decal's untagged tail (module documentation); `tail_at` is its absolute position in the file (a
/// per-vertex light map's bulk arrays carry their own position). `Err` unless the bytes are consumed exactly.
pub fn parse_static_receivers(tail: &[u8], tail_at: usize) -> Result<Vec<RawReceiver>, String> {
    let mut c = Cursor { bytes: tail, at: 0 };
    let n = c.word()?;
    let n = usize::try_from(n).map_err(|_| format!("a negative receiver count {n}"))?;
    if n > tail.len() / 4 {
        return Err(format!("a receiver count {n} past the tail"));
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let component = c.word()?;
        let nv = c.sized(RECEIVER_VERTEX_BYTES, "vertices")?;
        let mut positions = Vec::with_capacity(nv);
        for _ in 0..nv {
            let vertex = c.take(RECEIVER_VERTEX_BYTES)?;
            let f = |k: usize| f32::from_le_bytes([vertex[k], vertex[k + 1], vertex[k + 2], vertex[k + 3]]);
            positions.push([f(0), f(4), f(8)]);
        }
        let ni = c.sized(2, "indices")?;
        for _ in 0..ni {
            let b = c.take(2)?;
            let index = usize::from(u16::from_le_bytes([b[0], b[1]]));
            if index >= nv {
                return Err(format!("receiver {i}: index {index} past {nv} vertices"));
            }
        }
        let triangles = c.word()?;
        let tri_ok = usize::try_from(triangles).ok().and_then(|t| t.checked_mul(3)) == Some(ni);
        if !tri_ok && !(ni == 0 && nv == 0) {
            return Err(format!("receiver {i}: {ni} indices for {triangles} triangles"));
        }
        let (map, end) = crate::lightmap::parse_light_map(tail, c.at, tail_at)?;
        c.at = end;
        let light_map = match map {
            crate::lightmap::RawLightMap::None => "none",
            crate::lightmap::RawLightMap::Vertex { samples, .. } => {
                if samples.len() != nv {
                    return Err(format!("receiver {i}: {} light samples for {nv} vertices", samples.len()));
                }
                "vertex"
            }
            crate::lightmap::RawLightMap::Texture { .. } => "texture",
        };
        let trailer = [c.word()?, c.word()?, c.word()?];
        out.push(RawReceiver { component, positions, indices: ni, triangles, light_map, trailer });
    }
    if c.at != tail.len() {
        return Err(format!("{} bytes left after {n} receivers", tail.len() - c.at));
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------------- placed decals

/// Where a placed decal's frame came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    /// The serialized `Hit*` frame, equal to the actor's.
    Serialized,
    /// The serialized `Hit*` frame, which differs from the actor's.
    SerializedNotActor,
    /// No usable `HitNormal` serialized: the actor's.
    Actor,
}

/// One baked receiver as the census shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReceiverRow {
    pub class: String,
    pub vertices: usize,
    pub triangles: i32,
    pub light_map: &'static str,
    /// Whether every vertex is inside the decal's box (false for receivers whose vertices are in their own local
    /// space, or cooked at another box).
    pub inside: bool,
}

/// One placed decal component and its owner.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedDecal {
    pub level: u32,
    pub level_name: String,
    pub actor_class: String,
    pub actor_path: String,
    pub component_path: String,
    pub shape: Result<DecalShape, String>,
    pub frame_source: FrameSource,
    /// The material's path in the scene and its class, when one is set and read.
    pub material: Option<String>,
    pub material_class: Option<String>,
    pub static_decal: bool,
    pub movable: bool,
    pub actor_hidden: bool,
    pub receivers: Result<Vec<ReceiverRow>, String>,
}

/// The decals of a scene's levels.
#[derive(Debug, Clone, Default)]
pub struct SceneDecals {
    pub map: String,
    pub placed: Vec<PlacedDecal>,
    /// Every decal-named export of the levels by class (actors, components, materials, and the particle and
    /// behaviour classes that spawn decals in play).
    pub classes: BTreeMap<String, usize>,
    /// What could not be read, one line each.
    pub errors: Vec<String>,
}

impl SceneDecals {
    /// Reads the decals of `scene`'s levels through `defs` and `space` (the scene's own), reading each decal's
    /// material into the scene (`Scene::add_material`); call before the material library is read so the library
    /// holds them.
    pub fn read(defs: &mut DefStore, space: &mut ObjectSpace, scene: &mut Scene) -> SceneDecals {
        let mut out = SceneDecals { map: scene.map.clone(), ..SceneDecals::default() };
        let levels: Vec<(u32, String, u32)> = scene
            .levels
            .iter()
            .enumerate()
            .map(|(i, l)| (u32::try_from(i).unwrap_or(u32::MAX), l.name.clone(), l.package))
            .collect();
        for (level, level_name, package) in levels {
            let count = defs.packages().get(package).exports.len();
            for index in 1..=i32::try_from(count).unwrap_or(i32::MAX) {
                let (class, path, outer) = {
                    let pkg = defs.packages().get(package);
                    let Ok(entry) = pkg.object(index) else { continue };
                    if entry.class == 0 {
                        continue;
                    }
                    (pkg.path_of(entry.class).unwrap_or_default(), pkg.path_of(index).unwrap_or_default(), entry.outer)
                };
                let short = class.rsplit('.').next().unwrap_or(&class);
                if !short.contains("Decal") {
                    continue;
                }
                *out.classes.entry(class.clone()).or_default() += 1;
                if class != COMPONENT_CLASS {
                    continue;
                }
                let Some(rest) = path.strip_prefix("TheWorld.PersistentLevel.") else { continue };
                if !rest.contains('.') {
                    continue;
                }
                match read_placed(defs, space, scene, (level, &level_name, package), index, outer, &path) {
                    Ok(p) => out.placed.push(p),
                    Err(e) => out.errors.push(format!("{level_name}:{path}: {e}")),
                }
            }
        }
        out
    }

    /// The census lines (module documentation), before drawing.
    pub fn census(&self) -> Vec<String> {
        let map = &self.map;
        let mut lines = Vec::new();
        let classes: Vec<String> = self.classes.iter().map(|(c, n)| format!("{c} {n}")).collect();
        lines.push(format!("decals {map}: decal-named exports by class: {}", classes.join(", ")));
        let mut actors: BTreeMap<&str, usize> = BTreeMap::new();
        let mut frames = [0usize; 3];
        let mut flags: BTreeMap<String, usize> = BTreeMap::new();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
        let (mut fitted, mut refused, mut receivers, mut inside, mut verts, mut tris) = (0, 0, 0, 0, 0usize, 0i64);
        let (mut statics, mut movables, mut shapes_refused) = (0, 0, 0);
        for p in &self.placed {
            *actors.entry(p.actor_class.as_str()).or_default() += 1;
            statics += usize::from(p.static_decal);
            movables += usize::from(p.movable);
            frames[match p.frame_source {
                FrameSource::Serialized => 0,
                FrameSource::SerializedNotActor => 1,
                FrameSource::Actor => 2,
            }] += 1;
            match &p.shape {
                Ok(s) => {
                    let r = s.receivers;
                    let key = format!(
                        "bsp {} static meshes {} terrain {} skeletal {} backfaces {}",
                        u8::from(r.bsp),
                        u8::from(r.static_meshes),
                        u8::from(r.terrain),
                        u8::from(r.skeletal),
                        u8::from(r.backfaces)
                    );
                    *flags.entry(key).or_default() += 1;
                }
                Err(_) => shapes_refused += 1,
            }
            match &p.receivers {
                Ok(rows) => {
                    fitted += 1;
                    for r in rows {
                        receivers += 1;
                        inside += usize::from(r.inside);
                        verts += r.vertices;
                        tris += i64::from(r.triangles);
                        *kinds.entry(format!("{} ({} light map)", r.class, r.light_map)).or_default() += 1;
                    }
                }
                Err(e) => {
                    refused += 1;
                    *refusals.entry(e.chars().take(60).collect()).or_default() += 1;
                }
            }
        }
        let a: Vec<String> = actors.iter().map(|(c, n)| format!("{c} {n}")).collect();
        lines.push(format!(
            "decals {map}: {} placed DecalComponents (owners: {}); bStaticDecal {statics}, bMovableDecal {movables}; \
             shape refused {shapes_refused}; frame from the serialized Hit* frame {} (equal to the actor's), {} \
             (differing from the actor's), from the actor {}",
            self.placed.len(),
            a.join(", "),
            frames[0],
            frames[1],
            frames[2]
        ));
        for (k, n) in &flags {
            lines.push(format!("decals {map}: receiver flags {k}: {n}"));
        }
        lines.push(format!(
            "decals {map}: baked receivers fitted on {fitted} decals, refused on {refused}; {receivers} receivers, \
             {verts} vertices, {tris} triangles; {inside} receivers wholly inside their decal's box (the rest in their \
             own local space or cooked at another box)"
        ));
        for (k, n) in &kinds {
            lines.push(format!("decals {map}: baked receiver {k}: {n}"));
        }
        for (k, n) in &refusals {
            lines.push(format!("decals {map}: baked receivers refused: {k}: {n}"));
        }
        let mut materials: BTreeMap<String, usize> = BTreeMap::new();
        for p in &self.placed {
            let key = match (&p.material, &p.material_class) {
                (Some(m), Some(c)) => format!("{m} ({c})"),
                (Some(m), None) => m.clone(),
                _ => "none".into(),
            };
            *materials.entry(key).or_default() += 1;
        }
        lines.push(format!("decals {map}: {} decal materials", materials.len()));
        for (m, n) in &materials {
            lines.push(format!("decals {map}: material {m}: {n} decals"));
        }
        for e in self.errors.iter().take(10) {
            lines.push(format!("decals {map}: not read: {e}"));
        }
        lines
    }
}

/// Reads one placed decal component and its owner.
fn read_placed(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &mut Scene,
    (level, level_name, package): (u32, &str, u32),
    index: i32,
    outer: i32,
    path: &str,
) -> Result<PlacedDecal, String> {
    let o = defs.load_export(space, package, index, PropertyPrefix::Component).map_err(|e| e.to_string())?;
    let (actor_class, actor_path) = {
        let pkg = defs.packages().get(package);
        let entry = pkg.object(outer).map_err(|e| e.to_string())?;
        (pkg.path_of(entry.class).unwrap_or_default(), pkg.path_of(outer).unwrap_or_default())
    };
    let actor = defs.load_export(space, package, outer, PropertyPrefix::PlacedActor).map_err(|e| e.to_string())?;
    let location = read_vector(space, actor, "Location")?;
    let rotation = read_rotator(space, actor, "Rotation")?;
    let actor_hidden = read_bool(space, actor, "bHidden").unwrap_or(false);
    let from_actor = DecalFrame::from_actor(location, rotation);
    let float = |name: &str, fallback: f32| read_float(space, o, name).unwrap_or(fallback);
    let flag = |name: &str| read_bool(space, o, name);
    let hit = DecalFrame::from_hit(
        read_vector(space, o, "HitLocation").unwrap_or(location),
        read_vector(space, o, "HitNormal").unwrap_or([0.0; 3]),
        read_vector(space, o, "HitTangent").unwrap_or([0.0; 3]),
    );
    let (frame, frame_source) = match hit {
        Some(h) => {
            let moved = sub(h.location, from_actor.location);
            let same = dot(moved, moved) < 0.25
                && dot(h.normal, from_actor.normal) > 0.999
                && dot(h.tangent, from_actor.tangent) > 0.999;
            (h, if same { FrameSource::Serialized } else { FrameSource::SerializedNotActor })
        }
        None => (from_actor, FrameSource::Actor),
    };
    let receivers = Receivers {
        bsp: flag("bProjectOnBSP")?,
        static_meshes: flag("bProjectOnStaticMeshes")?,
        terrain: flag("bProjectOnTerrain")?,
        skeletal: flag("bProjectOnSkeletalMeshes")?,
        backfaces: flag("bProjectOnBackfaces")?,
    };
    let shape = DecalShape {
        frame,
        size: DecalSize {
            width: read_float(space, o, "Width")?,
            height: read_float(space, o, "Height")?,
            near: read_float(space, o, "NearPlane")?,
            far: read_float(space, o, "FarPlane")?,
        },
        tile: [float("TileX", 1.0), float("TileY", 1.0)],
        offset: [float("OffsetX", 0.0), float("OffsetY", 0.0)],
        rotation_degrees: float("DecalRotation", 0.0),
        backface_dot: float("BackfaceAngle", 0.001),
        receivers,
    };
    let shape = match shape.refusal() {
        Some(why) => Err(why.to_string()),
        None => Ok(shape),
    };
    let static_decal = flag("bStaticDecal").unwrap_or(false);
    let movable = flag("bMovableDecal").unwrap_or(false);
    let (material, material_class) = match read_object(space, o, "DecalMaterial")? {
        Some(m) => {
            let class = space.heap.get(m).ok().map(|x| space.classes.layout(x.class).path().as_str().to_string());
            match scene.add_material(defs, space, m) {
                Ok(p) => (Some(p), class),
                Err(e) => return Err(format!("DecalMaterial: {e}")),
            }
        }
        None => (None, None),
    };
    // The baked receivers after the tags.
    let pkg = defs.packages().get(package);
    let tail = (|| -> Result<(&[u8], usize), String> {
        let object = pkg.object(index).map_err(|e| e.to_string())?;
        let offset = usize::try_from(object.offset).map_err(|_| "a negative export offset")?;
        let size = usize::try_from(object.size).map_err(|_| "a negative export size")?;
        let tagged =
            props::read_tagged(pkg, index, PropertyPrefix::Component.bytes(), &NoArrayTypes).map_err(|e| e.to_string())?;
        let end = offset.checked_add(size).ok_or("the export's end overflows")?;
        let at = offset.checked_add(tagged.end).ok_or("the tail's position overflows")?;
        Ok((pkg.data.get(at..end).ok_or("the tail is past the data")?, at))
    })();
    let receivers = tail.and_then(|(bytes, at)| parse_static_receivers(bytes, at)).map(|raw| {
        raw.into_iter()
            .map(|r| ReceiverRow {
                class: pkg
                    .object(r.component)
                    .ok()
                    .and_then(|e| pkg.path_of(e.class).ok())
                    .unwrap_or_else(|| format!("export {}", r.component)),
                vertices: r.positions.len(),
                triangles: r.triangles,
                light_map: r.light_map,
                inside: !r.positions.is_empty() && shape.as_ref().is_ok_and(|s| r.positions.iter().all(|p| s.contains(*p))),
            })
            .collect()
    });
    Ok(PlacedDecal {
        level,
        level_name: level_name.to_string(),
        actor_class,
        actor_path,
        component_path: path.to_string(),
        shape,
        frame_source,
        material,
        material_class,
        static_decal,
        movable,
        actor_hidden,
        receivers,
    })
}

// ------------------------------------------------------------------------------------------- the live decal set

/// Why a placed decal is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    NoMaterial,
    BadShape,
    LevelHidden,
    ActorHidden,
    NoLook,
}

impl Skip {
    pub fn text(self) -> &'static str {
        match self {
            Skip::NoMaterial => "no DecalMaterial",
            Skip::BadShape => "shape refused",
            Skip::LevelHidden => "its level is hidden at start",
            Skip::ActorHidden => "its actor is bHidden",
            Skip::NoLook => "its material has no drawable look",
        }
    }
}

/// A live spawned decal.
#[derive(Debug, Clone, PartialEq)]
pub struct Spawned {
    pub material: String,
    pub shape: DecalShape,
    pub age: f32,
    /// Seconds; 0 or less: until replaced.
    pub lifetime: f32,
}

/// What [`Decals::spawn`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnOutcome {
    /// Added; `replaced` when the pool was full and the oldest was dropped.
    Spawned { replaced: bool },
    /// Refused: the material has no drawable look ([`DecalLayer::prepare`] it first).
    NoLook,
    /// Refused: the frame, size or lifetime cannot be drawn.
    BadShape,
    /// Lane R2-OPTIONS hook: refused, the bullet decals option is Off (`DynamicDecals` FALSE).
    Off,
}

/// Every decal the renderer draws: the placed ones (fixed at load) and the spawned ones.
#[derive(Debug, Clone, Default)]
pub struct Decals {
    pub placed: Vec<(String, DecalShape)>,
    pub spawned: VecDeque<Spawned>,
    /// The material paths with a drawable look (spawns of any other are refused).
    pub drawable: BTreeSet<String>,
    pub spawns_refused: usize,
    pub spawns_replaced: usize,
    /// Lane R2-OPTIONS hook: the options' pool clears seen (crate::settings::decal_pool_clears).
    pub pool_clears_seen: u64,
}

impl Decals {
    /// The combat entry point (lane V4-COMBATFX): projects `material` (a scene material path with a prepared look,
    /// [`DecalLayer::prepare`]) from `transform` over `size` for `lifetime` seconds (0 or less: until replaced). A
    /// spawned decal projects on world surfaces, front faces only ([`Receivers::default`]).
    pub fn spawn(&mut self, material: &str, transform: DecalFrame, size: DecalSize, lifetime: f32) -> SpawnOutcome {
        // Lane R2-OPTIONS hook: the bullet decals option (Off spawns none; the cap the options' close set).
        if !crate::settings::dynamic_decals() {
            self.spawns_refused += 1;
            return SpawnOutcome::Off;
        }
        self.take_pool_clear();
        let cap = crate::settings::decal_cap().unwrap_or(MAX_SPAWNED).max(1);
        let shape = DecalShape::new(transform, size);
        if shape.refusal().is_some() || !lifetime.is_finite() {
            self.spawns_refused += 1;
            return SpawnOutcome::BadShape;
        }
        if !self.drawable.contains(material) {
            self.spawns_refused += 1;
            return SpawnOutcome::NoLook;
        }
        let replaced = self.spawned.len() >= cap; // Lane R2-OPTIONS hook: was MAX_SPAWNED
        while self.spawned.len() >= cap {
            self.spawned.pop_front();
            self.spawns_replaced += 1;
        }
        self.spawned.push_back(Spawned { material: material.to_string(), shape, age: 0.0, lifetime });
        SpawnOutcome::Spawned { replaced }
    }

    /// Ages the spawned decals by `seconds` and drops the ones whose lifetime ran out.
    pub fn step(&mut self, seconds: f32) {
        self.take_pool_clear(); // Lane R2-OPTIONS hook
        for s in &mut self.spawned {
            s.age += seconds.max(0.0);
        }
        self.spawned.retain(|s| s.lifetime <= 0.0 || s.age < s.lifetime);
    }

    /// Lane R2-OPTIONS hook: drops the spawned decals when the options' close cleared the pool
    /// (`DecalManager.ClearAllPoolComponents`, after lowering the cap to Normal).
    fn take_pool_clear(&mut self) {
        let clears = crate::settings::decal_pool_clears();
        if clears != self.pool_clears_seen {
            self.pool_clears_seen = clears;
            self.spawned.clear();
        }
    }

    /// Drops every spawned decal.
    pub fn clear_spawned(&mut self) {
        self.spawned.clear();
    }

    /// Every live decal: its material path and shape, placed first in load order, then spawned oldest first.
    pub fn live(&self) -> impl Iterator<Item = (&str, &DecalShape)> {
        self.placed
            .iter()
            .map(|(m, s)| (m.as_str(), s))
            .chain(self.spawned.iter().map(|s| (s.material.as_str(), &s.shape)))
    }
}

/// The decals of a scene with their looks and GPU side, owned by the scene renderer (`SceneRenderer::decals`).
pub struct DecalLayer {
    pub decals: Decals,
    pub looks: LookSet,
    /// Material paths whose slot is unlit (`MaterialSlot::unlit`).
    pub unlit: BTreeSet<String>,
    gpu: Option<DecalGpu>,
    /// The load census, one line each.
    pub census: Vec<String>,
    /// What the last frame drew: decals on screen, decals off screen.
    pub last: (usize, usize),
}

impl DecalLayer {
    /// The placed decals of `read` that can be drawn, given the start visibility; looks are chosen for their
    /// materials. Call while the store and scene are alive.
    pub fn new(
        read: &SceneDecals,
        start: Option<&crate::draw::movers::StartVisibility>,
        scene: &Scene,
        library: &MaterialLibrary,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) -> DecalLayer {
        let mut layer = DecalLayer {
            decals: Decals::default(),
            looks: LookSet::default(),
            unlit: BTreeSet::new(),
            gpu: None,
            census: read.census(),
            last: (0, 0),
        };
        let materials: Vec<String> = read.placed.iter().filter_map(|p| p.material.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        layer.prepare(&materials, scene, library, decode);
        let mut skipped: BTreeMap<Skip, usize> = BTreeMap::new();
        let mut drawn: BTreeMap<String, usize> = BTreeMap::new();
        let mut not_honoured = 0usize;
        for p in &read.placed {
            let skip = match (&p.material, &p.shape) {
                (None, _) => Some(Skip::NoMaterial),
                (_, Err(_)) => Some(Skip::BadShape),
                _ if start.is_some_and(|s| s.hidden_levels.contains_key(&p.level)) => Some(Skip::LevelHidden),
                _ if p.actor_hidden => Some(Skip::ActorHidden),
                (Some(m), _) if !layer.decals.drawable.contains(m) => Some(Skip::NoLook),
                _ => None,
            };
            match (skip, &p.material, &p.shape) {
                (None, Some(m), Ok(s)) => {
                    let r = s.receivers;
                    if !(r.bsp && r.static_meshes && r.terrain) {
                        not_honoured += 1;
                    }
                    let lit = if layer.unlit.contains(m) { "unlit" } else { "lit" };
                    let mode = layer.looks.looks.get(m).map_or("?".to_string(), |l| format!("{:?} {lit}", l.mode));
                    *drawn.entry(mode).or_default() += 1;
                    layer.decals.placed.push((m.clone(), *s));
                }
                (Some(why), ..) => *skipped.entry(why).or_default() += 1,
                _ => {}
            }
        }
        let map = &read.map;
        for (key, n) in layer.looks.census() {
            layer.census.push(format!("decals {map}: material look {key}: {n} materials"));
        }
        let mut by_material: BTreeMap<String, usize> = BTreeMap::new();
        for p in &read.placed {
            if let Some(m) = &p.material {
                let outcome = match layer.looks.looks.get(m).map(|l| &l.outcome) {
                    Some(Ok(o)) => format!("drawn: {o}"),
                    Some(Err(e)) => format!("not drawn: {e}"),
                    None => "no look".into(),
                };
                *by_material.entry(format!("{m}: {outcome}")).or_default() += 1;
            }
        }
        for (k, n) in &by_material {
            layer.census.push(format!("decals {map}: material {k} ({n} placed)"));
        }
        let drawn_text: Vec<String> = drawn.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let skipped_text: Vec<String> = skipped.iter().map(|(k, n)| format!("{} {n}", k.text())).collect();
        layer.census.push(format!(
            "decals {map}: drawn {} of {} placed (by blend: {}); skipped {} ({}); receiver flags not honoured on {} \
             drawn (a decal that leaves out BSP, static meshes or terrain is drawn on all three)",
            layer.decals.placed.len(),
            read.placed.len(),
            if drawn_text.is_empty() { "none".into() } else { drawn_text.join(", ") },
            skipped.values().sum::<usize>(),
            if skipped_text.is_empty() { "none".into() } else { skipped_text.join(", ") },
            not_honoured
        ));
        layer
    }

    /// Chooses looks for `materials` (scene material paths) not chosen yet, so placed or spawned decals of them
    /// draw. Call while the store and scene are alive; the GPU uploads new looks at the next frame.
    pub fn prepare(
        &mut self,
        materials: &[String],
        scene: &Scene,
        library: &MaterialLibrary,
        decode: &mut dyn FnMut(&str) -> Result<ow_assets::texture::TextureAsset, String>,
    ) {
        let pairs: Vec<(String, Option<String>)> = materials
            .iter()
            .map(|m| (m.clone(), scene.materials.contains_key(m.as_str()).then(|| m.clone())))
            .collect();
        self.looks.choose(&pairs, scene, library, decode);
        for m in materials {
            let decoded = &self.looks.decoded;
            if let Some(look) = self.looks.looks.get_mut(m.as_str())
                && let Some(why) = decal_refusal(look, &|i| decoded.get(i).map(|t| t.path.as_str()))
            {
                look.outcome = Err(why.to_string());
            }
        }
        for m in materials {
            if let Some(read) = scene.materials.get(m.as_str())
                && MaterialSlot::of(m, read, Some(library)).unlit
            {
                self.unlit.insert(m.clone());
            }
            if self.looks.drawable(Some(m)).is_some() {
                self.decals.drawable.insert(m.clone());
            }
        }
    }

    /// Builds the pipelines and uploads the looks' textures.
    pub fn attach(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut gpu = DecalGpu::new(device);
        gpu.upload_looks(device, queue, &mut self.looks, &self.decals.drawable, &self.unlit);
        self.gpu = Some(gpu);
    }

    /// Draws every live decal into `target` (the scene's HDR colour), reading `depth` (the opaque pass's depth, not
    /// attached). `SceneRenderer::encode_with` calls it between the opaque batches and the caller's world objects.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        size: (u32, u32),
        view_proj: &Mat4,
        eye: [f32; 3],
        lighting: &crate::render::Lighting,
    ) {
        let Some(gpu) = &mut self.gpu else { return };
        gpu.upload_looks(device, queue, &mut self.looks, &self.decals.drawable, &self.unlit);
        let frame = Frame { size, view_proj, eye, lighting };
        self.last = gpu.encode(device, queue, encoder, target, depth, &frame, &self.decals);
    }

    /// Whether anything can be drawn (so the renderer splits its scene pass for the decals only when needed).
    pub fn is_empty(&self) -> bool {
        self.gpu.is_none() || (self.decals.placed.is_empty() && self.decals.spawned.is_empty())
    }

    /// One line of what the last frame drew.
    pub fn frame_line(&self) -> String {
        format!(
            "{} decals on screen, {} off screen; {} spawned alive, {} spawns refused, {} replaced",
            self.last.0,
            self.last.1,
            self.decals.spawned.len(),
            self.decals.spawns_refused,
            self.decals.spawns_replaced
        )
    }
}

/// Why a look the emitter rules would draw is not drawn on a decal (module documentation, "Material"), given the
/// path of each decoded texture by index:
/// - a texture from a channel-packed composite (an object name ending `_Comp`, folded): on the test maps such a
///   texture holds a different mask in each of R, G and B (two decal materials share one, each reading its own
///   channel), and the stripped graph does not say which channel a material reads, so drawn whole it lays the three
///   masks over each other in false colours. Name-based, UNVERIFIED;
/// - a translucent look whose only texture has no alpha channel (opacity taken from its R): the stripped graph's
///   colour and opacity are not known, and drawn so a dark mark with light streaks (the tire marks) shows as light
///   streaks; lane V1-TRANSLUCENT leaves such meshes out for the same reason.
pub fn decal_refusal<'a>(
    look: &crate::particles::render::Look,
    path_of: &dyn Fn(usize) -> Option<&'a str>,
) -> Option<&'static str> {
    if look.outcome.is_err() {
        return None;
    }
    let packed = [look.texture, look.opacity]
        .into_iter()
        .flatten()
        .filter_map(path_of)
        .any(|p| p.rsplit('.').next().is_some_and(|name| name.to_ascii_lowercase().ends_with("_comp")));
    if packed {
        return Some("a channel-packed composite texture (_Comp): the channel the stripped graph reads is not known");
    }
    if look.alpha == AlphaFrom::ColourR {
        return Some("translucent, its only texture has no alpha channel: the stripped graph's colour and opacity are not known");
    }
    None
}

// --------------------------------------------------------------------------------------------------------- GPU

/// The inverse of a 4x4 matrix (column-major, `cols[c][r]`), in `f64`, column-major too; `None` when singular.
pub fn invert(m: &Mat4) -> Option<[[f64; 4]; 4]> {
    // Row-major, augmented with the identity: a[r][c].
    let mut a = [[0f64; 8]; 4];
    for (r, row) in a.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().take(4).enumerate() {
            *cell = f64::from(m.cols[c][r]);
        }
        row[4 + r] = 1.0;
    }
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        if !(a[pivot][col].abs() > 1e-300) {
            return None;
        }
        a.swap(col, pivot);
        let p = a[col][col];
        for v in a[col].iter_mut() {
            *v /= p;
        }
        let pivot_row = a[col];
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let f = row[col];
                for (v, pv) in row.iter_mut().zip(pivot_row) {
                    *v -= f * pv;
                }
            }
        }
    }
    let mut out = [[0f64; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, cell) in col.iter_mut().enumerate() {
            *cell = a[r][4 + c];
        }
    }
    out.iter().flatten().all(|v| v.is_finite()).then_some(out)
}

/// `view_proj` times a translation by `eye`: the projection of positions relative to the eye.
pub fn relative_view_proj(view_proj: &Mat4, eye: [f32; 3]) -> Mat4 {
    let mut cols = view_proj.cols;
    for (r, cell) in cols[3].iter_mut().enumerate() {
        let moved = f64::from(view_proj.cols[0][r]) * f64::from(eye[0])
            + f64::from(view_proj.cols[1][r]) * f64::from(eye[1])
            + f64::from(view_proj.cols[2][r]) * f64::from(eye[2])
            + f64::from(view_proj.cols[3][r]);
        *cell = moved as f32;
    }
    Mat4 { cols }
}

/// Bytes of the decal pass's globals: two matrices and five `vec4`s.
const GLOBALS_BYTES: u64 = 64 * 2 + 16 * 5;
/// Floats per decal instance: seven `vec4`s.
pub const INSTANCE_FLOATS: usize = 28;

/// The decal shader (module documentation).
pub const SHADER: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // width, height, exposure, 0
    size: vec4<f32>,
    sun_dir: vec4<f32>,
    sun: vec4<f32>,
    sky_upper: vec4<f32>,
    sky_lower: vec4<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var scene_depth: texture_depth_2d;
// colour: rgb multiplier and opacity; flags: (mode, clip, alpha source, lit). Modes: 0 translucent, 1 additive,
// 2 modulate, 3 alpha-tested. Alpha sources: 0 the colour texture's alpha, 1 the opacity texture's R, 2 the colour
// texture's R.
struct Look { colour: vec4<f32>, flags: vec4<f32> };
@group(1) @binding(0) var decal_colour: texture_2d<f32>;
@group(1) @binding(1) var decal_sampler: sampler;
@group(1) @binding(2) var<uniform> look: Look;
@group(1) @binding(3) var decal_opacity: texture_2d<f32>;

struct Inst {
    // the screen rectangle, NDC x0 y0 x1 y1
    @location(0) rect: vec4<f32>,
    // origin - eye, then the opacity multiplier
    @location(1) origin: vec4<f32>,
    // tangent / width, near
    @location(2) tangent: vec4<f32>,
    // binormal / height, far
    @location(3) binormal: vec4<f32>,
    // normal, backface dot (below -1: back faces decaled)
    @location(4) normal: vec4<f32>,
    // tile x y, offset x y
    @location(5) tiling: vec4<f32>,
    // cos, sin of the rotation, depth tolerance, 0
    @location(6) turn: vec4<f32>,
};
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) origin: vec4<f32>,
    @location(1) @interpolate(flat) tangent: vec4<f32>,
    @location(2) @interpolate(flat) binormal: vec4<f32>,
    @location(3) @interpolate(flat) normal: vec4<f32>,
    @location(4) @interpolate(flat) tiling: vec4<f32>,
    @location(5) @interpolate(flat) turn: vec4<f32>,
};

@vertex
fn vs_decal(inst: Inst, @builtin(vertex_index) index: u32) -> VOut {
    var out: VOut;
    let x = select(inst.rect.x, inst.rect.z, (index & 1u) == 1u);
    let y = select(inst.rect.y, inst.rect.w, (index & 2u) == 2u);
    out.clip = vec4<f32>(x, y, 0.0, 1.0);
    out.origin = inst.origin;
    out.tangent = inst.tangent;
    out.binormal = inst.binormal;
    out.normal = inst.normal;
    out.tiling = inst.tiling;
    out.turn = inst.turn;
    return out;
}

@fragment
fn fs_decal(in: VOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.clip.xy);
    let depth = textureLoad(scene_depth, px, 0);
    let ndc = vec4<f32>(in.clip.x / globals.size.x * 2.0 - 1.0, 1.0 - in.clip.y / globals.size.y * 2.0, depth, 1.0);
    let h = globals.inv_view_proj * ndc;
    let rel = h.xyz / h.w;
    // The receiver's normal from the position's screen derivatives, toward the eye (before any discard).
    var n = cross(dpdx(rel), dpdy(rel));
    if (dot(n, -rel) < 0.0) {
        n = -n;
    }
    // Depth 0 is the cleared far plane (the sky dome writes no depth): nothing to decal.
    if (depth <= 0.0) {
        discard;
    }
    let d = rel - in.origin.xyz;
    let u = dot(d, in.tangent.xyz);
    let v = dot(d, in.binormal.xyz);
    let z = -dot(d, in.normal.xyz);
    let tol = in.turn.z;
    if (abs(u) > 0.5 || abs(v) > 0.5 || z < in.tangent.w - tol || z > in.binormal.w + tol) {
        discard;
    }
    let nl = length(n);
    if (in.normal.w >= -1.0 && (nl <= 0.0 || dot(n / nl, in.normal.xyz) < in.normal.w)) {
        discard;
    }
    let ru = u * in.turn.x - v * in.turn.y;
    let rv = u * in.turn.y + v * in.turn.x;
    let uv = vec2<f32>((0.5 - ru) * in.tiling.x + in.tiling.z, (0.5 - rv) * in.tiling.y + in.tiling.w);
    // The top mip: screen derivatives of uv jump at receiver edges, so no mip is picked from them.
    let t = textureSampleLevel(decal_colour, decal_sampler, uv, 0.0);
    let o = textureSampleLevel(decal_opacity, decal_sampler, uv, 0.0);
    var alpha = t.a;
    if (look.flags.z > 1.5) {
        alpha = t.r;
    } else if (look.flags.z > 0.5) {
        alpha = o.r;
    }
    var rgb = max(t.rgb * look.colour.rgb, vec3<f32>(0.0));
    alpha = clamp(alpha * look.colour.a * in.origin.w, 0.0, 1.0);
    let mode = look.flags.x;
    if (look.flags.w > 0.5 && (mode < 0.5 || mode > 2.5)) {
        // A lit translucent or tested decal: the host's sun-and-sky rule at the receiver's normal, times the
        // exposure (no shadow, light map or fog).
        var unit = vec3<f32>(0.0, 0.0, 1.0);
        if (nl > 0.0) {
            unit = n / nl;
        }
        let sun = globals.sun.rgb * max(dot(unit, normalize(globals.sun_dir.xyz)), 0.0);
        let sky = mix(globals.sky_lower.rgb, globals.sky_upper.rgb, unit.z * 0.5 + 0.5);
        rgb = rgb * (sun + sky) * globals.size.z;
    }
    if (mode > 2.5) {
        if (alpha < look.flags.y) {
            discard;
        }
        return vec4<f32>(rgb, 1.0);
    }
    if (mode > 1.5) {
        return vec4<f32>(mix(vec3<f32>(1.0), rgb, alpha), 1.0);
    }
    if (mode > 0.5) {
        return vec4<f32>(rgb * alpha, 0.0);
    }
    return vec4<f32>(rgb, alpha);
}
"#;

fn mode_index(m: Mode) -> f32 {
    match m {
        Mode::Translucent => 0.0,
        Mode::Additive => 1.0,
        Mode::Modulate => 2.0,
        Mode::Tested => 3.0,
    }
}

fn alpha_index(a: AlphaFrom) -> f32 {
    match a {
        AlphaFrom::Colour => 0.0,
        AlphaFrom::OpacityR => 1.0,
        AlphaFrom::ColourR => 2.0,
    }
}

/// What one frame draws with.
pub struct Frame<'a> {
    pub size: (u32, u32),
    pub view_proj: &'a Mat4,
    pub eye: [f32; 3],
    pub lighting: &'a crate::render::Lighting,
}

/// The decal pass on the GPU: pipelines by mode, a bind group per uploaded look, the frame's instances.
pub struct DecalGpu {
    pipelines: BTreeMap<Mode, wgpu::RenderPipeline>,
    globals: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    look_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    views: Vec<Option<wgpu::TextureView>>,
    white: Option<wgpu::TextureView>,
    groups: BTreeMap<String, (Mode, wgpu::BindGroup)>,
    instances: Option<(wgpu::Buffer, u64)>,
    /// Look textures that did not upload (no mip fits the device).
    pub textures_not_uploaded: usize,
}

impl DecalGpu {
    pub fn new(device: &wgpu::Device) -> DecalGpu {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("decals"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("decal globals"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let look_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("decal look"),
            entries: &[
                texture(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform(2, wgpu::ShaderStages::FRAGMENT),
                texture(3),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("decals"),
            bind_group_layouts: &[Some(&globals_layout), Some(&look_layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4
        ];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: (INSTANCE_FLOATS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        })];
        let mut pipelines = BTreeMap::new();
        for mode in [Mode::Translucent, Mode::Additive, Mode::Modulate, Mode::Tested] {
            let part = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
            // The scene target's alpha is left as the opaque pass wrote it.
            let keep_alpha = part(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One);
            let colour = match mode {
                Mode::Translucent => part(wgpu::BlendFactor::SrcAlpha, wgpu::BlendFactor::OneMinusSrcAlpha),
                Mode::Additive => part(wgpu::BlendFactor::One, wgpu::BlendFactor::One),
                Mode::Modulate => part(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Zero),
                Mode::Tested => part(wgpu::BlendFactor::One, wgpu::BlendFactor::Zero),
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("decals"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_decal"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_decal"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: crate::post::chain::SCENE_FORMAT,
                        blend: Some(wgpu::BlendState { color: colour, alpha: keep_alpha }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            pipelines.insert(mode, pipeline);
        }
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("decal globals"),
            size: GLOBALS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("decal"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        DecalGpu {
            pipelines,
            globals,
            globals_layout,
            look_layout,
            sampler,
            views: Vec::new(),
            white: None,
            groups: BTreeMap::new(),
            instances: None,
            textures_not_uploaded: 0,
        }
    }

    /// Uploads the textures decoded since the last call and makes a bind group for each drawable look without one.
    pub fn upload_looks(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        looks: &mut LookSet,
        drawable: &BTreeSet<String>,
        unlit: &BTreeSet<String>,
    ) {
        if self.views.len() == looks.decoded.len() && drawable.iter().all(|k| self.groups.contains_key(k)) {
            return;
        }
        let max = device.limits().max_texture_dimension_2d;
        for t in looks.decoded.iter_mut().skip(self.views.len()) {
            let chain = crate::render::mip_chain(t, max);
            let view = if chain.is_empty() {
                self.textures_not_uploaded += 1;
                None
            } else {
                let levels: Vec<(u32, u32, &[u8])> =
                    chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                let srgb = crate::colour::space_of(t).is_srgb();
                Some(crate::render::upload_rgba(device, queue, &levels, srgb).create_view(&Default::default()))
            };
            // The decoded copy is on the GPU now.
            t.mips.clear();
            self.views.push(view);
        }
        let white = self
            .white
            .get_or_insert_with(|| {
                crate::render::upload_rgba(device, queue, &[(1, 1, &[255, 255, 255, 255][..])], false)
                    .create_view(&Default::default())
            })
            .clone();
        for key in drawable {
            if self.groups.contains_key(key) {
                continue;
            }
            let Some(look) = looks.looks.get(key) else { continue };
            let view_of = |t: Option<usize>| match t {
                Some(i) => self.views.get(i).and_then(Option::as_ref),
                None => Some(&white),
            };
            let (Some(view), Some(opacity)) = (view_of(look.texture), view_of(look.opacity)) else { continue };
            let lit = if unlit.contains(key) { 0.0 } else { 1.0 };
            let mut bytes = Vec::with_capacity(32);
            for v in look.colour.into_iter().chain([mode_index(look.mode), look.clip, alpha_index(look.alpha), lit]) {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("decal look"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, &bytes);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("decal look"),
                layout: &self.look_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(opacity) },
                ],
            });
            self.groups.insert(key.clone(), (look.mode, group));
        }
    }

    /// Draws `decals`; returns (on screen, off screen).
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        frame: &Frame<'_>,
        decals: &Decals,
    ) -> (usize, usize) {
        let (floats, ranges, counts) = instances(decals, frame.view_proj, frame.eye, &|m| self.groups.contains_key(m));
        if floats.is_empty() {
            return counts;
        }
        let rel = relative_view_proj(frame.view_proj, frame.eye);
        let Some(inv) = invert(&rel) else { return counts };
        let l = frame.lighting;
        let mut g: Vec<f32> = Vec::with_capacity(GLOBALS_BYTES as usize / 4);
        g.extend(rel.cols.iter().flatten());
        g.extend(inv.iter().flatten().map(|v| *v as f32));
        g.extend([frame.size.0 as f32, frame.size.1 as f32, l.exposure, 0.0]);
        for v3 in [l.sun_direction, l.sun, l.sky_upper, l.sky_lower] {
            g.extend(v3.iter().chain(&[0.0]));
        }
        queue.write_buffer(&self.globals, 0, &floats_bytes(&g));
        let bytes = floats_bytes(&floats);
        let need = bytes.len() as u64;
        if self.instances.as_ref().is_none_or(|(_, cap)| *cap < need) {
            let cap = need.next_power_of_two().max(4096);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("decal instances"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instances = Some((buffer, cap));
        }
        let Some((buffer, _)) = &self.instances else { return counts };
        queue.write_buffer(buffer, 0, &bytes);
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("decal globals"),
            layout: &self.globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("decals"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_bind_group(0, &globals_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        let mut bound: Option<Mode> = None;
        for (material, range) in &ranges {
            let Some((mode, group)) = self.groups.get(material) else { continue };
            let Some(pipeline) = self.pipelines.get(mode) else { continue };
            if bound != Some(*mode) {
                pass.set_pipeline(pipeline);
                bound = Some(*mode);
            }
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..4, range.clone());
        }
        counts
    }
}

fn floats_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The frame's instance floats ([`INSTANCE_FLOATS`] each), grouped by material in first-seen order (placed in load
/// order, then spawned), with each material's instance range, and the (on screen, off screen) counts. `uploaded`
/// says which materials can draw; the others are left out of both counts.
pub fn instances(
    decals: &Decals,
    view_proj: &Mat4,
    eye: [f32; 3],
    uploaded: &dyn Fn(&str) -> bool,
) -> (Vec<f32>, Vec<(String, std::ops::Range<u32>)>, (usize, usize)) {
    let mut by_material: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
    let mut order: Vec<&str> = Vec::new();
    let (mut on, mut off) = (0usize, 0usize);
    for (material, s) in decals.live() {
        if !uploaded(material) {
            continue;
        }
        let Some(rect) = s.screen_rect(view_proj) else {
            off += 1;
            continue;
        };
        on += 1;
        let f = &s.frame;
        let o = sub(f.location, eye);
        let (sin, cos) = s.rotation_degrees.to_radians().sin_cos();
        let backface = if s.receivers.backfaces { -2.0 } else { s.backface_dot };
        let entry = by_material.entry(material).or_insert_with(|| {
            order.push(material);
            Vec::new()
        });
        entry.extend(rect);
        entry.extend([o[0], o[1], o[2], 1.0]);
        entry.extend(scale(f.tangent, 1.0 / s.size.width).into_iter().chain([s.size.near]));
        entry.extend(scale(f.binormal, 1.0 / s.size.height).into_iter().chain([s.size.far]));
        entry.extend(f.normal.into_iter().chain([backface]));
        entry.extend([s.tile[0], s.tile[1], s.offset[0], s.offset[1]]);
        entry.extend([cos, sin, DEPTH_TOLERANCE, 0.0]);
    }
    let mut floats = Vec::new();
    let mut ranges = Vec::new();
    for m in order {
        let start = u32::try_from(floats.len() / INSTANCE_FLOATS).unwrap_or(u32::MAX);
        floats.extend_from_slice(&by_material[m]);
        let end = u32::try_from(floats.len() / INSTANCE_FLOATS).unwrap_or(u32::MAX);
        ranges.push((m.to_string(), start..end));
    }
    (floats, ranges, (on, off))
}

// ------------------------------------------------------------------------------------------------ the census mode

/// `--decal-census`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: std::path::PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--game DIR --decal-census MAP [MAP]...`; any other flag is refused.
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
            "--decal-census" => census = true,
            flag if flag.starts_with("--") => {
                return Err(format!("--decal-census takes --game and map names only, not {flag}"));
            }
            map if census => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--decal-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// `ow-host --game DIR --decal-census MAP [MAP]...`: loads each map as `--capture` does (start visibility
/// included), reads its decals and their looks, and prints the census: by class, drawn, skipped and why. Draws
/// nothing and writes no file.
pub fn run(args: &CensusArgs) -> std::process::ExitCode {
    let mut code = std::process::ExitCode::SUCCESS;
    for map in &args.maps {
        match census(args, map) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                eprintln!("ow-host --decal-census: {map}: {e}");
                code = std::process::ExitCode::from(1);
            }
        }
    }
    code
}

fn census(args: &CensusArgs, map: &str) -> Result<Vec<String>, String> {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, file) = crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ObjectSpace::new();
    let assets = crate::scene::SceneAssets::new(install.cooked.clone());
    let mut scene =
        Scene::load_at(&mut defs, &mut space, &assets, &name, file.as_deref()).map_err(|e| format!("loading {map}: {e}"))?;
    let read = SceneDecals::read(&mut defs, &mut space, &mut scene);
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let start = crate::draw::movers::read_start_visibility(&install.cooked, &scene);
    let layer = DecalLayer::new(&read, Some(&start), &scene, &library, &mut |p| {
        crate::material::decode_texture(&defs, &scene, &library, p)
    });
    // `OW_DECAL_TEXTURES=DIR`: each decoded look texture's first mip as a PNG, for inspection (game-derived: keep DIR
    // under an ignored folder such as `local/`).
    if let Some(dir) = std::env::var_os("OW_DECAL_TEXTURES") {
        for t in &layer.looks.decoded {
            if let Some(m) = t.mips.iter().find(|m| m.width > 0)
                && let Ok(png) = ow_assets::png::encode(m.width, m.height, &m.rgba)
            {
                let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{}.png", t.path)), png);
            }
        }
    }
    let mut lines = layer.census;
    if std::env::var_os("OW_DECAL_DETAILS").is_some() {
        let used: BTreeSet<&str> = read.placed.iter().filter_map(|p| p.material.as_deref()).collect();
        for line in crate::render::translucent::evidence(&scene, &library) {
            if used.iter().any(|m| line.starts_with(&format!("translucent evidence {m}:"))) {
                lines.push(format!("decals {map}: {line}"));
            }
        }
        for p in &read.placed {
            let Ok(s) = &p.shape else { continue };
            let f = &s.frame;
            let inside = p.receivers.as_ref().map_or(0, |r| r.iter().filter(|r| r.inside).count());
            lines.push(format!(
                "decals {map}: decal {}:{} {} at [{:.0}, {:.0}, {:.0}] normal [{:.2}, {:.2}, {:.2}] tangent [{:.2}, {:.2}, \
                 {:.2}] {}x{} depth {}..{}; {inside} receivers inside",
                p.level_name,
                p.actor_path,
                p.material.as_deref().unwrap_or("-"),
                f.location[0],
                f.location[1],
                f.location[2],
                f.normal[0],
                f.normal[1],
                f.normal[2],
                f.tangent[0],
                f.tangent[1],
                f.tangent[2],
                s.size.width,
                s.size.height,
                s.size.near,
                s.size.far
            ));
        }
    }
    for p in &read.placed {
        if let Some(m) = &p.material {
            let info = library.materials.get(m.as_str());
            let blend = info.and_then(|i| i.blend_name.clone()).unwrap_or_else(|| "?".into());
            let lighting = info.and_then(|i| i.lighting_model.clone()).unwrap_or_else(|| "?".into());
            let line = format!("decals {map}: material {m}: blend {blend}, lighting {lighting}");
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests;
