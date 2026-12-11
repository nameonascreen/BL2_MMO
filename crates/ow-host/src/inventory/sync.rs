//! Lane R9-INVENTORY (BL2_MMO fork, AI-assisted, Claude Code). The world's inventory back into play: what the game's
//! script did in the world's inventory manager (an equip from the backpack, a swap of quick slots, a weapon sent to
//! the backpack or dropped) moves the play loadout's weapons (`crate::loadout`) to the same slots, and the weapon the
//! world's pawn holds becomes the one play holds. Decision: [`crate::inventory::RECORD_R9`].
//!
//! **How.** The world thread publishes its manager as plain data each tick (`world_items::WorldInventory`: each
//! weapon's definition-data key, `QuickSelectSlot`, readied flag and mark, and the key of the pawn's `Weapon`). On
//! each play step, when that has changed ([`apply`]):
//! - each loadout weapon takes the slot of a world weapon with the same key (matched one to one, readied first); a
//!   loadout weapon with no readied match goes to the backpack (slot 0), and one with no match at all (dropped) too;
//! - when the world's pawn holds a weapon whose loadout weapon is not the one play holds, play asks for that weapon's
//!   slot (`Request::Slot`), so the loadout's own switch (put-down, equip, view model) runs; when the held weapon left
//!   its slot and the world holds none, the lowest filled slot is asked for.
//!
//! The rules are the host's mirror of the world's state, not the game's (the game has one inventory, not two).
//! UNVERIFIED.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::loadout::{Loadout, Request};

use super::world_items::{WorldInventory, part_field};

/// A loadout weapon file's identity, as [`super::world_items::key_of_item`] makes it from an inventory item.
pub fn key_of_spec(spec: &crate::weapon::WeaponSpec) -> String {
    let mut parts: Vec<String> = spec.parts.iter().map(|(s, p)| format!("{}={}", part_field(s), p)).collect();
    parts.sort();
    format!("{}|{}|{}", spec.definition, spec.balance.as_deref().unwrap_or("None"), parts.join("|")).to_ascii_lowercase()
}

static SEEN: AtomicU64 = AtomicU64::new(0);
/// Lane R11-INVENTORY: each loadout weapon's key and view-model id, as the last [`apply`] saw them.
static KEY_IDS: Mutex<Vec<(String, u8)>> = Mutex::new(Vec::new());

/// Lane R11-INVENTORY: the view-model id of the loadout weapon with `key` (a dropped pickup's gun).
pub fn id_of_key(key: &str) -> Option<u8> {
    KEY_IDS.lock().ok()?.iter().find(|(k, _)| k == key).map(|(_, id)| *id)
}
static SLOT_IDS: Mutex<Vec<(u8, u8)>> = Mutex::new(Vec::new());

/// The view-model id ([`crate::loadout::SlotWeapon::id`]) of the weapon in quick slot `slot`, as the last
/// [`apply`] left it; the slot itself before any (the ids start as the slots).
pub fn id_in_slot(slot: u8) -> u8 {
    SLOT_IDS.lock().ok().and_then(|g| g.iter().find(|(s, _)| *s == slot).map(|(_, id)| *id)).unwrap_or(slot)
}

/// The slot-to-id table's generation (it changes when [`apply`] moved something), for the thumbnails' re-layout.
pub fn generation() -> u64 {
    SEEN.load(Ordering::Relaxed)
}

/// What one [`apply`] did, for the run's log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    pub moved: Vec<String>,
    pub request: Option<Request>,
}

/// The slots `world` gives the loadout's weapons (index into `weapons` -> slot), by the module's matching rule.
pub fn slots_for(keys: &[(String, u8)], world: &WorldInventory) -> Vec<u8> {
    let mut used = vec![false; world.items.len()];
    let mut out = vec![0u8; keys.len()];
    // Readied matches first, then the backpack's.
    for pass in [true, false] {
        for (i, (key, _)) in keys.iter().enumerate() {
            if pass && out[i] != 0 {
                continue;
            }
            let found = world
                .items
                .iter()
                .enumerate()
                .find(|(j, w)| !used[*j] && w.key == *key && (w.readied && w.slot > 0) == pass);
            if let Some((j, w)) = found {
                used[j] = true;
                if pass {
                    out[i] = w.slot;
                }
            }
        }
    }
    out
}

/// Applies the world's inventory to `loadout` when it changed since the last call (module documentation).
pub fn apply(loadout: &mut Loadout) -> Option<Applied> {
    if let Ok(mut g) = KEY_IDS.lock() {
        *g = loadout.weapons.iter().map(|w| (w.key.clone(), w.id)).collect(); // Lane R11-INVENTORY
    }
    let world = super::world_items::world_inventory()?;
    if world.generation == SEEN.load(Ordering::Relaxed) {
        return None;
    }
    SEEN.store(world.generation, Ordering::Relaxed);
    let keys: Vec<(String, u8)> = loadout.weapons.iter().map(|w| (w.key.clone(), w.slot)).collect();
    if keys.iter().all(|(k, _)| k.is_empty()) {
        return None;
    }
    let slots = slots_for(&keys, &world);
    let mut out = Applied::default();
    let held_before = loadout.held();
    for (w, slot) in loadout.weapons.iter_mut().zip(slots) {
        if w.slot != slot {
            out.moved.push(format!("{} slot {} -> {}", w.label, w.slot, slot));
            w.slot = slot;
        }
    }
    if let Ok(mut g) = SLOT_IDS.lock() {
        *g = loadout.weapons.iter().filter(|w| w.slot > 0).map(|w| (w.slot, w.id)).collect();
    }
    let held_key = world.held.clone();
    let wanted = held_key.and_then(|k| loadout.weapons.iter().position(|w| w.key == k && w.slot > 0));
    out.request = match wanted {
        Some(i) if i != held_before => Some(Request::Slot(loadout.weapons[i].slot)),
        Some(_) => None,
        None if loadout.weapons.get(held_before).is_some_and(|w| w.slot == 0) => {
            loadout.weapons.iter().filter(|w| w.slot > 0).map(|w| w.slot).min().map(Request::Slot)
        }
        None => None,
    };
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::world_items::HeldItem;
    use super::*;

    fn held(key: &str, slot: u8, readied: bool) -> HeldItem {
        HeldItem { key: key.into(), slot, readied, mark: 1, in_backpack: !readied }
    }

    #[test]
    fn readied_matches_take_their_slots_and_the_rest_go_to_the_backpack() {
        let keys = vec![("a".to_string(), 1), ("b".to_string(), 2), ("c".to_string(), 0)];
        let world = WorldInventory { items: vec![held("c", 1, true), held("a", 0, false), held("b", 2, true)], held: Some("c".into()), generation: 1 };
        assert_eq!(slots_for(&keys, &world), vec![0, 2, 1]);
    }

    #[test]
    fn two_weapons_of_one_key_are_matched_one_to_one() {
        let keys = vec![("a".to_string(), 1), ("a".to_string(), 0)];
        let world = WorldInventory { items: vec![held("a", 0, false), held("a", 2, true)], held: None, generation: 1 };
        assert_eq!(slots_for(&keys, &world), vec![2, 0]);
    }
}
