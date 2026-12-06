//! Owner: BL2_MMO fork. A counted placement fallback for pawn spawns in `ParityMode::Off`. AI-assisted (Claude Code,
//! BL2_MMO fork). **A stand-in, UNVERIFIED in game.**
//!
//! **Why.** A pawn's spawn meets collision rules this port cannot answer yet: the spot search needs a level collision
//! service (BSP only) and an actor walk whose rule for placed static-mesh primitives is not read, and the post-spawn
//! encroachment check and base search are refusals too (NATIVE_SPAWN_PLACEMENT.md, NATIVE_ENCROACHMENT_CHECK.md). So
//! no pawn could be spawned in a loaded map, the script player's among them.
//!
//! **The fallback**, only when a host installs [`SpawnFallbacks`] (the fork's ow-host does; upstream's tests and CLI
//! do not, so their behaviour is unchanged), and only for a class that is `Engine.Pawn` or `Engine.Inventory` (an item
//! handed to a pawn rides on it and blocks nothing) or `WillowGame.InteractionProxy` (the use-trigger a pawn spawns at
//! its own location; it blocks nothing) or `WillowGame.PlayerStandIn` (the front end's character on display in the menu
//! level, placed by script at its stand-in point; nothing plays against it) or `WillowGame.WillowPickup` (an item on the
//! ground, placed by its spawner at the spot the spawner names; it blocks no one and is picked up by use; decision
//! 2026-12-05-63) or `WillowGame.WillowInteractiveObject` (a chest, switch or machine a spawner or body composition makes at
//! a designer-placed spot; decision 2026-12-05-70) or a child of one: where one of the
//! four steps below would refuse for collision (a `NotYet`), the spawn goes on as if the step found nothing to do, and
//! the step is counted by name and class:
//! 1. the spot search: the actor is placed at the requested location (for the player, a designer-placed start);
//! 2. the base precheck before the actor is made;
//! 3. the encroachment check after `PreBeginPlay`;
//! 4. the base search after the begin-play events (the pawn keeps no `Base`);
//! 5. `Actor.SetPhysics`' base search into a walking-type mode (no floor found: the base is left as it is).
//!
//! Any other error of those steps, and every step for any other class, is unchanged.

use ow_core::DetMap;
use ow_object::ids::ClassId;
use ow_vm::api::Vm;
use ow_vm::error::VmError;

/// The fallbacks taken, by step and class (a VM service; its presence turns the fallback on).
#[derive(Debug, Default)]
pub struct SpawnFallbacks(pub DetMap<String, usize>);

impl SpawnFallbacks {
    pub fn lines(&self) -> Vec<String> {
        self.0.iter().map(|(k, n)| format!("spawn collision fallback {k} x{n}")).collect()
    }
}

/// Whether the fallback applies to a spawn of `class` (module notes).
pub fn applies(vm: &Vm, class: ClassId) -> bool {
    vm.parity == ow_core::ParityMode::Off
        && vm.service::<SpawnFallbacks>().is_some()
        && ["Engine.Pawn", "Engine.Inventory", "WillowGame.InteractionProxy", "WillowGame.PlayerStandIn", "WillowGame.WillowPickup", "WillowGame.WillowInteractiveObject"]
            .iter()
            .any(|path| vm.space.classes.by_path(path).is_some_and(|p| vm.space.classes.is_child_of(class, p)))
}

/// [`take`] for a step after the actor was made (the encroachment check, the base search), which also applies to an
/// actor that blocks nothing and moves through nothing: `bBlockActors` and `bCollideWorld` both clear (BL2_MMO fork,
/// decision 2026-12-05-58: the touch-only actors a body composition spawns from templates, such as damage areas; like
/// the interaction proxy above, it blocks nothing, so no encroachment or base can come of it). UNVERIFIED.
pub fn take_for(vm: &Vm, actor: ow_object::ids::ObjRef, step: &str, e: VmError) -> Result<(), VmError> {
    let class = vm.space.heap.get(actor)?.class;
    let off = vm.parity == ow_core::ParityMode::Off && vm.service::<SpawnFallbacks>().is_some();
    let flag = |n: &str| crate::actors::flag(&vm.space, actor, n).unwrap_or(true);
    if off && !applies(vm, class) && matches!(e, VmError::NotYet(_)) && !flag("bBlockActors") && !flag("bCollideWorld") {
        let path = vm.space.classes.get_layout(class).map(|l| l.path().to_string()).unwrap_or_default();
        if let Some(s) = vm.service::<SpawnFallbacks>()
            && let Ok(mut s) = s.try_borrow_mut()
        {
            *s.0.entry(format!("{step} on {path} (blocks nothing)")).or_default() += 1;
        }
        return Ok(());
    }
    take(vm, class, step, e)
}

/// Takes the fallback for `step` when it applies and `e` is a `NotYet`; otherwise `e` back.
pub fn take(vm: &Vm, class: ClassId, step: &str, e: VmError) -> Result<(), VmError> {
    if !applies(vm, class) || !matches!(e, VmError::NotYet(_)) {
        return Err(e);
    }
    let path = vm.space.classes.get_layout(class).map(|l| l.path().to_string()).unwrap_or_default();
    if let Some(s) = vm.service::<SpawnFallbacks>() {
        if let Ok(mut s) = s.try_borrow_mut() {
            *s.0.entry(format!("{step} on {path}")).or_default() += 1;
        }
    }
    Ok(())
}

/// The body class each pawn's composition was built from (the fork's `InitializePawnMeshes` repeat rule; installed with
/// [`SpawnFallbacks`] by the host).
#[derive(Debug, Default)]
pub struct BuiltBodies(pub ow_core::DetMap<ow_object::ids::ObjRef, ow_object::ids::ObjRef>);
