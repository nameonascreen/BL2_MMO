//! Owner: lane V0-COLOUR. Each texture class's decode space, pinned on invented packages read through the real
//! `ow-assets` readers; the sRGB curves and the output transform; a drawn check (ignored: it needs an adapter) that
//! a texture's space and the target's format give one encode, never two; and an ignored installed check that the
//! class defaults this module assumes are the installed `Engine.upk`'s.

use super::*;
use ow_package::package::Package;
use ow_package::testkit::{PackageBuilder, words};

/// Tags to give an invented texture.
#[derive(Default, Clone, Copy)]
struct Tags<'a> {
    srgb: Option<bool>,
    compression: Option<&'a str>,
    lod_group: Option<&'a str>,
}

/// A 4 x 4 PF_A8R8G8B8 texture of class `class` (one solid `bgra` mip) with `tags`, read with the reader the host
/// uses for that class: `read_lighting_texture` for the lighting classes (with their trailer), else `read_texture`.
fn texture(class: &str, tags: Tags<'_>, bgra: [u8; 4]) -> TextureAsset {
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let class_ref = b.add_import("Core", "Class", 0, class);
    let mut payload = words(&[0]);
    payload.extend(b.enum_tag("Format", "EPixelFormat", "PF_A8R8G8B8"));
    if let Some(v) = tags.srgb {
        payload.extend(b.bool_tag("SRGB", v));
    }
    if let Some(c) = tags.compression {
        payload.extend(b.enum_tag("CompressionSettings", "TextureCompressionSettings", c));
    }
    if let Some(g) = tags.lod_group {
        payload.extend(b.enum_tag("LODGroup", "TextureGroup", g));
    }
    payload.extend(b.none());
    payload.extend(vec![0u8; 16]);
    payload.extend(words(&[1, 0, 64, 64, 0]));
    for _ in 0..16 {
        payload.extend(bgra);
    }
    payload.extend(words(&[4, 4]));
    let lighting = matches!(class, "LightMapTexture2D" | "ShadowMapTexture2D");
    if lighting {
        let trailer = if class == "LightMapTexture2D" {
            ow_assets::texture::LIGHTMAP_TRAILER
        } else {
            ow_assets::texture::TEXTURE_TRAILER
        };
        payload.extend(vec![0u8; trailer]);
    }
    b.add_export(class_ref, "Probe", payload);
    let package = Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap();
    let path = std::path::Path::new(".");
    let types = &ow_package::props::NoArrayTypes;
    if lighting {
        ow_assets::texture::read_lighting_texture(&package, 1, 4, types, path).unwrap()
    } else {
        ow_assets::texture::read_texture(&package, 1, 4, types, path).unwrap()
    }
}

const GREY: [u8; 4] = [128, 128, 128, 255];

#[test]
fn the_reader_carries_the_colour_tags_as_serialized() {
    let t = texture(
        "Texture2D",
        Tags {
            srgb: Some(false),
            compression: Some("TC_Normalmap"),
            lod_group: Some("TEXTUREGROUP_WorldNormalMap"),
        },
        GREY,
    );
    assert_eq!(t.class, "Texture2D");
    assert_eq!(t.srgb, Some(false));
    assert_eq!(t.compression.as_deref(), Some("TC_Normalmap"));
    assert_eq!(t.lod_group.as_deref(), Some("TEXTUREGROUP_WorldNormalMap"));
    // The pixels are untouched by the tags.
    assert_eq!(&t.mips[0].rgba[..4], &[128, 128, 128, 255]);
    let bare = texture("Texture2D", Tags::default(), GREY);
    assert_eq!((bare.srgb, bare.compression, bare.lod_group), (None, None, None));
    let on = texture("Texture2D", Tags { srgb: Some(true), ..Tags::default() }, GREY);
    assert_eq!(on.srgb, Some(true));
}

