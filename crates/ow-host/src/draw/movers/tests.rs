//! Owner: lane V2-MOVERS. Tests of the start visibility and the mover animator on invented placements and poses
//! (AGENTS.md rule 9): every path, level name and number is made up.

use super::*;
use crate::draw::DrawPlan;
use crate::scene::{HiddenFlags, MeshStatus, SceneAssets, SceneLevel, SceneMesh};
use ow_assets::mesh::{MeshAsset, MeshLod, MeshSection, MeshVertex};

fn actor(location: [f32; 3], yaw: i32) -> ActorPose {
    ActorPose { location, rotation: Rotator::new(0, yaw, 0), draw_scale: 1.0, draw_scale3d: [1.0; 3] }
}

fn component() -> ComponentPose {
    ComponentPose { translation: [10.0, 0.0, 0.0], rotation: Rotator::default(), scale: 1.0, scale3d: [1.0; 3] }
}

fn placed(owner: &str, actor_name: &str, at: [f32; 3], owner_hidden: bool) -> Placement {
    Placement {
        path: format!("TheWorld.PersistentLevel.{actor_name}.StaticMeshComponent_0"),
        owner_class: owner.into(),
        mesh: "Meshes.Box".into(),
        pose: Pose::Attached { actor: actor(at, 0), component: component() },
        hidden: HiddenFlags { hidden_game: false, owner_hidden },
        materials: vec![],
    }
}

fn tri() -> SceneMesh {
    let mut lod = MeshLod::default();
    for p in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]] {
        let mut v = MeshVertex::default();
        v.position = p;
        v.normal = [0.0, 0.0, 1.0];
        v.uvs = vec![[0.0, 0.0]];
        lod.vertices.push(v);
    }
    lod.indices = vec![0, 1, 2];
    let mut s = MeshSection::default();
    s.face_count = 1;
    s.max_vertex = 2;
    lod.sections.push(s);
    let mut asset = MeshAsset::default();
    asset.lods.push(lod);
    SceneMesh { holder: None, status: MeshStatus::Decoded(asset), section_materials: vec![None] }
}

/// Two levels, `Test_P` (0) and `Test_Set` (1): a static mesh, a door, a hidden lift in level 0; a set piece in
/// level 1.
fn scene() -> Scene {
    let mut scene = Scene::empty("Test_P", SceneAssets::new("."));
    scene.levels.push(SceneLevel { name: "Test_P".into(), package: 0 });
    scene.levels.push(SceneLevel { name: "Test_Set".into(), package: 1 });
    scene.meshes.insert("Meshes.Box".into(), tri());
    let rows = [
        (0, placed("Engine.StaticMeshActor", "StaticMeshActor_1", [0.0; 3], false)),
        (0, placed("Engine.InterpActor", "InterpActor_2", [100.0, 0.0, 0.0], false)),
        (0, placed("Engine.InterpActor", "InterpActor_3", [200.0, 0.0, 0.0], true)),
        (1, placed("Engine.InterpActor", "InterpActor_4", [300.0, 0.0, 0.0], false)),
    ];
    for (i, (level, p)) in rows.into_iter().enumerate() {
        scene.placements.insert(ExportKey { level, export: i as i32 + 1 }, p);
    }
    scene
}

#[test]
fn a_level_is_hidden_unless_its_last_load_action_makes_it_visible() {
    assert!(level_hidden_at_start(&[]));
    assert!(!level_hidden_at_start(&["Make Visible".into()]));
    assert!(level_hidden_at_start(&["Make Visible".into(), "Hide".into()]));
    assert!(!level_hidden_at_start(&["Hide".into(), "make visible".into()]));
}

#[test]
fn toggles_apply_in_order_over_the_serialized_flag() {
    assert!(apply_toggles(false, &["Hide".into()]));
    assert!(!apply_toggles(true, &["UnHide".into()]));
    assert!(apply_toggles(true, &["Toggle".into(), "Toggle".into()]));
    assert!(!apply_toggles(false, &["Hide".into(), "Toggle".into()]));
    assert!(apply_toggles(true, &["Unknown".into()]));
}

