//! Owner: lane V1-NORMAL. Tests of the normal-map rules on invented values (AGENTS.md rule 9); the drawn test needs a
//! GPU adapter or the software fallback and is `#[ignore]`d in the ordinary run
//! (`cargo test -p ow-host -- --ignored material::normal`).

use super::*;
use crate::draw::{Batch, BatchKey, DrawPlan, Instance, SectionRange, Vertex};
use crate::scene::{MaterialStatus, MaterialTexture, TextureSource};
use ow_assets::mesh::MeshVertex;
use ow_package::package::Package;
use ow_package::testkit::{PackageBuilder, words};

fn texture(path: &str, parameter: Option<&str>, depth: u32) -> MaterialTexture {
    MaterialTexture { path: path.to_string(), parameter: parameter.map(str::to_string), from: TextureSource::Expression, depth }
}

fn material(textures: Vec<MaterialTexture>) -> SceneMaterial {
    SceneMaterial { class: "Engine.Material".into(), parent: None, textures, two_sided: None, status: MaterialStatus::Read }
}

#[test]
fn normal_names_take_nrm_and_normal_endings() {
    for (name, normal) in [
        ("Pkg.Tex.Wall_Nrm", true),
        ("Pkg.Tex.Wall_NRM_02", true),
        ("Pkg.Tex.Wall_Normal", true),
        ("Pkg.Tex.Wall_N", false),
        ("Pkg.Tex.Wall_Dif", false),
        ("Pkg.Tex.Wall_Nrm_Mask", false),
    ] {
        assert_eq!(is_normal_name(name), normal, "{name}");
    }
}

#[test]
fn the_normal_comes_from_names_then_an_unnamed_sample_then_the_cooked_list() {
    let texture2d = |_: &str| Some("Engine.Texture2D".to_string());
    // Named: a normal-channel parameter, the child's replacing the parent's.
    let named = material(vec![
        texture("T.Child_Nrm", Some("p_Normal"), 0),
        texture("T.Parent_Nrm", Some("p_Normal"), 1),
        texture("T.Wall_Dif", Some("p_Diffuse"), 0),
    ]);
    assert_eq!(normal_source(&named, &[], &texture2d), NormalSource::Named);
    let c = channel_candidates(&named, Channel::Normal);
    assert_eq!(c.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["T.Child_Nrm"]);
    // A sole unnamed sample named as a normal map.
    let unnamed = material(vec![
        texture("T.Rock_Nrm", Some("MaterialExpressionTextureSampleParameter2D_3"), 0),
        texture("T.Rock_Dif", Some("MaterialExpressionTextureSampleParameter2D_4"), 0),
    ]);
    assert_eq!(normal_source(&unnamed, &[], &texture2d), NormalSource::Unnamed("T.Rock_Nrm".into()));
    // The cooked list's sole `_Nrm` Texture2D; two make it ambiguous; a cube does not count.
    let none = material(Vec::new());
    let cooked = ["T.Hull_Dif".to_string(), "T.Hull_Nrm".to_string()];
    assert_eq!(normal_source(&none, &cooked, &texture2d), NormalSource::Cooked("T.Hull_Nrm".into()));
    let two = ["T.A_Nrm".to_string(), "T.B_Normal".to_string()];
    assert_eq!(normal_source(&none, &two, &texture2d), NormalSource::None);
    let cube = |_: &str| Some("Engine.TextureCube".to_string());
    assert_eq!(normal_source(&none, &cooked, &cube), NormalSource::None);
}

fn vertex(tangent_x: [u8; 4], tangent_z: [u8; 4]) -> MeshVertex {
    let mut v = MeshVertex::default();
    v.tangent_x = tangent_x;
    v.tangent_z = tangent_z;
    v
}

