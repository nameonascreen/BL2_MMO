//! Lane R4-LOADOUT (BL2_MMO fork, AI-assisted, Claude Code). The play mode's weapon loadout: the player's weapons in
//! their quick slots, switching between them by the script's rules, each slot's own view model, damage and fire
//! rate, and the player's ammo pools that weapons of one ammo resource share. Decision: [`RECORD`].
//!
//! **Tools.** bl-sdk live reads and REA are not installed on this machine: nothing here was read from the running
//! game or decoded with REA, and nothing stands in for them. The rules are read from the installed script with
//! `research/script_disasm.py` (listings under ignored `local/analysis/r4-loadout/`, none reproduced), the native
//! facts from `docs/verification/NATIVE_INVENTORY_EQUIP.md` and `NATIVE_DAMAGE_DEATH.md` (the pool's
//! `SetCurrentValue`), the numbers from the installed packages and the player's own save. **Every rule is
//! UNVERIFIED in the running game.**
//!
//! **Where the weapons come from.** BL2_MMO fork (decision 2026-12-14-11): with no weapon files, the save's own weapons
//! ([`save_entries`], their serials decoded as decision 2026-12-14-07 reads them). Otherwise the weapons come from weapon files (`--weapon FILE`, repeatable, or `--loadout FILE`,
//! [`parse_loadout`]), each evaluated as `crate::weapon::evaluate` evaluates the single weapon. What the save gives,
//! where one is read ([`read_save`]): `InventorySlotData.WeaponReadyMax` (the open slots) and every `ResourceData`
//! entry (resource, pool definition, `Amount`, `UpgradeLevel`), the fields `ow_save::model` checked.
//!
//! **Slots** ([`assign_slots`]): a weapon file with no slot takes `AssignNextAvailableDefaultQuickSlot`'s slot: the
//! first free of 1, 2, 3, 4, slot 3 only while `WeaponReadyMax` >= 3 and slot 4 only while it is >= 4. A named slot
//! (`SafelySetQuickSlot`) evicts the weapon that held it; a slot above `WeaponReadyMax` is refused. A weapon with no
//! slot left goes to the backpack (counted; play has no backpack). `WeaponReadyMax` is the save's; with no save it is
//! the inventory manager's class default ([`read_ready_max_default`]). The native `ConditionalFixWeaponReadyMax`,
//! which can raise a save's value by two missions' completion, is not applied (the missions' numbers are not read,
//! NATIVE_INVENTORY_EQUIP.md).
//!
//! **Switching** ([`Loadout`], each rule from the script):
//! - Number keys (`WillowPlayerController.EquipWeaponFromSlot`, then the manager's): slot 0 does nothing; the weapon
//!   whose `QuickSelectSlot` is the slot becomes current (`SetCurrentWeapon`). The wheel (`NextWeapon`,
//!   `PrevWeapon`): from the current weapon's slot, or the pending weapon's while one is pending, the next (or
//!   previous) filled slot of 1..4, cyclic, at most four steps (`FillWeaponSwitchSlots`). The controller's own
//!   checks: a request during a shared weapon action (melee, grenade; lane R5-MELEE-GRENADE, `crate::melee`) is
//!   refused there; no interaction icon shows and the game is not paused in play. A dual-wield action skill is not modelled.
//! - `SetCurrentWeapon` (`InternalSetCurrentWeapon`): the current weapon again does nothing, unless it is putting down
//!   (then it is made current again at once and equips anew: `ChangedWeapon`, `Activate`). Otherwise the weapon is
//!   pending (`SetPendingWeapon`) and the current one is put down (`TryPutDown`). A second request during a put-down
//!   only changes the pending weapon.
//! - `TryPutDown` (`WillowWeapon`): a reload is stopped (`StopReloading`; the refill not done stays undone), the
//!   magazine is remembered (`TryPutDownEx`: `LastReloadCnt`), and the weapon puts down (`WeaponPuttingDown`; its
//!   `BeginState` ends any firing, `ForceEndFire`). So the script lets a switch interrupt a reload and firing; neither
//!   blocks it. During a put-down R is refused (`WeaponPuttingDown.CanPerformAction` answers false).
//! - The put-down lasts `GetPutDownTime()` = the weapon's `PutDownTime` x the pawn's `WeaponSwapTimeMultiplier`, or
//!   0.01 s when that is 0 or less (`TimeWeaponPutDown`). Then `WeaponIsDown` and `ChangedWeapon`: the pending fire is
//!   cleared (`ClearAllPendingFire`), the pending weapon becomes current and `Activate`s (`WeaponEquipping`).
//! - Equipping: the ammo is brought up (`InitializeAmmoAfterBringUp`: a magazine that was full when put down is the
//!   clip size again, else the remembered count capped by the clip size, then capped by the rounds the pool holds); it
//!   lasts `GetEquipTime()` = `EquipTime` x `WeaponSwapTimeMultiplier` (0.01 s when 0 or less). `GrabEquipTime`
//!   replaces it only when the pawn grabs a weapon pickup (`bGrabWeaponPickup`): no pickups in play, so it is read and
//!   reported, never used. Then `WeaponEquipped`: the weapon is `Active`, and with an empty magazine and spare rounds
//!   a reload starts at once (`StartReload`). R during equipping starts a reload (`BeginReload` goes to
//!   `WeaponReloading` from any state, and `WeaponEquipping.EndState` clears the equip timer), so the equip ends there.
//!   A request for the equipping weapon itself does nothing; another one puts it down (from its full put-down time).
//! - The trigger reaches the gun only while the weapon is ready (not putting down or equipping). A trigger held
//!   across `ChangedWeapon` does not fire the new weapon until it is pressed again: the change clears the pending fire,
//!   and the engine raises `StartFire` on a press only (public UE3 input behaviour, UNVERIFIED for BL2). A press
//!   during the equip fires when the equip ends (`Active.BeginState` begins the pending fire).
//! - The game's timers count from the tick that set them; a phase that ends within a step starts the next phase on
//!   that step with no carried time (the host's reading of UE3 timers, UNVERIFIED).
//! - At the start the weapon in the lowest filled slot is held, ready, with no draw played (which weapon the game
//!   holds after loading is native, not read: UNVERIFIED).
//!
//! **Ammo pools** ([`AmmoPool`], shared through [`crate::ammo::Ammo::with_pool`]): one pool per `AmmoResource`, from
//! its `ResourcePoolDefinition`. Its maximum is `ResourcePool.CalculateBaseValues` with `ApplyUpgrades` (script):
//! the definition's `BaseMaxValue`, plus, with an upgrade level above 0, its `MaxValueUpgrade`, each an
//! `AttributeInitializationData` evaluated by `ow-attr`; the level is clamped to `0 ..= TotalUpgradeCount`
//! (`GetUpgradeLevel`). The pool's minimum is `BaseMinValue`; it starts at `StartingValue`, or the minimum or the
//! maximum by `StartWithMinValue` / `StartWithMaxValue`, kept inside them (`InitializeAuthoritative`). With a save:
//! each saved resource's pool is created from the saved pool definition, its upgrade level set, then its current value
//! set to the saved `Amount` (`ServerSetResourceSaveGameData`); the weapons then add nothing (the save's weapons carry
//! no stored ammo, `ServerSetWeaponSaveGameData` sets it to 0). With no save: the pool for a resource is the
//! resource's `DefaultResourcePoolDefinition` ([`default_pool_definition`]; which definition a new character's pool
//! takes is native and not read: UNVERIFIED), and each weapon given adds its `StartingAmmoCount` (capped by the weapon's
//! `MaxStoredAmmo`, the no-pool `AddAmmo`) to its pool (`AssociateAmmoPool`). `SetCurrentValue` keeps the value
//! between the minimum and the maximum (NATIVE_DAMAGE_DEATH.md); a resource with `bIntegerOnlyUpdates` truncates.
//! `GetAmmoCount` is the pool's value as an integer.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ow_core::{NotYet, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::ObjectSpace;
use ow_object::ids::ObjRef;
use ow_object::value::Value;

use ow_attr::AttributeSystem;
use ow_attr::api::EvalCx;
use ow_vm::api::Vm;

use crate::scene::read;

use crate::ammo::Ammo;
use crate::weapon::Gun;

/// The decision this module answers to.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-08-24-weapon-loadout-quick-slots-switching-and-shared-ammo-pools.md";

/// The quick slots (`QuickSelectSlot` 1..4).
pub const QUICK_SLOTS: u8 = 4;

/// A phase counts as due within this much of zero, seconds (the same margin as `crate::ammo`). Not a game value.
const READY: f64 = 1e-9;

/// The shortest timer the script sets (`TimeWeaponPutDown`, `TimeWeaponEquipping`: 0.01 s when the time is 0 or less).
pub const MIN_TIMER: f64 = 0.01;

// ------------------------------------------------------------------------------------------------- inputs

