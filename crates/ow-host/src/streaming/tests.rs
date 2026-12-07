//! Lane V2-STREAMING tests, on invented values only.

use super::*;
use crate::draw::movers::InstanceSink;
use crate::frame::Affine;

/// A cube of half size `h` around `c`, as eight corners and twelve triangles.
fn cube(c: [f64; 3], h: f64) -> Hull {
    let mut v = Vec::new();
    for i in 0..8 {
        v.push([
            c[0] + if i & 1 == 0 { -h } else { h },
            c[1] + if i & 2 == 0 { -h } else { h },
            c[2] + if i & 4 == 0 { -h } else { h },
        ]);
    }
    let t: Vec<[u32; 3]> = vec![
        [0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1],
        [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3],
    ];
    hull_planes(&v, &t)
}

fn kismet_level(name: &str, scene: u32) -> StreamingLevel {
    StreamingLevel::new(name, scene, Kind::Kismet)
}

fn named(op: &str, n: usize) -> DetMap<String, usize> {
    let mut m = DetMap::new();
    m.insert(op.to_string(), n);
    m
}

#[test]
fn actions_follow_the_stock_flags() {
    let s = LevelState::default();
    assert!(s.apply(Action::Load { make_visible: true }).shown());
    assert!(!s.apply(Action::Load { make_visible: false }).shown());
    assert!(s.apply(Action::Show).shown(), "Make Visible also loads");
    assert!(!LevelState::SHOWN.apply(Action::Hide).shown());
    assert_eq!(LevelState::SHOWN.apply(Action::Unload), LevelState::default());
    assert_eq!(Action::from_input("Make Visible", false), Some(Action::Show));
    assert_eq!(Action::from_input("LOAD", true), Some(Action::Load { make_visible: true }));
    assert_eq!(Action::from_input("Finished", true), None);
}

#[test]
fn hull_planes_contain_the_inside_only() {
    let v = Volume::new("P.TheWorld.PersistentLevel.LevelStreamingVolume_0", Usage::LoadingAndVisibility, vec!["Sub".into()], vec![cube([100.0, 0.0, 0.0], 50.0)]);
    assert!(v.contains([100.0, 10.0, -10.0]));
    assert!(!v.contains([0.0, 0.0, 0.0]));
    // A box element (corners, no triangles) is its bounding box.
    let corners = [[0.0, 0.0, 0.0], [10.0, 20.0, 30.0]];
    let b = Volume::new("x", Usage::Loading, vec![], vec![hull_planes(&corners, &[])]);
    assert!(b.contains([5.0, 5.0, 5.0]));
    assert!(!b.contains([5.0, 25.0, 5.0]));
}

#[test]
fn volumes_load_and_show_by_usage() {
    let vols = vec![
        Volume::new("a", Usage::Loading, vec!["Sub".into()], vec![cube([0.0; 3], 10.0)]),
        Volume::new("b", Usage::LoadingAndVisibility, vec!["Sub".into()], vec![cube([100.0, 0.0, 0.0], 10.0)]),
    ];
    assert_eq!(volume_state(&vols, "sub", [0.0; 3]), Some(LevelState { loaded: true, visible: false }));
    assert_eq!(volume_state(&vols, "Sub", [100.0, 0.0, 0.0]), Some(LevelState::SHOWN));
    assert_eq!(volume_state(&vols, "Sub", [500.0, 0.0, 0.0]), Some(LevelState::default()));
    assert_eq!(volume_state(&vols, "Other", [0.0; 3]), None);
    // A volume that does not read leaves the level to the other rules; a disabled one does not count.
    let mut unread = vols.clone();
    unread[0].unread = Some("an invented reason".into());
    assert_eq!(volume_state(&unread, "Sub", [100.0, 0.0, 0.0]), None);
    let mut disabled = vols;
    disabled[1].disabled = true;
    assert_eq!(volume_state(&disabled, "Sub", [100.0, 0.0, 0.0]), Some(LevelState::default()));
}

