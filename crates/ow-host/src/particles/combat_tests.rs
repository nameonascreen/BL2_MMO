//! Lane V4-COMBATFX: the event-to-effect mapping and the spawning, on synthetic tables (invented paths and values,
//! rule 9).

use std::collections::BTreeMap;
use std::sync::Arc;

use ow_assets::particles::{Fields, ParticleSystemDef};

use super::*;

fn system(path: &str) -> Arc<ParticleSystemDef> {
    Arc::new(ParticleSystemDef {
        path: path.into(),
        package: 0,
        class: "ParticleSystem".into(),
        fields: Fields::default(),
        emitters: Vec::new(),
        issues: Vec::new(),
    })
}

fn response(particle: Option<&str>, decal: Option<&str>) -> Response {
    Response {
        particle: particle.map(str::to_string),
        decals: decal.map(|d| vec![d.to_string()]).unwrap_or_default(),
        width: 20.0,
        height: 10.0,
        min_scale: 1.0,
        max_scale: 2.0,
        depth: 8.0,
        random_rotation: true,
    }
}

fn table() -> CombatDefs {
    let mut surfaces = BTreeMap::new();
    surfaces.insert(
        "Test.Phys_Stone".to_string(),
        SurfaceResponses {
            responses: vec![
                ("Test.Impact_Other".into(), response(Some("Test.Part_Wrong"), None)),
                ("Test.Impact_Base".into(), response(Some("Test.Part_Stone"), Some("Test.Decal_Stone"))),
            ],
            parent: None,
        },
    );
    surfaces.insert(
        "Test.Phys_Child".to_string(),
        SurfaceResponses { responses: Vec::new(), parent: Some("Test.Phys_Stone".into()) },
    );
    surfaces.insert(
        "Test.Phys_Shield".to_string(),
        SurfaceResponses { responses: vec![("Test.Impact_Base".into(), response(Some("Test.Part_Shield"), None))], parent: None },
    );
    let mut impacts = BTreeMap::new();
    impacts.insert(
        "Test.Impact_Boom".to_string(),
        ImpactDef { chain: vec!["Test.Impact_Boom".into()], fallback: Some(response(None, Some("Test.Decal_Scorch"))) },
    );
    let mut status = BTreeMap::new();
    status.insert(
        Element::Fire,
        StatusRead { definition: "Test.Status_Fire".into(), coordinated: vec!["Test.Coord".into()], particles: vec![], material_parameters: 2, ..Default::default() },
    );
    CombatDefs {
        weapon: Some("Test.WeaponType".into()),
        element: Some(Element::Shock),
        muzzle: vec![
            (Some(Element::Corrosive), Some("Test.Is_Corrosive".into()), "Test.Part_Muzzle_Corrosive".into()),
            (Some(Element::Shock), Some("Test.Is_Shock".into()), "Test.Part_Muzzle_Shock".into()),
            (None, None, "Test.Part_Muzzle_Default".into()),
        ],
        view_offset: [10.0, 0.0, 0.0],
        tracer: Some("Test.Part_Tracer".into()),
        impact: Some(ImpactDef {
            chain: vec!["Test.Impact_Leaf".into(), "Test.Impact_Base".into()],
            fallback: Some(response(Some("Test.Part_Fallback"), None)),
        }),
        impacts,
        surfaces,
        placement_surfaces: vec![None, Some("Test.Phys_Child".into())],
        shield_surface: Some("Test.Phys_Shield".into()),
        explosions: vec![
            (
                Some(Element::Fire),
                "Test.Explosion_Fire".into(),
                vec![
                    Band { min_radius: 0.0, max_radius: 100.0, min_scale: 1.0, max_scale: 1.0, template: Some("Test.Part_Small".into()), impact: Some("Test.Impact_Boom".into()) },
                    Band { min_radius: 101.0, max_radius: 300.0, min_scale: 0.5, max_scale: 1.5, template: Some("Test.Part_Big".into()), impact: None },
                ],
            ),
            (None, "Test.Explosion_Default".into(), vec![Band { min_radius: 0.0, max_radius: 50.0, min_scale: 1.0, max_scale: 1.0, template: Some("Test.Part_Default_Boom".into()), impact: None }]),
        ],
        status,
        ..CombatDefs::default()
    }
}

