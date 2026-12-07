//! Lane V4-DECALS: synthetic fixtures only (invented values).

use super::*;

fn floor_shape() -> DecalShape {
    // A floor decal at (100, 200, 50): normal up, tangent +X, so the binormal is up x X = +Y.
    let frame = DecalFrame::from_hit([100.0, 200.0, 50.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]).expect("frame");
    DecalShape::new(frame, DecalSize { width: 40.0, height: 20.0, near: 0.0, far: 30.0 })
}

#[test]
fn the_actor_frame_is_minus_x_minus_y_plus_z_and_right_handed() {
    // Pitch -16384 points X down: the normal (-X) is up.
    let f = DecalFrame::from_actor([1.0, 2.0, 3.0], Rotator::new(-16384, 0, 0));
    assert!((f.normal[2] - 1.0).abs() < 1e-5, "{:?}", f.normal);
    let b = cross(f.normal, f.tangent);
    for k in 0..3 {
        assert!((b[k] - f.binormal[k]).abs() < 1e-5, "binormal = normal x tangent");
    }
}

#[test]
fn from_hit_orthogonalises_the_tangent_and_refuses_parallel_axes() {
    let f = DecalFrame::from_hit([0.0; 3], [0.0, 0.0, 2.0], [1.0, 0.0, 0.5]).expect("frame");
    assert!(dot(f.normal, f.tangent).abs() < 1e-6);
    assert!((dot(f.tangent, f.tangent) - 1.0).abs() < 1e-5);
    assert_eq!(DecalFrame::from_hit([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 3.0]), None);
    assert_eq!(DecalFrame::from_hit([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]), None);
    let g = DecalFrame::facing([0.0; 3], [0.0, 0.0, 1.0], 30.0).expect("facing");
    assert!(dot(g.normal, g.tangent).abs() < 1e-6);
}

#[test]
fn the_box_runs_width_on_the_tangent_height_on_the_binormal_depth_into_the_surface() {
    let s = floor_shape();
    assert!(s.contains([100.0, 200.0, 50.0]));
    assert!(s.contains([119.0, 209.0, 40.0]));
    assert!(!s.contains([121.0, 200.0, 40.0]), "past half the width");
    assert!(!s.contains([100.0, 211.0, 40.0]), "past half the height");
    assert!(!s.contains([100.0, 200.0, 52.0]), "in front of the near plane, past the tolerance");
    assert!(s.contains([100.0, 200.0, 50.5]), "within the tolerance");
    assert!(!s.contains([100.0, 200.0, 18.0]), "past the far plane");
    assert_eq!(s.local([110.0, 205.0, 40.0]), [0.25, 0.25, 10.0]);
}

#[test]
fn uv_is_centred_and_flipped_on_both_axes_then_tiled_and_offset() {
    let mut s = floor_shape();
    assert_eq!(s.uv([100.0, 200.0, 50.0]), [0.5, 0.5]);
    assert_eq!(s.uv([120.0, 210.0, 50.0]), [0.0, 0.0]);
    assert_eq!(s.uv([80.0, 190.0, 50.0]), [1.0, 1.0]);
    s.tile = [2.0, 1.0];
    s.offset = [0.25, 0.0];
    assert_eq!(s.uv([120.0, 210.0, 50.0]), [0.25, 0.0]);
    s.tile = [1.0, 1.0];
    s.offset = [0.0, 0.0];
    s.rotation_degrees = 90.0;
    let uv = s.uv([110.0, 200.0, 50.0]);
    assert!((uv[0] - 0.5).abs() < 1e-5 && (uv[1] - 0.25).abs() < 1e-5, "{uv:?}");
}

#[test]
fn refusal_names_bad_shapes() {
    let mut s = floor_shape();
    assert_eq!(s.refusal(), None);
    s.size.width = 0.0;
    assert_eq!(s.refusal(), Some("a zero width or height"));
    s = floor_shape();
    s.size.far = 0.0;
    assert_eq!(s.refusal(), Some("FarPlane not past NearPlane"));
    s = floor_shape();
    s.frame.location[0] = f32::NAN;
    assert_eq!(s.refusal(), Some("a non-finite frame or size"));
}

fn camera() -> Mat4 {
    let camera = crate::camera::FlyCamera::at([100.0, 0.0, 200.0], Rotator::new(-8192, 16384, 0));
    camera.view_projection(640, 480).expect("view")
}

