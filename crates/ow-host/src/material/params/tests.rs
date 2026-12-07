//! Lane V1-PARAMS: synthetic checks of the tint rules (invented values).

use super::*;

fn node(class: &str, parameter: Option<&str>, constant: Option<[f32; 3]>, inputs: Vec<(&str, GraphNode)>) -> GraphNode {
    GraphNode {
        class: class.into(),
        parameter: parameter.map(Into::into),
        constant,
        inputs: inputs.into_iter().map(|(n, g)| (n.to_string(), g)).collect(),
    }
}

fn sample() -> GraphNode {
    node("MaterialExpressionTextureSampleParameter2D", Some("Diffuse"), None, vec![])
}

fn info(scalars: &[(&str, f32)]) -> MaterialInfo {
    let mut i = MaterialInfo::empty();
    i.scalars = scalars.iter().map(|(n, v)| (n.to_string(), *v)).collect();
    i
}

#[test]
fn a_multiply_chain_over_one_sample_gives_its_terms_product() {
    let tint = node("MaterialExpressionVectorParameter", Some("Colour_A"), None, vec![]);
    let bright = node("MaterialExpressionScalarParameter", Some("Gain_B"), None, vec![]);
    let inner = node("MaterialExpressionMultiply", None, None, vec![("A", sample()), ("B", tint)]);
    let root = node("MaterialExpressionMultiply", None, None, vec![("A", inner), ("B", bright)]);
    let values = |n: &str| match n {
        "Colour_A" => Some([0.5, 0.25, 1.0]),
        "Gain_B" => Some([2.0; 3]),
        _ => None,
    };
    let mut used = Vec::new();
    assert_eq!(root.factor(&values, &mut used), Ok((true, [1.0, 0.5, 2.0])));
    assert_eq!(used, vec!["colour_a".to_string(), "gain_b".to_string()]);
}

#[test]
fn another_node_or_two_samples_are_refused_by_name() {
    let lerp = node("MaterialExpressionLinearInterpolate", None, None, vec![("A", sample())]);
    assert_eq!(lerp.factor(&|_| None, &mut Vec::new()), Err("MaterialExpressionLinearInterpolate".into()));
    let two = node("MaterialExpressionMultiply", None, None, vec![("A", sample()), ("B", sample())]);
    assert_eq!(two.factor(&|_| None, &mut Vec::new()), Err("Multiply of two samples".into()));
}

#[test]
fn the_graph_tint_applies_to_a_textured_slot_only() {
    let k = node("MaterialExpressionConstant3Vector", None, Some([0.5, 0.5, 0.5]), vec![]);
    let root = node("MaterialExpressionMultiply", None, None, vec![("A", sample()), ("B", k)]);
    let mut chain = ChainParams { graph: DiffuseGraph::Walked(root), ..ChainParams::default() };
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, [0.5; 3]);
    decide(&info(&[]), &mut chain, false);
    assert_eq!(chain.tint, NO_TINT);
}

#[test]
fn a_graph_parameter_takes_the_chains_value() {
    let p = node("MaterialExpressionVectorParameter", Some("Colour_A"), None, vec![]);
    let root = node("MaterialExpressionMultiply", None, None, vec![("A", p), ("B", sample())]);
    let mut chain = ChainParams {
        vectors: vec![("colour_a".into(), [0.2, 0.4, 0.6, 1.0])],
        graph: DiffuseGraph::Walked(root),
        ..ChainParams::default()
    };
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, [0.2, 0.4, 0.6]);
    assert_eq!(chain.uses, vec![("colour_a".to_string(), Use::Graph)]);
}

#[test]
fn a_stripped_graph_with_no_named_tint_draws_untinted_and_says_why() {
    let mut chain = ChainParams {
        vectors: vec![("Glow_C".into(), [3.0, 0.0, 0.0, 1.0])],
        graph: DiffuseGraph::NoExpression,
        ..ChainParams::default()
    };
    decide(&info(&[("Scale_D", 4.0)]), &mut chain, true);
    let named = |n: &str| NAMED_DIFFUSE_TINTS.iter().any(|(t, _)| *t == n);
    assert!(!named("glow_c") && !named("scale_d"));
    assert_eq!(chain.tint, NO_TINT);
    assert_eq!(chain.uses.len(), 2);
    assert!(chain.uses.iter().all(|(_, u)| matches!(u, Use::Skipped(_))));
}

#[test]
fn the_tint_is_written_after_the_wind() {
    let mut bytes = vec![0u8; TINT_OFFSET + TINT_BYTES];
    set_tint(&mut bytes, [0.25, 0.5, 0.75]);
    let f = |i: usize| f32::from_le_bytes(bytes[TINT_OFFSET + i * 4..][..4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3)], [0.25, 0.5, 0.75, 1.0]);
    assert!(bytes[..TINT_OFFSET].iter().all(|&b| b == 0));
}

