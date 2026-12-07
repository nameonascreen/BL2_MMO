//! Owner: lane V1-TRANSLUCENT. Synthetic fixtures only: invented material names, textures and values.

use super::*;
use crate::scene::{MaterialStatus, MaterialTexture, TextureSource};

fn material(textures: &[(&str, &str)]) -> SceneMaterial {
    SceneMaterial {
        class: "Engine.MaterialInstanceConstant".into(),
        parent: None,
        textures: textures
            .iter()
            .map(|(p, t)| MaterialTexture {
                path: (*t).into(),
                parameter: Some((*p).into()),
                from: TextureSource::Instance,
                depth: 0,
            })
            .collect(),
        two_sided: None,
        status: MaterialStatus::Read,
    }
}

fn info(blend: Blend, cooked: &[&str]) -> MaterialInfo {
    MaterialInfo {
        base: Some("PkgZ.Base".into()),
        blend_name: None,
        blend,
        lighting_model: Some("MLM_Unlit".into()),
        two_sided: None,
        opacity_mask_clip: crate::material::DEFAULT_CLIP,
        cooked_textures: cooked.iter().map(|s| (*s).into()).collect(),
        expression_classes: Vec::new(),
        scalars: Vec::new(),
        diffuse: DiffuseSource::None,
        sky: None,
        error: None,
    }
}

fn texture2d(_: &str) -> Option<String> {
    Some("Engine.Texture2D".into())
}

#[test]
fn a_mask_and_a_colour_draw_a_translucent_material_with_no_diffuse() {
    let m = material(&[("Mask", "PkgA.Tex.Shape_A")]);
    let mut i = info(Blend::Translucent, &["PkgA.Tex.Shape_A", "PkgA.Tex.Other_B"]);
    i.scalars = vec![("Opacity".into(), 0.25)];
    let ev = BlendedMaterial { inputs: [Input::Absent, Input::Stripped, Input::Stripped, Input::Absent], ..Default::default() };
    let vectors = vec![("p_WaterColorB".to_string(), [0.5, 0.25, 0.125, 1.0])];
    let source = decide(&m, &i, &ev, &vectors, &texture2d);
    assert_eq!(source, Some(Source::ColourMask { colour: [0.5, 0.25, 0.125], mask: "PkgA.Tex.Shape_A".into() }));
    assert_eq!(opacity_scalar(&i, &ev), Some(0.25));
    let slot = SlotTranslucent { source, opacity: Some(0.25), skipped_instances: 0, water: None };
    assert_eq!(slot.uniform(), [1.0, 0.25, 1.0, 0.0]);
}

#[test]
fn the_emissive_vector_parameter_is_the_colour_when_the_input_names_one() {
    let m = material(&[("Mask", "PkgA.Tex.Shape_A")]);
    let i = info(Blend::Translucent, &[]);
    let ev = BlendedMaterial {
        inputs: [
            Input::Absent,
            Input::Connected { class: "MaterialExpressionVectorParameter".into(), parameter: Some("Glow".into()) },
            Input::Stripped,
            Input::Absent,
        ],
        ..Default::default()
    };
    let vectors = vec![("Color".to_string(), [1.0; 4]), ("Glow".to_string(), [0.0, 1.0, 0.0, 1.0])];
    assert_eq!(
        decide(&m, &i, &ev, &vectors, &texture2d),
        Some(Source::ColourMask { colour: [0.0, 1.0, 0.0], mask: "PkgA.Tex.Shape_A".into() })
    );
}

#[test]
fn a_sole_cooked_texture_is_drawn_and_stubs_do_not_count() {
    let m = material(&[]);
    let i = info(Blend::Modulate, &["PkgB.Tex.Logo_C", "Common_Textures.Stub.StubGray_Gray"]);
    let ev = BlendedMaterial::default();
    assert_eq!(decide(&m, &i, &ev, &[], &texture2d), Some(Source::CookedSole("PkgB.Tex.Logo_C".into())));
    let mut slot = crate::draw::MaterialSlot::of("PkgB.Mat", &m, None);
    SlotTranslucent { source: Some(Source::CookedSole("PkgB.Tex.Logo_C".into())), ..Default::default() }.apply(&mut slot);
    assert_eq!(slot.diffuse.len(), 1);
}

