//! Owner: lane V1-EMISSIVE. Tests of the emissive rules on invented values (AGENTS.md rule 9); the drawn test needs a
//! GPU adapter or the software fallback and is `#[ignore]`d in the ordinary run
//! (`cargo test -p ow-host -- --ignored material::emissive`).

use super::*;
use crate::draw::{Batch, BatchKey, DrawPlan, Instance, MeshData, SectionRange, Vertex};
use crate::scene::{MaterialStatus, MaterialTexture, TextureSource};
use ow_package::package::Package;
use ow_package::testkit::{PackageBuilder, words};

fn texture(path: &str, parameter: &str, depth: u32) -> MaterialTexture {
    MaterialTexture {
        path: path.to_string(),
        parameter: Some(parameter.to_string()),
        from: TextureSource::Instance,
        depth,
    }
}

fn material(textures: Vec<MaterialTexture>) -> SceneMaterial {
    SceneMaterial { class: "Engine.MaterialInstanceConstant".into(), parent: None, textures, two_sided: None, status: MaterialStatus::Read }
}

fn info(scalars: &[(&str, f32)]) -> MaterialInfo {
    let mut i = MaterialInfo::empty();
    i.lighting_model = Some("MLM_Phong".into());
    i.scalars = scalars.iter().map(|(n, v)| (n.to_string(), *v)).collect();
    i
}

