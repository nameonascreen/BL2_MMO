//! Lane R12-POPULATION: drawing the spawned interactive objects (module notes in [`crate::population`]).
//!
//! Each skeletal mesh component the spawn built is drawn through the pawn layer, from the component template it was
//! made from (read through the drawer's own store: `crate::anim::pawns::read_component`, as lane R11-SKELPROPS reads
//! a placed actor's component), at the object's own `Location`, `Rotation`, `DrawScale` and `DrawScale3D`. The
//! template's own `Translation`, `Rotation` and scales compose under it (`frame::component_to_world`); that a body
//! composition attachment sits at its template's relative pose is UNVERIFIED. Static mesh components (lane R13-LOOT)
//! become scene placements (`Scene::add_spawned_static`) drawn as placed static meshes are, at the object's pose with
//! the component's own pose under it. A hidden object is not drawn (counted).

use ow_core::units::Rotator;
use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;

use super::PopulatedObject;
use crate::anim::pawns::{self, Pawn};
use crate::frame::Placement;
use crate::scene::Scene;

fn bump(map: &mut DetMap<String, usize>, key: impl Into<String>) {
    *map.entry(key.into()).or_insert(0) += 1;
}

/// The most spawned objects drawn (a host limit for memory: each is a loaded skeletal look; a map like Southern Shelf
/// spawns about 300); the nearest to `OW_SPAWN_AT`, when set, are drawn first. `OW_POPULATION_DRAW_MAX` overrides it.
pub const DRAW_MAX_DEFAULT: usize = 160;

/// Loads each object's skeletal components as pawn-layer entries; the report lines (counts, then each refusal).
pub fn load(defs: &mut DefStore, space: &mut ObjectSpace, scene: &mut Scene, objects: &[PopulatedObject]) -> (Vec<Pawn>, Vec<String>) {
    let mut out = Vec::new();
    let mut counts: DetMap<String, usize> = DetMap::new();
    let mut refusals = Vec::new();
    let cap = std::env::var("OW_POPULATION_DRAW_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(DRAW_MAX_DEFAULT);
    let anchor: Option<[f32; 3]> = std::env::var(super::world::SPAWN_AT_ENV).ok().and_then(|v| {
        let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (p.len() == 3).then(|| [p[0], p[1], p[2]])
    });
    let mut order: Vec<&PopulatedObject> = objects.iter().collect();
    if let Some(a) = anchor {
        let d = |o: &PopulatedObject| (0..3).map(|i| (o.location[i] - a[i]).powi(2)).sum::<f32>();
        order.sort_by(|x, y| d(x).total_cmp(&d(y)));
    }
    let next_static = &mut 0usize; // Lane R13-LOOT
    for (n, o) in order.into_iter().enumerate() {
        bump(&mut counts, format!("spawned {}", o.kind));
        if n >= cap {
            bump(&mut counts, "not drawn: past the host's draw cap (OW_POPULATION_DRAW_MAX)");
            continue;
        }
        if o.hidden {
            bump(&mut counts, "not drawn: hidden (bHidden)");
            continue;
        }
        // Lane R13-LOOT: each static mesh component becomes a scene placement at the object's pose with the
        // component's own pose under it (`Pose::Attached`, as a placed actor's component), its mesh and materials read
        // as a placed component's are. Keys under `SPAWNED_LEVEL`, numbered in order.
        for (k, st) in o.statics.iter().enumerate() {
            if st.hidden {
                bump(&mut counts, "static mesh component not drawn: HiddenGame");
                continue;
            }
            let pose = ow_assets::scene::Pose::Attached {
                actor: ow_assets::scene::ActorPose {
                    location: o.location,
                    rotation: Rotator::new(o.rotation[0], o.rotation[1], o.rotation[2]),
                    draw_scale: o.draw_scale,
                    draw_scale3d: o.draw_scale3d,
                },
                component: ow_assets::scene::ComponentPose {
                    translation: st.translation,
                    rotation: Rotator::new(st.rotation[0], st.rotation[1], st.rotation[2]),
                    scale: st.scale,
                    scale3d: st.scale3d,
                },
            };
            let key = ow_assets::scene::ExportKey { level: ow_assets::scene::SPAWNED_LEVEL, export: i32::try_from(*next_static).unwrap_or(i32::MAX) };
            *next_static += 1;
            let label = format!("{}.StaticMeshComponent#{k}", o.path);
            match scene.add_spawned_static(defs, space, key, &label, &o.class, &st.mesh, pose, &st.materials) {
                Ok(_) => bump(&mut counts, "static mesh component drawn (scene placement)"),
                Err(e) => {
                    bump(&mut counts, "static mesh component not drawn: its mesh or materials did not read");
                    refusals.push(format!("population static not drawn {label} ({}): {e}", st.mesh));
                }
            }
        }
        if o.skeletal.is_empty() {
            bump(&mut counts, "not drawn: the spawn built no skeletal mesh component");
            continue;
        }
        let placement = Placement::new(o.location, Rotator::new(o.rotation[0], o.rotation[1], o.rotation[2]), o.draw_scale, o.draw_scale3d);
        let mut drew = false;
        for (k, template) in o.skeletal.iter().enumerate() {
            let label = if k == 0 { o.path.clone() } else { format!("{}#{k}", o.path) };
            let result = (|| -> Result<Pawn, String> {
                let p = ObjectPath::parse(template).map_err(|_| format!("{template} is not an object path"))?;
                let t = defs.find(space, &p).map_err(|e| e.to_string())?.ok_or_else(|| format!("the drawer's store does not hold {template}"))?;
                defs.ensure_loaded(space, t).map_err(|e| e.to_string())?;
                let def = pawns::read_component(defs, space, &label, t, t)?;
                pawns::load_component(defs, space, scene, &label, def, placement)
            })();
            match result {
                Ok(pawn) => {
                    drew = true;
                    out.push(pawn);
                }
                Err(e) => {
                    bump(&mut counts, format!("component not drawn: {}", e.split(": ").next().unwrap_or(&e)));
                    refusals.push(format!("population object not drawn {label} ({template}): {e}"));
                }
            }
        }
        if drew {
            bump(&mut counts, format!("drawn {}", o.kind));
        }
    }
    let mut lines: Vec<String> = counts.iter().map(|(k, n)| format!("population draw {k}: {n}")).collect();
    lines.extend(refusals);
    lines.extend(objects.iter().map(|o| {
        format!(
            "population object {} ({}, {}): {} at ({:.0}, {:.0}, {:.0}) yaw {}, {} skeletal, {} static",
            o.path,
            o.kind,
            o.class.rsplit('.').next().unwrap_or(""),
            o.definition,
            o.location[0],
            o.location[1],
            o.location[2],
            o.rotation[1],
            o.skeletal.len(),
            o.statics.len()
        )
    }));
    (out, lines)
}
