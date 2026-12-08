//! Owner: lane V5-CHAIN. Tests of the post-process chain on invented values. The drawn test needs a GPU adapter (or
//! the platform's software adapter) and the census reads the installed game, so both are `#[ignore]`d in the
//! ordinary run: `cargo test -p ow-host -- --ignored post::chain`.

use super::*;
use crate::executor::block_on;

fn settings(fields: &[(&str, Field)]) -> Settings {
    Settings { fields: fields.iter().map(|(n, f)| (n.to_string(), f.clone())).collect() }
}

fn colour(r: f32, g: f32, b: f32) -> Field {
    Field::Struct(settings(&[("R", Field::Float(r)), ("G", Field::Float(g)), ("B", Field::Float(b))]))
}

/// A box volume from `lo` to `hi` (uu).
fn volume(name: &str, priority: f32, lo: [f64; 3], hi: [f64; 3], s: Settings) -> PostVolume {
    PostVolume {
        path: name.into(),
        priority,
        enabled: true,
        settings: s,
        hulls: vec![hull_planes(&[lo, hi], &[])],
        ..PostVolume::default()
    }
}

fn inputs(volumes: Vec<PostVolume>) -> PostInputs {
    PostInputs {
        world: Some((
            "Map.TheWorld.PersistentLevel.WorldInfo_0".into(),
            settings(&[
                ("bEnableBloom", Field::Bool(true)),
                ("Bloom_Scale", Field::Float(1.0)),
                ("Bloom_InterpolationDuration", Field::Float(1.0)),
                ("Scene_HighLights", colour(1.0, 1.0, 1.0)),
                ("Scene_InterpolationDuration", Field::Float(0.0)),
            ]),
        )),
        volumes,
        ..PostInputs::default()
    }
}

fn warm() -> Settings {
    settings(&[
        ("bEnableBloom", Field::Bool(false)),
        ("Bloom_Scale", Field::Float(3.0)),
        ("Bloom_InterpolationDuration", Field::Float(2.0)),
        ("Scene_HighLights", colour(1.0, 0.5, 0.0)),
        ("Scene_InterpolationDuration", Field::Float(0.0)),
    ])
}

#[test]
fn the_blend_factor_is_ue3s() {
    assert_eq!(blend_factor(0.0, 0.0, 0.016), 1.0);
    assert_eq!(blend_factor(1.0, 0.5, 0.5), 1.0);
    assert!((blend_factor(2.0, 0.0, 0.5) - 0.25).abs() < 1e-6);
    // Half of the way is gone: the rest of 1 s is 0.5 s, of which 0.25 s is half.
    assert!((blend_factor(1.0, 0.5, 0.25) - 0.5).abs() < 1e-6);
}

#[test]
fn the_highest_priority_containing_enabled_volume_wins() {
    let mut vs = vec![
        volume("Low", 1.0, [-100.0; 3], [100.0; 3], Settings::default()),
        volume("High", 5.0, [0.0; 3], [50.0; 3], Settings::default()),
        volume("Tie", 5.0, [0.0; 3], [50.0; 3], Settings::default()),
    ];
    assert_eq!(volume_at(&vs, [10.0; 3]), Some(1), "the earlier of a tie");
    assert_eq!(volume_at(&vs, [-10.0; 3]), Some(0));
    assert_eq!(volume_at(&vs, [500.0; 3]), None);
    vs[1].enabled = false;
    assert_eq!(volume_at(&vs, [10.0; 3]), Some(2));
    vs[0].unbound = Some(true);
    assert_eq!(volume_at(&vs, [500.0; 3]), Some(0), "an unbound volume applies everywhere");
}

#[test]
fn a_volume_replaces_the_defaults_and_blends_by_its_category_durations() {
    let inputs = inputs(vec![volume("Warm", 1.0, [0.0; 3], [100.0; 3], warm())]);
    let mut blend = Blend::default();
    // The first frame snaps to what is in effect.
    let r = blend.update(&inputs, [-50.0; 3], 0.0).clone();
    assert_eq!((r.volume, r.settled, r.settings.float("Bloom_Scale")), (None, true, Some(1.0)));
    let _ = blend.update(&inputs, [-50.0; 3], 1.0);
    // Entering the volume: Bloom over the target's 2 s, Scene at once, the bool at once.
    let r = blend.update(&inputs, [50.0; 3], 1.5).clone();
    assert_eq!(r.volume, Some(0));
    assert!(!r.settled);
    assert!((r.settings.float("Bloom_Scale").unwrap() - 1.5).abs() < 1e-5, "{:?}", r.settings.float("Bloom_Scale"));
    assert_eq!(r.settings.bool("bEnableBloom"), Some(false));
    assert_eq!(r.settings.floats("Scene_HighLights", ["R", "G", "B"]), Some([1.0, 0.5, 0.0]));
    let r = blend.update(&inputs, [50.0; 3], 3.0).clone();
    assert!(r.settled);
    assert_eq!(r.settings, warm());
    // A clock that goes back (a capture view's first frame) snaps.
    let r = blend.update(&inputs, [-50.0; 3], 0.0).clone();
    assert!(r.settled);
    assert_eq!(r.settings.float("Bloom_Scale"), Some(1.0));
}

