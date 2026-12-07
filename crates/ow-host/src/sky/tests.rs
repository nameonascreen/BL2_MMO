//! Lane V2-SKY tests: synthetic names and values only (rule 9).

use super::*;
use crate::material::{Blend, DiffuseSource, MaterialInfo};

fn info(base: Option<&str>, scalars: &[(&str, f32)]) -> MaterialInfo {
    MaterialInfo {
        base: base.map(str::to_string),
        blend_name: None,
        blend: Blend::Additive,
        lighting_model: Some("MLM_Unlit".into()),
        two_sided: Some(false),
        opacity_mask_clip: 0.5,
        cooked_textures: Vec::new(),
        expression_classes: Vec::new(),
        scalars: scalars.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
        diffuse: DiffuseSource::None,
        sky: None,
        error: None,
    }
}

#[test]
fn roles_follow_the_base_then_the_names() {
    let m = |m: &str, b: Option<&str>| vec![(m.to_string(), b.map(str::to_string))];
    assert_eq!(classify("Pkg.Meshes.Bowl", "Map_Light", &m("Pkg.Mats.A", Some(SKY_MASTER))), Some(SkyRole::Dome));
    assert_eq!(
        classify("Pkg.Meshes.Curtain", "Map_Light", &m("Pkg.Mats.B", Some("Common_Materials.Sky.Other"))),
        Some(SkyRole::SkyLayer)
    );
    assert_eq!(classify("Pkg.Plane", "Map_P", &m("Env.Mats.Mat_CloudThing", None)), Some(SkyRole::Cloud));
    assert_eq!(classify("Props.Mesh.Moon", "Map_Light", &m("Props.Mats.Mati_Rock", None)), Some(SkyRole::Moon));
    // A moon base is not a moon, and an effect package's moon is not either.
    assert_eq!(classify("Props.Mesh.MoonBase02", "Map_P", &m("Props.Mats.Mati_Rock", None)), None);
    assert_eq!(classify("Props.Mesh.Box", "Map_P", &m("FX_Things.Mats.Mat_StationMoon", None)), None);
    assert_eq!(classify("Prop_Skybox.Meshes.Hill", "Map_Land", &m("Mats.Rock", None)), Some(SkyRole::Backdrop));
    assert_eq!(classify("Props.Hill", "Map_Skybox", &m("Mats.Rock", None)), Some(SkyRole::Backdrop));
    assert_eq!(classify("Props.FarDistantRidge", "Map_P", &m("Mats.Rock", None)), Some(SkyRole::Backdrop));
    assert_eq!(classify("Props.Crate", "Map_P", &m("Mats.Wood", None)), None);
}

#[test]
fn the_aurora_weight_is_its_enable_scalar_clamped() {
    assert_eq!(layer_weight(&info(Some(AURORA_MASTER), &[("p_enableaurara", 0.0)])), Some(0.0));
    assert_eq!(layer_weight(&info(Some(AURORA_MASTER), &[(AURORA_ENABLE, 0.25)])), Some(0.25));
    assert_eq!(layer_weight(&info(Some(AURORA_MASTER), &[(AURORA_ENABLE, 3.0)])), Some(1.0));
    // No scalar, or another base: no weight (drawn as before).
    assert_eq!(layer_weight(&info(Some(AURORA_MASTER), &[])), None);
    assert_eq!(layer_weight(&info(Some("Pkg.Other"), &[(AURORA_ENABLE, 0.0)])), None);
}

#[test]
fn the_look_defaults_to_fogged_and_the_track_schema_parses() {
    assert!(SkyLook::default().fog);
    let mut typer = SchemaTyper::new_empty();
    typer.add_text(TRACK_SCHEMA).unwrap();
    assert_eq!(typer.len(), 2);
}