#[test]
fn each_texture_class_decodes_in_its_pinned_space() {
    use Space::{Linear, Srgb};
    let cases: [(&str, Tags<'_>, Space, Role); 12] = [
        // A diffuse (or emissive, or any colour) texture: no tag, the class default.
        ("Texture2D", Tags::default(), Srgb, Role::Colour),
        ("Texture2D", Tags { lod_group: Some("TEXTUREGROUP_Effects"), ..Tags::default() }, Srgb, Role::Colour),
        // A mask or data texture whose package turns SRGB off.
        ("Texture2D", Tags { srgb: Some(false), ..Tags::default() }, Linear, Role::Data),
        // Grayscale follows the flag: no vector compression.
        ("Texture2D", Tags { compression: Some("TC_Grayscale"), ..Tags::default() }, Srgb, Role::Colour),
        // Normal maps: SRGB off, or a vector compression with no tag (it overrides the default).
        (
            "Texture2D",
            Tags {
                srgb: Some(false),
                compression: Some("TC_Normalmap"),
                lod_group: Some("TEXTUREGROUP_WorldNormalMap"),
            },
            Linear,
            Role::Normal,
        ),
        ("Texture2D", Tags { compression: Some("TC_Normalmap"), ..Tags::default() }, Linear, Role::Normal),
        ("Texture2D", Tags { compression: Some("TC_NormalmapAlpha"), ..Tags::default() }, Linear, Role::Normal),
        // A vector compression wins over an explicit SRGB True too.
        (
            "Texture2D",
            Tags { srgb: Some(true), compression: Some("TC_NormalmapBC5"), ..Tags::default() },
            Linear,
            Role::Normal,
        ),
        // A normal-map LOD group with neither tag is still sRGB: the group does not decide the space.
        (
            "Texture2D",
            Tags { lod_group: Some("TEXTUREGROUP_WorldNormalMap"), ..Tags::default() },
            Srgb,
            Role::Normal,
        ),
        // Light maps: no tag on any of Sanctuary's, the class default (UNVERIFIED for the intrinsic class).
        ("LightMapTexture2D", Tags::default(), Srgb, Role::LightMap),
        // Shadow maps: SRGB False on every one of Sanctuary's.
        ("ShadowMapTexture2D", Tags { srgb: Some(false), ..Tags::default() }, Linear, Role::ShadowMap),
        // Terrain weight maps: SRGB False on every one of Sanctuary's (PF_G8 there; the space is the tag's).
        ("TerrainWeightMapTexture", Tags { srgb: Some(false), ..Tags::default() }, Linear, Role::WeightMap),
    ];
    for (class, tags, space, role) in cases {
        let t = if class == "TerrainWeightMapTexture" {
            // The reader takes weight maps in PF_G8 only: pin the rule on the tags directly.
            assert_eq!(decode_space(class, tags.srgb, tags.compression), space, "{class}");
            continue;
        } else {
            texture(class, tags, GREY)
        };
        assert_eq!(space_of(&t), space, "{class} {:?} {:?}", tags.srgb, tags.compression);
        assert_eq!(role_of(&t), role, "{class} {:?} {:?}", tags.srgb, tags.compression);
    }
}

#[test]
fn the_census_counts_spaces_roles_and_overrides() {
    let mut c = ColourCensus::default();
    c.count(&texture("Texture2D", Tags::default(), GREY));
    c.count(&texture("Texture2D", Tags { compression: Some("TC_Normalmap"), ..Tags::default() }, GREY));
    c.count(&texture("LightMapTexture2D", Tags::default(), GREY));
    c.count(&texture("ShadowMapTexture2D", Tags { srgb: Some(false), ..Tags::default() }, GREY));
    assert_eq!((c.srgb, c.linear, c.vector_override), (2, 2, 1));
    assert_eq!(c.by_role, [1, 1, 0, 1, 0, 1]);
}

#[test]
fn the_srgb_curves_invert_each_other_and_hit_the_known_values() {
    for i in 0..=255u8 {
        let c = f32::from(i) / 255.0;
        assert!((linear_to_srgb(srgb_to_linear(c)) - c).abs() < 1e-4, "{i}");
    }
    // 128/255 decodes to 0.2158 linear; linear 0.5 encodes to 0.7354 (byte 188).
    assert!((srgb_to_linear(128.0 / 255.0) - 0.2158).abs() < 1e-4);
    assert!((linear_to_srgb(0.5) * 255.0 - 187.5).abs() < 0.5);
    assert_eq!(srgb_to_linear(0.0), 0.0);
    assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn the_output_is_encoded_once_whatever_the_target() {
    use wgpu::TextureFormat as F;
    for f in [F::Rgba8UnormSrgb, F::Bgra8UnormSrgb] {
        assert!(!encodes_in_shader(f));
        assert!(shader_prelude(f).starts_with("const COLOUR_ENCODE_OUTPUT: bool = false;\n"));
    }
    for f in [F::Rgba8Unorm, F::Bgra8Unorm] {
        assert!(encodes_in_shader(f));
        assert!(shader_prelude(f).starts_with("const COLOUR_ENCODE_OUTPUT: bool = true;\n"));
    }
    assert!(shader_prelude(F::Rgba8Unorm).contains("const COLOUR_VERTEX_LIGHT_SRGB: bool = true;"));
    let linear = wgpu::Color { r: 0.5, g: 0.0, b: 1.0, a: 0.25 };
    assert_eq!(clear_colour(F::Rgba8UnormSrgb, linear), linear);
    let plain = clear_colour(F::Bgra8Unorm, linear);
    assert!((plain.r - f64::from(linear_to_srgb(0.5))).abs() < 1e-6);
    // The curve at 1.0 is 1.0 to f32 rounding.
    assert_eq!((plain.g, plain.a), (0.0, 0.25));
    assert!((plain.b - 1.0).abs() < 1e-6, "{}", plain.b);
}

#[test]
fn the_class_defaults_are_the_texture_default() {
    assert!(TEXTURE_DEFAULT_SRGB);
    for (class, _) in CLASSES {
        assert!(class_default_srgb(class), "{class}");
    }
}

// ------------------------------------------------------------------------------------------------ drawn check

/// The centre pixel of an unlit, opaque triangle textured with `texture` (or lit only by a per-vertex light map of
/// red `vertex_red` on a white texture), drawn into a `format` target.
fn drawn(format: wgpu::TextureFormat, diffuse: TextureAsset, vertex_red: Option<u8>) -> [u8; 4] {
    use crate::camera::FlyCamera;
    use crate::draw::{
        Batch, BatchKey, DiffuseCandidate, DrawPlan, Instance, InstanceLight, LightMode, LightingSlot,
        MaterialSlot, MeshData, SectionRange, Vertex,
    };
    use crate::executor::block_on;
    use crate::render::{Lighting, SceneRenderer};
    use ow_core::units::Rotator;
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()
    .or_else(|| {
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .ok()
    })
    .expect("an adapter, or the software fallback");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let errors = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = std::sync::Arc::clone(&errors);
    device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
        sink.lock().unwrap().push(e.to_string());
    }));
    let vertices = [[0.0, -50.0, -50.0], [0.0, 150.0, -50.0], [0.0, -50.0, 150.0]]
        .map(|position| Vertex {
            position,
            normal: [-1.0, 0.0, 0.0],
            uv: [0.0, 0.0],
            lightmap_uv: [0.5, 0.5],
        })
        .to_vec();
    let mesh = MeshData {
        path: "Meshes.Probe".into(),
        vertices,
        indices: vec![0, 1, 2],
        sections: vec![SectionRange {
            first_index: 0,
            index_count: 3,
        }],
        lightmap_uvs: true,
        lod: 0, // Lane V2-CULL hook
    };
    let affine = crate::frame::Placement::new([200.0, 0.0, 0.0], Rotator::default(), 1.0, [1.0; 3])
        .affine()
        .unwrap();
    let mut inst = Instance::new(&affine);
    let mut lightings = Vec::new();
    if vertex_red.is_some() {
        inst.light = InstanceLight {
            mode: LightMode::Vertex,
            scales: [[1.0; 3], [0.0; 3]],
            ..Default::default()
        };
        lightings.push(LightingSlot {
            samples: Some(vec![[0, 0, vertex_red.unwrap_or(0), 0, 0, 0, 0, 0]; 3]),
            ..Default::default()
        });
    }
    let slot = MaterialSlot {
        path: "Mats.Probe".into(),
        diffuse: vec![DiffuseCandidate {
            path: "Tex.0".into(),
            priority: 100,
            stub: false,
        }],
        constant: None,
        blend: crate::material::Blend::Opaque,
        unlit: vertex_red.is_none(),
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
        lightings,
        outline: Default::default(),
        post: Default::default(), // Lane V5-CHAIN hook
        terrain_layers: Default::default(),
        normals: Default::default(),
        vertex_colour: Default::default(), // Lane V1-VCOLOR
        emissive: Default::default(), // lane V1-EMISSIVE
        animated: Default::default(), // lane V1-ANIM
        movers: Default::default(), // Lane V2-MOVERS
        foliage: Default::default(), // Lane V2-FOLIAGE
        cull: Default::default(), // Lane V2-CULL
        batches: vec![Batch {
            key: BatchKey {
                mesh: 0,
                section: 0,
                material: Some(0),
                lighting: vertex_red.map(|_| 0),
                two_sided: true,
                mirrored: false,
            },
            instances: vec![inst],
        }],
        stats: Default::default(),
    };
    let dark = Lighting {
        sun_direction: [-1.0, 0.0, 0.0],
        sun: [0.0; 3],
        sky_upper: [0.0; 3],
        sky_lower: [0.0; 3],
        exposure: 1.0,
        fog: Default::default(), // Lane V3-FOG
        dynamic: Default::default(), // Lane V3-DYNLIGHTS
        shadow: Default::default(), // Lane V3-SHADOWS hook
    };
    let mut diffuse = Some(diffuse);
    let mut source = |_: &str| diffuse.take().ok_or_else(|| "decoded once".to_string());
    let mut r = SceneRenderer::new(&device, &queue, format, &plan, dark, &mut source).unwrap();
    let camera = FlyCamera::at([0.0; 3], Rotator::default());
    let vp = camera.view_projection(32, 32).unwrap();
    let rgba = r.capture(&device, &queue, (32, 32), &vp, [0.0; 3]).unwrap();
    assert_eq!(errors.lock().unwrap().as_slice(), &[] as &[String]);
    let px = &rgba[(16 * 32 + 16) * 4..][..4];
    [px[0], px[1], px[2], px[3]]
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn a_textures_space_and_the_target_give_one_encode() {
    use wgpu::TextureFormat as F;
    let near = |px: [u8; 4], want: [u8; 3]| px[..3].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 2);
    for format in [F::Rgba8UnormSrgb, F::Rgba8Unorm, F::Bgra8UnormSrgb, F::Bgra8Unorm] {
        // An sRGB texture comes back as its bytes, on either kind of target.
        let px = drawn(format, texture("Texture2D", Tags::default(), GREY), None);
        assert!(near(px, [128, 128, 128]), "{format:?} {px:?}");
        // A linear one (SRGB False) is taken as 0.502 linear: byte 188 once encoded.
        let px = drawn(format, texture("Texture2D", Tags { srgb: Some(false), ..Tags::default() }, GREY), None);
        assert!(near(px, [188, 188, 188]), "{format:?} {px:?}");
        // A per-vertex light map sample of red 128 on a white texture decodes as sRGB: red 128 again.
        let white = texture("Texture2D", Tags::default(), [255, 255, 255, 255]);
        let px = drawn(format, white, Some(128));
        assert!(near(px, [128, 0, 0]), "{format:?} {px:?}");
    }
}