#[test]
fn packed_tangents_take_tangent_x_and_the_sign_byte_and_are_counted() {
    let mut lod = ow_assets::mesh::MeshLod::default();
    lod.vertices = vec![
        vertex([255, 128, 128, 7], [128, 128, 255, 255]),
        vertex([128, 255, 128, 255], [128, 128, 255, 0]),
        vertex([255, 255, 128, 0], [128, 128, 255, 9]),
        vertex([128, 128, 128, 0], [128, 128, 255, 255]),
    ];
    assert_eq!(
        packed_tangents(&lod),
        vec![[255, 128, 128, 255], [128, 255, 128, 0], [255, 255, 128, 9], [128, 128, 128, 255]]
    );
    let mut s = TangentStats::default();
    count_tangents(&lod, &mut s);
    assert_eq!((s.vertices, s.sign_positive, s.sign_negative, s.sign_other), (4, 2, 1, 1));
    assert_eq!(s.x_w.into_iter().collect::<Vec<_>>(), [(0, 2), (7, 1), (255, 1)]);
    // X, Y perpendicular to Z; the X+Y diagonal is too; the zero vector is degenerate.
    assert_eq!((s.perpendicular, s.near_perpendicular, s.oblique, s.degenerate), (3, 0, 0, 1));
}

#[test]
fn bytes_pack_and_unpack_as_the_mesh_reader_does() {
    assert_eq!(unpack(255), 1.0);
    assert_eq!(unpack(0), -1.0);
    for b in [0u8, 1, 64, 127, 128, 200, 255] {
        assert_eq!(pack(unpack(b)), b);
    }
    assert_eq!(pack(5.0), 255);
}

fn quad(flip_v: bool) -> MeshData {
    let v = if flip_v { -1.0 } else { 1.0 };
    let vertices = [([0.0, 0.0], [0.0, 0.0]), ([10.0, 0.0], [1.0, 0.0]), ([0.0, 10.0], [0.0, v]), ([10.0, 10.0], [1.0, v])]
        .map(|(p, uv)| Vertex { position: [p[0], p[1], 0.0], normal: [0.0, 0.0, 1.0], uv, lightmap_uv: uv })
        .to_vec();
    MeshData {
        path: "Quad".into(),
        vertices,
        indices: vec![0, 2, 1, 1, 2, 3],
        sections: vec![SectionRange { first_index: 0, index_count: 6 }],
        lightmap_uvs: false,
        lod: 0, // Lane V2-CULL hook
    }
}

#[test]
fn derived_tangents_follow_the_uvs() {
    // U along +X, V along +Y, normal +Z: tangent +X, binormal cross(Z, X) = +Y along V, sign positive.
    assert!(derived_tangents(&quad(false)).iter().all(|t| *t == [255, 128, 128, 255]));
    // V running along -Y flips the sign only.
    assert!(derived_tangents(&quad(true)).iter().all(|t| *t == [255, 128, 128, 0]));
    // Degenerate UVs give no tangent.
    let mut flat = quad(false);
    for v in &mut flat.vertices {
        v.uv = [0.5, 0.5];
    }
    assert!(derived_tangents(&flat).iter().all(|t| *t == NO_TANGENT));
}

