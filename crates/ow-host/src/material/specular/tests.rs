//! Owner: lane V1-SPEC. Tests of the specular rules on invented values (AGENTS.md rule 9).

use super::*;
use crate::material::params::{ChainParams, DiffuseGraph, GraphNode};
use crate::scene::{MaterialStatus, MaterialTexture, TextureSource as From};

fn node(class: &str, parameter: Option<&str>, constant: Option<[f32; 3]>, inputs: Vec<(&str, GraphNode)>) -> GraphNode {
    GraphNode {
        class: class.into(),
        parameter: parameter.map(Into::into),
        constant,
        inputs: inputs.into_iter().map(|(n, g)| (n.to_string(), g)).collect(),
    }
}

fn texture(path: &str, parameter: Option<&str>, depth: u32) -> MaterialTexture {
    MaterialTexture { path: path.to_string(), parameter: parameter.map(str::to_string), from: From::Instance, depth }
}

fn material(textures: Vec<MaterialTexture>) -> SceneMaterial {
    SceneMaterial { class: "Engine.Material".into(), parent: None, textures, two_sided: None, status: MaterialStatus::Read }
}

fn info() -> MaterialInfo {
    let mut i = MaterialInfo::empty();
    i.lighting_model = Some("MLM_Phong".into());
    i
}

fn params(vectors: &[(&str, [f32; 4])], diffuse_walked: bool) -> ChainParams {
    ChainParams {
        vectors: vectors.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
        graph: if diffuse_walked {
            DiffuseGraph::Walked(node("MaterialExpressionStaticSwitchParameter", Some("sw_A"), None, vec![]))
        } else {
            DiffuseGraph::NoExpression
        },
        ..ChainParams::default()
    }
}

fn no_class(_: &str) -> Option<String> {
    Some("Engine.Texture2D".into())
}

fn run(m: &SceneMaterial, i: &MaterialInfo, p: Option<&ChainParams>, chain: &mut ChainSpecular) {
    decide(m, i, p, &no_class, chain);
}

#[test]
fn spec_names_take_spec_endings_only() {
    for (name, spec) in [
        ("Pkg.Tex.Wall_Spec", true),
        ("Pkg.Tex.Wall_SPEC_02", true),
        ("Pkg.Tex.Wall_Specular", true),
        ("Pkg.Tex.Wall_S", false),
        ("Pkg.Tex.Wall_Dif", false),
        ("Pkg.Tex.Inspector", false),
    ] {
        assert_eq!(is_spec_name(name), spec, "{name}");
    }
}

#[test]
fn a_multiply_of_a_sample_and_a_vector_gives_the_texture_and_colour() {
    let s = node("MaterialExpressionTextureSampleParameter2D", Some("Shine_T"), None, vec![]);
    let v = node("MaterialExpressionVectorParameter", Some("Shine_C"), None, vec![]);
    let root = node("MaterialExpressionMultiply", None, None, vec![("A", s), ("B", v)]);
    let values = |n: &str| (n == "Shine_C").then_some([0.5, 0.25, 0.125]);
    let mut budget = 8;
    assert_eq!(eval_colour(&root, &values, &mut budget), Ok((Some("Shine_T".into()), [0.5, 0.25, 0.125])));
    let switch = node("MaterialExpressionStaticSwitchParameter", Some("sw_B"), None, vec![]);
    assert_eq!(eval_colour(&switch, &values, &mut 8), Err("MaterialExpressionStaticSwitchParameter".into()));
}

