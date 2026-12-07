//! Lane V1-VCOLOR: synthetic fixtures only (AGENTS.md rule 9).

use super::*;
use crate::material::params::GraphNode;

fn node(class: &str, inputs: Vec<(&str, GraphNode)>) -> GraphNode {
    GraphNode {
        class: class.into(),
        parameter: None,
        constant: None,
        inputs: inputs.into_iter().map(|(n, g)| (n.to_string(), g)).collect(),
    }
}

#[test]
fn tangent_and_colour_words_interleave_with_defaults() {
    let t = [[1, 2, 3, 4], [5, 6, 7, 8]];
    let c = [[9, 10, 11, 12], [13, 14, 15, 16]];
    assert_eq!(
        tangent_colour_bytes(2, Some(&t), Some(&c), [128; 4]),
        vec![1, 2, 3, 4, 9, 10, 11, 12, 5, 6, 7, 8, 13, 14, 15, 16]
    );
    assert_eq!(tangent_colour_bytes(1, None, None, [128; 4]), vec![128, 128, 128, 128, 255, 255, 255, 255]);
    assert_eq!(tangent_colour_bytes(2, None, None, [0; 4]).len() as u64, 2 * TANGENT_COLOUR_BYTES);
}

#[test]
fn light_words_carry_samples_and_an_override_flag() {
    let s = [[1, 2, 3, 4, 5, 6, 7, 8]];
    let c = [[9, 10, 11, 12]];
    assert_eq!(light_words(None, None), None);
    assert_eq!(light_words(Some(&s), None).unwrap(), vec![1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(light_words(None, Some(&c)).unwrap(), vec![0, 0, 0, 0, 0, 0, 0, 0, 9, 10, 11, 12, 1, 0, 0, 0]);
    assert_eq!(light_words(Some(&s), Some(&c)).unwrap().len() as u64, LIGHT_WORDS_BYTES);
    // Lengths that differ are refused.
    assert_eq!(light_words(Some(&s), Some(&[[0; 4], [0; 4]])), None);
}

#[test]
fn paint_needs_the_switch_on_and_a_paint_texture() {
    let textures = [
        ("Tex.Stub.Common_Textures.Stub.Gray", Some("p_DiffuseVertexPaint"), 0),
        ("Tex.Far", Some("p_DiffuseVertexPaint"), 2),
        ("Tex.Near", Some("P_DIFFUSEVERTEXPAINT"), 1),
        ("Tex.Diffuse", Some("p_Diffuse"), 0),
    ];
    let it = || textures.iter().map(|&(p, n, d)| (p, n, d));
    assert_eq!(decide_paint(None, it(), None), Err(PaintSkip::NoSwitch));
    assert_eq!(decide_paint(Some(false), it(), None), Err(PaintSkip::SwitchOff));
    // The nearest non-stub entry, and the colour multiplier's RGB.
    assert_eq!(
        decide_paint(Some(true), it(), Some([0.5, 0.25, 2.0, 7.0])),
        Ok(VertexPaint { texture: "Tex.Near".into(), dif_mod: [0.5, 0.25, 2.0] })
    );
    // A stub only when nothing else is named; white without a multiplier.
    let stub = [("X.Common_Textures.Stub.Gray", Some("p_DiffuseVertexPaint"), 3)];
    assert_eq!(
        decide_paint(Some(true), stub.iter().copied(), None),
        Ok(VertexPaint { texture: "X.Common_Textures.Stub.Gray".into(), dif_mod: [1.0; 3] })
    );
    assert_eq!(decide_paint(Some(true), textures[3..].iter().copied(), None), Err(PaintSkip::NoTexture));
}

#[test]
fn the_paint_vec4_is_written_after_the_translucent_vec4() {
    let mut params = vec![0u8; PAINT_OFFSET + PAINT_BYTES];
    let paint = VertexPaint { texture: "T".into(), dif_mod: [0.5, 1.0, 2.0] };
    set_paint(&mut params, Some(&paint), true);
    let floats: Vec<f32> =
        params[PAINT_OFFSET..].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert_eq!(floats, vec![0.5, 1.0, 2.0, 1.0]);
    set_paint(&mut params, Some(&paint), false);
    assert!(params[PAINT_OFFSET..].iter().all(|&b| b == 0));
    assert_eq!(PAINT_OFFSET, crate::render::translucent::TRANSLUCENT_OFFSET + crate::render::translucent::TRANSLUCENT_BYTES);
}

#[test]
fn vertex_colour_paths_are_found_under_any_input() {
    let vc = node(VERTEX_COLOR_CLASS, vec![]);
    let lerp = node("MaterialExpressionLinearInterpolate", vec![("A", node("MaterialExpressionConstant", vec![])), ("Alpha", vc)]);
    let mut paths = Vec::new();
    paths_to_vertex_colour(&lerp, &mut paths, &mut Vec::new());
    assert_eq!(paths, vec![vec!["LinearInterpolate.Alpha".to_string()]]);
    let mut none = Vec::new();
    paths_to_vertex_colour(&node("MaterialExpressionConstant", vec![]), &mut none, &mut Vec::new());
    assert!(none.is_empty());
}