/// Weapon switch requests so far, as running counts (a press shorter than a frame still counts; the simulation acts
/// on the counts' growth). Within one step the slot requests are taken first, slot 1 to 4, then the wheel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SwitchRequests {
    /// Per quick slot 1..4 (`EquipWeaponFromSlot`).
    pub slots: [u64; 4],
    /// `NextWeapon`, `PrevWeapon`.
    pub next: u64,
    pub prev: u64,
}

/// One request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// `EquipWeaponFromSlot(n)`, n in 1..=4 (0 does nothing).
    Slot(u8),
    Next,
    Prev,
}

impl SwitchRequests {
    /// The requests in `self` that `before` had not seen, in the order they are taken.
    pub fn since(&self, before: &SwitchRequests) -> Vec<Request> {
        let mut out = Vec::new();
        for (i, (now, was)) in self.slots.iter().zip(before.slots.iter()).enumerate() {
            for _ in 0..now.saturating_sub(*was).min(8) {
                out.push(Request::Slot(i as u8 + 1));
            }
        }
        for _ in 0..self.next.saturating_sub(before.next).min(8) {
            out.push(Request::Next);
        }
        for _ in 0..self.prev.saturating_sub(before.prev).min(8) {
            out.push(Request::Prev);
        }
        out
    }

    /// Counts one more of `action`, a binding's action name, when it is a switch action ([`action_request`]).
    pub fn hear(&mut self, action: &str) -> bool {
        match action_request(action) {
            Some(Request::Slot(n)) if (1..=QUICK_SLOTS).contains(&n) => self.slots[usize::from(n - 1)] += 1,
            Some(Request::Next) => self.next += 1,
            Some(Request::Prev) => self.prev += 1,
            _ => return false,
        }
        true
    }
}

/// The request a binding's action name asks for: the names the game's PC devices give the wheel and the number keys
/// ([`SWITCH_ACTIONS`]).
pub fn action_request(action: &str) -> Option<Request> {
    SWITCH_ACTIONS.iter().find(|(a, _)| a.eq_ignore_ascii_case(action)).map(|(_, r)| *r)
}

/// The switch action names of the game's input actions and what each asks for (read with `ow-package --properties`
/// from `GD_Input.Actions`: `InputAction_NextWeapon` and `InputAction_PrevWeapon` name `NextWeapon` and
/// `PreviousWeapon`, whose console commands are `NextWeapon` and `PrevWeapon`; `InputAction_QuickSelectUp`, `Down`,
/// `Left` and `Right` name `Slot1` to `Slot4`, whose commands are `EquipWeaponFromSlot QuickSelectUp` and so on,
/// quick slots 1 to 4). The keyboard device binds One to Four to the four, the mouse binds `MouseScrollUp` to the
/// previous weapon and `MouseScrollDown` to the next (decision [`RECORD`]).
pub const SWITCH_ACTIONS: [(&str, Request); 6] = [
    ("NextWeapon", Request::Next),
    ("PreviousWeapon", Request::Prev),
    ("Slot1", Request::Slot(1)),
    ("Slot2", Request::Slot(2)),
    ("Slot3", Request::Slot(3)),
    ("Slot4", Request::Slot(4)),
];

/// A play-script segment's switch request on its first tick: its name's first word is `switch`, the second a slot
/// number (1..4), `next` or `prev` (a host convention for scripted runs, as `reload` is for R).
pub fn segment_request(name: &str) -> Option<Request> {
    let mut words = name.split_whitespace();
    if words.next() != Some("switch") {
        return None;
    }
    match words.next()? {
        "next" => Some(Request::Next),
        "prev" => Some(Request::Prev),
        n => n.parse::<u8>().ok().filter(|n| (1..=QUICK_SLOTS).contains(n)).map(Request::Slot),
    }
}

// ------------------------------------------------------------------------------------------------- sources

/// One weapon of a loadout file: a quick slot when named, and the weapon file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadoutEntry {
    pub slot: Option<u8>,
    pub file: PathBuf,
    /// BL2_MMO fork (decision 2026-12-14-11): the weapon file's text held in memory (a save's weapon,
    /// [`save_entries`]); `file` is then only its name in the report.
    pub text: Option<String>,
    /// BL2_MMO fork (decision 2026-12-14-11): a save's weapon with no quick slot: straight to the backpack.
    pub backpack: bool,
}

impl LoadoutEntry {
    /// The weapon file's text: the held text, else the file read.
    fn text(&self) -> Result<String, String> {
        match &self.text {
            Some(t) => Ok(t.clone()),
            None => std::fs::read_to_string(&self.file).map_err(|err| format!("the weapon file {}: {err}", self.file.display())),
        }
    }
}

/// The save the player's weapons were built from this process ([`save_entries`]), if they were.
static BUILT_FROM: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// BL2_MMO fork (decision 2026-12-14-13): the save this process's weapons came from (none when they came from weapon
/// files or no save was read).
pub fn built_from() -> Option<PathBuf> {
    BUILT_FROM.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// BL2_MMO fork (decision 2026-12-14-11): the chosen save's weapons as loadout entries, for a play start with no
/// `--weapon` or `--loadout` (Continue, a double-click start). Each packed weapon (field 54) is decoded and resolved as
/// the menu figure's are (`crate::world::serials`, decision 2026-12-14-07) and written as a weapon file's text:
/// definition, balance, manufacturer, the parts, prefix, title, and its game stage as the level (1 to 80). A weapon in
/// quick slot 1 to 4 asks for that slot; any other goes to the backpack. A weapon whose type does not resolve is
/// left out and reported. Returns the entries and report lines.
pub fn save_entries(cooked: &Path) -> (Vec<LoadoutEntry>, Vec<String>) {
    let mut lines = Vec::new();
    let Some(file) = choose_save_file() else { return (Vec::new(), lines) };
    *BUILT_FROM.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(file.clone());
    let packed = std::fs::read(&file)
        .ok()
        .and_then(|b| ow_save::sav::read(&b).ok())
        .and_then(|raw| ow_save::proto::Message::parse(&raw).ok())
        .map(|m| ow_save::model::packed(&m, ow_save::model::PACKED_WEAPONS))
        .unwrap_or_default();
    if packed.is_empty() {
        lines.push(format!("loadout: the save {} holds no weapon", file.display()));
        return (Vec::new(), lines);
    }
    // With the DLC folders: a serial's set may name a DLC's asset libraries.
    let Ok(store) = ow_assets::movement::sanctuary::installed_store(cooked) else { return (Vec::new(), lines) };
    let mut defs = ow_defs::store::DefStore::new(store, ow_defs::identity::IdentityPolicy::FirstInScanOrder, ow_core::ParityMode::Off);
    let mut space = ObjectSpace::new();
    let mut libs = match crate::world::serials::Libraries::open(&mut defs, &mut space) {
        Ok(l) => l,
        Err(e) => {
            lines.push(format!("loadout: the asset libraries did not open: {e}"));
            return (Vec::new(), lines);
        }
    };
    let mut out = Vec::new();
    for (n, p) in packed.iter().enumerate() {
        let w = match libs.weapon(&mut defs, &mut space, p) {
            Ok(w) => w,
            Err(e) => {
                lines.push(format!("loadout: save weapon {n} not decoded: {e}"));
                continue;
            }
        };
        let Some(definition) = w.weapon_type.clone() else {
            lines.push(format!("loadout: save weapon {n} left out: its type did not resolve ({})", w.missing.join("; ")));
            continue;
        };
        let mut text = format!("definition {definition}\n");
        if let Some(b) = &w.balance {
            text.push_str(&format!("balance {b}\n"));
        }
        if let Some(m) = &w.manufacturer {
            text.push_str(&format!("manufacturer {m}\n"));
        }
        for (slot, path) in &w.parts {
            match slot.as_str() {
                "Prefix" => text.push_str(&format!("prefix {path}\n")),
                "Title" => text.push_str(&format!("title {path}\n")),
                _ => text.push_str(&format!("part {slot} {path}\n")),
            }
        }
        text.push_str(&format!("level {}\n", w.game_stage.clamp(1, 80)));
        let slot = u8::try_from(p.quick_slot).ok().filter(|s| (1..=4).contains(s));
        out.push(LoadoutEntry {
            slot,
            file: PathBuf::from(format!("{} weapon {n}", file.display())),
            text: Some(text),
            backpack: slot.is_none(),
        });
    }
    lines.push(format!("loadout: {} of {} weapons from the save {}", out.len(), packed.len(), file.display()));
    (out, lines)
}

/// A loadout file: one weapon file per line, optionally after its quick slot (`2 local/weapons/smg.txt`); `#` starts
/// a comment; relative paths are taken from `base` (the loadout file's folder).
pub fn parse_loadout(text: &str, base: &Path) -> Result<Vec<LoadoutEntry>, String> {
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        // Lane R10-INVENTORY: `gear` lines name items (crate::inventory::gear), not weapons.
        if line.is_empty() || crate::inventory::gear::is_gear_line(line) {
            continue;
        }
        let (slot, file) = match line.split_once(char::is_whitespace) {
            Some((first, rest)) if first.parse::<u8>().is_ok() => {
                let s = first.parse::<u8>().unwrap_or(0);
                if !(1..=QUICK_SLOTS).contains(&s) {
                    return Err(format!("line {}: slot {s} is not 1..{QUICK_SLOTS}", n + 1));
                }
                (Some(s), rest.trim())
            }
            _ => (None, line),
        };
        if file.is_empty() {
            return Err(format!("line {}: no weapon file", n + 1));
        }
        let p = PathBuf::from(file);
        out.push(LoadoutEntry { slot, file: if p.is_absolute() { p } else { base.join(p) }, text: None, backpack: false });
    }
    if out.is_empty() {
        return Err("the loadout names no weapon".into());
    }
    Ok(out)
}