fn le(words: &[i32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// An invented static parameter tail: one texture reference, no lookups, one switch and one mask, no normals or
/// terrain layers. Names index into `["None", "sw_Glow", "chan_Mask"]`.
fn tail(switch: bool, mask: [bool; 4]) -> Vec<u8> {
    let mut b = le(&[0, 0, 7]);
    b.extend([0u8; 16]);
    b.extend(le(&[0, 1, -3, 1, 2, 3, 4, 5, 6, 0, 9]));
    b.extend([0u8; 16]);
    b.extend(le(&[1, 1, 0, i32::from(switch), 1]));
    b.extend([0u8; 16]);
    b.extend(le(&[1, 2, 2]));
    b.extend(le(&mask.map(i32::from)));
    b.extend(le(&[0]));
    b.extend([0u8; 16]);
    b.extend(le(&[0, 0]));
    b
}

fn names() -> Vec<String> {
    ["None", "sw_Glow", "chan_Mask"].map(String::from).to_vec()
}

#[test]
fn the_static_parameter_set_decodes_switches_and_masks_exactly() {
    let set = static_parameters(&tail(true, [false, true, false, false]), &names()).unwrap();
    assert_eq!(set.switches, vec![StaticEntry { name: "sw_Glow".into(), value: [true, false, false, false], overrides: true }]);
    // The name's number 2 is the second instance: `_1`.
    assert_eq!(set.masks, vec![StaticEntry { name: "chan_Mask_1".into(), value: [false, true, false, false], overrides: false }]);
}

#[test]
fn a_static_parameter_set_that_does_not_consume_its_bytes_is_refused() {
    let mut extra = tail(false, [true; 4]);
    extra.push(0);
    assert!(static_parameters(&extra, &names()).unwrap_err().contains("left over"));
    let short = tail(false, [true; 4]);
    assert!(static_parameters(&short[..short.len() - 1], &names()).is_err());
    // A boolean other than 0 or 1 is refused.
    let mut bad = tail(false, [true; 4]);
    let at = bad.len() - 8 - 16 - 4 - 16;
    bad[at] = 2;
    assert!(static_parameters(&bad, &names()).is_err());
}

fn entry(name: &str, value: PropValue) -> PropEntry {
    PropEntry::new(name, 0, value, None)
}

#[test]
fn the_input_reads_a_null_expression_as_stripped_and_a_missing_one_as_unconnected() {
    let none = |_: i32| (String::new(), None);
    assert_eq!(input_of(&[entry("Expression", PropValue::Object(0))], &none), EmissiveInput::Stripped);
    let vector = |_: i32| ("Engine.MaterialExpressionVectorParameter".to_string(), Some("Color".to_string()));
    assert_eq!(
        input_of(&[entry("Expression", PropValue::Object(5))], &vector),
        EmissiveInput::Connected { class: "Engine.MaterialExpressionVectorParameter".into(), parameter: Some("Color".into()) }
    );
    let constant = PropValue::Struct {
        ty: "Color".into(),
        fields: vec![
            entry("B", PropValue::Byte(0)),
            entry("G", PropValue::Byte(128)),
            entry("R", PropValue::Byte(255)),
            entry("A", PropValue::Byte(255)),
        ],
        start: 0,
    };
    assert_eq!(
        input_of(&[entry("Mask", PropValue::Int(1)), entry("Constant", constant)], &none),
        EmissiveInput::Unconnected(Some([255, 128, 0]))
    );
    assert_eq!(input_of(&[entry("Mask", PropValue::Int(1))], &none), EmissiveInput::Unconnected(None));
}

fn stripped(switch: Option<bool>, mask: Option<[bool; 4]>, vectors: &[(&str, [f32; 4])]) -> EmissiveMaterial {
    EmissiveMaterial {
        input: EmissiveInput::Stripped,
        vectors: vectors.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
        switches: switch.map(|s| ("sw_Emissive".to_string(), s)).into_iter().collect(),
        masks: mask.map(|m| ("chan_EmissiveMask".to_string(), m)).into_iter().collect(),
        static_set: None,
    }
}

#[test]
fn a_stripped_input_takes_the_named_texture_gated_by_the_switch() {
    let m = material(vec![texture("T.Lamp_Emis", "p_emissive", 0), texture("Common_Textures.Stub.StubWhite_Gray", "p_emissive", 1)]);
    let scale = [("p_EmissiveScale", [2.0, 1.0, 0.5, 1.0])];
    // On, with the child's texture, the colour times the strength scalar, the mask's one channel.
    let on = emissive_source(&m, &info(&[("p_EmissiveBrightness", 2.0)]), &stripped(Some(true), Some([false, true, false, false]), &scale));
    let EmissiveSource::Texture { candidates, channels, colour } = &on else { panic!("{on:?}") };
    assert_eq!(candidates.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["T.Lamp_Emis"]);
    assert_eq!(*channels, Channels::One(1));
    assert_eq!(*colour, [4.0, 2.0, 1.0]);
    assert_eq!(uniform(&on, true), [4.0, 2.0, 1.0, 2.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(uniform(&on, false), [0.0; 8]);
    // Off: skipped.
    assert_eq!(emissive_source(&m, &info(&[]), &stripped(Some(false), None, &scale)), EmissiveSource::Skipped(Skip::SwitchOff));
    // No switch, no mask, no colour: RGB times white.
    let plain = emissive_source(&m, &info(&[]), &stripped(None, None, &[]));
    assert!(matches!(plain, EmissiveSource::Texture { channels: Channels::Rgb, colour: [1.0, 1.0, 1.0], .. }), "{plain:?}");
    // A zero strength draws nothing.
    let zero = emissive_source(&m, &info(&[("p_emissive", 0.0)]), &stripped(Some(true), None, &scale));
    assert_eq!(zero, EmissiveSource::Skipped(Skip::ZeroStrength));
    // Two channels of the mask: no rule.
    let two = emissive_source(&m, &info(&[]), &stripped(Some(true), Some([true, true, false, false]), &[]));
    assert_eq!(two, EmissiveSource::Skipped(Skip::MaskChannels));
}

#[test]
fn stubs_colours_without_textures_and_unlit_materials_are_skipped() {
    let stub = material(vec![texture("Common_Textures.Stub.StubWhite_Gray", "p_emissive", 0)]);
    let colour = [("p_EmissiveScale", [1.0, 1.0, 1.0, 1.0])];
    assert_eq!(emissive_source(&stub, &info(&[]), &stripped(Some(true), None, &colour)), EmissiveSource::Skipped(Skip::StubTexture));
    let bare = material(vec![texture("T.Wall_Dif", "p_Diffuse", 0)]);
    assert_eq!(emissive_source(&bare, &info(&[]), &stripped(None, None, &colour)), EmissiveSource::Skipped(Skip::NoTexture));
    assert_eq!(emissive_source(&bare, &info(&[]), &stripped(None, None, &[])), EmissiveSource::Skipped(Skip::NoNamedSource));
    let mut unlit = info(&[]);
    unlit.lighting_model = Some("MLM_Unlit".into());
    let lamp = material(vec![texture("T.Lamp_Emis", "p_emissive", 0)]);
    assert_eq!(emissive_source(&lamp, &unlit, &stripped(None, None, &[])), EmissiveSource::Skipped(Skip::Unlit));
    // No tag: no emissive, whatever the names say.
    let absent = EmissiveMaterial { input: EmissiveInput::Absent, ..stripped(Some(true), None, &colour) };
    assert_eq!(emissive_source(&lamp, &info(&[]), &absent), EmissiveSource::None);
}

#[test]
fn with_no_emissive_name_a_sole_cooked_emis_texture_draws() {
    let bare = material(Vec::new());
    let mut i = info(&[]);
    i.cooked_textures = vec!["T.Sign_Dif".into(), "T.Sign_Emis".into(), "T.Sign_Msk".into()];
    let class_of = |t: &str| Some(if t == "T.NotATexture_Emis" { "Engine.TextureCube" } else { "Engine.Texture2D" }.to_string());
    let found = emissive_source_with(&bare, &i, &stripped(None, None, &[]), &class_of);
    let EmissiveSource::CookedTexture(c) = &found else { panic!("{found:?}") };
    assert_eq!(c.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["T.Sign_Emis"]);
    assert_eq!(uniform(&found, true), [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(uniform(&found, false), [0.0; 8]);
    // Without classes (plain `emissive_source`) the rule never applies.
    assert_eq!(emissive_source(&bare, &i, &stripped(None, None, &[])), EmissiveSource::Skipped(Skip::NoNamedSource));
    // Two candidates, a switch present, or a colour parameter: not taken.
    let mut two = i.clone();
    two.cooked_textures.push("T.Other_Emissive_2".into());
    assert_eq!(emissive_source_with(&bare, &two, &stripped(None, None, &[]), &class_of), EmissiveSource::Skipped(Skip::NoNamedSource));
    assert_eq!(emissive_source_with(&bare, &i, &stripped(Some(true), None, &[]), &class_of), EmissiveSource::Skipped(Skip::NoNamedSource));
    let colour = [("p_EmissiveScale", [1.0, 1.0, 1.0, 1.0])];
    assert_eq!(emissive_source_with(&bare, &i, &stripped(None, None, &colour), &class_of), EmissiveSource::Skipped(Skip::NoTexture));
    // Only a `Texture2D` counts.
    let mut cube = info(&[]);
    cube.cooked_textures = vec!["T.NotATexture_Emis".into()];
    assert_eq!(emissive_source_with(&bare, &cube, &stripped(None, None, &[]), &class_of), EmissiveSource::Skipped(Skip::NoNamedSource));
}

#[test]
fn a_vector_parameter_on_the_input_and_an_unconnected_constant_draw_as_colours() {
    let m = material(Vec::new());
    let ev = EmissiveMaterial {
        input: EmissiveInput::Connected { class: "Engine.MaterialExpressionVectorParameter".into(), parameter: Some("Glow".into()) },
        vectors: vec![("glow".into(), [0.5, 0.25, 0.0, 1.0])],
        ..Default::default()
    };
    assert_eq!(emissive_source(&m, &info(&[]), &ev), EmissiveSource::Vector("Glow".into(), [0.5, 0.25, 0.0]));
    let black = EmissiveMaterial { vectors: vec![("Glow".into(), [0.0, 0.0, 0.0, 1.0])], ..ev.clone() };
    assert_eq!(emissive_source(&m, &info(&[]), &black), EmissiveSource::Skipped(Skip::ZeroStrength));
    let switch = EmissiveMaterial {
        input: EmissiveInput::Connected { class: "Engine.MaterialExpressionStaticSwitchParameter".into(), parameter: None },
        ..Default::default()
    };
    assert_eq!(emissive_source(&m, &info(&[]), &switch), EmissiveSource::Skipped(Skip::SwitchInputsStripped));
    let constant = EmissiveMaterial { input: EmissiveInput::Unconnected(Some([255, 0, 0])), ..Default::default() };
    assert_eq!(emissive_source(&m, &info(&[]), &constant), EmissiveSource::Constant([1.0, 0.0, 0.0]));
    assert_eq!(uniform(&EmissiveSource::Constant([1.0, 0.0, 0.0]), false), [1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0]);
    let black = EmissiveMaterial { input: EmissiveInput::Unconnected(Some([0, 0, 0])), ..Default::default() };
    assert_eq!(emissive_source(&m, &info(&[]), &black), EmissiveSource::None);
}

#[test]
fn the_values_go_after_the_tint_in_the_material_uniform() {
    let mut params = vec![0u8; EMISSIVE_OFFSET + EMISSIVE_BYTES];
    set_uniform(&mut params, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    assert_eq!(EMISSIVE_OFFSET, 112); // after the wind (64..96) and V1-PARAMS' tint (96..112)
    assert_eq!(&params[EMISSIVE_OFFSET..EMISSIVE_OFFSET + 4], &1.0f32.to_le_bytes());
    assert_eq!(&params[EMISSIVE_OFFSET + 28..], &8.0f32.to_le_bytes());
    assert!(params[..EMISSIVE_OFFSET].iter().all(|&b| b == 0));
}

fn texture_of(data: &[u8]) -> TextureAsset {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let class = b.add_import("Core", "Class", 0, "Texture2D");
    let mut payload = words(&[0]);
    payload.extend(b.enum_tag("Format", "EPixelFormat", "PF_A8R8G8B8"));
    payload.extend(b.none());
    payload.extend(vec![0u8; 16]);
    let n = data.len() as u32;
    payload.extend(words(&[1, 0, n, n, 0]));
    payload.extend(data);
    payload.extend(words(&[4, 4]));
    b.add_export(class, "Probe", payload);
    let package = Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap();
    ow_assets::texture::read_texture(&package, 1, 4, &ow_package::props::NoArrayTypes, std::path::Path::new("."))
        .unwrap()
}

/// The centre pixel (RGBA) of a lit grey triangle ahead of a camera at the origin, in a scene with no light at all,
/// drawn with emissive source `source` (its texture a uniform `texel`).
fn centre(device: &wgpu::Device, queue: &wgpu::Queue, source: EmissiveSource, texel: [u8; 4]) -> [u8; 4] {
    use crate::render::{Lighting, SceneRenderer};
    use ow_core::units::Rotator;
    let vertices = [[0.0, -50.0, -50.0], [0.0, 150.0, -50.0], [0.0, -50.0, 150.0]]
        .map(|position| Vertex { position, normal: [-1.0, 0.0, 0.0], uv: [0.0, 0.0], lightmap_uv: [0.0, 0.0] })
        .to_vec();
    let mesh = MeshData {
        path: "Meshes.Probe".into(),
        vertices,
        indices: vec![0, 1, 2],
        sections: vec![SectionRange { first_index: 0, index_count: 3 }],
        lightmap_uvs: false,
        lod: 0, // Lane V2-CULL hook
    };
    let affine = crate::frame::Placement::new([200.0, 0.0, 0.0], Rotator::default(), 1.0, [1.0; 3]).affine().unwrap();
    let slot = MaterialSlot {
        path: "Mats.Probe".into(),
        diffuse: Vec::new(),
        constant: None,
        blend: crate::material::Blend::Opaque,
        unlit: false,
        clip: crate::material::DEFAULT_CLIP,
        sky: None,
        tint: [1.0; 3],
        specular: Default::default(), // Lane V1-SPEC
        translucent: Default::default(),
        master: Default::default(), // Lane V1-MASTERS
    };
    let plan = DrawPlan {
        meshes: vec![mesh],
        slots: vec![slot],
        lightings: Vec::new(),
        batches: vec![Batch {
            key: BatchKey { mesh: 0, section: 0, material: Some(0), lighting: None, two_sided: true, mirrored: false },
            instances: vec![Instance::new(&affine)],
        }],
        stats: Default::default(),
        outline: Default::default(),
        post: Default::default(), // Lane V5-CHAIN hook
        terrain_layers: Default::default(),
        normals: Default::default(),
        vertex_colour: Default::default(), // Lane V1-VCOLOR
        emissive: PlanEmissive { slots: vec![SlotEmissive { source }], sources: Default::default() },
        animated: Default::default(), // lane V1-ANIM
        movers: Default::default(),
        foliage: Default::default(),
        cull: Default::default(), // Lane V2-CULL
    };
    let mut decode = |_: &str| Ok::<_, String>(texture_of(&texel.repeat(16)));
    let dark = Lighting { sun_direction: [0.0, 0.0, 1.0], sun: [0.0; 3], sky_upper: [0.0; 3], sky_lower: [0.0; 3], exposure: 1.0, fog: Default::default(), dynamic: Default::default(), shadow: Default::default() }; // Lane V3-FOG, V3-DYNLIGHTS, V3-SHADOWS
    let mut r = SceneRenderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm, &plan, dark, &mut decode).unwrap();
    let camera = crate::camera::FlyCamera::at([0.0; 3], Rotator::default());
    let vp = camera.view_projection(32, 32).unwrap();
    let rgba = r.capture(device, queue, (32, 32), &vp, [0.0; 3]).unwrap();
    let at = (16 * 32 + 16) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn the_emissive_term_shows_where_there_is_no_light() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = crate::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .or_else(|_| crate::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())))
    .expect("an adapter, or the software fallback");
    let (device, queue) =
        crate::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let errors = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = std::sync::Arc::clone(&errors);
    device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
        sink.lock().unwrap().push(e.to_string());
    }));
    let none = centre(&device, &queue, EmissiveSource::None, [0; 4]);
    let red = centre(&device, &queue, EmissiveSource::Constant([1.0, 0.0, 0.0]), [0; 4]);
    // One channel (G, 255) of the texture, drawn grey times the colour (0, 1, 0).
    let one = EmissiveSource::Texture {
        candidates: vec![DiffuseCandidate { path: "T.Probe_Emis".into(), priority: 80, stub: false }],
        channels: Channels::One(1),
        colour: [0.0, 1.0, 0.0],
    };
    let green = centre(&device, &queue, one, [0, 255, 0, 255]);
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    assert!(none[0] < 4 && none[1] < 4, "{none:?}");
    assert!(red[0] > 250 && red[1] < 4, "{red:?}");
    assert!(green[1] > 250 && green[0] < 4, "{green:?}");
}
