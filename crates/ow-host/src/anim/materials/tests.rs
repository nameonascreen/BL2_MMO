//! Lane V1-CHARMAT: tests of the character material rules, on invented values (rule 9).

use super::*;

fn lookup(texture: i32, u: f32) -> Lookup {
    Lookup { texcoord: 0, texture, u_scale: u, v_scale: 1.0 }
}

#[test]
fn layout_counts_the_half_width_lookups_of_the_mask() {
    assert_eq!(layout_from_lookups(&[lookup(2, 0.5), lookup(2, 0.5), lookup(0, 1.0)], 2), Some(MaskLayout::Split));
    assert_eq!(layout_from_lookups(&[lookup(1, 0.5), lookup(0, 1.0)], 1), Some(MaskLayout::Half));
    assert_eq!(layout_from_lookups(&[lookup(2, 0.5), lookup(2, 1.0)], 2), Some(MaskLayout::Whole));
    assert_eq!(layout_from_lookups(&[lookup(0, 0.5)], 2), None);
    assert_eq!(layout_from_lookups(&[], 0), None);
    let other_coord = Lookup { texcoord: 1, texture: 2, u_scale: 0.5, v_scale: 1.0 };
    assert_eq!(layout_from_lookups(&[other_coord], 2), None);
}

#[test]
fn zones_need_a_zone_vector() {
    let none = decide_zones(&|_| None, &|_| None, None, MaskLayout::Split);
    assert!(none.is_none());
}