#[test]
fn what_cannot_be_read_is_skipped_with_its_reason() {
    let none = BlendedMaterial { inputs: [Input::Absent, Input::Absent, Input::Stripped, Input::Absent], ..Default::default() };
    let i = info(Blend::Translucent, &[]);
    assert_eq!(decide(&material(&[]), &i, &none, &[], &texture2d), Some(Source::Skipped(Skip::EmitsNothing)));
    let coloured = BlendedMaterial {
        inputs: [
            Input::Absent,
            Input::Connected { class: "MaterialExpressionVectorParameter".into(), parameter: Some("Color".into()) },
            Input::Connected { class: "MaterialExpressionStaticSwitchParameter".into(), parameter: None },
            Input::Absent,
        ],
        ..Default::default()
    };
    let vectors = vec![("Color".to_string(), [0.0, 0.0, 0.0, 1.0])];
    assert_eq!(decide(&material(&[]), &i, &coloured, &vectors, &texture2d), Some(Source::Skipped(Skip::NoTexture)));
    let several = info(Blend::Translucent, &["PkgC.T.One_A", "PkgC.T.Two_B"]);
    assert_eq!(decide(&material(&[]), &several, &coloured, &vectors, &texture2d), Some(Source::Skipped(Skip::SeveralTextures)));
    // Opaque materials and ones with a diffuse are not this lane's.
    assert_eq!(decide(&material(&[]), &info(Blend::Opaque, &["PkgC.T.One_A"]), &none, &[], &texture2d), None);
    assert_eq!(decide(&material(&[("p_Diffuse", "PkgC.T.One_A")]), &i, &none, &[], &texture2d), None);
}

#[test]
fn the_opacity_scalar_needs_a_connected_opacity_input() {
    let mut i = info(Blend::Translucent, &[]);
    i.scalars = vec![("opacity".into(), 1.5)];
    let unconnected = BlendedMaterial { inputs: [Input::Absent, Input::Absent, Input::Absent, Input::Absent], ..Default::default() };
    assert_eq!(opacity_scalar(&i, &unconnected), None);
    let stripped = BlendedMaterial { inputs: [Input::Absent, Input::Absent, Input::Stripped, Input::Absent], ..Default::default() };
    assert_eq!(opacity_scalar(&i, &stripped), Some(1.0));
    i.blend = Blend::Additive;
    assert_eq!(opacity_scalar(&i, &stripped), None);
}

#[test]
fn inputs_read_constants_nulls_and_expressions() {
    use ow_package::props::{PropEntry, PropValue};
    let field = |n: &str, v: PropValue| PropEntry::new(n, 0, v, None);
    let none = |_| (String::new(), None);
    assert_eq!(input_of(&[field("Expression", PropValue::Object(0))], &none), Input::Stripped);
    assert_eq!(input_of(&[field("Constant", PropValue::Float(0.5))], &none), Input::Unconnected(Some([0.5; 3])));
    assert_eq!(input_of(&[], &none), Input::Unconnected(None));
    let named = |_| ("MaterialExpressionScalarParameter".to_string(), Some("Fade".to_string()));
    assert_eq!(
        input_of(&[field("Expression", PropValue::Object(7))], &named),
        Input::Connected { class: "MaterialExpressionScalarParameter".into(), parameter: Some("Fade".into()) }
    );
}

#[test]
fn the_sort_point_is_the_section_bounds_centre_through_the_world() {
    use crate::draw::{MeshData, SectionRange, Vertex};
    let v = |p: [f32; 3]| Vertex { position: p, normal: [0.0, 0.0, 1.0], uv: [0.0; 2], lightmap_uv: [0.0; 2] };
    let mesh = MeshData {
        path: "PkgD.Mesh".into(),
        vertices: vec![v([0.0, 0.0, 0.0]), v([10.0, 0.0, 0.0]), v([10.0, 20.0, 4.0]), v([100.0, 100.0, 100.0])],
        indices: vec![0, 1, 2, 3, 3, 3],
        sections: vec![SectionRange { first_index: 0, index_count: 3 }],
        lightmap_uvs: false,
        lod: 0, // Lane V2-CULL hook
    };
    assert_eq!(section_centre(&mesh, 0, 3), [5.0, 10.0, 2.0]);
    let mut world = crate::frame::Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0; 4]] };
    world.cols[3] = [100.0, 0.0, -1.0, 1.0];
    assert_eq!(world_point(&world, [5.0, 10.0, 2.0]), [105.0, 10.0, 1.0]);
    // Far section first: the one whose centre, not origin, is farther.
    let order = crate::draw::back_to_front(&[(0, 0, [105.0, 10.0, 1.0]), (1, 0, [0.0, 0.0, 300.0])], [0.0; 3]);
    assert_eq!(order, vec![(1, 0), (0, 0)]);
}
