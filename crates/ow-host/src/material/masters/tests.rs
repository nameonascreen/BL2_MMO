//! Lane V1-MASTERS tests. Synthetic fixtures only (rule 9): invented names, textures and values.

use super::*;
use crate::scene::{MaterialStatus, MaterialTexture, SceneMaterial, TextureSource};

fn i32s(out: &mut Vec<u8>, values: &[i32]) {
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// An invented permutation tail in the recovered layout: two textures, one lookup, one switch, one component mask.
fn tail() -> Vec<u8> {
    let mut t = Vec::new();
    i32s(&mut t, &[0, 0, 7]);
    t.extend_from_slice(&[0xab; 16]);
    i32s(&mut t, &[0, 2, -3, 5]);
    i32s(&mut t, &[0; 6]);
    i32s(&mut t, &[1, 0, 1]);
    t.extend_from_slice(&4.0f32.to_le_bytes());
    t.extend_from_slice(&1.0f32.to_le_bytes());
    i32s(&mut t, &[0]);
    t.extend_from_slice(&[0; 16]);
    i32s(&mut t, &[1, 0, 0, 1, 1]);
    t.extend_from_slice(&[0; 16]);
    i32s(&mut t, &[1, 1, 0, 0, 0, 1, 0, 0]);
    t.extend_from_slice(&[0; 16]);
    i32s(&mut t, &[0, 0]);
    t
}

#[test]
fn a_permutation_tail_decodes_exactly() {
    let names = vec!["sw_Invented".to_string(), "chan_Invented".to_string()];
    let p = decode_permutation(&tail(), &names).expect("decodes");
    assert_eq!(p.id, [0xab; 16]);
    assert_eq!(p.textures, vec![-3, 5]);
    assert_eq!(p.lookups, vec![Lookup { texcoord: 0, texture: 1, u_scale: 4.0, v_scale: 1.0 }]);
    assert_eq!(p.switches, vec![("sw_invented".to_string(), true)]);
    assert_eq!(p.masks, vec![("chan_invented".to_string(), [false, false, true, false])]);
}

#[test]
fn a_permutation_tail_with_bytes_left_over_is_refused() {
    let names = vec!["sw_Invented".to_string(), "chan_Invented".to_string()];
    let mut t = tail();
    t.push(0);
    assert!(decode_permutation(&t, &names).unwrap_err().contains("left over"));
    assert!(decode_permutation(&tail()[..40], &names).is_err());
}

fn texture(path: &str, parameter: &str, depth: u32, from: TextureSource) -> MaterialTexture {
    MaterialTexture { path: path.into(), parameter: Some(parameter.into()), from, depth }
}

fn material(textures: Vec<MaterialTexture>) -> SceneMaterial {
    SceneMaterial { class: "Engine.MaterialInstanceConstant".into(), parent: None, textures, two_sided: None, status: MaterialStatus::Read }
}

#[test]
fn a_parameter_is_sampled_by_its_value_at_the_holder_or_its_default() {
    let m = material(vec![
        texture("T.Child_Layer", "p_Layer", 0, TextureSource::Instance),
        texture("T.Holder_Layer", "p_Layer", 1, TextureSource::Instance),
        texture("T.Stub_A", "p_Layer", 2, TextureSource::Expression),
        texture("T.Stub_B", "p_Other", 2, TextureSource::Expression),
    ]);
    let chain = |textures: &[&str]| ChainMaster {
        source: PermutationSource::Instance("T.Holder".into()),
        textures: textures.iter().map(|s| s.to_string()).collect(),
        holder_depth: 1,
        ..Default::default()
    };
    // The holder's value or the default in the list: sampled; the child's value alone is not looked at.
    assert_eq!(sampled(&chain(&["T.Holder_Layer"]), &m, "p_layer"), Some(true));
    assert_eq!(sampled(&chain(&["T.Stub_A"]), &m, "P_LAYER"), Some(true));
    assert_eq!(sampled(&chain(&["T.Child_Layer", "T.Stub_B"]), &m, "p_layer"), Some(false));
    // A name the chain does not have, and an unread list, say nothing.
    assert_eq!(sampled(&chain(&["T.Stub_B"]), &m, "p_absent"), None);
    assert_eq!(sampled(&chain(&[]), &m, "p_layer"), None);
}

#[test]
fn the_uniform_follows_the_paint_vec4_and_defaults_to_scale_one() {
    assert_eq!(MASTER_OFFSET, 208);
    let mut params = vec![0u8; MASTER_OFFSET + MASTER_BYTES];
    set_uniform(&mut params, None, false, false);
    let read = |params: &[u8], i: usize| f32::from_le_bytes(params[MASTER_OFFSET + i * 4..MASTER_OFFSET + i * 4 + 4].try_into().unwrap());
    let f = |i: usize| read(&params, i);
    assert_eq!([f(0), f(1), f(2)], [0.0, 1.0, 1.0]);
    // A rule whose texture did not bind is drawn generic; with it, its mode and values.
    let slot = SlotMaster {
        rule: Rule::Snow,
        uv_scale: [1.0, 3.0],
        values: [[2.0, 2.0, 0.5, 0.5], [1.0, 1.0, 1.0, 0.7], [10.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
        ..Default::default()
    };
    set_uniform(&mut params, Some(&slot), true, false);
    assert_eq!(read(&params, 0), 0.0);
    set_uniform(&mut params, Some(&slot), true, true);
    let got: Vec<f32> = [0, 2, 4, 11, 12, 18].iter().map(|&i| read(&params, i)).collect();
    assert_eq!(got, vec![1.0, 3.0, 2.0, 0.7, 10.0, 1.0]);
}
