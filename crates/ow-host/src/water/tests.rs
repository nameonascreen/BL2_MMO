//! Owner: lane V2-WATER. Synthetic fixtures only: invented material names, textures and values.

use std::path::PathBuf;

use super::*;
use crate::material::params::{ChainParams, DiffuseGraph, SwitchSource};
use crate::material::{DiffuseSource, MaterialInfo};
use crate::scene::{MaterialStatus, MaterialTexture, SceneAssets, SceneMaterial, TextureSource};

fn info(blend: Blend, cooked: &[&str], scalars: &[(&str, f32)]) -> MaterialInfo {
    MaterialInfo {
        base: Some("PkgZ.Base".into()),
        blend_name: None,
        blend,
        lighting_model: None,
        two_sided: None,
        opacity_mask_clip: crate::material::DEFAULT_CLIP,
        cooked_textures: cooked.iter().map(|s| (*s).into()).collect(),
        expression_classes: Vec::new(),
        scalars: scalars.iter().map(|(n, v)| ((*n).into(), *v)).collect(),
        diffuse: DiffuseSource::None,
        sky: None,
        error: None,
    }
}

fn chain(vectors: &[(&str, [f32; 4])], switches: &[(&str, bool)]) -> ChainParams {
    ChainParams {
        vectors: vectors.iter().map(|(n, v)| ((*n).into(), *v)).collect(),
        overridden: Vec::new(),
        graph: DiffuseGraph::Unread,
        switches: switches.iter().map(|(n, v)| ((*n).into(), *v)).collect(),
        switch_source: SwitchSource::Instance,
        tint: crate::material::params::NO_TINT,
        uses: Vec::new(),
        error: None,
    }
}

fn material(textures: &[(&str, &str)]) -> SceneMaterial {
    SceneMaterial {
        class: "Engine.MaterialInstanceConstant".into(),
        parent: None,
        textures: textures
            .iter()
            .map(|(p, t)| MaterialTexture { path: (*t).into(), parameter: Some((*p).into()), from: TextureSource::Instance, depth: 0 })
            .collect(),
        two_sided: None,
        status: MaterialStatus::Read,
    }
}

/// A scene and library holding one material `PkgA.Mat_W` (invented).
fn fixture(i: MaterialInfo, c: ChainParams, textures: &[(&str, &str)]) -> (Scene, MaterialLibrary) {
    let mut scene = Scene::empty("Test_P", SceneAssets::new(PathBuf::new()));
    scene.materials.insert("PkgA.Mat_W".into(), material(textures));
    let mut library = MaterialLibrary::default();
    library.materials.insert("PkgA.Mat_W".into(), i);
    library.params.materials.insert("PkgA.Mat_W".into(), c);
    (scene, library)
}

#[test]
fn families_are_told_apart_by_their_parameter_names() {
    let set = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
    assert_eq!(kind_of(&set(&["p_watercolorb", "cubemap", "mask"])), Some(Kind::Puddle));
    assert_eq!(kind_of(&set(&["p_watercolorb", "wavescale"])), Some(Kind::Puddle));
    assert_eq!(kind_of(&set(&["p_wavespeed", "s_depthbiasscale", "watera_nrm"])), Some(Kind::OpenWater));
    assert_eq!(kind_of(&set(&["p_riverspeed", "p_waternormal"])), Some(Kind::River));
    // A colour alone, or a wave scale alone (a wind master uses one), is not water.
    assert_eq!(kind_of(&set(&["p_watercolorb"])), None);
    assert_eq!(kind_of(&set(&["p_wavescale", "p_windspeed"])), None);
}

#[test]
fn a_puddle_reads_its_world_scales_speed_cube_and_reflection_weight() {
    let i = info(
        Blend::Translucent,
        &["PkgA.Tex.Ripple_Nrm", "PkgA.Tex.Sky_Cube", "PkgA.Tex.Shape"],
        &[("Speed", 0.5), ("CubeLerpAlpha", 0.25), ("Desaturation", 0.5), ("Opacity", 0.75)],
    );
    let c = chain(&[("p_WaterColorB", [0.1, 0.2, 0.3, 1.0]), ("wavescale", [0.5, 0.25, 0.4, 0.0])], &[("depthbiasswitch", false)]);
    let (scene, library) = fixture(i, c, &[("Mask", "PkgA.Tex.Shape"), ("CubeMap", "PkgA.Tex.Sky_Cube")]);
    let m = WaterMaterial::read(&scene, &library, "PkgA.Mat_W").unwrap();
    assert_eq!(m.kind, Kind::Puddle);
    assert_eq!(m.colour, [0.1, 0.2, 0.3]);
    assert_eq!(m.normal.as_deref(), Some("PkgA.Tex.Ripple_Nrm"));
    assert_eq!((m.scales, m.strengths, m.world, m.speed), ([0.5, 0.25], [0.4, 0.4], true, 0.5));
    assert_eq!((m.reflect, m.desaturation, m.opacity, m.depth_fade), (0.25, 0.5, 0.75, None));
    assert_eq!(m.cube.as_ref().map(|c| c.path.as_str()), Some("PkgA.Tex.Sky_Cube"));
    assert!(m.unused.iter().any(|u| u.contains("DepthBiasSwitch off")));
}

