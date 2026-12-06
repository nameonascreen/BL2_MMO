//! Owner: lane V0-GREY. Tests of the diffuse package rules on invented values (AGENTS.md rule 9).

use super::*;
use crate::material::MaterialInfo;
use crate::scene::{MaterialStatus, MaterialTexture, SceneAssets, SceneTexture, TextureSource};

fn texture(path: &str, parameter: Option<&str>, depth: u32) -> MaterialTexture {
    MaterialTexture { path: path.to_string(), parameter: parameter.map(str::to_string), from: TextureSource::Instance, depth }
}

fn material(textures: Vec<MaterialTexture>) -> SceneMaterial {
    SceneMaterial { class: "Engine.MaterialInstanceConstant".into(), parent: None, textures, two_sided: None, status: MaterialStatus::Read }
}

fn info(blend: Blend, cooked: &[&str]) -> MaterialInfo {
    MaterialInfo { blend, cooked_textures: cooked.iter().map(|s| s.to_string()).collect(), ..MaterialInfo::empty() }
}

/// Every name is a `Texture2D` except those ending in `Cube`.
fn class_of(t: &str) -> Option<String> {
    Some(if t.ends_with("Cube") { "Engine.TextureCube" } else { "Engine.Texture2D" }.to_string())
}

#[test]
fn a_colour_luminosity_master_is_told_by_its_two_parameters() {
    let both = material(vec![texture("P.T.A_HS", Some("Color"), 0), texture("P.T.A_L", Some("LUMINOSITY"), 1)]);
    assert!(is_hls(&both));
    assert!(!is_hls(&material(vec![texture("P.T.A_HS", Some("Color"), 0)])));
    assert!(!is_hls(&material(vec![texture("P.T.A_L", Some("Luminosity"), 0)])));
}

#[test]
fn the_first_unclaimed_cooked_dif_of_an_opaque_material_is_taken() {
    let none = material(vec![]);
    // Several _Dif: the first in list order (normals and cubes are not _Dif).
    let cooked = ["P.T.Hull_N", "P.T.Room_Cube", "P.T.Hull_Dif", "Q.T.Smoke_Dif"];
    assert_eq!(first_cooked_dif(&none, &info(Blend::Opaque, &cooked), &class_of), Some("P.T.Hull_Dif".into()));
    // One the chain binds under a non-diffuse name is left out; an unnamed sample name claims nothing.
    let claimed = material(vec![texture("P.T.Glow_Dif", Some("p_InternalGlow"), 0)]);
    let list = ["P.T.Glow_Dif", "P.T.Body_Dif"];
    assert_eq!(first_cooked_dif(&claimed, &info(Blend::Opaque, &list), &class_of), Some("P.T.Body_Dif".into()));
    let unnamed = material(vec![texture("P.T.Glow_Dif", Some("MaterialExpressionTextureSampleParameter2D_3"), 0)]);
    assert_eq!(first_cooked_dif(&unnamed, &info(Blend::Opaque, &list), &class_of), Some("P.T.Glow_Dif".into()));
    // A sole _Dif (twice listed) is the existing rule's, and masked or blended materials are not taken.
    assert_eq!(first_cooked_dif(&none, &info(Blend::Opaque, &["P.T.A_Dif", "P.T.A_Dif"]), &class_of), None);
    assert_eq!(first_cooked_dif(&none, &info(Blend::Masked, &list), &class_of), None);
    assert_eq!(first_cooked_dif(&none, &info(Blend::Translucent, &list), &class_of), None);
    // Every _Dif claimed: nothing.
    let all = material(vec![texture("P.T.Glow_Dif", Some("Mask"), 0), texture("P.T.Body_Dif", Some("Emissive"), 0)]);
    assert_eq!(first_cooked_dif(&all, &info(Blend::Opaque, &list), &class_of), None);
}

#[test]
fn refine_fills_only_what_the_tools_rules_left_empty() {
    let none = material(vec![]);
    let mut i = info(Blend::Opaque, &["P.T.A_Dif", "P.T.B_Dif"]);
    refine(&none, &mut i, &class_of);
    assert_eq!(i.diffuse, DiffuseSource::CookedFirstDif("P.T.A_Dif".into()));
    assert_eq!(i.diffuse.texture(), Some("P.T.A_Dif"));
    // A found source is kept.
    let mut kept = info(Blend::Opaque, &["P.T.A_Dif", "P.T.B_Dif"]);
    kept.diffuse = DiffuseSource::Unnamed("P.T.C_Dif".into());
    refine(&none, &mut kept, &class_of);
    assert_eq!(kept.diffuse, DiffuseSource::Unnamed("P.T.C_Dif".into()));
    // A colour/luminosity master loses the luminosity atlas the sole-texture rule took, and takes no rule 2.
    let hls = material(vec![texture("P.T.A_HS", Some("Color"), 0), texture("P.T.A_L", Some("Luminosity"), 0)]);
    let mut master = info(Blend::Opaque, &["P.T.A_HS", "P.T.A_L"]);
    master.diffuse = DiffuseSource::CookedSole("P.T.A_L".into());
    refine(&hls, &mut master, &class_of);
    assert_eq!(master.diffuse, DiffuseSource::None);
}