/// Where a weapon went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// Readied in this quick slot.
    Slot(u8),
    /// Not readied (no slot left, or its named slot is closed); play has no backpack.
    Backpack(String),
}

/// The slots of weapons given in order (module documentation, "Slots"): `named[i]` is weapon i's named slot.
pub fn assign_slots(named: &[Option<u8>], ready_max: i32) -> Vec<Placement> {
    let open = |s: u8| s <= 2 || i32::from(s) <= ready_max;
    let mut taken: Vec<Option<usize>> = vec![None; usize::from(QUICK_SLOTS)];
    let mut out = vec![Placement::Backpack(String::new()); named.len()];
    for (i, n) in named.iter().enumerate() {
        match n {
            Some(s) if !(1..=QUICK_SLOTS).contains(s) => {
                out[i] = Placement::Backpack(format!("slot {s} is not a quick slot"));
            }
            Some(s) if !open(*s) => {
                out[i] = Placement::Backpack(format!("slot {s} is above WeaponReadyMax {ready_max}"));
            }
            Some(s) => {
                // SafelySetQuickSlot: the weapon holding it loses it (and goes back as not readied).
                if let Some(prev) = taken[usize::from(s - 1)].replace(i) {
                    out[prev] = Placement::Backpack(format!("slot {s} given to a later weapon"));
                }
                out[i] = Placement::Slot(*s);
            }
            None => match (1..=QUICK_SLOTS).find(|s| open(*s) && taken[usize::from(s - 1)].is_none()) {
                Some(s) => {
                    taken[usize::from(s - 1)] = Some(i);
                    out[i] = Placement::Slot(s);
                }
                None => out[i] = Placement::Backpack(format!("no free slot of {} open", ready_max.clamp(0, 4))),
            },
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------- the save

/// One `ResourceData` entry of the save.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedResource {
    pub resource: String,
    pub pool: String,
    pub amount: f32,
    pub upgrade_level: i32,
}

/// What the loadout reads from the player's save.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SaveLoadout {
    pub file: PathBuf,
    /// `InventorySlotData.WeaponReadyMax`, when the save holds it.
    pub weapon_ready_max: Option<i32>,
    pub resources: Vec<SavedResource>,
}

/// The save file the loadout reads: `OW_SAVE_FILE` when set (or handed over by a travel), else the save Continue loads.
/// Picking another character in the menu does not rebuild the loadout yet (it is built once per process).
pub fn choose_save_file() -> Option<PathBuf> {
    if let Some(f) = crate::world::travel::var(crate::world::saves::SAVE_FILE_ENV) {
        return Some(PathBuf::from(f));
    }
    // BL2_MMO fork (decision 2026-12-14-11): the save Continue loads (the profile's last saved game, else the newest),
    // the same choice as the menu's figure (`crate::menu::scene::stand_in_save`).
    crate::menu::scene::stand_in_save().map(|(p, _)| p)
}

/// The loadout's fields of a save message (`ow_save::model`: 11 `ResourceData`, 13 `InventorySlotData`).
pub fn save_fields(m: &ow_save::proto::Message) -> (Option<i32>, Vec<SavedResource>) {
    use ow_save::model as f;
    use ow_save::proto::{Message, Wire};
    let signed = |v: u64| v as i64 as i32;
    let ready = m.message(f::INVENTORY_SLOT_DATA).and_then(|e| e.varint(2)).map(signed);
    let mut resources = Vec::new();
    for w in m.all(f::RESOURCE_DATA) {
        let Wire::Bytes(b) = w else { continue };
        let Ok(e) = Message::parse(b) else { continue };
        let amount = match e.get(3) {
            Some(Wire::Fixed32(x)) => f32::from_bits(*x),
            _ => 0.0,
        };
        resources.push(SavedResource {
            resource: e.text(1).unwrap_or_default(),
            pool: e.text(2).unwrap_or_default(),
            amount,
            upgrade_level: e.varint(4).map_or(0, signed),
        });
    }
    (ready, resources)
}

/// Reads the loadout's fields of the save at `path`.
pub fn read_save(path: &Path) -> Result<SaveLoadout, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let message = ow_save::sav::read(&bytes).map_err(|e| e.to_string())?;
    let m = ow_save::proto::Message::parse(&message).map_err(|e| e.to_string())?;
    let (weapon_ready_max, resources) = save_fields(&m);
    Ok(SaveLoadout { file: path.to_path_buf(), weapon_ready_max, resources })
}

// ------------------------------------------------------------------------------------------------- pools

/// A resource pool definition, as read ([`read_pool_definition`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PoolDef {
    /// The resource (`ResourcePoolDefinition.Resource`) and the definition, by path.
    pub resource: String,
    pub definition: String,
    /// `BaseMaxValue` evaluated, and `MaxValueUpgrade` evaluated at each upgrade level 1 ..= `TotalUpgradeCount`
    /// (index 0 is level 1).
    pub base_max: f64,
    pub upgrade_max: Vec<f64>,
    pub total_upgrade_count: i32,
    pub base_min: f64,
    pub starting_value: f64,
    pub start_with_min: bool,
    pub start_with_max: bool,
    /// The resource's `bIntegerOnlyUpdates`.
    pub integer_only: bool,
}

impl PoolDef {
    /// The maximum at `level` (module documentation, "Ammo pools").
    pub fn max_at(&self, level: i32) -> f64 {
        let level = level.clamp(0, self.total_upgrade_count.max(0));
        let up = if level > 0 { self.upgrade_max.get(level as usize - 1).copied().unwrap_or(0.0) } else { 0.0 };
        self.base_max + up
    }
}

/// One player ammo pool.
#[derive(Debug, Clone, PartialEq)]
pub struct AmmoPool {
    pub def: PoolDef,
    pub upgrade_level: i32,
    pub max: f64,
    pub min: f64,
    /// `CurrentValue`.
    pub current: f64,
}

impl AmmoPool {
    /// `InitializeAuthoritative` then `SetUpgradeLevel(level)` (module documentation).
    pub fn new(def: PoolDef, level: i32) -> AmmoPool {
        let level = level.clamp(0, def.total_upgrade_count.max(0));
        let (max, min) = (def.max_at(level), def.base_min);
        let mut current = if def.start_with_min {
            min
        } else if def.start_with_max {
            max
        } else {
            def.starting_value
        };
        current = if min > max { min } else { current.clamp(min, max) };
        AmmoPool { def, upgrade_level: level, max, min, current }
    }

    /// `SetCurrentValue`: kept between the minimum and the maximum (the minimum when it is the greater); a resource of
    /// integer-only updates truncates (the remainder the native keeps is not modelled).
    pub fn set_current(&mut self, v: f64) {
        let mut v = if self.min > self.max { self.min } else { v.clamp(self.min, self.max) };
        if self.def.integer_only {
            v = v.trunc();
        }
        self.current = v;
    }

    /// `AddCurrentValueImpulse`.
    pub fn impulse(&mut self, d: f64) {
        self.set_current(self.current + d);
    }

    /// `GetAmmoCount` with this pool: its value as an integer.
    pub fn count(&self) -> i32 {
        self.current.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    }

    pub fn text(&self) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 2);
        format!(
            "pool {} ({}): {} of max {} (upgrade level {} of {}; max by level: {}), min {}",
            self.def.resource,
            self.def.definition,
            f(self.current),
            f(self.max),
            self.upgrade_level,
            self.def.total_upgrade_count,
            (0..=self.def.total_upgrade_count.clamp(0, 64)).map(|l| f(self.def.max_at(l))).collect::<Vec<_>>().join(", "),
            f(self.min)
        )
    }
}

/// A shared pool.
pub type SharedPool = Rc<RefCell<AmmoPool>>;