fn particles(plan: &Plan) -> Vec<(&'static str, String)> {
    plan.spawns
        .iter()
        .filter_map(|s| match s {
            Spawn::Particle { what, template, .. } => Some((*what, template.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn element_names() {
    assert_eq!(Element::from_name("D.WeaponDamage_Is_Incendiary"), Some(Element::Fire));
    assert_eq!(Element::from_name("D.WeaponDamage_Is_Amp"), Some(Element::Slag));
    assert_eq!(Element::from_name("GD_Impact.DamageType.DmgType_Normal"), Some(Element::Normal));
    assert_eq!(Element::from_name("Something"), None);
}

#[test]
fn muzzle_picks_the_weapons_element_then_the_default() {
    let mut t = table();
    assert_eq!(t.muzzle_for(Element::Shock), Some("Test.Part_Muzzle_Shock"));
    assert_eq!(t.muzzle_for(Element::Normal), Some("Test.Part_Muzzle_Default"));
    t.muzzle.pop();
    assert_eq!(t.muzzle_for(Element::Fire), None);
}

#[test]
fn fire_spawns_muzzle_and_tracer_ahead_of_the_eye() {
    let t = table();
    let plan = t.plan(&CombatEvent::Fire { origin: [0.0; 3], direction: [0.0, 2.0, 0.0], end: [0.0, 500.0, 0.0] }, &mut Stream::new(1));
    assert_eq!(particles(&plan), vec![("muzzle", "Test.Part_Muzzle_Shock".into()), ("tracer", "Test.Part_Tracer".into())]);
    let Spawn::Particle { affine, .. } = &plan.spawns[0] else { panic!() };
    // The view offset's 10 uu forward is along the shot (+Y), and the system's X axis is the shot.
    assert!((affine.translation[1] - 10.0).abs() < 1e-4 && affine.translation[0].abs() < 1e-4);
    assert!((affine.rows[0][1] - 1.0).abs() < 1e-6);
    assert!(plan.unresolved.is_empty());
}

/// Lane V2-VIEWMODEL: with a drawn muzzle the flash and tracer start there and face the shot's end.
#[test]
fn fire_from_a_drawn_muzzle_starts_there_and_faces_the_end() {
    let t = table();
    let event = CombatEvent::Fire { origin: [0.0; 3], direction: [0.0, 1.0, 0.0], end: [0.0, 500.0, 0.0] };
    let plan = t.plan_at(&event, &mut Stream::new(1), Some([30.0, 100.0, 0.0]));
    assert_eq!(plan.spawns.len(), 2);
    for s in &plan.spawns {
        let Spawn::Particle { affine, .. } = s else { panic!() };
        assert_eq!(affine.translation, [30.0, 100.0, 0.0]);
        // X runs from the muzzle to the end: (-30, 400, 0) normalised.
        let x = affine.rows[0];
        assert!((x[0] + 30.0 / 401.1234).abs() < 1e-3 && (x[1] - 400.0 / 401.1234).abs() < 1e-3, "{x:?}");
    }
}

#[test]
fn hit_uses_the_surface_chain_then_the_fallback() {
    let t = table();
    let mut rng = Stream::new(7);
    // Placement 1's surface has no responses; its parent's second entry matches the impact's parent.
    let plan = t.plan(&CombatEvent::Hit { point: [1.0, 2.0, 3.0], normal: [0.0, 0.0, 1.0], surface: Surface::Placement(1) }, &mut rng);
    assert_eq!(particles(&plan), vec![("impact", "Test.Part_Stone".into())]);
    let decal = plan.spawns.iter().find_map(|s| match s {
        Spawn::Decal { material, size, frame, .. } => Some((material.clone(), *size, *frame)),
        _ => None,
    });
    let (material, size, frame) = decal.expect("a decal");
    assert_eq!(material, "Test.Decal_Stone");
    assert!(size.width >= 20.0 && size.width <= 40.0 && (size.width / size.height - 2.0).abs() < 1e-4);
    assert!(size.near < 0.0 && size.far > 0.0);
    assert_eq!(frame.normal, [0.0, 0.0, 1.0]);
    // No surface: the fallback, which names no decal.
    let plan = t.plan(&CombatEvent::Hit { point: [0.0; 3], normal: [1.0, 0.0, 0.0], surface: Surface::Placement(0) }, &mut rng);
    assert_eq!(particles(&plan), vec![("impact", "Test.Part_Fallback".into())]);
    assert_eq!(plan.unresolved, vec![("impact decal", "the response names no DecalMaterials".to_string())]);
}

#[test]
fn shield_hit_break_and_status() {
    let t = table();
    let mut rng = Stream::new(3);
    let plan = t.plan(&CombatEvent::ShieldHit { point: [0.0; 3], normal: [1.0, 0.0, 0.0] }, &mut rng);
    assert_eq!(particles(&plan), vec![("shield hit", "Test.Part_Shield".into())]);
    assert!(plan.unresolved.is_empty());
    let plan = t.plan(&CombatEvent::ShieldBroken { at: [0.0; 3] }, &mut rng);
    assert_eq!(plan.unresolved.len(), 1);
    let plan = t.plan(&CombatEvent::StatusApplied { pawn: "p".into(), element: Element::Fire, at: [0.0; 3] }, &mut rng);
    assert!(plan.spawns.is_empty());
    assert!(plan.unresolved[0].1.contains("2 material parameters"));
    let plan = t.plan(&CombatEvent::StatusApplied { pawn: "p".into(), element: Element::Shock, at: [0.0; 3] }, &mut rng);
    assert_eq!(plan.unresolved[0].1, "no status effect read for shock");
}

#[test]
fn explosion_band_by_radius_and_its_impact_decal() {
    let t = table();
    let mut rng = Stream::new(5);
    let ev = |element, radius| CombatEvent::Explosion { at: [0.0; 3], normal: [0.0, 0.0, 1.0], element, radius, surface: Surface::Unknown };
    let plan = t.plan(&ev(Element::Fire, 50.0), &mut rng);
    assert_eq!(particles(&plan), vec![("explosion", "Test.Part_Small".into())]);
    assert!(plan.spawns.iter().any(|s| matches!(s, Spawn::Decal { material, .. } if material == "Test.Decal_Scorch")));
    // Radius 200 is in the second band, half way: scale 1.0.
    let plan = t.plan(&ev(Element::Fire, 200.5), &mut rng);
    let Spawn::Particle { template, affine, .. } = &plan.spawns[0] else { panic!() };
    assert_eq!(template, "Test.Part_Big");
    let len = affine.rows[0].iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((len - 1.0).abs() < 1e-3, "{len}");
    // Past every band: the nearest. An element with no entry: the default explosion.
    assert_eq!(t.band_for(Element::Fire, 9000.0).unwrap().1.template.as_deref(), Some("Test.Part_Big"));
    assert_eq!(t.band_for(Element::Shock, 10.0).unwrap().0, "Test.Explosion_Default");
}

#[test]
fn handle_spawns_counts_and_reuses_finished_slots() {
    let t = table();
    let mut templates = BTreeMap::new();
    for p in ["Test.Part_Muzzle_Shock", "Test.Part_Stone"] {
        templates.insert(p.to_string(), system(p));
    }
    let mut fx = CombatFx::new(t, templates, vec!["Test.Part_Tracer: wrong class".into()]);
    let mut world = ParticleWorld::new(1);
    let mut decals = Decals::default();
    decals.drawable.insert("Test.Decal_Stone".into());
    let fire = CombatEvent::Fire { origin: [0.0; 3], direction: [1.0, 0.0, 0.0], end: [900.0, 0.0, 0.0] };
    fx.handle(&fire, &mut world, Some(&mut decals));
    assert_eq!(world.systems.len(), 1);
    assert_eq!(fx.census.spawned.get("muzzle"), Some(&1));
    assert_eq!(fx.census.unresolved.get(&("tracer", "Test.Part_Tracer: wrong class".to_string())), Some(&1));
    // A system with no emitters is finished at once: the next spawn takes its slot.
    let hit = CombatEvent::Hit { point: [900.0, 0.0, 0.0], normal: [-1.0, 0.0, 0.0], surface: Surface::Material("Test.Phys_Stone".into()) };
    fx.handle(&hit, &mut world, Some(&mut decals));
    assert_eq!(world.systems.len(), 1);
    assert_eq!(world.systems[0].template, "Test.Part_Stone");
    assert_eq!(fx.census.reused, 1);
    assert_eq!(decals.spawned.len(), 1);
    assert_eq!(fx.census.decals.get("impact decal"), Some(&1));
    let lines = fx.census_lines();
    assert!(lines.iter().any(|l| l.contains("slots reused 1")));
}

#[test]
fn capture_spec() {
    let (items, view) = parse_capture_spec("fire, hit,explosion:fire:200,Test.Part_X@start_street").unwrap();
    assert_eq!(items, vec!["fire", "hit", "explosion:fire:200", "Test.Part_X"]);
    assert_eq!(view.as_deref(), Some("start_street"));
    assert!(parse_capture_spec("bogus").is_err());
    assert!(parse_capture_spec("status:nothing").is_err());
    let ev = capture_events(&items, [0.0; 3], [1.0, 0.0, 0.0], [100.0, 0.0, 0.0], [-1.0, 0.0, 0.0], Surface::Unknown, [0.0, 50.0, 0.0]);
    assert_eq!(ev.len(), 4);
    // The shooter 50 uu above the eye, aimed down at the hit.
    assert!(matches!(&ev[0], CombatEvent::Fire { origin, direction, .. } if origin[2] == 50.0 && direction[2] < 0.0));
    assert!(matches!(&ev[2], CombatEvent::Explosion { radius, element: Element::Fire, .. } if *radius == 200.0));
    assert!(matches!(&ev[3], CombatEvent::System { path, .. } if path == "Test.Part_X"));
}
