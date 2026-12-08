//! Lane V1-WEAPMAT: synthetic tests for the weapon material (invented names and values, rule 9).

use super::*;

fn v4(r: f32) -> [f32; 4] {
    [r, r, r, 1.0]
}

#[test]
fn part_vectors_follow_the_native_slot_order_and_a_later_part_wins() {
    let mut vectors = vec![("p_Tint".to_string(), v4(0.5))];
    // Given out of order: the Material slot's value must land last, the Body's first.
    let parts = vec![
        ("Material".to_string(), "M.Mat".to_string(), vec![("p_Glow".to_string(), v4(3.0))]),
        ("Elemental".to_string(), "M.Elem".to_string(), vec![("p_Glow".to_string(), v4(2.0))]),
        ("Body".to_string(), "M.Body".to_string(), vec![("p_tint".to_string(), v4(0.25))]),
        ("Prefix".to_string(), "M.Name".to_string(), vec![("p_Tint".to_string(), v4(9.0))]),
    ];
    let applied = apply_part_vectors(&mut vectors, &parts);
    assert_eq!(applied.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["Body", "Elemental", "Material"]);
    assert_eq!(vectors, vec![("p_Tint".to_string(), v4(0.25)), ("p_Glow".to_string(), v4(3.0))]);
}

#[test]
fn only_slot_zero_fragments_are_painted() {
    assert_eq!(painted_sections(&[0, 1, 0, 2]), vec![0, 2]);
    assert!(painted_sections(&[]).is_empty());
}

#[test]
fn the_detail_name_table_is_the_records() {
    assert_eq!(detail_channel_by_name("Pkg.Weap_LauncherShotgunPistol_Comp", "X.WT_Something_Pistol"), Some(2));
    assert_eq!(detail_channel_by_name("Weap_AssaultSubSniper_Comp", "X.WT_SMG"), Some(1));
    assert_eq!(detail_channel_by_name("Weap_AssaultSubSniper_Comp", "X.WT_AssaultRifle"), Some(0));
    assert_eq!(detail_channel_by_name("Other_Comp", "X.WT_Pistol"), None);
    assert_eq!(detail_channel_by_name("Weap_AssaultSubSniper_Comp", "X.Unknown"), None);
}

fn def() -> PaintDef {
    PaintDef {
        material: "M.Mic".into(),
        vectors: vec![
            ("p_DColor".into(), [0.1, 0.2, 0.3, 1.0]),
            ("p_BColorMidtone".into(), [0.7, 0.0, 0.0, 1.0]),
            ("p_PatternColor".into(), v4(1.0)),
            ("p_PatternChannelScale".into(), [1.0, 0.0, 0.0, 0.0]),
            ("p_PatternScalePosition".into(), [2.0, 2.0, 0.5, 0.0]),
            ("p_EmissiveColor".into(), [5.0, 0.0, 0.0, 1.0]),
        ],
        scalars: vec![("p_ReplacePattern".into(), 1.0), ("p_HighlightsIntensity".into(), 0.6)],
        masks: vec![("p_WeapClassSelect".into(), [false, true, false, false])],
        ..PaintDef::default()
    }
}

#[test]
fn the_uniform_takes_the_chain_and_defaults_the_rest() {
    let have = Available { detail: true, normal: true, pattern: true, decal: true, reflect: true, uv1: true };
    let (v, on, how) = paint_uniform(&def(), have, Some(0));
    assert_eq!(v[0], [0.1, 0.2, 0.3, 1.0]);
    // Zone B midtone at 1 + 3 * 1 + 1; an unset zone tone is white.
    assert_eq!(v[5], [0.7, 0.0, 0.0, 1.0]);
    assert_eq!(v[1], [1.0; 4]);
    assert_eq!(v[10], [0.6, 0.0, 0.0, 0.0]);
    // The static mask wins over the name table.
    assert_eq!(v[11], [0.0, 1.0, 0.0, 0.0]);
    assert!(how.starts_with("p_WeapClassSelect G"));
    // The pattern has every input; the decal and the reflection lack theirs.
    assert!(on.pattern && !on.decal && !on.reflect);
    assert_eq!(v[20][2..], [1.0, 0.0]);
    assert_eq!(v[15], [1.0, 1.0, 1.0, 1.0]);
    // Emissive needs the normal texture (its blue channel is the mask).
    assert_eq!(v[24], [5.0, 0.0, 0.0, 1.0]);
    assert_eq!(v[23][2], DIFFUSE_SCALE);
}

