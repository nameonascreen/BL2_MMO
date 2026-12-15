//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). The 3D weapon thumbnails on screen: the play drawer makes
//! each quick slot's thumbnail once the StatusMenu is open ([`Thumbs::update`], `crate::inventory::thumbs`), lays them
//! into a stage-sized image at the equipped cells' rectangles the feed read from the movie
//! (`crate::inventory::feed::cell_rects`), and the window draws that image over the movies ([`ThumbOverlay`]); the
//! play screenshots paint it the same way ([`Thumbs::composite`]).
//!
//! Upstream's occlusion-aware GPU compositor (`3c058ca2`) is not taken: a thumbnail sits inside its cell rectangle,
//! fitted whole (upstream's `contain` rule) with a small inset, and nothing hides it (upstream hid thumbnails under
//! its cards; here the cards and cells do not overlap in the game's own layout, which is UNVERIFIED for every state).

use std::sync::{Arc, Mutex};

use super::thumbs::{self, Thumb};
use crate::world::movies::STAGE;

/// Inset of a thumbnail inside its cell, px (host choice).
const INSET: f32 = 4.0;

/// The stage image the window draws, and its revision.
static STAGE_IMAGE: Mutex<(u64, Option<Arc<Vec<u8>>>)> = Mutex::new((0, None));

fn publish(image: Option<Arc<Vec<u8>>>) {
    if let Ok(mut g) = STAGE_IMAGE.lock() {
        g.0 += 1;
        g.1 = image;
    }
}

/// Lane R11-INVENTORY: paints the last published thumbnail image over a `w` x `h` sRGB screenshot of the movies (the
/// menu shots, `OW_MENU_SHOTS`), as the window draws it over them. False when none is published.
pub fn paint_over(rgba: &mut [u8], w: u32, h: u32) -> bool {
    let image = STAGE_IMAGE.lock().ok().and_then(|g| g.1.clone());
    let Some(img) = image else { return false };
    crate::hud::composite(rgba, w, h, &img, STAGE.0, STAGE.1);
    true
}

/// The play drawer's thumbnails.
#[derive(Debug, Default)]
pub struct Thumbs {
    /// By view-model id (the quick slot it was built in; backpack weapons from 5).
    pub made: Vec<(u8, Thumb)>,
    /// Whether the slots were tried (once per run).
    pub tried: bool,
    pub notes: Vec<String>,
    /// The cell rectangles the stage image was laid out for.
    laid_for: Vec<(u8, [f32; 4])>,
    /// Lane R9-INVENTORY: the slot table's generation it was laid out for (`crate::inventory::sync`).
    laid_generation: u64,
    /// Lane R11-INVENTORY: the backpack cells it was laid out for (`crate::inventory::feed::backpack_rects`).
    laid_backpack: Vec<([f32; 4], String)>,
    /// BL2_MMO fork: gun-only thumbnails by weapon identity (None when it could not be drawn).
    by_key: Vec<(String, Option<Thumb>)>,
    loader: GunLoader,
}

/// BL2_MMO fork (decision 2026-12-11-18): whether a list with cells to cover is open: the StatusMenu, or another
/// movie's inventory list (a vending machine's) whose cells the world published.
fn lists_open() -> bool {
    super::status_menu::is_open() || !super::feed::backpack_rects().is_empty()
}

/// BL2_MMO fork: the gun-only thumbnails' own package store (as the item drawer opens one), opened on first use.
#[derive(Default)]
pub struct GunLoader {
    store: Option<Result<(ow_defs::DefStore, ow_object::heap::ObjectSpace, crate::scene::Scene), String>>,
}

impl std::fmt::Debug for GunLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GunLoader")
    }
}