/// A 4 x 4 one-mip texture of `format` whose stored mip bytes are `data`.
fn texture_of(format: &str, data: &[u8]) -> TextureAsset {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let class = b.add_import("Core", "Class", 0, "Texture2D");
    let mut payload = words(&[0]);
    payload.extend(b.enum_tag("Format", "EPixelFormat", format));
    payload.extend(b.enum_tag("CompressionSettings", "TextureCompressionSettings", "TC_Normalmap"));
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

#[test]
fn the_form_comes_from_the_format_and_the_channels() {
    // PF_A8R8G8B8 and PF_DXT1: X, Y in R, G.
    assert_eq!(form_of(&texture_of("PF_A8R8G8B8", &[255, 128, 217, 255].repeat(16))), Some(NormalForm::Rg));
    assert_eq!(form_of(&texture_of("PF_DXT1", &[0xE0, 0x07, 0xE0, 0x07, 0, 0, 0, 0])), Some(NormalForm::Rg));
    // PF_DXT5 with red one value and alpha varying: the swizzled form. Alpha endpoints 255 and 0, the first eight
    // texels index 0 and the last eight index 1; colour endpoints both pure green.
    let swizzled = [255, 0, 0, 0, 0, 0x49, 0x92, 0x24, 0xE0, 0x07, 0xE0, 0x07, 0, 0, 0, 0];
    assert_eq!(form_of(&texture_of("PF_DXT5", &swizzled)), Some(NormalForm::Ag));
    // The same with constant alpha: R, G.
    let plain = [255, 255, 0, 0, 0, 0, 0, 0, 0xE0, 0x07, 0xE0, 0x07, 0, 0, 0, 0];
    assert_eq!(form_of(&texture_of("PF_DXT5", &plain)), Some(NormalForm::Rg));
    // One channel holds no vector.
    assert_eq!(form_of(&texture_of("PF_G8", &[128; 16])), None);
    assert_eq!(NormalForm::shader_value(None), 0.0);
    assert_eq!(NormalForm::shader_value(Some(NormalForm::Ag)), 2.0);
}

#[test]
fn the_form_goes_into_the_material_uniform() {
    let mut params = vec![0u8; 64];
    set_form(&mut params, 2.0);
    assert_eq!(&params[FORM_OFFSET..FORM_OFFSET + 4], &2.0f32.to_le_bytes());
    assert!(params[..FORM_OFFSET].iter().all(|&b| b == 0));
}

/// The centre pixel's red byte of a lit, two-sided grey triangle 200 uu ahead of a camera at the origin facing +X,
/// its normal -X, its packed tangent +Y, lit only by a sun toward (-1, 1, 0); `normal_x` is the normal map's X
/// (`None`: no normal map).
fn lit_red(device: &wgpu::Device, queue: &wgpu::Queue, normal_x: Option<f32>) -> u8 {
    use crate::render::{Lighting, SceneRenderer};
    use ow_core::units::Rotator;
    let vertices = [[0.0, -50.0, -50.0], [0.0, 150.0, -50.0], [0.0, -50.0, 150.0]]
        .map(|position| Vertex {
            position,
            normal: [-1.0, 0.0, 0.0],
            uv: [position[1] / 200.0, position[2] / 200.0],
            lightmap_uv: [0.0, 0.0],
        })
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
    let slot = crate::draw::MaterialSlot {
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
    let mut normals = PlanNormals {
        tangents: vec![Some(MeshTangents::Packed(vec![[128, 255, 128, 255]; 3]))],
        slots: vec![SlotNormal::default()],
        stats: Default::default(),
    };
    if normal_x.is_some() {
        normals.slots[0].candidates.push(DiffuseCandidate { path: "Nrm".into(), priority: 80, stub: false });
    }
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
        normals,
        vertex_colour: Default::default(), // Lane V1-VCOLOR
        emissive: Default::default(), // lane V1-EMISSIVE
        animated: Default::default(), // lane V1-ANIM
        movers: Default::default(), // Lane V2-MOVERS
        foliage: Default::default(), // Lane V2-FOLIAGE
        cull: Default::default(), // Lane V2-CULL
    };
    let x = normal_x.unwrap_or(0.0);
    let mut source = |_: &str| Ok::<_, String>(texture_of("PF_A8R8G8B8", &[255, 128, pack(x), 255].repeat(16)));
    let lighting = Lighting {
        sun_direction: [-1.0, 1.0, 0.0],
        sun: [1.0; 3],
        sky_upper: [0.0; 3],
        sky_lower: [0.0; 3],
        exposure: 1.0,
        fog: Default::default(), // Lane V3-FOG
        dynamic: Default::default(), // Lane V3-DYNLIGHTS
        shadow: Default::default(), // Lane V3-SHADOWS hook
    };
    let mut r =
        SceneRenderer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb, &plan, lighting, &mut source).unwrap();
    assert_eq!(r.normals.upload.mapped, usize::from(normal_x.is_some()));
    let camera = crate::camera::FlyCamera::at([0.0; 3], Rotator::default());
    let vp = camera.view_projection(32, 32).unwrap();
    let rgba = r.capture(device, queue, (32, 32), &vp, [0.0; 3]).unwrap();
    rgba[(16 * 32 + 16) * 4]
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn a_normal_map_turns_the_lit_normal_along_the_tangent() {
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
    // The flat surface faces the sun at 45 degrees; tilted toward +Y (the tangent) it faces it fully, away from it
    // almost edge on.
    let flat = lit_red(&device, &queue, None);
    let toward = lit_red(&device, &queue, Some(0.7));
    let away = lit_red(&device, &queue, Some(-0.7));
    // A zero X keeps the normal (Z rebuilt as 1).
    let zero = lit_red(&device, &queue, Some(0.0));
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    assert!(toward > flat && flat > away, "toward {toward}, flat {flat}, away {away}");
    assert!(zero.abs_diff(flat) <= 2, "zero {zero}, flat {flat}");
}