#[test]
fn screen_rect_is_inside_ndc_and_none_behind_the_eye() {
    let s = floor_shape();
    let r = s.screen_rect(&camera()).expect("on screen");
    assert!(r[0] < r[2] && r[1] < r[3]);
    assert!(r.iter().all(|v| (-1.0..=1.0).contains(v)), "{r:?}");
    let behind = crate::camera::FlyCamera::at([100.0, 400.0, 200.0], Rotator::new(0, 16384, 0)).view_projection(640, 480).expect("view");
    assert_eq!(s.screen_rect(&behind), None);
    // The eye inside the box: the whole screen.
    let inside = crate::camera::FlyCamera::at([100.0, 200.0, 40.0], Rotator::new(0, 0, 0)).view_projection(640, 480).expect("view");
    assert_eq!(s.screen_rect(&inside), Some([-1.0, -1.0, 1.0, 1.0]));
}

#[test]
fn the_relative_inverse_takes_a_projected_point_back_to_its_offset_from_the_eye() {
    let vp = camera();
    let eye = [100.0, 0.0, 200.0];
    let p = [110.0, 205.0, 45.0];
    let clip = vp.apply([p[0], p[1], p[2], 1.0]);
    let ndc = [clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3], 1.0];
    let inv = invert(&relative_view_proj(&vp, eye)).expect("invertible");
    let mut h = [0f64; 4];
    for (c, col) in inv.iter().enumerate() {
        for r in 0..4 {
            h[r] += col[r] * f64::from(ndc[c]);
        }
    }
    for k in 0..3 {
        let got = h[k] / h[3];
        let want = f64::from(p[k] - eye[k]);
        assert!((got - want).abs() < 0.05, "axis {k}: {got} vs {want}");
    }
    assert_eq!(invert(&Mat4 { cols: [[0.0; 4]; 4] }), None);
}

fn vertex(p: [f32; 3]) -> Vec<u8> {
    let mut v = Vec::new();
    for f in p {
        v.extend_from_slice(&f.to_le_bytes());
    }
    v.extend_from_slice(&[0u8; RECEIVER_VERTEX_BYTES - 12]);
    v
}

fn words(out: &mut Vec<u8>, w: &[i32]) {
    for x in w {
        out.extend_from_slice(&x.to_le_bytes());
    }
}

/// One receiver: `vertices`, `indices`, the triangle count given, no light map, the trailer.
fn receiver(out: &mut Vec<u8>, component: i32, vertices: &[[f32; 3]], indices: &[u16], triangles: i32) {
    words(out, &[component, 28, vertices.len() as i32]);
    for p in vertices {
        out.extend(vertex(*p));
    }
    words(out, &[2, indices.len() as i32]);
    for i in indices {
        out.extend_from_slice(&i.to_le_bytes());
    }
    words(out, &[triangles, 0, 0, 3, -1]);
}

#[test]
fn baked_receivers_parse_and_check_their_oracles() {
    let mut t = Vec::new();
    words(&mut t, &[2]);
    receiver(&mut t, 7, &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]], &[0, 1, 2], 1);
    receiver(&mut t, 8, &[], &[], 0);
    let r = parse_static_receivers(&t, 1000).expect("parses");
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].component, 7);
    assert_eq!(r[0].positions[2], [7.0, 8.0, 9.0]);
    assert_eq!((r[0].indices, r[0].triangles, r[0].light_map, r[0].trailer), (3, 1, "none", [0, 3, -1]));
    assert!(r[1].positions.is_empty());
}

#[test]
fn baked_receivers_refuse_what_breaks_an_oracle() {
    let one = |idx: &[u16], tris: i32| {
        let mut t = Vec::new();
        words(&mut t, &[1]);
        receiver(&mut t, 7, &[[0.0; 3], [1.0; 3], [2.0; 3]], idx, tris);
        t
    };
    assert!(parse_static_receivers(&one(&[0, 1, 3], 1), 0).unwrap_err().contains("past 3 vertices"));
    assert!(parse_static_receivers(&one(&[0, 1, 2], 2), 0).unwrap_err().contains("indices for 2 triangles"));
    let mut extra = one(&[0, 1, 2], 1);
    extra.push(0);
    assert!(parse_static_receivers(&extra, 0).unwrap_err().contains("left after"));
    let mut wrong_size = Vec::new();
    words(&mut wrong_size, &[1, 7, 24, 0]);
    assert!(parse_static_receivers(&wrong_size, 0).unwrap_err().contains("element size 24"));
    let mut short = Vec::new();
    words(&mut short, &[1, 7, 28, 1000]);
    assert!(parse_static_receivers(&short, 0).unwrap_err().contains("past the tail"));
    let mut lightmap = one(&[0, 1, 2], 1);
    // Replace the light map type (word after the triangle count) with an unknown one.
    let at = lightmap.len() - 16;
    lightmap[at..at + 4].copy_from_slice(&9i32.to_le_bytes());
    assert!(parse_static_receivers(&lightmap, 0).unwrap_err().contains("light map type 9"));
}

fn size() -> DecalSize {
    DecalSize { width: 10.0, height: 10.0, near: 0.0, far: 8.0 }
}