#[test]
fn the_graph_rule_reads_the_sample_texture_and_scalar_power() {
    let s = node("MaterialExpressionTextureSampleParameter2D", Some("Shine_T"), None, vec![]);
    let k = node("MaterialExpressionConstant3Vector", None, Some([0.5; 3]), vec![]);
    let mut chain = ChainSpecular {
        colour_graph: InputGraph::Walked(node("MaterialExpressionMultiply", None, None, vec![("A", s), ("B", k)])),
        power_graph: InputGraph::Walked(node("MaterialExpressionScalarParameter", Some("Gloss_P"), None, vec![])),
        ..ChainSpecular::default()
    };
    let mut i = info();
    i.scalars = vec![("Gloss_P".into(), 24.0)];
    let m = material(vec![texture("Pkg.Tex.Far", Some("Shine_T"), 2), texture("Pkg.Tex.Near", Some("Shine_T"), 0)]);
    run(&m, &i, Some(&params(&[], true)), &mut chain);
    assert_eq!(chain.rule, Rule::Graph);
    assert_eq!(chain.texture, TextureSource::Graph("Shine_T".into()));
    assert_eq!(chain.candidates.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), vec!["Pkg.Tex.Near"]);
    assert_eq!((chain.colour, chain.power, chain.power_source), ([0.5; 3], 24.0, ValueSource::Graph));
}

#[test]
fn an_input_naming_no_expression_falls_to_the_names() {
    let packed = [("p_SpecColor_SpecPow", [1.0, 1.0, 1.0, 20.0])];
    let mut chain = ChainSpecular { colour_graph: InputGraph::NoExpression, ..ChainSpecular::default() };
    run(&material(vec![]), &info(), Some(&params(&packed, true)), &mut chain);
    assert_eq!((chain.rule.clone(), chain.power), (Rule::Name, 20.0));
    // No specular name: none.
    let mut chain = ChainSpecular { colour_graph: InputGraph::NoExpression, ..ChainSpecular::default() };
    run(&material(vec![]), &info(), Some(&params(&[], true)), &mut chain);
    assert!(matches!(chain.rule, Rule::None(ref why) if why.contains("no specular name")), "{:?}", chain.rule);
    // The other colour names and the power scalar.
    let mut chain = ChainSpecular { colour_graph: InputGraph::NoExpression, ..ChainSpecular::default() };
    let mut i = info();
    i.scalars = vec![("Spec_Power".into(), 12.0)];
    run(&material(vec![]), &i, Some(&params(&[("SpecColor", [0.5, 0.0, 0.0, 1.0])], false)), &mut chain);
    assert_eq!((chain.colour, chain.power), ([0.5, 0.0, 0.0], 12.0));
}

#[test]
fn the_packed_vector_gives_colour_and_power_in_range() {
    let stripped = InputGraph::Walked(node("MaterialExpressionStaticSwitchParameter", Some("sw_C"), None, vec![]));
    let mut chain = ChainSpecular { colour_graph: stripped.clone(), ..ChainSpecular::default() };
    run(&material(vec![]), &info(), Some(&params(&[("p_speccolor_specpow", [0.25, 0.5, 0.75, 32.0])], true)), &mut chain);
    assert_eq!(chain.rule, Rule::Name);
    assert_eq!((chain.colour, chain.power, chain.colour_source), ([0.25, 0.5, 0.75], 32.0, ValueSource::Name));
    assert!(chain.candidates.is_empty());
    // An alpha outside the range is not a power.
    let mut chain = ChainSpecular { colour_graph: stripped.clone(), ..ChainSpecular::default() };
    run(&material(vec![]), &info(), Some(&params(&[("p_speccolor_specpow", [1.0, 1.0, 1.0, 0.5])], true)), &mut chain);
    assert_eq!((chain.power, chain.power_source), (DEFAULT_POWER, ValueSource::Default));
    // Black is no specular.
    let mut chain = ChainSpecular { colour_graph: stripped, ..ChainSpecular::default() };
    run(&material(vec![]), &info(), Some(&params(&[("p_speccolor_specpow", [0.0, 0.0, 0.0, 9.0])], true)), &mut chain);
    assert!(!chain.lit());
}