#[test]
fn the_census_counts_names_and_uses() {
    let mut inputs = ParamInputs::default();
    let mut chain = ChainParams {
        vectors: vec![("Glow_C".into(), [1.0; 4])],
        overridden: vec!["glow_c".into()],
        graph: DiffuseGraph::NoExpression,
        ..ChainParams::default()
    };
    decide(&info(&[]), &mut chain, true);
    inputs.materials.insert("Pkg.Mat_A".into(), chain.clone());
    inputs.materials.insert("Pkg.Mat_B".into(), ChainParams { overridden: Vec::new(), ..chain });
    let mut library = MaterialLibrary::default();
    library.materials.insert("Pkg.Mat_A".into(), info(&[]));
    library.materials.insert("Pkg.Mat_B".into(), info(&[]));
    let census = inputs.census(&library);
    assert_eq!(census.materials, 2);
    assert_eq!(census.graph_none, 2);
    let glow = &census.names["vector glow_c"];
    assert_eq!((glow.chains, glow.overridden), (2, 1));
    assert!(census.lines()[2].starts_with("params vector glow_c: 2 chains, 1 set by an instance; not applied 2"));
}

#[test]
fn a_named_tint_waits_for_its_switch_where_the_chain_has_it() {
    let mut chain = ChainParams {
        vectors: vec![("P_DiffMod".into(), [0.5, 0.25, 1.0, 1.0])],
        graph: DiffuseGraph::NoExpression,
        ..ChainParams::default()
    };
    // A chain without the switch: applied as is.
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, [0.5, 0.25, 1.0]);
    chain.switches = vec![("sw_scalediffuse".into(), false)];
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, NO_TINT);
    assert_eq!(chain.uses[0], ("p_diffmod".into(), Use::Skipped("not in the drawn permutation: sw_scalediffuse is off".into())));
    chain.switches = vec![("sw_scalediffuse".into(), true)];
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, [0.5, 0.25, 1.0]);
    assert_eq!(chain.uses[0], ("p_diffmod".into(), Use::Name));
    decide(&info(&[]), &mut chain, false);
    assert_eq!(chain.tint, NO_TINT);
}

#[test]
fn colourize_terms_are_counted_by_their_switch_and_never_applied() {
    let mut chain = ChainParams {
        vectors: vec![("p_AColorShadow".into(), [0.1, 0.2, 0.3, 1.0])],
        switches: vec![("sw_colorize".into(), true)],
        graph: DiffuseGraph::NoExpression,
        ..ChainParams::default()
    };
    decide(&info(&[]), &mut chain, true);
    assert_eq!(chain.tint, NO_TINT);
    assert!(matches!(&chain.uses[0].1, Use::Skipped(why) if why.contains("stripped branch")));
}

/// A synthetic trailing block in the recovered layout: an empty resource and the given switches, then empty mask,
/// normal and terrain arrays.
fn tail(switches: &[(i32, i32, i32)]) -> Vec<u8> {
    let mut b = Vec::new();
    let w = |b: &mut Vec<u8>, v: i32| b.extend_from_slice(&v.to_le_bytes());
    w(&mut b, 0); // error strings
    w(&mut b, 0); // texture dependencies
    w(&mut b, 3);
    b.extend_from_slice(&[7u8; 16]);
    w(&mut b, 1);
    w(&mut b, 1); // one texture reference
    w(&mut b, -5);
    for _ in 0..6 {
        w(&mut b, 0);
    }
    w(&mut b, 0); // lookups
    w(&mut b, 0); // trailing word
    b.extend_from_slice(&[9u8; 16]);
    w(&mut b, switches.len() as i32);
    for &(name, number, value) in switches {
        w(&mut b, name);
        w(&mut b, number);
        w(&mut b, value);
        w(&mut b, 1);
        b.extend_from_slice(&[1u8; 16]);
    }
    for _ in 0..3 {
        w(&mut b, 0);
    }
    b
}

#[test]
fn static_switches_decode_only_when_the_bytes_meet() {
    let names: Vec<String> = vec!["None".into(), "Sw_A".into(), "Sw_B".into()];
    let bytes = tail(&[(1, 0, 1), (2, 3, 0)]);
    assert_eq!(static_switches(&bytes, &names), Ok(vec![("Sw_A".into(), true), ("Sw_B_2".into(), false)]));
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(static_switches(&long, &names), Err("1 bytes left over".into()));
    assert!(static_switches(&tail(&[(1, 0, 2)]), &names).unwrap_err().starts_with("non-boolean 2"));
    assert!(static_switches(&tail(&[(9, 0, 1)]), &names).unwrap_err().starts_with("bad name (9, 0)"));
    assert!(static_switches(&bytes[..bytes.len() - 1], &names).is_err());
}