#[test]
fn open_water_fades_by_its_bias_scale_and_a_river_flows() {
    let i = info(
        Blend::Translucent,
        &[],
        &[("p_WaveSpeed", 0.75), ("p_WaveScale", 10.0), ("s_DepthBiasScale", 40.0), ("Opacity", 0.5), ("p_FogOpacity", 0.25)],
    );
    let c = chain(&[("p_DeepWaterColor", [0.5, 0.5, 0.5, 1.0]), ("p_SkyColor", [0.2, 0.4, 0.6, 1.0]), ("p_FogColor", [1.0, 0.0, 0.0, 8.0])], &[]);
    let (scene, library) = fixture(i, c, &[("WaterA_NRM", "PkgA.Tex.Waves_Nm")]);
    let m = WaterMaterial::read(&scene, &library, "PkgA.Mat_W").unwrap();
    assert_eq!(m.kind, Kind::OpenWater);
    assert_eq!(m.colour, [0.1, 0.2, 0.3]);
    assert_eq!(m.normal.as_deref(), Some("PkgA.Tex.Waves_Nm"));
    assert_eq!((m.scales[0], m.world, m.flowing, m.depth_fade, m.opacity), (10.0, false, false, Some(40.0), 0.5));
    assert_eq!(m.fog, Some(([1.0, 0.0, 0.0], 0.25)));

    // No sky colour: the host's sky (a negative marker of the deep colour).
    let i = info(Blend::Translucent, &[], &[("p_WaveSpeed", 0.75), ("s_DepthBiasScale", 40.0)]);
    let (scene, library) = fixture(i, chain(&[("p_DeepWaterColor", [0.5, 0.25, 1.0, 1.0])], &[]), &[]);
    assert_eq!(WaterMaterial::read(&scene, &library, "PkgA.Mat_W").unwrap().colour, [-0.5, -0.25, -1.0]);

    let i = info(Blend::Translucent, &[], &[("p_RiverSpeed", 2.0), ("WaveB_Intensity", 0.25)]);
    let c = chain(&[("p_ShadowColor", [0.1, 0.2, 0.3, 1.0]), ("p_TexCoordScale", [1.0, 2.0, 0.0, 1.0]), ("p_SpecColor", [1.0, 1.0, 0.5, 0.5])], &[]);
    let (scene, library) = fixture(i, c, &[("p_WaterNormal", "PkgA.Tex.Flow_Nm")]);
    let m = WaterMaterial::read(&scene, &library, "PkgA.Mat_W").unwrap();
    assert_eq!(m.kind, Kind::River);
    assert_eq!((m.scales, m.speed, m.flowing, m.strengths), ([1.0, 2.0], 2.0, true, [1.0, 0.25]));
    assert_eq!(m.glint, Some([0.5, 0.5, 0.25]));
}

#[test]
fn an_opaque_material_with_water_names_is_not_drawn_as_water() {
    let i = info(Blend::Opaque, &[], &[("p_RiverSpeed", 2.0)]);
    let (scene, library) = fixture(i, chain(&[], &[]), &[("p_WaterNormal", "PkgA.Tex.Flow_Nm")]);
    assert!(WaterMaterial::read(&scene, &library, "PkgA.Mat_W").is_none());
}

#[test]
fn the_uniform_has_the_shader_layout() {
    let i = info(Blend::Translucent, &[], &[("p_WaveSpeed", 0.75), ("p_WaveScale", 10.0), ("s_DepthBiasScale", 40.0)]);
    let (scene, library) = fixture(i, chain(&[("p_DeepWaterColor", [1.0; 4]), ("p_SkyColor", [0.5; 4])], &[]), &[]);
    let m = WaterMaterial::read(&scene, &library, "PkgA.Mat_W").unwrap();
    let frame = FrameWater { inv_view_proj: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]], time: 2.0, size: (640, 360) };
    let bytes = uniform_bytes(&m, 1.0, false, false, None, &frame);
    assert_eq!(bytes.len(), WATER_BYTES);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    // colour, waves, flow, reflect, fade, fog, glint, screen after the 16-float matrix.
    assert_eq!([f(16), f(17), f(18), f(19)], [0.5, 0.5, 0.5, 0.0]);
    assert_eq!([f(20), f(22), f(23)], [10.0, 0.75, 0.0]);
    assert_eq!(f(27), 1.0);
    assert_eq!([f(30), f(31)], [0.0, WATER_F0]);
    assert_eq!([f(32), f(33), f(34), f(35)], [40.0, 1.0, 2.0, GLINT_POWER]);
    assert_eq!(f(40), -1.0);
    assert_eq!([f(44), f(45)], [640.0, 360.0]);
}

#[test]
fn the_census_parses_its_flags() {
    let args: Vec<std::ffi::OsString> = ["--game", "/g", "--water-census", "A_P", "B_P"].iter().map(Into::into).collect();
    let parsed = parse_args(&args).unwrap();
    assert_eq!(parsed.maps, vec!["A_P".to_string(), "B_P".to_string()]);
    let bad: Vec<std::ffi::OsString> = ["--game", "/g", "--water-census", "--view", "x"].iter().map(Into::into).collect();
    assert!(parse_args(&bad).is_err());
    let lines = census("Test_P", &WaterInputs::default(), None);
    assert_eq!(lines[0], "water Test_P: level exports named Water/Fluid by class: none");
}
