//! Owner: lane V2-TERRAINLIGHT. Tests of the terrain light reading and table on invented values (AGENTS.md rule 9):
//! every reference, size, scale and bias is made up.

use super::*;

fn le(words: &[i32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn f(v: f32) -> i32 {
    v.to_bits() as i32
}

#[test]
fn a_light_map_after_a_bounds_tree_parses_and_reports_its_end() {
    // Two invented 37-byte nodes, then type 2 with one GUID, slots 11 and 12, then the trailing words.
    let mut bytes = le(&[2]);
    bytes.extend([0x5au8; 2 * NODE_BYTES]);
    let at = bytes.len();
    bytes.extend(le(&[2, 1]));
    bytes.extend([0x11u8; 16]);
    bytes.extend(le(&[11, f(1.0), f(1.0), f(1.0), 12, f(3.0), f(3.0), f(3.0), 0, 0, 0, 0]));
    bytes.extend(le(&[f(0.25), f(0.125), f(0.5), f(0.75)]));
    let end = bytes.len();
    bytes.extend(le(&[1, 42, 8, 4]));
    let (raw, after) = crate::lightmap::parse_light_map(&bytes, at, 500).unwrap();
    assert_eq!(after, end);
    assert_eq!(
        raw,
        RawLightMap::Texture {
            guids: 1,
            textures: [11, 12, 0],
            scales: [[1.0; 3], [3.0; 3], [0.0; 3]],
            uv_scale: [0.25, 0.125],
            uv_bias: [0.5, 0.75],
        }
    );
    // A light map type the structure does not have is refused.
    let mut bad = bytes.clone();
    bad[at..at + 4].copy_from_slice(&7i32.to_le_bytes());
    assert!(crate::lightmap::parse_light_map(&bad, at, 500).unwrap_err().contains("type 7"));
}

#[test]
fn a_rectangle_fits_when_it_spans_the_padded_section_on_a_whole_or_half_texel() {
    // An invented 256 x 128 atlas; a 10 x 4 patch section at resolution 2: 29 x 17 texels.
    let size = [256, 128];
    let texels = [29.0, 17.0];
    let scale = [29.0 / 256.0, 17.0 / 128.0];
    assert!(rect_fits(size, scale, [3.0 / 256.0, 5.0 / 128.0], texels, 0.0));
    assert!(!rect_fits(size, scale, [3.5 / 256.0, 5.0 / 128.0], texels, 0.0));
    assert!(rect_fits(size, scale, [3.5 / 256.0, 5.5 / 128.0], texels, 0.5));
    assert!(!rect_fits(size, [30.0 / 256.0, 17.0 / 128.0], [3.0 / 256.0, 5.0 / 128.0], texels, 0.0));
}

#[test]
fn patch_vertices_map_to_texel_centres_past_the_padding() {
    // Section base (6, 2), size (10, 4), resolution 2, an invented 29 x 17 texel rectangle at texel (3, 5) of 256 x 128.
    let scale = [29.0 / 256.0, 17.0 / 128.0];
    let bias = [3.0 / 256.0, 5.0 / 128.0];
    let m = patch_to_atlas([6, 2], [10, 4], 2, scale, bias, 0.5);
    let texel = |x: f32, y: f32| [(x * m[0] + m[2]) * 256.0, (y * m[1] + m[3]) * 128.0];
    // The section's first vertex at texel 3 + 4 (centre +0.5); its last at 3 + 4 + 10 x 2.
    let first = texel(6.0, 2.0);
    let last = texel(16.0, 6.0);
    assert!((first[0] - 7.5).abs() < 1e-3 && (first[1] - 9.5).abs() < 1e-3, "{first:?}");
    assert!((last[0] - 27.5).abs() < 1e-3 && (last[1] - 17.5).abs() < 1e-3, "{last:?}");
    // A shadow map's bias holds its half texel already: no centre offset.
    let s = patch_to_atlas([6, 2], [10, 4], 2, scale, [3.5 / 256.0, 5.5 / 128.0], 0.0);
    assert!(((6.0 * s[0] + s[2]) * 256.0 - 7.5).abs() < 1e-3);
}

fn component(base: [u32; 2], textures: [&str; 2], shadow: Option<&str>, fit: bool) -> ComponentLighting {
    ComponentLighting {
        path: "Level.Terrain_0.TerrainComponent_0".into(),
        base,
        size: [4, 4],
        light_map: Some(LightMap::Texture {
            textures: [Some(textures[0].into()), Some(textures[1].into()), None],
            scales: [[1.0; 3], [2.0; 3], [0.0; 3]],
            uv_scale: [13.0 / 64.0; 2],
            uv_bias: [0.0; 2],
        }),
        shadow: shadow.map(|t| ShadowMap {
            texture: t.into(),
            uv_scale: [13.0 / 64.0; 2],
            uv_bias: [0.5 / 64.0; 2],
            shadow_factor: false,
        }),
        fit: RectFit { light_map: Some(fit), shadow: shadow.map(|_| fit) },
    }
}

#[test]
fn the_plan_lights_components_on_the_terrains_atlases_and_counts_the_rest() {
    let terrain = TerrainComponents {
        resolution: 1,
        resolution_tagged: true,
        components: vec![
            component([0, 0], ["lightmap:a", "lightmap:b"], Some("lightmap:s"), true),
            component([4, 0], ["lightmap:a", "lightmap:b"], Some("lightmap:s"), false),
            component([0, 4], ["lightmap:c", "lightmap:b"], Some("lightmap:t"), true),
        ],
    };
    let mut plan = PlanLight::default();
    assert!(plan.plan(&terrain, 3, false).is_none());
    assert_eq!(plan.stats.not_blended, 3);
    let table = plan.plan(&terrain, 3, true).unwrap();
    assert_eq!(table.textures, [Some("lightmap:a".into()), Some("lightmap:b".into())]);
    assert_eq!(table.shadow_texture.as_deref(), Some("lightmap:s"));
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[1].rect, [4.0, 0.0, 8.0, 4.0]);
    assert!(table.rows[0].light.is_some() && table.rows[0].shadow == Some((table.rows[0].shadow.unwrap().0, true)));
    assert!(table.rows[1].light.is_none() && table.rows[1].shadow.is_none());
    assert!(table.rows[2].light.is_none() && table.rows[2].shadow.is_none());
    let s = plan.stats;
    assert_eq!((s.terrains, s.lit, s.shadowed), (1, 1, 1));
    assert_eq!((s.light_misfit, s.shadow_misfit, s.light_other_atlas, s.shadow_other_atlas), (1, 1, 1, 1));
    assert!(plan.get(3).is_some() && plan.get(4).is_none());
}

#[test]
fn the_table_drops_maps_whose_atlases_did_not_decode() {
    let terrain = TerrainComponents {
        resolution: 1,
        resolution_tagged: true,
        components: vec![component([0, 0], ["lightmap:a", "lightmap:b"], Some("lightmap:s"), true)],
    };
    let mut plan = PlanLight::default();
    let table = plan.plan(&terrain, 0, true).unwrap().clone();
    let floats = |b: Vec<u8>| -> Vec<f32> { b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect() };
    let mut upload = LightUpload::default();
    let v = floats(table_bytes(Some(&table), true, true, &mut upload));
    assert_eq!(v.len(), TABLE_BYTES / 4);
    assert_eq!(v[0], 1.0);
    assert_eq!(&v[4..8], &[0.0, 0.0, 4.0, 4.0]);
    assert_eq!((v[4 + 15], v[4 + 19]), (2.0, 2.0));
    assert_eq!(&v[4 + 16..4 + 19], &[2.0, 2.0, 2.0]);
    let v = floats(table_bytes(Some(&table), false, true, &mut upload));
    assert_eq!((v[4 + 15], v[4 + 19]), (0.0, 2.0));
    let v = floats(table_bytes(None, true, true, &mut upload));
    assert!(v.iter().all(|x| *x == 0.0));
    assert_eq!((upload.terrains, upload.lit, upload.shadowed, upload.light_undecoded), (2, 1, 2, 1));
}