// ------------------------------------------------------------------------------------------- installed check

#[test]
#[ignore = "reads the installed game (OW_BL2_ROOT)"]
fn class_defaults_match_the_installed_engine_package() {
    use ow_core::ParityMode;
    let Some(root) = std::env::var_os("OW_BL2_ROOT") else {
        panic!("set OW_BL2_ROOT to the Borderlands 2 install folder");
    };
    let install = crate::find_install(std::path::Path::new(&root)).expect("an install");
    let mut defs = ow_defs::DefStore::open(
        install.cooked.clone(),
        ow_defs::identity::IdentityPolicy::FirstInScanOrder,
        ParityMode::Off,
    )
    .expect("the store");
    let mut space = ow_object::heap::ObjectSpace::new();
    for (class, path) in CLASSES {
        match path {
            Some(path) => {
                let srgb = defs
                    .with_class_default(&mut space, path, |s, o| {
                        crate::scene::read(s, o, "SRGB").map(|v| v.cloned())
                    })
                    .expect("the class default")
                    .expect("a readable SRGB");
                assert_eq!(
                    srgb,
                    Some(ow_object::value::Value::Bool(class_default_srgb(class))),
                    "{path}"
                );
            }
            // No package defines the intrinsic class: the store cannot find it.
            None => assert!(
                defs.class_id(&mut space, &format!("Engine.{class}")).is_err(),
                "Engine.{class} is defined in a package after all: read its default"
            ),
        }
    }
}