/// The pool definition at `path`, read in `vm`'s store (module documentation, "Ammo pools"). The upgrade's value at
/// each level is `MaxValueUpgrade` evaluated by `ow-attr` with the level in place of the definition's
/// `UpgradeLevelAttribute` ([`init_value`]).
pub fn read_pool_definition(vm: &mut Vm, sys: &AttributeSystem, path: &str) -> Result<PoolDef, String> {
    let o = find(vm, path)?;
    let resource = match read(&vm.space, o, "Resource")? {
        Some(Value::Object(Some(r))) => *r,
        _ => return Err(format!("{path}: no Resource")),
    };
    let _ = vm.defs.ensure_loaded(&mut vm.space, resource);
    let integer_only = matches!(read(&vm.space, resource, "bIntegerOnlyUpdates")?, Some(Value::Bool(true)));
    let resource_path = full_path(vm, resource);
    let upgrade_attr = match read(&vm.space, o, "UpgradeLevelAttribute")? {
        Some(Value::Object(r)) => *r,
        _ => None,
    };
    let total = match read(&vm.space, o, "TotalUpgradeCount")? {
        Some(Value::Int(n)) => *n,
        _ => 0,
    };
    let number = |v: Option<&Value>, name: &str| -> Result<f64, String> {
        match v {
            Some(Value::Float(f)) => Ok(f64::from(*f)),
            Some(Value::Int(i)) => Ok(f64::from(*i)),
            None => Ok(0.0),
            Some(v) => Err(format!("{path}: {name} holds a {}", v.kind_name())),
        }
    };
    let base = read(&vm.space, o, "BaseMaxValue")?.cloned().ok_or_else(|| format!("{path}: no BaseMaxValue"))?;
    let base_max = init_value(vm, sys, &base, upgrade_attr, 0).map_err(|e| format!("{path}: BaseMaxValue: {e}"))?;
    let mut upgrade_max = Vec::new();
    if let Some(up) = read(&vm.space, o, "MaxValueUpgrade")?.cloned() {
        for level in 1..=total.clamp(0, 64) {
            upgrade_max.push(init_value(vm, sys, &up, upgrade_attr, level).map_err(|e| format!("{path}: MaxValueUpgrade: {e}"))?);
        }
    }
    let flag = |vm: &Vm, name: &str| matches!(read(&vm.space, o, name), Ok(Some(Value::Bool(true))));
    Ok(PoolDef {
        resource: resource_path,
        definition: full_path(vm, o),
        base_max,
        upgrade_max,
        total_upgrade_count: total,
        base_min: number(read(&vm.space, o, "BaseMinValue")?, "BaseMinValue")?,
        starting_value: number(read(&vm.space, o, "StartingValue")?, "StartingValue")?,
        start_with_min: flag(vm, "StartWithMinValue"),
        start_with_max: flag(vm, "StartWithMaxValue"),
        integer_only,
    })
}

/// An `AttributeInitializationData`'s value with no context (`ow-attr`'s `evaluate_init`, source none), the pool's
/// upgrade level attribute replaced by the constant `level` (`SetUpgradeLevel` sets that attribute's base value on
/// the provider to the level, and `GetUpgradeLevel` reads it back). An attribute that needs a context answers what
/// `ow-attr` answers with none.
pub fn init_value(vm: &mut Vm, sys: &AttributeSystem, data: &Value, upgrade_attr: Option<ObjRef>, level: i32) -> Result<f64, String> {
    let mut d = ow_attr::eval::init_data(&vm.space, data).map_err(|e| e.to_string())?;
    if d.base_value_attribute.is_some() && d.base_value_attribute == upgrade_attr {
        d.base_value_attribute = None;
        d.base_value_constant = level as f32;
    }
    let v = sys.evaluate_init(&d, None, None, &mut EvalCx::new(vm)).map_err(|e| e.to_string())?;
    Ok(f64::from(v))
}

/// The pool definition a resource names as its default (`ResourceDefinition.DefaultResourcePoolDefinition`), for a
/// pool the save does not hold: which definition the game gives a new character's pool is native and not read; the
/// resource's own default is taken (UNVERIFIED).
pub fn default_pool_definition(vm: &mut Vm, resource: &str) -> Result<String, String> {
    let r = find(vm, resource)?;
    match read(&vm.space, r, "DefaultResourcePoolDefinition")? {
        Some(Value::Object(Some(d))) => {
            let d = *d;
            Ok(full_path(vm, d))
        }
        _ => Err(format!("{resource} names no DefaultResourcePoolDefinition")),
    }
}

/// The inventory manager class, for `WeaponReadyMax`'s default.
pub const INVENTORY_MANAGER_CLASS: &str = "WillowGame.WillowInventoryManager";

/// `WeaponReadyMax` of the inventory manager's class default (an attribute property: its value).
pub fn read_ready_max_default(vm: &mut Vm) -> Result<i32, String> {
    let o = vm.defs.class_default(&mut vm.space, INVENTORY_MANAGER_CLASS).map_err(|e| e.to_string())?;
    match read(&vm.space, o, "WeaponReadyMax")? {
        Some(Value::Int(n)) => Ok(*n),
        Some(Value::Float(f)) => Ok(*f as i32),
        Some(v) => Err(format!("WeaponReadyMax holds a {}", v.kind_name())),
        None => Err("no WeaponReadyMax".into()),
    }
}

/// The pawn's `WeaponSwapTimeMultiplier`: the player pawn archetype's (the one `ow_assets`'s movement reader finds),
/// else the player pawn class default's.
pub fn read_swap_multiplier(vm: &mut Vm) -> Result<(f64, String), String> {
    let mut from = Vec::new();
    if let Ok(class) = find(vm, &crate::player_class::class_path())
        && let Ok(Some(Value::Str(arch))) = read(&vm.space, class, "PawnArchetypePath")
    {
        let arch = arch.to_string();
        if let Ok(o) = find(vm, &arch) {
            from.push((o, arch));
        }
    }
    if let Ok(o) = vm.defs.class_default(&mut vm.space, ow_assets::movement::pawn_data::PAWN_CLASS) {
        from.push((o, format!("the class default of {}", ow_assets::movement::pawn_data::PAWN_CLASS)));
    }
    for (o, name) in from {
        match read(&vm.space, o, "WeaponSwapTimeMultiplier")? {
            Some(Value::Float(f)) if f.is_finite() => return Ok((f64::from(*f), name)),
            _ => continue,
        }
    }
    Err("WeaponSwapTimeMultiplier not read".into())
}

// Lane R5-MELEE-GRENADE hook: shared with crate::melee's reads.
pub(crate) fn find(vm: &mut Vm, path: &str) -> Result<ObjRef, String> {
    let parsed = ow_core::ObjectPath::parse(path).map_err(|e| format!("{path}: {e:?}"))?;
    let found = vm.defs.find(&mut vm.space, &parsed);
    vm.log.extend(vm.defs.take_log());
    let o = found.map_err(|e| format!("{path}: {e}"))?.ok_or_else(|| format!("{path} not found"))?;
    vm.defs.ensure_loaded(&mut vm.space, o).map_err(|e| format!("{path}: {e}"))?;
    Ok(o)
}

/// An object's full path: the VM's path name (an object referenced but not loaded yet may lack its outers in the
/// object space), else the outer chain.
pub(crate) fn full_path(vm: &Vm, o: ObjRef) -> String { // Lane R5-MELEE-GRENADE hook
    ow_vm::path_name::path_name(vm, o).unwrap_or_else(|_| path_of(&vm.space, o))
}

/// An object's path (`Outer.Name`).
fn path_of(space: &ObjectSpace, o: ObjRef) -> String {
    let mut parts = Vec::new();
    let mut at = Some(o);
    while let Some(r) = at {
        let Ok(obj) = space.heap.get(r) else { break };
        parts.push(space.names.text(obj.name).into_owned());
        at = obj.outer;
        if parts.len() > 64 {
            break;
        }
    }
    parts.reverse();
    parts.join(".")
}

// ------------------------------------------------------------------------------------------------- building

/// The globals definition the world's `WillowGlobals` names.
const GLOBALS_DEFINITION: &str = "GD_Globals.General.Globals";

/// The world's `WillowGlobals` from its class defaults with `TheGlobalsDefinition` set, recorded as the world's
/// globals: what the pools' upgrade attributes resolve their context through (the same set-up as the host's world
/// bring-up, `crate::world::bringup`, and `ow-package`'s map route; its pawn data step is left out, as nothing here
/// reads it).
pub(crate) fn set_up_globals(world: &mut ow_world::world::World) -> Result<(), String> { // Lane R5-MELEE-GRENADE hook
    let vm = &mut world.vm;
    let t_class = std::time::Instant::now();
    let class = vm.find_class("WillowGame.WillowGlobals").map_err(|e| e.to_string())?;
    let class_ms = t_class.elapsed().as_millis();
    let globals = ow_vm::interp::instantiate_from_defaults(vm, class).map_err(|e| e.to_string())?;
    if std::env::var_os("OW_LOAD_TRACE").is_some() {
        eprintln!("globals set-up: class {class_ms} ms, instance {} ms", t_class.elapsed().as_millis() - class_ms);
    }
    let t = std::time::Instant::now();
    let definition = find(vm, GLOBALS_DEFINITION)?;
    let t_find = t.elapsed().as_millis();
    ow_inventory::globals::globals_schemas(vm, globals, "the loadout's globals set-up").map_err(|e| e.to_string())?;
    if std::env::var_os("OW_LOAD_TRACE").is_some() {
        eprintln!("globals set-up: find {t_find} ms, schemas {} ms", t.elapsed().as_millis() - t_find);
    }
    let p = vm.space.prop(class, "TheGlobalsDefinition").ok_or("WillowGlobals declares no TheGlobalsDefinition")?;
    vm.space.write(globals, ow_object::ids::PropAddr::scalar(p), Value::Object(Some(definition))).map_err(|e| e.to_string())?;
    world.query().try_borrow_mut().map_err(|_| "the world query is borrowed".to_string())?.set_globals(globals);
    Ok(())
}