#[test]
fn volume_blend_times_apply_where_no_category_duration_does() {
    let s = settings(&[("Tint", Field::Float(2.0))]);
    let mut v = volume("V", 1.0, [0.0; 3], [100.0; 3], s);
    v.blend_in = Some(1.0);
    v.blend_out = Some(0.0);
    let inputs = PostInputs {
        world: Some(("W".into(), settings(&[("Tint", Field::Float(0.0))]))),
        volumes: vec![v],
        ..PostInputs::default()
    };
    let mut blend = Blend::default();
    let _ = blend.update(&inputs, [-1.0; 3], 0.0);
    let r = blend.update(&inputs, [1.0; 3], 0.5).clone();
    assert!((r.settings.float("Tint").unwrap() - 1.0).abs() < 1e-5);
    let r = blend.update(&inputs, [-1.0; 3], 0.6).clone();
    assert_eq!(r.settings.float("Tint"), Some(0.0), "blend out 0: at once");
}

#[test]
fn settings_read_by_name_and_differ_by_field() {
    let s = warm();
    assert_eq!(s.float("bloom_scale"), Some(3.0), "names ignore ASCII case");
    assert_eq!(s.float("Nope"), None);
    assert_eq!(s.category_duration("Bloom_Scale"), Some(2.0));
    assert_eq!(s.category_duration("Bloom_InterpolationDuration"), None);
    assert_eq!(s.category_duration("bEnableBloom"), None);
    let defaults = inputs(Vec::new()).world.unwrap().1;
    assert_eq!(s.differing(&defaults), vec!["bEnableBloom", "Bloom_Scale", "Bloom_InterpolationDuration", "Scene_HighLights"]);
    assert_eq!(s.show_fields(&["Bloom_Scale", "Absent"]), "Bloom_Scale=3");
}

#[test]
fn stages_and_kinds_follow_the_packages_names() {
    assert_eq!(Stage::of(Some("SDPG_WorldPreAlphaPostProcess")), Stage::BeforeTranslucency);
    assert_eq!(Stage::of(Some("SDPG_World")), Stage::AfterWorld); // Lane V5-DOF: the world group
    assert_eq!(Stage::of(None), Stage::AfterScene);
    assert_eq!(EntryKind::of("Engine.FXAAEffect"), EntryKind::Fxaa);
    assert_eq!(EntryKind::of("Engine.EdgeDetectionPostProcessEffect"), EntryKind::EdgeDetection);
    assert_eq!(EntryKind::of("Game.SomethingElse"), EntryKind::Other);
    let recorded = ChainEffect::recorded();
    let kinds: Vec<EntryKind> = recorded.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [EntryKind::AmbientOcclusion, EntryKind::EdgeDetection, EntryKind::Fxaa, EntryKind::Uber]);
    assert_eq!(recorded[1].stage, Stage::BeforeTranslucency);
}

#[test]
fn the_hdr_scene_target_is_not_encoded_in_the_shader() {
    assert!(!crate::colour::encodes_in_shader(SCENE_FORMAT));
    assert!(crate::colour::shader_prelude(SCENE_FORMAT).starts_with("const COLOUR_ENCODE_OUTPUT: bool = false;\n"));
    assert_eq!(crate::colour::clear_colour(SCENE_FORMAT, wgpu::Color::RED), wgpu::Color::RED);
}

fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

/// A pass that writes one colour everywhere.
struct Fill([f64; 4]);

impl PostPass for Fill {
    fn encode(&mut self, _: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, _: &wgpu::TextureView, output: &wgpu::TextureView) {
        let [r, g, b, a] = self.0;
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fill"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
    }
}