#[test]
fn a_named_texture_alone_is_white() {
    let mut chain = ChainSpecular { colour_graph: InputGraph::Unread, ..ChainSpecular::default() };
    let m = material(vec![texture("Pkg.Tex.Shine", Some("Tex_Spec"), 0)]);
    run(&m, &info(), None, &mut chain);
    assert_eq!(chain.rule, Rule::Name);
    assert_eq!(chain.texture, TextureSource::Named);
    assert_eq!(chain.colour, [1.0; 3]);
    // A sole unnamed sample named as a specular map.
    let mut chain = ChainSpecular::default();
    let m = material(vec![texture("Pkg.Tex.Wall_Spec", Some("MaterialExpressionTextureSampleParameter2D_3"), 1)]);
    run(&m, &info(), None, &mut chain);
    assert_eq!(chain.texture, TextureSource::Unnamed("Pkg.Tex.Wall_Spec".into()));
    // The cooked list's sole one.
    let mut chain = ChainSpecular::default();
    let mut i = info();
    i.cooked_textures = vec!["Pkg.Tex.Wall_Dif".into(), "Pkg.Tex.Wall_Spec".into()];
    run(&material(vec![]), &i, None, &mut chain);
    assert_eq!(chain.texture, TextureSource::Cooked("Pkg.Tex.Wall_Spec".into()));
}

#[test]
fn unlit_sky_additive_and_a_switch_off_have_none() {
    let packed = [("p_speccolor_specpow", [1.0, 1.0, 1.0, 20.0])];
    let mut unlit = info();
    unlit.lighting_model = Some("MLM_Unlit".into());
    let mut additive = info();
    additive.blend = Blend::Additive;
    let mut nondir = info();
    nondir.lighting_model = Some("MLM_NonDirectional".into());
    for i in [unlit, additive, nondir] {
        let mut chain = ChainSpecular::default();
        run(&material(vec![]), &i, Some(&params(&packed, false)), &mut chain);
        assert!(!chain.lit(), "{:?}", i.lighting_model);
    }
    let mut p = params(&packed, false);
    p.switches = vec![("breakupspec".into(), false)];
    let mut chain = ChainSpecular::default();
    run(&material(vec![]), &info(), Some(&p), &mut chain);
    assert!(chain.lit(), "only sw_specular gates");
    p.switches = vec![("sw_specular".into(), false)];
    let mut chain = ChainSpecular::default();
    run(&material(vec![]), &info(), Some(&p), &mut chain);
    assert!(matches!(chain.rule, Rule::None(ref why) if why.contains("sw_specular")));
}

#[test]
fn the_uniform_bytes_hold_colour_power_and_the_texture_flag() {
    let mut bytes = vec![0u8; SPEC_OFFSET + SPEC_BYTES];
    let spec = SlotSpecular { candidates: Vec::new(), colour: [0.5, 0.25, 1.0], power: 12.0 };
    set_specular(&mut bytes, &spec, true);
    let f = |k: usize| f32::from_le_bytes(bytes[SPEC_OFFSET + k * 4..][..4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3), f(4)], [0.5, 0.25, 1.0, 12.0, 1.0]);
    assert!(bytes[..SPEC_OFFSET].iter().all(|&b| b == 0));
}

#[test]
fn the_camera_position_comes_back_from_the_view_projection() {
    let eye = [1200.0f32, -340.0, 512.0];
    let rotation = ow_core::units::Rotator { pitch: -2000, yaw: 9000, roll: 300 };
    let view = crate::frame::view_matrix(eye, rotation).unwrap();
    let projection = crate::frame::perspective_reverse_z_infinite(70.0, 16.0 / 9.0, 10.0).unwrap();
    let got = camera_position(&projection.mul(&view)).unwrap();
    for k in 0..3 {
        assert!((got[k] - eye[k]).abs() < 0.05, "{got:?} vs {eye:?}");
    }
}

#[test]
fn pick_takes_the_next_candidate_when_one_fails() {
    let spec = SlotSpecular {
        candidates: vec![candidate("Pkg.Tex.A_Spec"), candidate("Pkg.Tex.B_Spec")],
        colour: [1.0; 3],
        power: 15.0,
    };
    let got = pick(&spec, &mut |p: &str| (p == "Pkg.Tex.B_Spec").then(|| p.to_string()));
    assert_eq!(got.as_deref(), Some("Pkg.Tex.B_Spec"));
    let mut upload = SpecularUpload::default();
    upload.count(&spec, false);
    upload.count(&SlotSpecular::default(), false);
    assert_eq!((upload.undecoded, upload.none), (1, 1));
}