/// The weapon files of `--weapon` (each with no slot) then the loadout file's.
pub fn entries(weapons: &[PathBuf], loadout: Option<&Path>) -> Result<Vec<LoadoutEntry>, String> {
    let mut out: Vec<LoadoutEntry> = weapons.iter().map(|f| LoadoutEntry { slot: None, file: f.clone(), text: None, backpack: false }).collect();
    if let Some(path) = loadout {
        let text = std::fs::read_to_string(path).map_err(|e| format!("the loadout file {}: {e}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new("."));
        out.extend(parse_loadout(&text, base).map_err(|e| format!("the loadout file {}: {e}", path.display()))?);
    }
    Ok(out)
}

/// What [`build`] made: the loadout (none when no weapon took a slot), each slotted weapon's file, and the report.
pub struct Built {
    pub loadout: Option<Loadout>,
    pub specs: Vec<(u8, crate::weapon::WeaponSpec)>,
    pub lines: Vec<String>,
    /// Lane R8-UPINV hook: the weapons not readied (no slot left), each evaluated when it evaluates: the inventory's
    /// backpack.
    pub backpack: Vec<(crate::weapon::WeaponSpec, Option<crate::weapon::WeaponStats>)>,
    /// BL2_MMO fork (decision 2026-12-14-14): each weapon's name as the game's script builds it, where it did.
    pub names: Vec<(crate::weapon::WeaponSpec, String)>,
}

impl Built {
    /// Lane R8-UPINV hook: the loadout as the inventory's items (crate::inventory::model): each slotted weapon with
    /// its evaluated numbers, then the backpack's. Call before the held weapon is taken out of its slot.
    pub fn inventory(&self) -> crate::inventory::model::Inventory {
        let numbers = |st: &crate::weapon::WeaponStats| crate::inventory::model::CardNumbers {
            damage: st.damage,
            projectiles: st.projectiles,
            fire_interval: st.fire_interval,
            clip_size: st.ammo.as_ref().ok().map(|a| a.clip_size),
            reload_time: st.ammo.as_ref().ok().map(|a| a.reload_time),
        };
        let item = |slot: Option<u8>, spec: &crate::weapon::WeaponSpec, st: Option<&crate::weapon::WeaponStats>| crate::inventory::model::Item {
            slot,
            definition: spec.definition.clone(),
            balance: spec.balance.clone(),
            manufacturer: spec.manufacturer.clone(),
            // BL2_MMO fork (decision 2026-12-14-14): the name parts too, so the world's weapon carries the save's
            // prefix and title (its name) rather than having new ones chosen.
            parts: spec
                .parts
                .iter()
                .cloned()
                .chain(spec.prefix.clone().map(|p| ("Prefix".to_string(), p)))
                .chain(spec.title.clone().map(|t| ("Title".to_string(), t)))
                .collect(),
            level: spec.level,
            numbers: st.map(numbers),
            name: self.names.iter().find(|(s, _)| s == spec).map(|(_, n)| n.clone()),
        };
        let mut items: Vec<crate::inventory::model::Item> = self
            .specs
            .iter()
            .map(|(slot, spec)| {
                let st = self.loadout.as_ref().and_then(|l| l.weapons.iter().find(|w| w.slot == *slot)).and_then(SlotWeapon::stats);
                item(Some(*slot), spec, st)
            })
            .collect();
        items.extend(self.backpack.iter().map(|(spec, st)| item(None, spec, st.as_ref())));
        crate::inventory::model::Inventory { items }
    }

    /// Lane R9-INVENTORY: every loadout weapon's file by its stable id ([`SlotWeapon::id`]): the slotted ones by slot,
    /// the backpack's from 5, for the view models (`crate::level_load`).
    pub fn view_specs(&self) -> Vec<(u8, crate::weapon::WeaponSpec)> {
        let mut out = self.specs.clone();
        let with_stats = self.backpack.iter().filter(|(_, st)| st.is_some());
        out.extend(with_stats.enumerate().map(|(n, (spec, _))| (5 + u8::try_from(n).unwrap_or(0), spec.clone())));
        out
    }

    /// The held weapon's file.
    pub fn held_spec(&self) -> Option<&crate::weapon::WeaponSpec> {
        let slot = self.loadout.as_ref()?.held_slot();
        self.specs.iter().find(|(s, _)| *s == slot).map(|(_, w)| w)
    }
}

/// Builds the loadout of `entries` against the install at `cooked` (module documentation): the save, the slots, each
/// weapon's evaluation, the pools, the guns and their ammunition.
pub fn build(cooked: &Path, entries: &[LoadoutEntry]) -> Result<Built, String> {
    let mut lines = Vec::new();
    let save = match choose_save_file() {
        Some(f) => match read_save(&f) {
            Ok(s) => {
                lines.push(format!(
                    "loadout: save {} (WeaponReadyMax {}, {} resources)",
                    f.display(),
                    s.weapon_ready_max.map_or_else(|| "not held".to_string(), |n| n.to_string()),
                    s.resources.len()
                ));
                Some(s)
            }
            Err(e) => {
                lines.push(format!("loadout: save {} not read ({e}); no save used", f.display()));
                None
            }
        },
        None => {
            lines.push("loadout: no save found (OW_SAVE_FILE, OW_SAVE_DIR or the game's save folder)".to_string());
            None
        }
    };
    // A VM over the install's store with the core natives, as `crate::weapon::evaluate` makes one, for the reads
    // and the pools' attribute evaluation.
    // The world (its engine globals) is what the pools' upgrade formula reads; at level 1 (the pools' numbers here
    // do not depend on the level).
    let t0 = std::time::Instant::now();
    // BL2_MMO fork (decision 2026-12-15-13): with the DLC folders (a DLC class's pawn).
    let defs = DefStore::new(ow_assets::movement::sanctuary::installed_store(cooked)?, IdentityPolicy::FirstInScanOrder, ParityMode::Off);
    let t_store = t0.elapsed().as_millis();
    let sys = Rc::new(AttributeSystem::standard().map_err(|e| e.to_string())?);
    let mut vm = Vm::new(ObjectSpace::new(), defs, Rc::clone(&sys), ParityMode::Off);
    ow_vm::natives_core::register(&mut vm).map_err(|e| e.to_string())?;
    let balance = crate::weapon::snapshot(1).map_err(|e| e.to_string())?;
    let mut world = ow_world::world::World::new(vm, ow_world::world::BalanceState::new(balance), &[]).map_err(|e| e.to_string())?;
    let t_world = t0.elapsed().as_millis();
    set_up_globals(&mut world).map_err(|e| format!("the world's globals: {e}"))?;
    // BL2_MMO fork: the set-up's end times, for diagnosing loads.
    lines.push(format!("loadout steps (ms, end times): store {t_store}, world {t_world}, globals {}", t0.elapsed().as_millis()));
    let vm = &mut world.vm;
    let ready_max = match save.as_ref().and_then(|s| s.weapon_ready_max) {
        Some(n) => {
            lines.push(format!("loadout: WeaponReadyMax {n} (the save's InventorySlotData)"));
            n
        }
        None => match read_ready_max_default(vm) {
            Ok(n) => {
                lines.push(format!("loadout: WeaponReadyMax {n} ({INVENTORY_MANAGER_CLASS}'s class default; no save value)"));
                n
            }
            Err(e) => return Err(format!("WeaponReadyMax: no save value and the class default did not read: {e}")),
        },
    };
    let (swap, swap_from) = match read_swap_multiplier(vm) {
        Ok((m, from)) => {
            lines.push(format!("loadout: WeaponSwapTimeMultiplier {} ({from})", ow_core::fmt::fmt_f(m, 4)));
            (Some(m), from)
        }
        Err(e) => {
            lines.push(format!("loadout: {e}; the switch times are used unscaled"));
            (None, String::new())
        }
    };
    let _ = swap_from;
    // A save's weapon with no quick slot goes to the backpack; the others take slots as before.
    let slotted: Vec<&LoadoutEntry> = entries.iter().filter(|e| !e.backpack).collect();
    let named: Vec<Option<u8>> = slotted.iter().map(|e| e.slot).collect();
    let mut placements_of = assign_slots(&named, ready_max).into_iter();
    let placements: Vec<Placement> = entries
        .iter()
        .map(|e| {
            if e.backpack {
                Placement::Backpack("no quick slot in the save".into())
            } else {
                placements_of.next().unwrap_or(Placement::Backpack("no slot".into()))
            }
        })
        .collect();
    // Each slotted weapon evaluated as the single weapon is.
    let mut evaluated = Vec::new();
    let mut backpack = Vec::new(); // Lane R8-UPINV hook
    for (e, place) in entries.iter().zip(&placements) {
        let slot = match place {
            Placement::Slot(s) => *s,
            Placement::Backpack(why) => {
                lines.push(format!("loadout: {} not readied: {why}", e.file.display()));
                // Lane R8-UPINV hook: a weapon not readied is the inventory's backpack (crate::inventory::model).
                if let Ok(spec) = e.text().and_then(|t| crate::weapon::parse_spec(&t).map_err(|e| e.to_string())) {
                    let stats = crate::weapon::evaluate(cooked, &spec).ok();
                    backpack.push((spec, stats));
                }
                continue;
            }
        };
        let text = e.text()?;
        let spec = crate::weapon::parse_spec(&text).map_err(|err| format!("the weapon file {}: {err}", e.file.display()))?;
        let started = std::time::Instant::now();
        let stats = crate::weapon::evaluate(cooked, &spec).map_err(|err| format!("the weapon {}: {err}", spec.definition))?;
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        lines.push(format!(
            "loadout slot {slot}: {} (level {}): damage {}, fire interval {} s, projectiles {}, range {}; {} (evaluated in {} ms)",
            spec.definition,
            spec.level,
            ow_core::fmt::fmt_f(stats.damage, 2),
            f(stats.fire_interval),
            stats.projectiles.map_or_else(|| "unresolved".to_string(), |p| ow_core::fmt::fmt_f(p, 0)),
            stats.range.map_or_else(|| "none".to_string(), |r| format!("{} uu", ow_core::fmt::fmt_f(r, 0))),
            stats.notifications_text(),
            started.elapsed().as_millis()
        ));
        match &stats.ammo {
            Ok(a) => lines.push(format!("loadout slot {slot} {}", a.text())),
            Err(err) => lines.push(format!("loadout slot {slot} ammo: {err}; the gun fires without ammunition")),
        }
        match &stats.switch_times {
            Ok(t) => lines.push(format!(
                "loadout slot {slot} switch: PutDownTime {} s, EquipTime {} s, GrabEquipTime {} (not used: no pickups)",
                f(t.put_down),
                f(t.equip),
                t.grab_equip.map_or_else(|| "not read".to_string(), |g| format!("{} s", f(g)))
            )),
            Err(err) => lines.push(format!("loadout slot {slot} switch: {err}; the script's 0.01 s floor is used")),
        }
        evaluated.push((slot, spec, stats));
    }
    // The pools for the resources the weapons use.
    let mut resources: Vec<String> = Vec::new();
    for (_, _, st) in &evaluated {
        if let Some(r) = st.ammo.as_ref().ok().and_then(|a| a.ammo_resource.clone())
            && !resources.iter().any(|x| x.eq_ignore_ascii_case(&r))
        {
            resources.push(r);
        }
    }
    let mut pools: Vec<(SharedPool, bool)> = Vec::new(); // (pool, weapons add their starting rounds)
    for r in &resources {
        let saved = save.as_ref().and_then(|s| s.resources.iter().find(|x| x.resource.eq_ignore_ascii_case(r)));
        let (def_path, level, amount, from) = match saved {
            Some(x) => (Some(x.pool.clone()), x.upgrade_level, Some(f64::from(x.amount)), "the save's ResourceData"),
            None => match default_pool_definition(vm, r) {
                Ok(d) => (Some(d), 0, None, "the resource's DefaultResourcePoolDefinition (no save entry)"),
                Err(e) => {
                    lines.push(format!("loadout: {e}"));
                    (None, 0, None, "")
                }
            },
        };
        let Some(def_path) = def_path else {
            lines.push(format!("loadout: no pool definition for {r}; its weapons keep their own StoredAmmo"));
            continue;
        };
        match read_pool_definition(vm, &sys, &def_path) {
            Ok(def) => {
                let mut pool = AmmoPool::new(def, level);
                if let Some(a) = amount {
                    pool.set_current(a);
                }
                lines.push(format!("loadout {} (from {from})", pool.text()));
                pools.push((Rc::new(RefCell::new(pool)), amount.is_none()));
            }
            Err(e) => lines.push(format!("loadout: the pool for {r} not read ({e}); its weapons keep their own StoredAmmo")),
        }
    }
    // (The world is dropped after the names are built, below.)
    // The guns, their ammunition in the pools, and the slots.
    let mut weapons = Vec::new();
    let mut specs = Vec::new();
    for (slot, spec, stats) in evaluated {
        let scaled = |t: f64| swap.map_or(t, |m| t * m);
        let (put_down, equip) = match &stats.switch_times {
            Ok(t) => (Some(scaled(t.put_down)), Some(scaled(t.equip))),
            Err(_) => (None, None),
        };
        let ammo = stats.ammo.as_ref().ok().cloned().map(|a| {
            let pool = a.ammo_resource.as_ref().and_then(|r| pools.iter().find(|(p, _)| p.borrow().def.resource.eq_ignore_ascii_case(r)));
            match pool {
                Some((p, add)) => Ammo::with_pool(a, Rc::clone(p), *add),
                None => Ammo::new(a),
            }
        });
        crate::world::damage::register_weapon(&spec.definition, &spec); // Lane R6-DAMAGE hook: the world builds it again
        let mut w = SlotWeapon::new(slot, spec.definition.clone(), put_down, equip, Gun::new(Ok(stats)), ammo);
        w.key = crate::inventory::sync::key_of_spec(&spec); // Lane R9-INVENTORY
        weapons.push(w);
        specs.push((slot, spec));
    }
    // Lane R9-INVENTORY: the backpack's weapons become loadout weapons too (slot 0, ids from 5), so equipping one in the
    // inventory can put it in the player's hands (`crate::inventory::sync`). Their ammunition joins a pool only when a
    // readied weapon made one for the same resource; otherwise each keeps its own (`Ammo::new`).
    for (n, (spec, stats)) in backpack.iter().filter_map(|(sp, st)| st.clone().map(|st| (sp, st))).enumerate() {
        let stats = stats;
        let scaled = |t: f64| swap.map_or(t, |m| t * m);
        let (put_down, equip) = match &stats.switch_times {
            Ok(t) => (Some(scaled(t.put_down)), Some(scaled(t.equip))),
            Err(_) => (None, None),
        };
        let ammo = stats.ammo.as_ref().ok().cloned().map(|a| {
            let pool = a.ammo_resource.as_ref().and_then(|r| pools.iter().find(|(p, _)| p.borrow().def.resource.eq_ignore_ascii_case(r)));
            match pool {
                Some((p, _)) => Ammo::with_pool(a, Rc::clone(p), false),
                None => Ammo::new(a),
            }
        });
        crate::world::damage::register_weapon(&spec.definition, spec);
        let spec: &crate::weapon::WeaponSpec = spec;
        let mut w = SlotWeapon::new(0, spec.definition.clone(), put_down, equip, Gun::new(Ok(stats)), ammo);
        w.id = 5 + u8::try_from(n).unwrap_or(0);
        w.key = crate::inventory::sync::key_of_spec(spec);
        weapons.push(w);
    }
    for (p, _) in &pools {
        lines.push(format!("loadout {} (after the weapons were given)", p.borrow().text()));
    }
    let loadout = Loadout::new(weapons, pools.into_iter().map(|(p, _)| p).collect());
    if let Some(l) = &loadout {
        lines.push(format!("loadout: {} weapons readied, holding {}", l.weapons.len(), l.label(l.held())));
    }
    // BL2_MMO fork (decision 2026-12-14-14): each weapon's name, from the game's script (`WillowWeapon`'s static
    // `GenerateHumanReadableNameFromDefinitionParts` on its `WeaponDefinitionData`): manufacturer, prefix and title
    // as the parts' and the manufacturer's localized names give them.
    let mut names = Vec::new();
    if let Err(e) = crate::inventory::natives::name_natives(&mut world.vm) {
        lines.push(format!("loadout names: the name natives did not bind: {e}"));
    }
    let all: Vec<crate::weapon::WeaponSpec> = specs.iter().map(|(_, s)| s.clone()).chain(backpack.iter().map(|(s, _)| s.clone())).collect();
    for spec in all {
        match weapon_name(&mut world.vm, &spec) {
            Ok(n) => {
                lines.push(format!("loadout name: {} (prefix {}, title {}) -> {n:?}", spec.definition, spec.prefix.as_deref().unwrap_or("None"), spec.title.as_deref().unwrap_or("None")));
                names.push((spec, n));
            }
            Err(e) => lines.push(format!("loadout name: {}: not built ({e})", spec.definition)),
        }
    }
    drop(world);
    Ok(Built { loadout, specs, lines, backpack, names })
}

/// The name the game's script gives `spec` (decision 2026-12-14-14).
fn weapon_name(vm: &mut ow_vm::api::Vm, spec: &crate::weapon::WeaponSpec) -> Result<String, String> {
    let item = crate::inventory::model::Item {
        slot: None,
        definition: spec.definition.clone(),
        balance: spec.balance.clone(),
        manufacturer: spec.manufacturer.clone(),
        parts: spec
            .parts
            .iter()
            .cloned()
            .chain(spec.prefix.clone().map(|p| ("Prefix".to_string(), p)))
            .chain(spec.title.clone().map(|t| ("Title".to_string(), t)))
            .collect(),
        level: spec.level,
        numbers: None,
        name: None,
    };
    let data = crate::inventory::world_items::definition_data(vm, &item)?;
    let f = vm.find_function("WillowGame.WillowWeapon.GenerateHumanReadableNameFromDefinitionParts").map_err(|e| e.to_string())?;
    // As `WillowWeapon.GetShortHumanReadableName` -> `GetInventoryCardString(False, True, True)`, the item card's
    // title: no manufacturer, the model name, the prefix and title.
    let r = vm.call(f, None, vec![data, Value::Bool(false), Value::Bool(true), Value::Bool(true)]).map_err(|e| e.to_string())?;
    match r.ret {
        Value::Str(s) => Ok(s.to_string()),
        other => Err(format!("a {} for the name", other.kind_name())),
    }
}

/// Lane R4-LOADOUT: the wheel's request when the game's bindings were not read (a run without the world): up asks
/// for the previous weapon, down for the next, as the game's PC devices bind `MouseScrollUp` and `MouseScrollDown`
/// (decision [`RECORD`]).
pub fn wheel_fallback(up: bool) -> &'static str {
    if up { "PreviousWeapon" } else { "NextWeapon" }
}

// ------------------------------------------------------------------------------------------------- switching

/// One readied weapon.
pub struct SlotWeapon {
    /// `QuickSelectSlot`.
    pub slot: u8,
    /// The weapon's definition (type), for the report and the view model.
    pub label: String,
    /// `PutDownTime` x `WeaponSwapTimeMultiplier` and `EquipTime` x it, seconds, before the 0.01 s floor; `None` when
    /// not read (then the floor is used and the report says so).
    pub put_down: Option<f64>,
    pub equip: Option<f64>,
    /// The gun and its ammunition while another weapon is held (the held one's are the play world's).
    stash: Option<(Gun, Option<Ammo>)>,
    /// Lane R9-INVENTORY: a stable identity for the view models and thumbnails (the slot it was built in, or 5 and up
    /// for a backpack weapon), and the weapon's definition-data key (`crate::inventory::world_items::key_of_item`), by
    /// which the world's inventory is matched (`crate::inventory::sync`). `slot` 0 is a weapon in the backpack.
    pub id: u8,
    pub key: String,
}

impl SlotWeapon {
    pub fn new(slot: u8, label: String, put_down: Option<f64>, equip: Option<f64>, gun: Gun, ammo: Option<Ammo>) -> SlotWeapon {
        SlotWeapon { slot, label, put_down, equip, stash: Some((gun, ammo)), id: slot, key: String::new() }
    }

    /// Lane R8-UPINV hook: the evaluated stats while the gun is in its slot (not the held one once taken).
    pub fn stats(&self) -> Option<&crate::weapon::WeaponStats> {
        self.stash.as_ref().and_then(|(g, _)| g.stats().as_ref().ok())
    }

    fn put_down_seconds(&self) -> f64 {
        timer(self.put_down)
    }

    fn equip_seconds(&self) -> f64 {
        timer(self.equip)
    }
}

/// A script timer's length: the time when above 0, else [`MIN_TIMER`].
fn timer(t: Option<f64>) -> f64 {
    match t {
        Some(t) if t > 0.0 && t.is_finite() => t,
        _ => MIN_TIMER,
    }
}

/// The held weapon's switch phase (its `Active`, firing and reloading states are `crate::ammo`'s).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Ready,
    PuttingDown { elapsed: f64, duration: f64 },
    Equipping { elapsed: f64, duration: f64 },
}