/// The centre pixel of the chain's output for a scene cleared to linear `scene`.
fn run(device: &wgpu::Device, queue: &wgpu::Queue, chain: &mut PostChain, scene: wgpu::Color) -> [u8; 4] {
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let depth = device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let vp = Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]] };
    let rgba = crate::anim::arms::capture_with(device, queue, format, (4, 4), &mut |encoder, target| {
        let hdr = chain.begin(device, (4, 4), [0.0; 3], 0.0);
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &hdr,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(scene), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        chain.finish(device, queue, encoder, &depth, target, &vp, [0.0; 3]);
        Ok(())
    })
    .unwrap();
    let px = &rgba[(2 * 4 + 2) * 4..][..4];
    [px[0], px[1], px[2], px[3]]
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn stubs_pass_through_and_an_installed_pass_runs_in_its_slot() {
    let Some((device, queue)) = headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    let mut chain = PostChain::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb, PostInputs::default(), &OutlineInputs::default());
    assert_eq!(chain.slots.len(), 4);
    assert!(matches!(chain.slots[1].pass, SlotPass::Outline));
    // Linear 0.5 encodes to sRGB byte 188; above 1 is clamped to 255 at the output, not before.
    let scene = wgpu::Color { r: 0.5, g: 2.0, b: 0.0, a: 1.0 };
    let px = run(&device, &queue, &mut chain, scene);
    assert!((i32::from(px[0]) - 188).abs() <= 1 && px[1] == 255 && px[2] == 0, "{px:?}");
    assert!(chain.install(EntryKind::Uber, Box::new(Fill([0.0, 0.0, 1.0, 1.0]))));
    assert!(!chain.install(EntryKind::Other, Box::new(Fill([0.0; 4]))));
    let px = run(&device, &queue, &mut chain, scene);
    assert_eq!(px, [0, 0, 255, 255]);
    // Lane V5-GRADE join: a pass at the grade's order runs last in the slot whatever the install order.
    assert!(chain.install_ordered(EntryKind::Uber, UBER_ORDER_GRADE, Box::new(Fill([1.0, 0.0, 0.0, 1.0]))));
    assert!(chain.install(EntryKind::Uber, Box::new(Fill([0.0, 1.0, 0.0, 1.0]))));
    let px = run(&device, &queue, &mut chain, scene);
    assert_eq!(px, [255, 0, 0, 255]);
}

/// The census on the installed game: `OW_BL2_ROOT` is the install folder, `OW_POST_MAPS` the maps (default
/// Sanctuary_P, Glacial_P, Frost_P). Prints to stdout only.
#[test]
#[ignore = "reads the installed game (OW_BL2_ROOT)"]
fn installed_census() {
    use ow_core::{PackageName, ParityMode};
    use ow_defs::identity::IdentityPolicy;
    let Some(root) = std::env::var_os("OW_BL2_ROOT") else {
        eprintln!("OW_BL2_ROOT not set: skipped");
        return;
    };
    let maps = std::env::var("OW_POST_MAPS").unwrap_or_else(|_| "Sanctuary_P,Glacial_P,Frost_P".into());
    let install = crate::find_install(std::path::Path::new(&root)).unwrap();
    for map in maps.split(',') {
        let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off).unwrap();
        let mut space = ObjectSpace::new();
        let assets = crate::scene::SceneAssets::new(install.cooked.clone());
        let name = PackageName::parse(map).unwrap();
        let scene = Scene::load_at(&mut defs, &mut space, &assets, &name, None).unwrap();
        let inputs = PostInputs::read(&mut defs, &mut space, &scene);
        for line in inputs.census() {
            println!("census {map} {line}");
        }
    }
}

#[test]
fn an_effect_takes_the_world_value_only_where_its_override_flag_is_set() {
    let s = settings(&[
        ("bOverride_Scene_Desaturation", Field::Bool(true)),
        ("Scene_Desaturation", Field::Float(0.2)),
        ("bOverride_Scene_Colorize", Field::Bool(false)),
        ("Scene_Colorize", colour(1.0, 1.0, 1.0)),
    ]);
    let mut uber = ChainEffect::recorded().remove(3);
    uber.values = vec![("SceneDesaturation".into(), Field::Float(0.0)), ("SceneColorize".into(), colour(0.5, 0.5, 0.5))];
    assert_eq!(effective(&s, "Scene_Desaturation", Some(&uber), "SceneDesaturation"), Some(Field::Float(0.2)));
    assert_eq!(effective(&s, "Scene_Colorize", Some(&uber), "SceneColorize"), Some(colour(0.5, 0.5, 0.5)));
    uber.use_world_settings = Some(false);
    assert_eq!(effective(&s, "Scene_Desaturation", Some(&uber), "SceneDesaturation"), Some(Field::Float(0.0)));
    // No entry: the setting itself.
    assert_eq!(effective(&s, "Scene_Colorize", None, "SceneColorize"), Some(colour(1.0, 1.0, 1.0)));
}