#[test]
fn spawn_needs_a_look_and_a_drawable_shape_and_expires() {
    let frame = DecalFrame::facing([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0).expect("frame");
    let mut d = Decals::default();
    assert_eq!(d.spawn("Pkg.BulletHole", frame, size(), 2.0), SpawnOutcome::NoLook);
    d.drawable.insert("Pkg.BulletHole".into());
    assert_eq!(d.spawn("Pkg.BulletHole", frame, DecalSize { width: 0.0, ..size() }, 2.0), SpawnOutcome::BadShape);
    assert_eq!(d.spawn("Pkg.BulletHole", frame, size(), f32::NAN), SpawnOutcome::BadShape);
    assert_eq!(d.spawn("Pkg.BulletHole", frame, size(), 2.0), SpawnOutcome::Spawned { replaced: false });
    assert_eq!(d.spawn("Pkg.BulletHole", frame, size(), 0.0), SpawnOutcome::Spawned { replaced: false });
    assert_eq!(d.spawns_refused, 3);
    d.step(1.5);
    assert_eq!(d.spawned.len(), 2);
    d.step(1.0);
    assert_eq!(d.spawned.len(), 1, "the 2 s decal ran out; the permanent one stays");
    assert_eq!(d.live().count(), 1);
}

#[test]
fn the_spawn_pool_replaces_the_oldest() {
    let frame = DecalFrame::facing([0.0; 3], [0.0, 0.0, 1.0], 0.0).expect("frame");
    let mut d = Decals::default();
    d.drawable.insert("M".into());
    for i in 0..MAX_SPAWNED {
        d.spawn("M", frame, DecalSize { width: 1.0 + i as f32, ..size() }, 0.0);
    }
    assert_eq!(d.spawn("M", frame, size(), 0.0), SpawnOutcome::Spawned { replaced: true });
    assert_eq!(d.spawned.len(), MAX_SPAWNED);
    assert_eq!(d.spawned.front().map(|s| s.shape.size.width), Some(2.0));
    assert_eq!(d.spawns_replaced, 1);
}

#[test]
fn instances_group_by_material_and_count_what_is_off_screen() {
    let mut d = Decals::default();
    let s = floor_shape();
    let mut far_away = s;
    far_away.frame.location = [100.0, -5000.0, 50.0];
    d.placed = vec![("A".into(), s), ("B".into(), s), ("A".into(), s), ("A".into(), far_away), ("C".into(), s)];
    let (floats, ranges, counts) = instances(&d, &camera(), [100.0, 0.0, 200.0], &|m| m != "C");
    assert_eq!(counts, (3, 1));
    assert_eq!(floats.len(), 3 * INSTANCE_FLOATS);
    assert_eq!(ranges, vec![("A".to_string(), 0..2), ("B".to_string(), 2..3)]);
    // The origin is relative to the eye, the tangent over the width.
    assert_eq!(&floats[4..8], &[0.0, 200.0, -150.0, 1.0]);
    assert_eq!(&floats[8..12], &[1.0 / 40.0, 0.0, 0.0, 0.0]);
}

#[test]
fn census_args_parse() {
    let a: Vec<std::ffi::OsString> = ["--game", "/g", "--decal-census", "Sanctuary_P", "Frost_P"].iter().map(Into::into).collect();
    let p = parse_args(&a).expect("parses");
    assert_eq!(p.maps, vec!["Sanctuary_P".to_string(), "Frost_P".to_string()]);
    let bad: Vec<std::ffi::OsString> = ["--game", "/g", "--decal-census"].iter().map(Into::into).collect();
    assert!(parse_args(&bad).is_err());
}

#[test]
fn decal_refusal_leaves_out_packed_composites_and_alpha_from_red() {
    use crate::particles::render::Look;
    let paths = |i: usize| match i {
        0 => Some("Pkg.Decals_01_Comp"),
        1 => Some("Pkg.Group.Stain_Dif"),
        _ => None,
    };
    let mut look = Look::refused("");
    look.outcome = Ok("diffuse texture");
    look.texture = Some(1);
    assert_eq!(decal_refusal(&look, &paths), None);
    look.texture = Some(0);
    assert!(decal_refusal(&look, &paths).is_some_and(|w| w.contains("_Comp")));
    look.texture = Some(1);
    look.opacity = Some(0);
    assert!(decal_refusal(&look, &paths).is_some(), "an opacity texture from a composite too");
    look.opacity = None;
    look.alpha = AlphaFrom::ColourR;
    assert!(decal_refusal(&look, &paths).is_some_and(|w| w.contains("no alpha channel")));
    look.outcome = Err("already refused".into());
    assert_eq!(decal_refusal(&look, &paths), None);
}