/// What happened, for the run's log.
#[derive(Debug, Clone, PartialEq)]
pub enum SwitchEvent {
    /// A request and the weapon it chose (by index), or why it did nothing.
    Requested(Request, Result<usize, &'static str>),
    PutDownStarted { from: usize, seconds: f64 },
    /// Another weapon became pending during a put-down.
    PendingChanged(usize),
    /// `ChangedWeapon`: `from` -> `to` (equal when the put-down was taken back).
    Changed { from: usize, to: usize },
    EquipStarted { weapon: usize, seconds: f64 },
    Equipped(usize),
    /// R during the equip started a reload, which ends the equip.
    EquipEndedByReload(usize),
    /// R refused while switching, and why.
    ReloadRefused(&'static str),
}

/// The counts the report prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SwitchCounts {
    pub requests: u64,
    pub ignored: u64,
    pub put_downs: u64,
    pub changes: u64,
    pub equips_started: u64,
    pub equips_done: u64,
    pub reloads_stopped_by_switch: u64,
    pub equips_ended_by_reload: u64,
    pub reloads_refused: u64,
}

/// The loadout between steps (module documentation, "Switching").
pub struct Loadout {
    pub weapons: Vec<SlotWeapon>,
    /// `Pawn.Weapon` and `InventoryManager.PendingWeapon`, by index into `weapons`.
    held: usize,
    pending: Option<usize>,
    phase: Phase,
    /// The pending fire was cleared and the trigger has stayed held since.
    trigger_masked: bool,
    pub pools: Vec<SharedPool>,
    pub counts: SwitchCounts,
    events: Vec<(u64, SwitchEvent)>,
    /// The last put-down's and equip's lengths, for the view model.
    pub last_put_down: Option<f64>,
    pub last_equip: Option<f64>,
}

impl Loadout {
    /// `weapons` readied, the lowest slot held (module documentation); `None` for no weapon. The held weapon's gun and
    /// ammunition are taken out of its slot: the caller holds them ([`Loadout::take_held`]).
    pub fn new(mut weapons: Vec<SlotWeapon>, pools: Vec<SharedPool>) -> Option<Loadout> {
        weapons.sort_by_key(|w| w.slot);
        // Lane R9-INVENTORY: backpack weapons (slot 0) are kept but never held at the start.
        let held = weapons.iter().position(|w| w.slot > 0)?;
        Some(Loadout {
            weapons,
            held,
            pending: None,
            phase: Phase::Ready,
            trigger_masked: false,
            pools,
            counts: SwitchCounts::default(),
            events: Vec::new(),
            last_put_down: None,
            last_equip: None,
        })
    }

