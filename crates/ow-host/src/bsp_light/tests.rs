//! Lane V2-BSPLIGHT tests. Every value is invented (AGENTS.md rule 9).

use super::*;

fn word(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn float(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn shorts(out: &mut Vec<u8>, v: &[u16]) {
    word(out, v.len() as i32);
    for n in v {
        out.extend_from_slice(&n.to_le_bytes());
    }
}

/// An invented component tail of model 7 with two elements: one lit (one GUID, textures 11 and 12, shadow map 13,
/// one light GUID) over nodes 0 and 1, one unlit over node 2.
fn tail(component: i32) -> Vec<u8> {
    let mut t = Vec::new();
    word(&mut t, 7);
    word(&mut t, 1);
    word(&mut t, 2);
    // Element 0.
    word(&mut t, 2);
    word(&mut t, 1);
    t.extend_from_slice(&[9; 16]);
    for (r, s) in [(11, 1.0), (12, 0.5), (0, 0.0)] {
        word(&mut t, r);
        for _ in 0..3 {
            float(&mut t, s);
        }
    }
    for v in [0.25, 0.5, 0.125, 0.0625] {
        float(&mut t, v);
    }
    word(&mut t, component);
    word(&mut t, 3);
    shorts(&mut t, &[0, 1]);
    word(&mut t, 1);
    word(&mut t, 13);
    word(&mut t, 1);
    t.extend_from_slice(&[4; 16]);
    // Element 1.
    word(&mut t, 0);
    word(&mut t, component);
    word(&mut t, 5);
    shorts(&mut t, &[2]);
    word(&mut t, 0);
    word(&mut t, 0);
    // Ordinal and nodes.
    t.extend_from_slice(&4u16.to_le_bytes());
    shorts(&mut t, &[0, 1, 2]);
    t
}

#[test]
fn a_component_tail_parses_exactly() {
    let c = parse_component(&tail(20)).expect("parses");
    assert_eq!(c.model, 7);
    assert_eq!(c.ordinal, 4);
    assert_eq!(c.nodes, vec![0, 1, 2]);
    assert_eq!(c.elements.len(), 2);
    let lit = c.elements[0].light_map.as_ref().expect("a light map");
    assert_eq!(lit.textures, [11, 12, 0]);
    assert_eq!(lit.scales[1], [0.5; 3]);
    assert_eq!(lit.uv_scale, [0.25, 0.5]);
    assert_eq!(lit.uv_bias, [0.125, 0.0625]);
    assert_eq!(c.elements[0].shadow_maps, vec![13]);
    assert_eq!(c.elements[0].light_guids, 1);
    assert_eq!(c.elements[1].light_map, None);
    assert_eq!(c.elements[1].material, 5);
}

#[test]
fn a_tail_with_bytes_left_or_cut_short_or_an_unknown_type_is_refused() {
    let mut long = tail(20);
    long.push(0);
    assert!(parse_component(&long).is_err(), "a byte left over");
    let short = tail(20);
    assert!(parse_component(&short[..short.len() - 1]).is_err(), "cut short");
    let mut kind = tail(20);
    kind[12] = 1; // element 0's light map type
    assert!(parse_component(&kind).is_err(), "type 1 is refused, as the tool does");
    let mut header = tail(20);
    header[4] = 2;
    assert!(parse_component(&header).is_err(), "the header word must be 1");
}

fn polygon(material: i32, component: [u16; 2]) -> ow_assets::bsp::Polygon {
    ow_assets::bsp::Polygon {
        points: vec![[0.0, 0.0, 5.0], [128.0, 0.0, 5.0], [128.0, 128.0, 5.0]],
        plane: [0.0, 0.0, 1.0, 5.0],
        triangles: vec![[0, 1, 2]],
        material,
        base: [0.0, 0.0, 0.0],
        texture_u: [1.0, 0.0, 0.0],
        texture_v: [0.0, 1.0, 0.0],
        lightmap_uvs: vec![[0.0, 0.0], [0.5, 0.0], [0.5, 0.5]],
        component,
    }
}

fn model() -> ow_assets::bsp::BspModel {
    ow_assets::bsp::BspModel {
        polygons: vec![polygon(3, [4, 0]), polygon(3, [4, 1]), polygon(5, [4, 2])],
        material_paths: vec![Some("Toy.A".into()), Some("Toy.A".into()), Some("Toy.B".into())],
    }
}

#[test]
fn membership_checks_owner_material_union_and_back_references() {
    let m = model();
    let c = parse_component(&tail(20)).unwrap();
    check_membership(&c, 20, &m).expect("consistent");
    assert!(check_membership(&c, 21, &m).is_err(), "an element owned by another component");
    let mut wrong_material = m.clone();
    wrong_material.polygons[2].material = 3;
    assert!(check_membership(&c, 20, &wrong_material).is_err(), "a node whose material is not its element's");
    let mut wrong_back = m.clone();
    wrong_back.polygons[1].component = [4, 2];
    assert!(check_membership(&c, 20, &wrong_back).is_err(), "a node's position back reference");
    let mut missing = c.clone();
    missing.nodes.pop();
    assert!(check_membership(&missing, 20, &m).is_err(), "the component's nodes are not its elements'");
}

#[test]
fn a_lit_mesh_groups_by_element_and_carries_the_light_map_uvs() {
    let m = model();
    let light = ModelLight {
        elements: vec![ElementLight::default(), ElementLight::default()],
        polygon_element: vec![Some(0), Some(1), None],
    };
    let (lit, keys) = mesh("Toy BSP", &m, Some(&light)).expect("a mesh");
    assert!(lit.lightmap_uvs);
    assert_eq!(lit.vertices[1].lightmap_uv, [0.5, 0.0]);
    assert_eq!(lit.vertices[1].uv, [1.0, 0.0]);
    assert_eq!(
        keys,
        vec![(Some("Toy.A".to_string()), Some(0)), (Some("Toy.A".to_string()), Some(1)), (Some("Toy.B".to_string()), None)]
    );
    let (plain, keys) = mesh("Toy BSP", &m, None).expect("a mesh");
    assert!(!plain.lightmap_uvs);
    assert_eq!(plain.vertices[1].lightmap_uv, plain.vertices[1].uv, "unlit: the texture UV, as before");
    assert_eq!(keys.len(), 2, "one section per material");
}

#[test]
fn an_element_slot_takes_the_rectangles_and_scales() {
    assert!(element_slot(&ElementLight::default()).is_none());
    let e = ElementLight {
        light_map: Some(LightMap::Texture {
            textures: [Some("lightmap:Toy.A".into()), Some("lightmap:Toy.B".into()), None],
            scales: [[1.0; 3], [0.5; 3], [0.0; 3]],
            uv_scale: [0.25, 0.5],
            uv_bias: [0.125, 0.0625],
        }),
        shadow: Some(ShadowMap {
            texture: "lightmap:Toy.S".into(),
            uv_scale: [0.5, 0.5],
            uv_bias: [0.0, 0.5],
            shadow_factor: false,
        }),
    };
    let (light, slot) = element_slot(&e).expect("lit");
    assert_eq!(light.mode, LightMode::Texture);
    assert_eq!(light.lightmap_rect, [0.25, 0.5, 0.125, 0.0625]);
    assert_eq!(light.scales, [[1.0; 3], [0.5; 3]]);
    assert_eq!(light.shadow, ShadowMode::DistanceField);
    assert_eq!(light.shadow_rect, [0.5, 0.5, 0.0, 0.5]);
    assert_eq!(slot.shadow.as_deref(), Some("lightmap:Toy.S"));
}