#[test]
fn zones_read_vectors_scales_and_defaults() {
    let vector = |n: &str| match n {
        "p_acolormidtone" => Some([0.2, 0.3, 0.4, 1.0]),
        "p_bcolorshadow" => Some([0.1, 0.0, 0.0, 1.0]),
        "p_bcolormidtone" => Some([0.5, 0.5, 0.5, 1.0]),
        "p_bcolorhilight" => Some([0.9, 0.8, 0.7, 1.0]),
        "p_colord" => Some([0.6, 0.6, 0.6, 1.0]),
        _ => None,
    };
    let scalar = |n: &str| match n {
        "p_highlightsintensity" => Some(2.0),
        "p_emissivescale" => Some(3.0),
        _ => None,
    };
    let r = decide_zones(&vector, &scalar, Some("Common.Master_NPC"), MaskLayout::Split).unwrap();
    assert_eq!(r.named, 4);
    // Zone A has only a midtone: its shadow and hilight take it.
    assert_eq!(r.zones[0], [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(r.zones[2], [0.2, 0.3, 0.4, 1.0]);
    assert_eq!(r.zones[3], [0.1, 0.0, 0.0, 1.0]);
    // Zone C is unnamed: black (no midtone to carry).
    assert_eq!(r.zones[7], [0.0; 4]);
    assert_eq!(r.colour_d, [0.6, 0.6, 0.6, 1.0]);
    assert_eq!(r.intensities, [2.0, 1.0]);
    // The emissive term only on the creature master, and only with the split light/dark map.
    assert_eq!(r.emissive, 0.0);
    let c = decide_zones(&vector, &scalar, Some("Common_Materials.Creature.Master_Creature"), MaskLayout::Split).unwrap();
    assert_eq!(c.emissive, 3.0);
    let c = decide_zones(&vector, &scalar, Some("Common_Materials.Creature.Master_Creature"), MaskLayout::Half).unwrap();
    assert_eq!(c.emissive, 0.0);
}

#[test]
fn floats_pack_the_uniform_block() {
    let mut s = CharSection::default();
    // Generic: no normal, no zones, ColorD white.
    let f = s.floats();
    assert_eq!(f[0], 0.0);
    assert_eq!(f[4], 0.0);
    assert_eq!(&f[12..16], &[1.0; 4]);
    s.normal = Some(3);
    s.normal_form = 2.0;
    let mut zones = [[0.0f32; 4]; 9];
    zones[8] = [7.0, 8.0, 9.0, 1.0];
    s.zones = Some(ZoneRule { zones, colour_d: [0.5; 4], intensities: [2.0, 3.0], emissive: 4.0, layout: MaskLayout::Half, named: 1 });
    // Zones without a mask texture stay off.
    s.rule = CharRule::Zones;
    assert_eq!(s.floats()[4], 0.0);
    s.mask = Some(1);
    let f = s.floats();
    assert_eq!(f[0], 2.0);
    assert_eq!(&f[4..9], &[1.0, 2.0, 3.0, 4.0, 2.0]);
    assert_eq!(&f[12..16], &[0.5; 4]);
    assert_eq!(&f[48..52], &[7.0, 8.0, 9.0, 1.0]);
    // Decision 2026-12-14-06: the decal block, only with its texture.
    s.decal = Some(DecalRule { colour: [1.0, 2.0, 3.0, 4.0], place: [5.0; 4], channels: [6.0; 4], intensity: 0.25 });
    assert_eq!(&s.floats()[52..68], &[0.0; 16]);
    s.decal_texture = Some(2);
    let f = s.floats();
    assert_eq!(&f[52..56], &[1.0, 2.0, 3.0, 4.0]);
    assert_eq!(&f[56..60], &[5.0; 4]);
    assert_eq!(&f[60..64], &[6.0; 4]);
    assert_eq!(&f[64..66], &[0.25, 1.0]);
}

#[test]
fn the_decal_needs_an_intensity_and_its_three_vectors() {
    let v = |n: &str| match n {
        DECAL_COLOR => Some([0.1, 0.2, 0.3, 1.0]),
        DECAL_PLACE => Some([2.0, 2.0, 0.0, 0.0]),
        DECAL_CHANNELS => Some([0.0, 1.0, 0.0, 0.0]),
        _ => None,
    };
    let on = |n: &str| (n == DECAL_INTENSITY).then_some(0.5);
    let off = |n: &str| (n == DECAL_INTENSITY).then_some(0.0);
    let d = decide_decal(&v, &on).unwrap();
    assert_eq!((d.intensity, d.place), (0.5, [2.0, 2.0, 0.0, 0.0]));
    assert_eq!(decide_decal(&v, &off), None);
    assert_eq!(decide_decal(&v, &|_| None), None);
    let no_place = |n: &str| if n == DECAL_PLACE { None } else { v(n) };
    assert_eq!(decide_decal(&no_place, &on), None);
}

#[test]
fn tangents_unpack_and_check_against_normals() {
    // X along +x, Z along +z, sign byte 255; then a vertex with Z opposite its normal and sign 0; then zero vectors.
    let packed = [[255, 128, 128, 128, 128, 128, 255, 255], [255, 128, 128, 128, 128, 128, 0, 0], [128; 8]];
    let normals = [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
    let (t, check) = tangents_of(&packed, &normals);
    assert_eq!(t.len(), 3);
    assert!((t[0][0] - 1.0).abs() < 1e-6 && t[0][3] == 1.0);
    assert_eq!(t[1][3], -1.0);
    assert_eq!(t[2], [0.0; 4]);
    assert_eq!(check, TangentCheck { vertices: 3, agree: 1, disagree: 1, zero_z: 1, zero_x: 1 });
}

#[test]
fn status_maps_names_it_knows_and_returns_the_rest() {
    let params = vec![
        ("Burn_GlowColor".to_string(), StatusValue::Vector([1.0, 0.5, 0.0, 1.0])),
        ("Burn_GlowIntensity".to_string(), StatusValue::Scalar(2.0)),
        ("Charred".to_string(), StatusValue::Scalar(1.0)),
    ];
    let (look, unmapped) = status_from_parameters(&params);
    assert_eq!(look.glow, [2.0, 1.0, 0.0, 1.0]);
    assert_eq!(look.tint, [1.0, 1.0, 1.0, 0.0]);
    assert_eq!(unmapped, vec!["Charred".to_string()]);
    let (none, _) = status_from_parameters(&[]);
    assert!(none.is_none());
    assert_eq!(none.bytes().len(), STATUS_BYTES);
    let (death, unmapped) = status_from_parameters(&[
        ("p_ElementalDeathColor".into(), StatusValue::Vector([1.0, 0.2, 0.0, 1.0])),
        ("P_DeathsValue".into(), StatusValue::Scalar(1.0)),
    ]);
    assert!(death.is_none());
    assert_eq!(unmapped.len(), 2);
    let (tinted, _) = status_from_parameters(&[("Slag_Tint".into(), StatusValue::Vector([0.5, 0.0, 0.5, 1.0]))]);
    assert_eq!(tinted.tint, [0.5, 0.0, 0.5, 1.0]);
}
