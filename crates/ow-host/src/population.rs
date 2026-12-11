//! Owner: lane R12-POPULATION (BL2_MMO fork, AI-assisted, Claude Code). The world's population: the chests, vending
//! machines, ammo boxes and enemies a level does not place but spawns at its population opportunities
//! (`PopulationOpportunityPoint` and its Willow subclass, `PopulationOpportunityDen`). Before this lane the fork spawned
//! none of them, so Sanctuary had no vending machine and no loot chest (lane R8-UPINV's finding).
//! Decision: `docs/decisions/2026-12/2026-12-11-01-the-world-s-population-spawns-at-its-opportunities.md`.
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine, there is no Ghidra here and the
//! maintainer's PC is not reachable: nothing below was read from the running game or from native code in this lane.
//! The script was read with `research/script_disasm.py` (raw listings under ignored `local/analysis/r12-population/`,
//! none reproduced), the den's native rules from the existing own-words note `NATIVE_BEHAVIOR_POPULATION.md`
//! (sections E2 to E4), and the data from the installed packages. **Every rule here is UNVERIFIED in the running game.**
//!
//! ## What the game's script does (own words, from the disassembly)
//! - `PopulationFactoryInteractiveObject.CreatePopulationActor`: asks the factory's object definition (the native
//!   `GetObjectDefinition`), creates the object (`CreateInteractiveObject`) at the spawn location (`GetSpawnLocation`:
//!   the location as given, or, with `bSpawnObjectOnGround`, a trace 300 uu down from it, raised by the skeletal mesh's
//!   box), adds the factory's `EnabledBehaviorSets` to the object, copies a Willow point's `MissionObjectiveBit` and
//!   runs the object's `InitializeFromDefinition(definition, false)`.
//! - `CreateInteractiveObject`: the master's `SpawnPopulationControlledActor` with the definition's
//!   `InteractiveObjectClass`, the location and rotation; then the factory's attribute starting values, the game stage
//!   and awesome level, and with an object balance definition: its grade (`SelectGradeIndex`), the experience level
//!   from that grade's modifier (else the balance's default), `InitializeBalanceDefinitionState`, and the balance's
//!   `SetupInteractiveObjectLoot` (native).
//! - The vending machine factory does the same with a `WillowVendingMachine` and, after the definition, copies its
//!   shop type, commerce markups, loot configuration names, featured item values and the game info's last shop reset
//!   time onto the machine, then `GenerateInventory`. The Black Market factory sets its market definition and shop type 3.
//! - `PopulationFactoryBalancedAIPawn.CreatePopulationActor` is `SpawnAIPawn`: the balance's pawn archetype (the native
//!   `GetPawnArchetype`), the location raised by the archetype's cylinder half height, the master's spawn with the
//!   archetype's class and the archetype as template, `PlayerMaster` set when the context is a player, then
//!   `SetupBalancedPopulationActor` (game stage, levels, the balance's state, item pools, flags, initial destination).
//! - `PopulationOpportunityDen.PostBeginPlay` only copies `MaxActiveActorsIsNormal` into its spawn data; the den's and
//!   the point's spawning (`DoSpawning`) and the master's tick are native.
//!
//! ## What this module runs
//! The opportunities' spawning and the master are native, so the driver is the host's ([`world`]); the factories'
//! own script runs in the VM, and the natives it stops at are bound in [`natives`] (each a stand-in, UNVERIFIED,
//! counted in the report). Where a rule comes from:
//! - **Dens** follow `NATIVE_BEHAVIOR_POPULATION.md` E3: one spawn per den per master tick, only while the den is
//!   enabled, a player pawn is within `SpawnRadius` horizontally and `DenHeight` vertically, the time is past
//!   `NextSpawnTime`, fewer than `MaxActiveActors` are alive and `MaxTotalActors` (0 is unlimited) is not reached;
//!   `NextSpawnTime` is armed by `RespawnDelay` after a spawn. The candidate weights are E3's (the entry's probability,
//!   times the factory's game-stage probability, 1.0 for a balanced AI pawn factory). The candidate pick and the spawn
//!   point pick were not read (E3, "Open"): the host draws a candidate from the weights with its own seeded stream
//!   and takes the den's spawn points in turn (host choices).
//! - **Points** (`PopulationOpportunityPoint.DoSpawning`, no note): the host spawns one actor per enabled point when
//!   the world starts, at the point's own location and rotation, from the candidate with the highest weight (first
//!   on a tie). A stand-in.
//! - **Game stage**: the opportunity's region (`GameStageRegion`) asked through the world's own
//!   `RegionDefinition.GetRegionGameStage` (the fork's binding, `crate::world::region_stage`), clamped to the
//!   opportunity's `MinimumGameStageForRegion`..`MaximumGameStageForRegion` where those are set; else the minimum.
//!   (`GetOpportunityGameStage` is native and not read; a stand-in.)
//! - **Enemies**: what the population spawn gives a pawn and the world's spawn does not, past the factory's script,
//!   is lane R7-ENEMY's `ow_combat::hit::settle_possessed` (as for the test enemy, decision 2026-12-09-07). They stand
//!   idle: no AI think loop is ported.
//!
//! **Drawing** ([`draw`]): a spawned interactive object's skeletal mesh components (the body composition its
//! definition builds) are drawn through the pawn layer, as lane R11-SKELPROPS draws placed skeletal actors; spawned
//! pawns are drawn through the pawn layer by their archetype, as R7-ENEMY's test enemy is: the world's load summary
//! lists each planned den spawn under a fixed label with its archetype, far below the map, and the world places it
//! once it spawns.