#[test]
fn start_rules_in_order() {
    let always = StreamingLevel::new("Px", 1, Kind::AlwaysLoaded);
    assert!(decide_start(&always, &[Action::Hide], None, &[], None).0.shown());

    let distance = StreamingLevel::new("D", 2, Kind::Distance { origin: [0.0; 3], max_distance: 100.0 });
    assert!(decide_start(&distance, &[], None, &[], Some([60.0, 0.0, 0.0])).0.shown());
    assert!(!decide_start(&distance, &[], None, &[], Some([160.0, 0.0, 0.0])).0.shown());

    let k = kismet_level("K", 3);
    // Load-time actions in order.
    let (s, why) = decide_start(&k, &[Action::Show, Action::Hide], None, &[], None);
    assert!(!s.shown() && why.contains("Make Visible, Hide"), "{why}");
    // Named by a visibility op that does not run at load: hidden.
    assert!(!decide_start(&k, &[], Some(&named(VISIBILITY_OP, 2)), &[], None).0.shown());
    // Named by a streaming op only, or by nothing: the stand-in shows it.
    assert!(decide_start(&k, &[], Some(&named("Engine.SeqAct_MultiLevelStreaming", 1)), &[], None).0.shown());
    let (s, why) = decide_start(&k, &[], None, &[], None);
    assert!(s.shown() && why.contains("stand-in"));
    // Volumes win over Kismet.
    let vols = vec![Volume::new("v", Usage::LoadingAndVisibility, vec!["K".into()], vec![cube([0.0; 3], 10.0)])];
    assert!(!decide_start(&k, &[Action::Show], None, &vols, Some([50.0, 0.0, 0.0])).0.shown());
    assert!(decide_start(&k, &[], Some(&named(VISIBILITY_OP, 1)), &vols, Some([0.0; 3])).0.shown());
}

fn streaming_of(levels: Vec<StreamingLevel>, volumes: Vec<Volume>) -> Streaming {
    let mut s = Streaming { levels, volumes, ..Streaming::default() };
    s.dynamic = s.levels.iter().filter(|l| l.dynamic).map(|l| l.scene).collect();
    s
}

#[test]
fn the_streamer_follows_requests_and_volumes() {
    let mut k = kismet_level("K", 1);
    k.dynamic = true;
    k.start = LevelState::default();
    let mut v = kismet_level("V", 2);
    v.dynamic = true;
    v.volume_driven = true;
    v.min_unload_seconds = 2.0;
    v.start = LevelState::SHOWN;
    let mut fixed = kismet_level("F", 3);
    fixed.start = LevelState::SHOWN;
    let vols = vec![Volume::new("vol", Usage::LoadingAndVisibility, vec!["V".into()], vec![cube([0.0; 3], 10.0)])];
    let mut s = Streamer::new(&streaming_of(vec![k, v, fixed], vols));
    assert_eq!(s.stats.dynamic, 2);
    let inside = [0.0; 3];
    let outside = [100.0, 0.0, 0.0];
    assert!(s.update(0.1, inside, &[]).is_empty());
    let mut requests = vec![KismetAction { level: "k".into(), op: VISIBILITY_OP.into(), action: Action::Show }];
    assert_eq!(s.update(0.1, inside, &requests), vec![(1, "K".to_string(), true)]);
    // A request is applied once, and one naming no dynamic level is counted.
    requests.push(KismetAction { level: "F".into(), op: VISIBILITY_OP.into(), action: Action::Hide });
    assert!(s.update(0.1, inside, &requests).is_empty());
    assert_eq!((s.stats.requests, s.stats.requests_unmatched), (2, 1));
    // Leaving the volume hides its level only after the unload delay.
    assert!(s.update(1.0, outside, &requests).is_empty(), "the clock starts when the view leaves");
    assert!(s.update(1.5, outside, &requests).is_empty(), "1.5 s outside");
    assert_eq!(s.update(1.0, outside, &requests), vec![(2, "V".to_string(), false)], "2.5 s outside");
    assert_eq!(s.update(0.1, inside, &requests), vec![(2, "V".to_string(), true)]);
}

struct Record(Vec<(BatchKey, u32, bool)>);

impl InstanceSink for Record {
    fn write(&mut self, key: &BatchKey, index: u32, instance: &Instance) {
        self.0.push((*key, index, instance.world.cols[3][3] != 0.0));
    }
}

#[test]
fn plan_levels_write_drawn_or_zero_instances() {
    let key = BatchKey { mesh: 0, section: 0, material: Some(0), lighting: None, two_sided: false, mirrored: false };
    let mut levels = PlanLevels::default();
    levels.record(3, key, 7, &Instance::new(&Affine::IDENTITY));
    assert_eq!(levels.instances(), 1);
    let mut sink = Record(Vec::new());
    assert_eq!(levels.show(3, false, &mut sink), 1);
    assert_eq!(levels.show(3, true, &mut sink), 1);
    assert_eq!(levels.show(4, true, &mut sink), 0);
    assert_eq!(sink.0, vec![(key, 7, false), (key, 7, true)]);
}

#[test]
fn usage_names_map_to_their_rule() {
    assert!(Usage::from_name("SVB_LoadingAndVisibility").makes_visible());
    assert!(Usage::from_name("SVB_VisibilityBlockingOnLoad").makes_visible());
    assert!(!Usage::from_name("SVB_Loading").makes_visible());
    assert!(!Usage::from_name("SVB_LoadingNotVisible").makes_visible());
    assert_eq!(Usage::from_name("SVB_Invented"), Usage::Other("SVB_Invented".into()));
}
