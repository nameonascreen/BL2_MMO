//! Owner: lane V2-VIEWMODEL. The view model's pure rules on invented values (rule 9).

use super::*;

fn frag(name: &str, first: u32, n: u32) -> FragmentDef {
    FragmentDef { name: name.into(), material: 0, first_index: first, triangles: n }
}

fn part(slot: &str, path: &str, frags: &[&str]) -> PartDef {
    PartDef { slot: slot.into(), path: path.into(), fragments: frags.iter().map(|f| f.to_string()).collect(), material: None, vectors: Vec::new(), gestalt_mode: None }
}

fn close(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

#[test]
fn parts_draw_their_fragments_and_a_none_part_draws_nothing() {
    let table = vec![frag("Body_A", 0, 10), frag("Body_A_Var1", 30, 5), frag("Barrel_B", 45, 7), frag("Scope_C", 66, 3)];
    let parts = vec![
        part("Body", "Test.Body.Body_A", &["Body_A", "Body_A_Var1"]),
        part("Barrel", "Test.Barrel.Barrel_B", &["Barrel_B"]),
        part("Sight", "Test.Sight.Sight_None", &["Scope_C"]),
        part("Grip", "Test.Grip.Grip_Q", &["Grip_Q"]),
    ];
    let (drawn, missing) = drawn_fragments(&parts, &table);
    assert_eq!(drawn.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Body_A", "Body_A_Var1", "Barrel_B"]);
    assert_eq!(missing, ["Grip_Q"]);
}

#[test]
fn the_muzzle_maps_through_the_first_drawn_fragment_that_names_it() {
    let table = vec![frag("Body_A", 0, 1), frag("Barrel_B", 3, 1), frag("Barrel_C", 6, 1)];
    let map = vec![
        ("Barrel_C".to_string(), "Muzzle".to_string(), "Barrel_C_Muzzle".to_string()),
        ("Barrel_B".to_string(), "Muzzle".to_string(), "Barrel_B_Muzzle".to_string()),
        ("Body_A".to_string(), "RearSight".to_string(), "Body_A_RearSight".to_string()),
    ];
    let drawn: Vec<&FragmentDef> = vec![&table[0], &table[1]];
    assert_eq!(mapped_socket(&drawn, &map, "Muzzle"), (Some("Barrel_B_Muzzle".into()), 1));
    assert_eq!(mapped_socket(&drawn, &map, "EjectPort"), (None, 0));
}

#[test]
fn the_arms_origin_is_the_eye_plus_the_offset_along_the_view() {
    // Yaw a quarter turn: forward is +Y, right is -X, up is +Z.
    let a = arms_placement([100.0, 200.0, 50.0], Rotator::new(0, 16384, 0), [15.0, 4.0, 2.0], IDLE_CAMERA_OFFSET).unwrap();
    let t = a.translation.map(|c| c as f32);
    assert!(close(t, [96.0, 215.0, 52.0], 1e-3), "{t:?}");
    // A pose whose Camera bone sits 100 uu higher is lowered by as much, so the bone lands where the idle puts it.
    let c = [IDLE_CAMERA_OFFSET[0], IDLE_CAMERA_OFFSET[1], IDLE_CAMERA_OFFSET[2] + 100.0];
    let b = arms_placement([100.0, 200.0, 50.0], Rotator::new(0, 16384, 0), [15.0, 4.0, 2.0], c).unwrap();
    assert!(close(b.translation.map(|v| v as f32), [96.0, 215.0, -48.0], 1e-3));
    let fwd = a.direction([1.0, 0.0, 0.0]).map(|c| c as f32);
    assert!(close(fwd, [0.0, 1.0, 0.0], 1e-5), "{fwd:?}");
}

#[test]
fn a_socket_composes_its_offset_then_its_bone_then_the_placement() {
    let socket = SocketDef {
        name: "Weapon".into(),
        bone: "Hand".into(),
        location: [1.0, 0.0, 0.0],
        rotation: Rotator::new(0, 16384, 0),
        scale: [1.0; 3],
    };
    let bone = Placement::new([0.0, 10.0, 0.0], Rotator::default(), 1.0, [1.0; 3]).affine().unwrap();
    let place = Placement::new([5.0, 0.0, 0.0], Rotator::default(), 1.0, [1.0; 3]).affine().unwrap();
    let w = socket_world(&socket, &bone, &place).unwrap();
    assert!(close(w.translation.map(|c| c as f32), [6.0, 10.0, 0.0], 1e-4));
    // The socket's quarter yaw turns its X axis onto +Y.
    assert!(close(w.direction([1.0, 0.0, 0.0]).map(|c| c as f32), [0.0, 1.0, 0.0], 1e-5));
}

#[test]
fn the_horizontal_fov_becomes_its_vertical_angle_at_the_aspect() {
    assert!((vertical_fov(90.0, 1.0).unwrap() - 90.0).abs() < 1e-3);
    // 2 atan(tan(22.5 degrees) / (16 / 9)) is about 26.23 degrees.
    let v = vertical_fov(45.0, 16.0 / 9.0).unwrap();
    assert!((v - 26.23).abs() < 0.01, "{v}");
    assert!(vertical_fov(45.0, 0.0).is_none());
}

#[test]
fn a_screen_matched_point_projects_where_the_foreground_point_does() {
    let eye = [10.0, 20.0, 30.0];
    let rot = Rotator::new(1000, -5000, 0);
    let p = [40.0, 5.0, 25.0];
    let (world, fg) = (60.0, 26.0);
    let q = screen_matched(p, eye, rot, world, fg);
    let pf = crate::frame::perspective_reverse_z_infinite(fg, 1.5, 1.0).unwrap();
    let pw = crate::frame::perspective_reverse_z_infinite(world, 1.5, 1.0).unwrap();
    let v = crate::frame::view_matrix(eye, rot).unwrap();
    let ndc = |m: &Mat4, x: [f32; 3]| {
        let c = m.mul(&v).apply([x[0], x[1], x[2], 1.0]);
        [c[0] / c[3], c[1] / c[3], c[3]]
    };
    let (a, b) = (ndc(&pf, p), ndc(&pw, q));
    assert!(close(a, b, 1e-4), "{a:?} {b:?}");
}

#[test]
fn a_hidden_bone_and_its_children_collapse_onto_it() {
    let at = |x: f32| Placement::new([x, 0.0, 0.0], Rotator::default(), 1.0, [1.0; 3]).affine().unwrap();
    let mut model = vec![at(0.0), at(5.0), at(7.0), at(9.0)];
    let parents = vec![None, Some(0), Some(1), Some(0)];
    hide_bones(&mut model, &parents, &[1]);
    assert_eq!(model[0], at(0.0));
    assert_eq!(model[3], at(9.0));
    for m in &model[1..3] {
        assert_eq!(m.rows, [[0.0; 3]; 3]);
        assert_eq!(m.translation, [5.0, 0.0, 0.0]);
    }
}