pub mod draw;
pub mod loot; // Lane R13-LOOT
pub mod natives;
pub mod vending; // Lane R14-LOOT
pub mod world;

use std::sync::Mutex;

use ow_object::ids::ObjRef;

/// The label prefix of a spawned population actor (a host label: a spawned actor has no name).
pub const LABEL_PREFIX: &str = "OW_POPULATION";

/// Spawned population actors and their labels (for `crate::world::damage::actor_path`).
static LABELS: Mutex<Vec<(ObjRef, String)>> = Mutex::new(Vec::new());

/// The host label of population actor `o`, if the population spawned it.
pub fn label(o: ObjRef) -> Option<String> {
    LABELS.lock().ok()?.iter().find(|(r, _)| *r == o).map(|(_, l)| l.clone())
}

/// Names `o` by `label` from now on.
pub fn set_label(o: ObjRef, label: String) {
    if let Ok(mut g) = LABELS.lock() {
        g.retain(|(r, _)| *r != o);
        g.push((o, label));
    }
}

/// One spawned interactive object as plain data for the drawer (it crosses to the play thread).
#[derive(Debug, Clone, PartialEq)]
pub struct PopulatedObject {
    /// Its host label ([`LABEL_PREFIX`]).
    pub path: String,
    /// Its class path.
    pub class: String,
    /// Its `InteractiveObjectDefinition`'s object path ("None" when unset).
    pub definition: String,
    /// What the census calls it (vending machine, loot container, ...).
    pub kind: String,
    pub location: [f32; 3],
    /// Pitch, yaw, roll (unreal units).
    pub rotation: [i32; 3],
    pub draw_scale: f32,
    pub draw_scale3d: [f32; 3],
    /// `bHidden` after its spawn.
    pub hidden: bool,
    /// The skeletal mesh components the spawn built, each by the object path of the template it was made from.
    pub skeletal: Vec<String>,
    /// Static mesh components the spawn built (lane R13-LOOT: drawn as placements, [`draw`]).
    pub statics: Vec<SpawnedStatic>,
}

/// Lane R13-LOOT: one static mesh component a spawned object holds, as plain data for the drawer.
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnedStatic {
    /// The mesh's object path.
    pub mesh: String,
    /// The component's `Translation`, `Rotation` (pitch, yaw, roll), `Scale` and `Scale3D`, relative to the object.
    pub translation: [f32; 3],
    pub rotation: [i32; 3],
    pub scale: f32,
    pub scale3d: [f32; 3],
    /// Its `Materials` overrides by slot (object paths; `None` for an empty slot).
    pub materials: Vec<Option<String>>,
    /// Its `HiddenGame`.
    pub hidden: bool,
}

/// What a population definition entry makes, by its factory class and target (the census's words).
pub fn kind_of(factory_class: &str, target: &str) -> &'static str {
    let t = target.to_ascii_lowercase();
    if factory_class.contains("VendingMachine") || factory_class.contains("BlackMarket") {
        "vending machine"
    } else if factory_class.contains("AIPawn") {
        "pawn"
    } else if factory_class.contains("Vehicle") {
        "vehicle"
    } else if t.contains("ammo") {
        "ammo box"
    } else if ["chest", "treasure", "box", "locker", "dumpster", "cooler", "fridge", "pile", "cashbox", "toilet", "mailbox", "laundry", "crate", "safe"]
        .iter()
        .any(|w| t.contains(w))
    {
        "loot container"
    } else if t.contains("barrel") || t.contains("gastank") || t.contains("explosive") {
        "explosive"
    } else {
        "other interactive"
    }
}

#[cfg(test)]
#[path = "population/tests.rs"]
mod tests;