#[test]
fn an_affine_times_its_inverse_is_the_identity() {
    let a = crate::frame::Placement::new([12.0, -40.0, 7.5], Rotator::new(1000, 20000, -3000), 2.0, [1.0, 0.5, 3.0])
        .affine()
        .unwrap();
    let i = a.then(&inverse(&a).unwrap());
    for r in 0..3 {
        for c in 0..3 {
            let want = if r == c { 1.0 } else { 0.0 };
            assert!((i.rows[r][c] - want).abs() < 1e-9, "{:?}", i.rows);
        }
        assert!(i.translation[r].abs() < 1e-9);
    }
    assert!(inverse(&Affine { rows: [[0.0; 3]; 3], translation: [0.0; 3] }).is_none());
}

#[test]
fn the_start_state_follows_level_toggles_and_flags() {
    let scene = scene();
    let mut start = StartVisibility::default();
    start.hidden_levels.insert(1, "an invented reason".into());
    start.toggled.insert((0, "TheWorld.PersistentLevel.InterpActor_2".into()), vec!["Hide".into()]);
    let keys: Vec<_> = scene.placements.keys().copied().collect();
    let p = |i: usize| scene.placements.get(&keys[i]).unwrap();
    let still = Visibility::new(start.clone(), false);
    assert_eq!(still.state(&keys[0], p(0)), StartState::Drawn);
    assert_eq!(still.state(&keys[1], p(1)), StartState::Hidden(HiddenBy::ToggledAtLoad));
    assert_eq!(still.state(&keys[2], p(2)), StartState::Hidden(HiddenBy::OwnerFlag));
    assert_eq!(still.state(&keys[3], p(3)), StartState::Hidden(HiddenBy::Level));
    let play = Visibility::new(start, true);
    assert_eq!(play.state(&keys[2], p(2)), StartState::HiddenMover(HiddenBy::OwnerFlag));
    // A level stays hidden in play: the world does not show levels.
    assert_eq!(play.state(&keys[3], p(3)), StartState::Hidden(HiddenBy::Level));
    // Without the lane's options, the serialized flags alone.
    assert_eq!(start_state(None, &keys[2], p(2)), StartState::Hidden(HiddenBy::OwnerFlag));
    assert_eq!(start_state(None, &keys[3], p(3)), StartState::Drawn);
}

#[test]
fn the_plan_records_movers_and_uploads_a_hidden_one_as_a_zero_matrix() {
    let scene = scene();
    let mut start = StartVisibility::default();
    start.hidden_levels.insert(1, "an invented reason".into());
    let plan = DrawPlan::build_visible(&scene, None, None, Some(&Visibility::new(start.clone(), true)));
    assert_eq!(plan.stats.placements, 4);
    assert_eq!(plan.stats.hidden, 2);
    assert_eq!(plan.stats.drawn, 2);
    assert_eq!(plan.movers.entries.len(), 2, "the door and the hidden lift");
    assert_eq!(plan.movers.hidden_movers, 1);
    assert_eq!(plan.movers.hidden.get(&HiddenBy::Level), Some(&1));
    let lift = &plan.movers.entries[1];
    assert_eq!(lift.actor, "Test_P.TheWorld.PersistentLevel.InterpActor_3");
    let (key, index) = lift.slots[0];
    let batch = plan.batches.iter().find(|b| b.key == key).unwrap();
    assert_eq!(batch.instances[index as usize].world, zero_instance().world);
    assert_eq!(batch.instances.len(), 3, "static mesh, door, lift share one batch");
    // A still plan (captures) leaves the hidden lift out.
    let still = DrawPlan::build_visible(&scene, None, None, Some(&Visibility::new(start, false)));
    assert!(still.movers.entries.is_empty());
    assert_eq!(still.batches[0].instances.len(), 2);
}

#[derive(Default)]
struct Sink(Vec<(BatchKey, u32, Instance)>);

impl InstanceSink for Sink {
    fn write(&mut self, key: &BatchKey, index: u32, instance: &Instance) {
        self.0.push((*key, index, *instance));
    }
}