#[test]
fn missing_textures_or_uv1_turn_terms_off() {
    let have = Available { detail: false, normal: false, pattern: true, decal: false, reflect: false, uv1: false };
    let mut d = def();
    d.masks.clear();
    let (v, on, how) = paint_uniform(&d, have, None);
    assert!(!on.pattern, "no UV set 1: no pattern");
    assert_eq!(v[24][3], 0.0, "no normal texture: no emissive");
    assert_eq!(v[25][0], 0.0);
    assert_eq!(v[11], [0.0, 0.0, 1.0, 0.0]);
    assert!(how.contains("UNVERIFIED"));
}

/// An invented instance tail: an empty compiled resource, then one switch and one component mask.
fn tail() -> Vec<u8> {
    let mut b = Vec::new();
    let i = |b: &mut Vec<u8>, v: i32| b.extend_from_slice(&v.to_le_bytes());
    i(&mut b, 0); // error strings
    i(&mut b, 0); // dependency map
    b.extend_from_slice(&[0; 4 + 16 + 4]);
    i(&mut b, 0); // textures
    b.extend_from_slice(&[0; 24]);
    i(&mut b, 0); // lookups
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&[0; 16]); // base GUID
    i(&mut b, 1);
    i(&mut b, 0); // name 0
    i(&mut b, 0);
    i(&mut b, 1); // value
    i(&mut b, 1); // override
    b.extend_from_slice(&[0; 16]);
    i(&mut b, 1);
    i(&mut b, 1); // name 1
    i(&mut b, 0);
    for v in [0, 0, 1, 0, 1] {
        i(&mut b, v);
    }
    b.extend_from_slice(&[0; 16]);
    i(&mut b, 0);
    i(&mut b, 0);
    b
}

#[test]
fn the_static_set_reader_returns_the_masks() {
    let names = vec!["sw_Thing".to_string(), "p_Select".to_string()];
    let (switches, masks) = crate::material::params::static_parameter_set(&tail(), &names).expect("decodes");
    assert_eq!(switches, vec![("sw_Thing".to_string(), true)]);
    assert_eq!(masks, vec![("p_Select".to_string(), [false, false, true, false])]);
    // The switch reader is unchanged by the hook.
    assert_eq!(crate::material::params::static_switches(&tail(), &names).expect("decodes"), switches);
    // One byte more is refused (exact consumption).
    let mut long = tail();
    long.push(0);
    assert!(crate::material::params::static_parameter_set(&long, &names).is_err());
}

/// A one-bone triangle pair with UVs, for the GPU test.
fn quad() -> ow_assets::skeletal::SkeletalMesh {
    use ow_assets::skeletal::{Bone, BoneTransform, Influence, SkeletalMesh, SkinSection, SkinVertex};
    let bones = vec![Bone::new("Root", None, BoneTransform::new([0.0, 0.0, 0.0, 1.0], [0.0; 3]))];
    let at = |x: f32, y: f32, k: usize| SkinVertex::new([x, y, 0.0], [x, y], k, vec![Influence::new(0, 1.0)]);
    let vertices = vec![at(0.0, 0.0, 0), at(1.0, 0.0, 1), at(1.0, 1.0, 2), at(0.0, 1.0, 3)];
    let mut mesh = SkeletalMesh::new(bones, vertices, vec![0, 1, 2, 0, 2, 3], vec![SkinSection::new(0, 0, 2)], vec![String::new()]);
    mesh.uv1 = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    mesh
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn the_gun_pipeline_validates_and_draws() {
    let Some((device, queue, errors)) = crate::anim::gpu::tests::headless() else {
        panic!("no adapter, not even the software fallback");
    };
    let mesh = quad();
    let normals = crate::anim::gpu::bind_normals(&mesh);
    let format = wgpu::TextureFormat::Rgba16Float;
    let gpu = SkinnedMesh::new(&device, format, &mesh, &normals).unwrap();
    let have = Available { detail: false, normal: false, pattern: true, decal: false, reflect: false, uv1: true };
    let (uniform, on, _) = paint_uniform(&def(), have, None);
    let paint = GunPaint { uniform: uniform.to_vec(), on, uv1: mesh.uv1.clone(), sections: vec![0], ..GunPaint::default() };
    let look = GunLook::new(&device, &queue, format, &gpu, mesh.vertices.len(), &paint, [None; 6], vec![(0, 6)]).unwrap();
    // One frame: skin, then draw into a small target.
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let (tv, dv) = (target.create_view(&Default::default()), depth.create_view(&Default::default()));
    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.skin(&queue, &mut encoder, &[crate::frame::Mat4::IDENTITY], &crate::frame::Mat4::IDENTITY).unwrap();
    gpu.set_view(&queue, &crate::frame::Mat4::IDENTITY, &crate::render::Lighting::viewer());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &tv,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &dv,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        look.draw_in(&mut pass, &gpu);
    }
    queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
}