fn library_of(scene: &Scene, rows: &[(&str, DiffuseSource)]) -> MaterialLibrary {
    let mut library = MaterialLibrary::default();
    for (path, source) in rows {
        assert!(scene.materials.contains_key(*path));
        library.materials.insert(path.to_string(), MaterialInfo { diffuse: source.clone(), ..MaterialInfo::empty() });
    }
    library
}

#[test]
fn a_master_takes_its_one_same_named_siblings_diffuse() {
    let mut scene = Scene::empty("Test_P", SceneAssets::new("."));
    let hls = || material(vec![texture("Pkg.Opt.A_HS", Some("Color"), 0), texture("Pkg.Opt.A_L", Some("Luminosity"), 0)]);
    scene.materials.insert("Pkg.Opt.Mati_Wall".into(), hls());
    scene.materials.insert("Pkg.Regular.Mati_Wall".into(), material(vec![texture("Pkg.Tex.Wall_Dif", Some("p_Diffuse"), 0)]));
    // Same name in another package, and another name in the same package: not siblings.
    scene.materials.insert("Other.Regular.Mati_Wall".into(), material(vec![texture("Other.Tex.X_Dif", Some("p_Diffuse"), 0)]));
    scene.materials.insert("Pkg.Regular.Mati_Roof".into(), material(vec![texture("Pkg.Tex.Roof_Dif", Some("p_Diffuse"), 0)]));
    let rows = [
        ("Pkg.Opt.Mati_Wall", DiffuseSource::None),
        ("Pkg.Regular.Mati_Wall", DiffuseSource::Named),
        ("Other.Regular.Mati_Wall", DiffuseSource::Named),
        ("Pkg.Regular.Mati_Roof", DiffuseSource::Named),
    ];
    let mut library = library_of(&scene, &rows);
    resolve_siblings(&mut library, &scene);
    assert_eq!(
        library.materials.get("Pkg.Opt.Mati_Wall").map(|i| i.diffuse.clone()),
        Some(DiffuseSource::Sibling { material: "Pkg.Regular.Mati_Wall".into(), texture: "Pkg.Tex.Wall_Dif".into() })
    );
    // Two siblings with a texture: no guess.
    scene.materials.insert("Pkg.Other.Mati_Wall".into(), material(vec![texture("Pkg.Tex.Wall2_Dif", Some("Diffuse"), 0)]));
    let mut rows2 = rows.to_vec();
    rows2.push(("Pkg.Other.Mati_Wall", DiffuseSource::Named));
    let mut library = library_of(&scene, &rows2);
    resolve_siblings(&mut library, &scene);
    assert_eq!(library.materials.get("Pkg.Opt.Mati_Wall").map(|i| i.diffuse.clone()), Some(DiffuseSource::None));
}

#[test]
fn each_untextured_slot_gets_one_reason() {
    let mut scene = Scene::empty("Test_P", SceneAssets::new("."));
    scene.materials.insert("M.Hls".into(), material(vec![texture("T.A", Some("Color"), 0), texture("T.B", Some("Luminosity"), 0)]));
    scene.materials.insert("M.Packed".into(), material(vec![]));
    scene.materials.insert("M.Bare".into(), material(vec![]));
    scene.materials.insert("M.Eye".into(), material(vec![]));
    scene.materials.insert("M.Glass".into(), material(vec![]));
    let mut library = MaterialLibrary::default();
    library.materials.insert("M.Hls".into(), info(Blend::Opaque, &[]));
    library.materials.insert("M.Packed".into(), info(Blend::Opaque, &["T.Map_Comp"]));
    library.materials.insert("M.Bare".into(), info(Blend::Opaque, &[]));
    library.materials.insert("M.Eye".into(), info(Blend::Masked, &["T.Flare_Dif", "T.Fade_Dif"]));
    library.materials.insert("M.Glass".into(), info(Blend::Translucent, &[]));
    for t in ["T.Flare_Dif", "T.Fade_Dif"] {
        library.textures.insert(t.into(), SceneTexture { class: "Engine.Texture2D".into(), holder: None });
    }
    let reason = |path: &str| slot_reason(&scene, &library, path, true, false, false);
    assert_eq!(slot_reason(&scene, &library, "M.Bare", false, false, false), None);
    assert_eq!(slot_reason(&scene, &library, "M.Bare", true, false, true), None);
    assert_eq!(slot_reason(&scene, &library, "M.Bare", true, true, false), Some(Reason::Constant));
    assert_eq!(reason("M.Missing"), Some(Reason::UnknownMaterial));
    assert_eq!(reason("M.Hls"), Some(Reason::ColourLuminosity));
    assert_eq!(reason("M.Packed"), Some(Reason::OnlyAuxiliary));
    assert_eq!(reason("M.Bare"), Some(Reason::NoTextures));
    assert_eq!(reason("M.Eye"), Some(Reason::SeveralDif));
    assert_eq!(reason("M.Glass"), Some(Reason::BlendedSkipped));
    assert_eq!(Kind::of("BSP 0:12"), Kind::Bsp);
    assert_eq!(Kind::of("TheWorld.PersistentLevel.Terrain_1 (terrain)"), Kind::Terrain);
    assert_eq!(Kind::of("Pkg.Meshes.Crate"), Kind::StaticMesh);
}