#[test]
fn the_animator_writes_only_what_the_world_changed() {
    let scene = scene();
    let plan = DrawPlan::build_visible(&scene, None, None, Some(&Visibility::new(StartVisibility::default(), true)));
    let mut animator = MoverAnimator::new(&plan.movers);
    let door = "Test_P.TheWorld.PersistentLevel.InterpActor_2";
    let lift = "Test_P.TheWorld.PersistentLevel.InterpActor_3";
    let set = "Test_Set.TheWorld.PersistentLevel.InterpActor_4";
    let mut lift_hidden = MoverActor::new(lift, [200.0, 0.0, 0.0], Rotator::default());
    lift_hidden.hidden = true;
    // As placed: nothing written.
    let still = vec![MoverActor::new(door, [100.0, 0.0, 0.0], Rotator::default()), lift_hidden.clone()];
    let mut sink = Sink::default();
    animator.hear(&still);
    animator.apply(&mut sink);
    assert!(sink.0.is_empty());
    // The door slides 50 uu and the lift is shown.
    let moved = vec![MoverActor::new(door, [150.0, 0.0, 0.0], Rotator::default()), MoverActor::new(lift, [200.0, 0.0, 0.0], Rotator::default())];
    animator.hear(&moved);
    animator.apply(&mut sink);
    assert_eq!(sink.0.len(), 2);
    let door_world = sink.0[0].2.world;
    assert_eq!(door_world.cols[3][0], 160.0, "component offset 10 under the actor at 150");
    assert_ne!(sink.0[1].2.world, zero_instance().world);
    // Again the same: nothing new.
    animator.hear(&moved);
    animator.apply(&mut sink);
    assert_eq!(sink.0.len(), 2);
    assert_eq!(animator.stats.moved, 1);
    assert_eq!(animator.stats.visibility_changed, 1);
    assert_eq!(animator.stats.matched, 2, "the set piece's actor ({set}) is not in the world's list");
}

/// Lane V2-STREAMING: a dynamic level hidden at start is uploaded hidden, and shown by its level.
#[test]
fn a_streamed_level_hidden_at_start_is_uploaded_and_shown_by_its_level() {
    let scene = scene();
    let mut start = StartVisibility::default();
    start.hidden_levels.insert(1, "an invented reason".into());
    let mut level = crate::streaming::StreamingLevel::new("Test_Set", 1, crate::streaming::Kind::Kismet);
    level.dynamic = true;
    start.streaming.levels.push(level);
    start.streaming.dynamic.insert(1);
    let plan = DrawPlan::build_visible(&scene, None, None, Some(&Visibility::new(start, true)));
    let set = plan.movers.entries.iter().find(|e| e.level == "Test_Set").expect("the set piece is kept");
    assert!(set.hidden_at_start && !set.owner_hidden_at_start);
    assert!(plan.movers.levels.hidden_at_start.contains("test_set"));
    let mut animator = MoverAnimator::new(&plan.movers);
    let mut sink = Sink::default();
    animator.hear(&[]);
    animator.apply(&mut sink);
    assert!(sink.0.is_empty(), "still hidden while its level is");
    animator.set_level_hidden("Test_Set", false);
    animator.apply(&mut sink);
    assert_eq!(sink.0.len(), 1);
    assert_ne!(sink.0[0].2.world, zero_instance().world);
    animator.set_level_hidden("Test_Set", true);
    animator.apply(&mut sink);
    assert_eq!(sink.0[1].2.world, zero_instance().world);
}

#[test]
fn an_actor_follows_its_moving_base() {
    let base_start = actor([0.0, 0.0, 0.0], 0);
    let entry = MoverEntry {
        actor: "L.Child".into(),
        start: actor([100.0, 0.0, 0.0], 0),
        component: component(),
        hidden_at_start: false,
        level: "L".into(),
        owner_hidden_at_start: false,
        mirrored: false,
        slots: vec![],
    };
    let mut child = MoverActor::new("L.Child", [100.0, 0.0, 0.0], Rotator::default());
    child.base = Some("L.Base".into());
    // The base turns a quarter turn about Z at the origin.
    let base = MoverActor::new("L.Base", [0.0, 0.0, 0.0], Rotator::new(0, 16384, 0));
    let actors: DetMap<&str, &MoverActor> = [("L.Child", &child), ("L.Base", &base)].into_iter().collect();
    let starts: DetMap<String, ActorPose> = [("L.Base".to_string(), base_start)].into_iter().collect();
    let (hidden, affine) = entry_pose(&entry, &actors, &starts).unwrap();
    assert!(!hidden);
    let t = affine.unwrap().translation;
    // The child's mesh origin (110, 0, 0) turned a quarter turn: (0, 110, 0).
    assert!(t[0].abs() < 1e-3 && (t[1] - 110.0).abs() < 1e-3, "{t:?}");
}