impl GunLoader {
    /// The thumbnail of the gun `spec` describes, drawn alone (`ViewModel::load_gun_only`).
    fn thumb(
        &mut self,
        spec: &super::world_items::GunSpec,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Result<Option<Thumb>, String> {
        let store = self.store.get_or_insert_with(super::item_draw::open_store);
        let (defs, space, scene) = store.as_mut().map_err(|e| e.clone())?;
        let sources = crate::weapon::view::ViewSources {
            body_class: crate::player_class::body_class(defs, space),
            weapon_type: Some(spec.weapon_type.clone()),
            parts: spec.parts.clone(),
            balance: spec.balance.clone(),
            manufacturer: spec.manufacturer.clone(),
        };
        let read = crate::weapon::view::ViewDefs::read(defs, space, &sources);
        let mut view = crate::weapon::view::ViewModel::load_gun_only(defs, space, scene, read)?;
        view.attach(device, queue, format)?;
        thumbs::render(&mut view, device, queue, format)
    }
}

/// Where a `tw` x `th` thumbnail goes inside `cell` (x, y, w, h): fitted whole, centred, inset.
pub fn fit(cell: [f32; 4], tw: u32, th: u32) -> Option<(i32, i32, u32, u32)> {
    let (w, h) = (cell[2] - 2.0 * INSET, cell[3] - 2.0 * INSET);
    if w <= 1.0 || h <= 1.0 || tw == 0 || th == 0 {
        return None;
    }
    let s = (w / tw as f32).min(h / th as f32);
    let (fw, fh) = ((tw as f32 * s).floor().max(1.0), (th as f32 * s).floor().max(1.0));
    let x = cell[0] + (cell[2] - fw) / 2.0;
    let y = cell[1] + (cell[3] - fh) / 2.0;
    Some((x.round() as i32, y.round() as i32, fw as u32, fh as u32))
}

impl Thumbs {
    /// Once the StatusMenu is open: makes each slot's thumbnail (the held view model at `held.0`, the others in
    /// `others`) on the first call, then lays them out whenever the cells moved.
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene_format: Option<wgpu::TextureFormat>,
        held: (u8, Option<&mut crate::weapon::view::ViewModel>),
        others: &mut [(u8, Option<crate::weapon::view::ViewModel>)],
    ) {
        if !lists_open() {
            if !self.laid_for.is_empty() || !self.laid_backpack.is_empty() {
                self.laid_for.clear();
                self.laid_backpack.clear(); // Lane R11-INVENTORY
                publish(None);
            }
            return;
        }
        if !self.tried {
            self.tried = true;
            match scene_format {
                Some(format) => {
                    let mut views: Vec<(u8, &mut crate::weapon::view::ViewModel)> = Vec::new();
                    if let (s, Some(v)) = held {
                        views.push((s, v));
                    }
                    views.extend(others.iter_mut().filter_map(|(s, v)| v.as_mut().map(|v| (*s, v))));
                    for (slot, v) in views {
                        match thumbs::render(v, device, queue, format) {
                            Ok(Some(t)) => {
                                self.notes.push(format!("slot {slot}: {} x {}, {} px covered", t.width, t.height, t.covered()));
                                // `OW_INVENTORY_THUMBS=<folder>`: each thumbnail also saved as a PNG (evidence).
                                if let Some(dir) = std::env::var_os("OW_INVENTORY_THUMBS") {
                                    let dir = std::path::PathBuf::from(dir);
                                    let _ = std::fs::create_dir_all(&dir);
                                    if let Ok(png) = ow_assets::png::encode(t.width, t.height, &t.rgba) {
                                        let _ = std::fs::write(dir.join(format!("thumb_slot{slot}.png")), png);
                                    }
                                }
                                self.made.push((slot, t));
                            }
                            Ok(None) => self.notes.push(format!("slot {slot}: no gun to draw")),
                            Err(e) => self.notes.push(format!("slot {slot}: {e}")),
                        }
                    }
                }
                None => self.notes.push("no scene format: not attached".into()),
            }
            self.notes.iter().for_each(|n| println!("inventory (R8-UPINV) thumbnail {n}"));
        }
        // BL2_MMO fork: a listed weapon that is not one of the loadout's view models gets a gun-only thumbnail, one a
        // frame (each is a load from the packages), kept by its identity.
        let mut drew_new = false;
        if let Some(format) = scene_format {
            let wanted = super::feed::backpack_rects().into_iter().map(|(_, k)| k).find(|k| {
                let made = super::sync::id_of_key(k).is_some_and(|id| self.made.iter().any(|(s, _)| *s == id));
                !made && !self.by_key.iter().any(|(b, _)| b == k)
            });
            if let Some(key) = wanted {
                let started = std::time::Instant::now();
                let result = match (key.strip_prefix("mesh:"), super::feed::gun_spec(&key)) {
                    // BL2_MMO fork (decision 2026-12-11-19): an item drawn from its static mesh.
                    (Some(mesh), _) => super::item_draw::thumbnail(mesh, device, queue, format),
                    (None, Some(spec)) => self.loader.thumb(&spec, device, queue, format),
                    (None, None) => Err("no gun description published".into()),
                };
                let short = key.strip_prefix("mesh:").unwrap_or_else(|| key.split('|').nth(1).unwrap_or(&key)).rsplit('.').next().unwrap_or("").to_string();
                match result {
                    Ok(Some(t)) => {
                        println!("inventory (R11-INVENTORY) gun-only thumbnail {short}: {} x {}, {} ms", t.width, t.height, started.elapsed().as_millis());
                        self.by_key.push((key, Some(t)));
                        drew_new = true;
                    }
                    Ok(None) => {
                        println!("inventory (R11-INVENTORY) gun-only thumbnail {short}: no gun to draw");
                        self.by_key.push((key, None));
                    }
                    Err(e) => {
                        println!("inventory (R11-INVENTORY) gun-only thumbnail {short}: {e}");
                        self.by_key.push((key, None));
                    }
                }
            }
        }
        let rects = super::feed::cell_rects();
        let generation = super::sync::generation(); // Lane R9-INVENTORY: re-laid when the slots moved
        let backpack = super::feed::backpack_rects(); // Lane R11-INVENTORY: the backpack cells too
        if drew_new || rects != self.laid_for || generation != self.laid_generation || backpack != self.laid_backpack {
            if backpack.len() != self.laid_backpack.len() && !backpack.is_empty() {
                let drawn = backpack.iter().filter(|(_, k)| super::sync::id_of_key(k).is_some_and(|id| self.made.iter().any(|(s, _)| *s == id))).count();
                println!("inventory (R11-INVENTORY) backpack thumbnails: {drawn} of {} weapon cells have a thumbnail", backpack.len());
            }
            self.laid_for = rects;
            self.laid_generation = generation;
            self.laid_backpack = backpack;
            publish(Some(Arc::new(self.stage_image())));
        }
    }

