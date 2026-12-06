//! Owner: lane V2-PAWNS (BL2_MMO fork, visual parity plan). The pawns a map's levels place, read from the packages
//! without running the world: for `--capture`, which draws a scene and never ticks a world (loading the world as
//! well would hold a second store and object space, and the play mode already reaches this machine's memory limit
//! on Sanctuary).
//!
//! AI-assisted (Claude Code).
//!
//! **Which actors.** Every export of each scene level ([`crate::scene::Scene::levels`], the persistent level and the
//! levels it streams) whose path in its file is `TheWorld.PersistentLevel.<name>` (an actor of the level, not a
//! template or a component) and whose class derives from `Engine.Pawn` ([`crate::world::PAWN_CLASS`]), in level then
//! export order. That is the selection `crate::world` makes from the world's actor list at load (lane H-WORLD), so
//! the two agree on Sanctuary's placed pawns as long as nothing has ticked: the world's pawns at load are its placed
//! actors. Pawns the game spawns later (population points, Kismet, missions) are not here, nor in the world's list
//! at load.
//!
//! **Transform.** The export's `Location` and `Rotation`, through the store (class defaults applied), and the object
//! path of its archetype, as `crate::world` reads them.

use ow_core::units::Rotator;
use ow_core::{DetMap, ObjectPath};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;

/// One placed pawn, as the packages place it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPawn {
    /// `<level file>.<path in the file>`, the form `crate::world::PawnActor::path` takes.
    pub path: String,
    pub class: String,
    pub archetype: Option<String>,
    pub location: [f32; 3],
    pub rotation: Rotator,
}

const LEVEL_PREFIX: &str = "TheWorld.PersistentLevel.";

/// The placed pawns of `scene`'s levels, and those whose transform could not be read (path and reason).
pub fn placed_pawns(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    scene: &crate::scene::Scene,
) -> (Vec<PlacedPawn>, Vec<String>) {
    let mut out = Vec::new();
    let mut refused = Vec::new();
    let Ok(pawn_class) = defs.class_id(space, crate::world::PAWN_CLASS) else {
        refused.push(format!("{} has no layout", crate::world::PAWN_CLASS));
        return (out, refused);
    };
    let mut is_pawn: DetMap<String, bool> = DetMap::new();
    for level in &scene.levels {
        // The candidates first (the package borrow ends before the store loads anything).
        let candidates: Vec<(String, String, Option<String>)> = {
            let pkg = defs.packages().get(level.package);
            (1..=i32::try_from(pkg.exports.len()).unwrap_or(0))
                .filter_map(|i| {
                    let path = pkg.path_of(i).ok()?;
                    let rest = path.strip_prefix(LEVEL_PREFIX)?;
                    if rest.contains('.') {
                        return None;
                    }
                    let entry = pkg.object(i).ok()?;
                    let class = match entry.class {
                        c if c < 0 => pkg.path_of(c).ok()?,
                        c if c > 0 => format!("{}.{}", pkg.name, pkg.path_of(c).ok()?),
                        _ => return None,
                    };
                    let archetype = (entry.archetype != 0).then(|| pkg.path_of(entry.archetype).ok()).flatten();
                    Some((format!("{}.{path}", pkg.name), class, archetype))
                })
                .collect()
        };
        for (path, class, archetype) in candidates {
            let pawn = match is_pawn.get(&class) {
                Some(&b) => b,
                None => {
                    let b = defs.class_id(space, &class).is_ok_and(|c| space.classes.is_child_of(c, pawn_class));
                    is_pawn.insert(class.clone(), b);
                    b
                }
            };
            if !pawn {
                continue;
            }
            let read = (|| -> Result<([f32; 3], Rotator), String> {
                let object = ObjectPath::parse(&path).map_err(|_| "not an object path".to_string())?;
                let o = defs
                    .find(space, &object)
                    .map_err(|e| e.to_string())?
                    .ok_or("the store does not hold it")?;
                defs.ensure_loaded(space, o).map_err(|e| e.to_string())?;
                Ok((
                    crate::scene::read_vector(space, o, "Location")?,
                    crate::scene::read_rotator(space, o, "Rotation")?,
                ))
            })();
            match read {
                Ok((location, rotation)) => out.push(PlacedPawn { path, class, archetype, location, rotation }),
                Err(e) => refused.push(format!("{path}: {e}")),
            }
        }
    }
    (out, refused)
}