    /// The held weapon's gun and ammunition, out of its slot (once, at the start). BL2_MMO fork (decision
    /// 2026-12-12-08): its ammunition is brought up again here (`InitializeAmmoAfterBringUp`), because the game brings
    /// the held weapon up after the whole inventory is given, so its `AmmoNotInClip` counts the rounds every weapon of
    /// the same pool added (two pistols: 6 / 54, not 6 / 24). UNVERIFIED order in the running game.
    pub fn take_held(&mut self) -> Option<(Gun, Option<Ammo>)> {
        let mut held = self.weapons.get_mut(self.held).and_then(|w| w.stash.take());
        if let Some((_, Some(a))) = held.as_mut() {
            a.bring_up();
        }
        held
    }

    pub fn held(&self) -> usize {
        self.held
    }

    pub fn held_slot(&self) -> u8 {
        self.weapons.get(self.held).map_or(0, |w| w.slot)
    }

    /// Lane R9-INVENTORY: the held weapon's stable identity (its view model's key, [`SlotWeapon::id`]).
    pub fn held_id(&self) -> u8 {
        self.weapons.get(self.held).map_or(0, |w| w.id)
    }

    pub fn pending(&self) -> Option<usize> {
        self.pending
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Putting down or equipping.
    pub fn switching(&self) -> bool {
        self.phase != Phase::Ready
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<(u64, SwitchEvent)> {
        std::mem::take(&mut self.events)
    }

    fn event(&mut self, step: u64, e: SwitchEvent) {
        self.events.push((step, e));
    }

    /// `FillWeaponSwitchSlots`: per slot 1..4, the first weapon holding it.
    fn switch_slots(&self) -> [Option<usize>; 4] {
        let mut out = [None; 4];
        for (i, w) in self.weapons.iter().enumerate() {
            if (1..=QUICK_SLOTS).contains(&w.slot) && out[usize::from(w.slot - 1)].is_none() {
                out[usize::from(w.slot - 1)] = Some(i);
            }
        }
        out
    }

    /// The weapon a request chooses (module documentation), or why none.
    pub fn choose(&self, r: Request) -> Result<usize, &'static str> {
        let slots = self.switch_slots();
        match r {
            Request::Slot(0) => Err("slot 0 does nothing"),
            Request::Slot(n) => self
                .weapons
                .iter()
                .position(|w| w.slot == n)
                .ok_or("no weapon in that slot"),
            Request::Next | Request::Prev => {
                let from = self.pending.unwrap_or(self.held);
                let mut slot = self.weapons.get(from).map_or(0, |w| w.slot);
                for _ in 0..QUICK_SLOTS {
                    slot = match r {
                        Request::Next => if slot == 0 || slot >= QUICK_SLOTS { 1 } else { slot + 1 },
                        _ => if slot <= 1 { QUICK_SLOTS } else { slot - 1 },
                    };
                    if let Some(i) = slots[usize::from(slot - 1)] {
                        return Ok(i);
                    }
                }
                Err("no filled slot")
            }
        }
    }

    /// One request (`SetCurrentWeapon` on the weapon it chooses); `held` is the held weapon's gun and ammunition.
    pub fn request(&mut self, r: Request, held: (&mut Gun, &mut Option<Ammo>), trigger: bool, step: u64) {
        self.counts.requests += 1;
        let chosen = self.choose(r);
        self.event(step, SwitchEvent::Requested(r, chosen));
        let Ok(desired) = chosen else {
            self.counts.ignored += 1;
            return;
        };
        match self.phase {
            Phase::PuttingDown { .. } if desired == self.held => {
                // Made current again at once: `ChangedWeapon` with itself pending, then `Activate`.
                self.pending = Some(desired);
                self.change(held, trigger, step);
            }
            Phase::PuttingDown { .. } => {
                if self.pending != Some(desired) {
                    self.pending = Some(desired);
                    self.event(step, SwitchEvent::PendingChanged(desired));
                }
            }
            _ if desired == self.held => {
                self.counts.ignored += 1;
            }
            _ => {
                self.pending = Some(desired);
                // TryPutDown.
                if let Some(a) = held.1.as_mut() {
                    if a.reloading() {
                        self.counts.reloads_stopped_by_switch += 1;
                    }
                    a.put_down(step);
                }
                let seconds = self.weapons[self.held].put_down_seconds();
                self.phase = Phase::PuttingDown { elapsed: 0.0, duration: seconds };
                self.counts.put_downs += 1;
                self.last_put_down = Some(seconds);
                self.event(step, SwitchEvent::PutDownStarted { from: self.held, seconds });
            }
        }
    }

    /// `ChangedWeapon`: the pending weapon made current, its ammunition brought up, and its equip started.
    fn change(&mut self, held: (&mut Gun, &mut Option<Ammo>), trigger: bool, step: u64) {
        let from = self.held;
        let to = self.pending.take().unwrap_or(from);
        if to != from {
            let out = (
                std::mem::replace(held.0, Gun::new(Err(NotYet::not_read("a weapon in the middle of a switch", RECORD)))),
                held.1.take(),
            );
            self.weapons[from].stash = Some(out);
            if let Some((g, a)) = self.weapons[to].stash.take() {
                *held.0 = g;
                *held.1 = a;
            }
            self.held = to;
        }
        self.counts.changes += 1;
        self.event(step, SwitchEvent::Changed { from, to });
        // ClearAllPendingFire: a trigger held now does not fire the new weapon until pressed again.
        self.trigger_masked = trigger;
        if let Some(a) = held.1.as_mut() {
            a.bring_up();
        }
        let seconds = self.weapons[to].equip_seconds();
        self.phase = Phase::Equipping { elapsed: 0.0, duration: seconds };
        self.counts.equips_started += 1;
        self.last_equip = Some(seconds);
        self.event(step, SwitchEvent::EquipStarted { weapon: to, seconds });
    }

    /// One step of `dt`: the put-down's and the equip's timers. Returns the trigger the ammunition and the gun may see.
    pub fn step(&mut self, held: (&mut Gun, &mut Option<Ammo>), trigger: bool, dt: f64, step: u64) -> bool {
        match self.phase {
            Phase::PuttingDown { elapsed, duration } => {
                let elapsed = elapsed + dt;
                if elapsed + READY >= duration {
                    self.change(held, trigger, step);
                } else {
                    self.phase = Phase::PuttingDown { elapsed, duration };
                }
            }
            Phase::Equipping { elapsed, duration } => {
                let elapsed = elapsed + dt;
                if elapsed + READY >= duration {
                    self.phase = Phase::Ready;
                    self.counts.equips_done += 1;
                    self.event(step, SwitchEvent::Equipped(self.held));
                    if let Some(a) = held.1.as_mut() {
                        a.equipped(step);
                    }
                } else {
                    self.phase = Phase::Equipping { elapsed, duration };
                }
            }
            Phase::Ready => {}
        }
        if !trigger {
            self.trigger_masked = false;
        }
        trigger && !self.trigger_masked && self.phase == Phase::Ready
    }

    /// R while switching (module documentation): refused during a put-down; during the equip, a reload the weapon
    /// allows starts and ends the equip.
    pub fn reload_while_switching(&mut self, ammo: &mut Option<Ammo>, step: u64) {
        match self.phase {
            Phase::PuttingDown { .. } => {
                self.counts.reloads_refused += 1;
                self.event(step, SwitchEvent::ReloadRefused("putting down (CanPerformAction is false)"));
            }
            Phase::Equipping { .. } => {
                if let Some(a) = ammo.as_mut() {
                    a.step(false, true, 0.0, step);
                    if a.reloading() {
                        self.phase = Phase::Ready;
                        self.counts.equips_ended_by_reload += 1;
                        self.event(step, SwitchEvent::EquipEndedByReload(self.held));
                    }
                }
            }
            Phase::Ready => {}
        }
    }

    /// Lane R5-MELEE-GRENADE hook: a shared weapon action (`crate::melee`) ended that had interrupted the equip:
    /// `WeaponBusy.FinishedWeaponAction` enters `WeaponEquipping` again, whose equip runs from its full time (UNVERIFIED
    /// that its timer restarts in `BeginState`).
    pub fn restart_equip(&mut self, step: u64) {
        if let Phase::Equipping { .. } = self.phase {
            let seconds = self.weapons[self.held].equip_seconds();
            self.phase = Phase::Equipping { elapsed: 0.0, duration: seconds };
            self.counts.equips_started += 1;
            self.last_equip = Some(seconds);
            self.event(step, SwitchEvent::EquipStarted { weapon: self.held, seconds });
        }
    }

    /// Lane R5-MELEE-GRENADE hook: putting down (a shared weapon action may not start: `CanPerformAction` is false).
    pub fn putting_down(&self) -> bool {
        matches!(self.phase, Phase::PuttingDown { .. })
    }

    /// Lane R5-MELEE-GRENADE hook: equipping.
    pub fn equipping(&self) -> bool {
        matches!(self.phase, Phase::Equipping { .. })
    }

    /// The label of weapon `i` (slot and type).
    pub fn label(&self, i: usize) -> String {
        self.weapons.get(i).map_or_else(|| format!("weapon {i}"), |w| if w.slot == 0 { format!("backpack ({})", w.label) } else { format!("slot {} ({})", w.slot, w.label) })
    }

    /// One event's log text.
    pub fn event_text(&self, e: &SwitchEvent) -> String {
        let f = |x: f64| ow_core::fmt::fmt_f(x, 4);
        let r = |r: &Request| match r {
            Request::Slot(n) => format!("slot {n}"),
            Request::Next => "next weapon".to_string(),
            Request::Prev => "previous weapon".to_string(),
        };
        match e {
            SwitchEvent::Requested(q, Ok(i)) => format!("request {}: {}", r(q), self.label(*i)),
            SwitchEvent::Requested(q, Err(why)) => format!("request {}: nothing ({why})", r(q)),
            SwitchEvent::PutDownStarted { from, seconds } => format!("put-down of {} started, {} s", self.label(*from), f(*seconds)),
            SwitchEvent::PendingChanged(i) => format!("pending weapon now {}", self.label(*i)),
            SwitchEvent::Changed { from, to } if from == to => format!("put-down taken back: {} again (ChangedWeapon)", self.label(*to)),
            SwitchEvent::Changed { from, to } => format!("changed weapon {} -> {} (ChangedWeapon)", self.label(*from), self.label(*to)),
            SwitchEvent::EquipStarted { weapon, seconds } => format!("equip of {} started, {} s", self.label(*weapon), f(*seconds)),
            SwitchEvent::Equipped(i) => format!("{} equipped (WeaponEquipped)", self.label(*i)),
            SwitchEvent::EquipEndedByReload(i) => format!("equip of {} ended by a reload (R)", self.label(*i)),
            SwitchEvent::ReloadRefused(why) => format!("R refused: {why}"),
        }
    }

    /// The summary line.
    pub fn summary(&self) -> String {
        let c = &self.counts;
        format!(
            "holding {} ({:?}); requests {} (did nothing {}), put-downs {} (reloads stopped {}), changes {}, equips \
             started {} done {} (ended by a reload {}), R refused while switching {}",
            self.label(self.held),
            self.phase,
            c.requests,
            c.ignored,
            c.put_downs,
            c.reloads_stopped_by_switch,
            c.changes,
            c.equips_started,
            c.equips_done,
            c.equips_ended_by_reload,
            c.reloads_refused
        )
    }
}

#[cfg(test)]
mod tests;