    /// The thumbnails laid into a stage-sized image (premultiplied sRGB) at the last cell rectangles.
    pub fn stage_image(&self) -> Vec<u8> {
        let (w, h) = STAGE;
        let mut img = vec![0u8; (w * h * 4) as usize];
        for (slot, rect) in &self.laid_for {
            // Lane R9-INVENTORY: the thumbnail of the weapon now in the cell's slot (its view-model id).
            let id = super::sync::id_in_slot(*slot);
            let Some((_, t)) = self.made.iter().find(|(s, _)| *s == id) else { continue };
            if let Some((x, y, fw, fh)) = fit(*rect, t.width, t.height) {
                thumbs::blit(&mut img, w, h, t, x, y, fw, fh);
            }
        }
        // Lane R11-INVENTORY: each backpack weapon cell gets its weapon's thumbnail (by its view-model id).
        for (rect, key) in &self.laid_backpack {
            let from_view = super::sync::id_of_key(key).and_then(|id| self.made.iter().find(|(s, _)| *s == id)).map(|(_, t)| t);
            // BL2_MMO fork: else its gun-only thumbnail.
            let from_key = || self.by_key.iter().find(|(k, _)| k == key).and_then(|(_, t)| t.as_ref());
            let Some(t) = from_view.or_else(from_key) else { continue };
            if let Some((x, y, fw, fh)) = fit(*rect, t.width, t.height) {
                thumbs::blit(&mut img, w, h, t, x, y, fw, fh);
            }
        }
        img
    }

    /// Paints the laid-out thumbnails over a screenshot (`w` x `h`, sRGB), stretched from the stage as the movies are.
    /// False when nothing is laid out.
    pub fn composite(&self, rgba: &mut [u8], w: u32, h: u32) -> bool {
        if (self.laid_for.is_empty() && self.laid_backpack.is_empty()) || (self.made.is_empty() && self.by_key.is_empty()) || !lists_open() {
            return false;
        }
        let img = self.stage_image();
        crate::hud::composite(rgba, w, h, &img, STAGE.0, STAGE.1);
        true
    }
}

const SHADER: &str = r"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(xy.x, 1.0 - xy.y);
    return o;
}
fn lin(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}
@fragment fn fs(o: Out) -> @location(0) vec4<f32> {
    let p = textureSample(tex, samp, o.uv);
    if (DECODE && p.a > 0.0) {
        return vec4<f32>(lin(p.rgb / p.a) * p.a, p.a);
    }
    return p;
}
";

/// The window's pass that draws the thumbnails' stage image over the frame (after the movies), as
/// `crate::movie_overlay` draws the movies' texture.
pub struct ThumbOverlay {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    texture: wgpu::Texture,
    revision: u64,
    shown: bool,
}

impl std::fmt::Debug for ThumbOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThumbOverlay").field("revision", &self.revision).finish_non_exhaustive()
    }
}

impl ThumbOverlay {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> ThumbOverlay {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("inventory thumbnails"),
            size: wgpu::Extent3d { width: STAGE.0, height: STAGE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("inventory thumbnails"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("inventory thumbnails"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("inventory thumbnails"),
            source: wgpu::ShaderSource::Wgsl(format!("const DECODE: bool = {};\n{SHADER}", format.is_srgb()).into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("inventory thumbnails"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("inventory thumbnails"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        ThumbOverlay { pipeline, bind, texture, revision: 0, shown: false }
    }

    /// Uploads a new stage image when one was published, and draws it over `target` while the StatusMenu is open.
    pub fn encode(&mut self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let (rev, image) = STAGE_IMAGE.lock().map(|g| (g.0, g.1.clone())).unwrap_or((0, None));
        if rev != self.revision {
            self.revision = rev;
            self.shown = image.is_some();
            if let Some(img) = image {
                queue.write_texture(
                    self.texture.as_image_copy(),
                    &img,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(STAGE.0 * 4), rows_per_image: Some(STAGE.1) },
                    wgpu::Extent3d { width: STAGE.0, height: STAGE.1, depth_or_array_layers: 1 },
                );
            }
        }
        if !self.shown || !lists_open() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("inventory thumbnails"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumbnail_fits_inside_its_cell() {
        let (x, y, w, h) = fit([100.0, 50.0, 200.0, 60.0], 256, 112).unwrap();
        assert!(w <= 192 && h <= 52);
        assert!(x >= 100 && y >= 50);
        assert!(x as u32 + w <= 300 && y as u32 + h <= 110);
        assert!(fit([0.0, 0.0, 6.0, 6.0], 256, 112).is_none());
    }
}
