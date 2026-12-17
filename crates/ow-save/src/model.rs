//! Owner: lane W7-SAVE; BL2_MMO fork (AI-assisted, Claude Code). What the save message's fields mean, as far as they
//! are checked. The numbers below were read from the maintainer's own two PC saves (kept under `local/`, never
//! committed), each by what its value shows:
//!
//! - 1: the `PlayerClassDefinition` path (a class path in both saves).
//! - 2: `ExpLevel`, 3: `ExpPoints` (a level and an experience total that go together in both saves).
//! - 7: `PlaythroughsCompleted` (1 for the save that had finished the first playthrough, 0 for the other).
//! - 19: `UIPreferences`, a message whose field 1 is the name the player gave the character.
//! - 20: `SaveGameId` (the number in the file's name, in both).
//! - 26: `LastSavedDate`, `yyyymmddhhmmss` text.
//! - 35: `AppliedCustomizations` (BL2_MMO fork, decision 2026-12-14-05), repeated text: customization definition
//!   paths, `"0"` for an empty slot (five entries in the maintainer's Siren save: a head first, a skin last).
//!
//! UNVERIFIED (named by a plausible reading only, not used for anything that changes play): 25 `TotalPlayTime` in
//! seconds, 17 `LastVisitedTeleporter`. Every other field is kept as it is and written back unchanged.

use crate::proto::{Message, Wire};

// BL2_MMO fork, read in both of the maintainer's saves by what the values show (each nested field in the order the
// struct declares its members, which the values agree with):
// - 6: `CurrencyOnHand`, packed varints, 13 of them (the currency table's size);
// - 8: `SkillData`, one message per skill: 1 the skill definition path, 2 `Grade`, 3 `GradePoints`, 4
//   `EquippedSlotIndex`;
// - 11: `ResourceData`, one message per resource: 1 the resource path, 2 its pool definition path, 3 `Amount` (a
//   32-bit float), 4 `UpgradeLevel`;
// - 13: `InventorySlotData`: 1 `InventorySlotMax_Misc`, 2 `WeaponReadyMax`, 3 `NumQuickSlotsFlourished`.
// - 18: `MissionPlaythroughs`, one message per playthrough in order (no playthrough number field): 2
//   `ActiveMission` (a mission path, or empty), 3 one `MissionData` entry per mission: 1 the mission path, 2 `Status`,
//   5 `ObjectivesProgress` (packed varints, one per `ObjectiveDefs` entry), 6 the active objective set as an index
//   into `ObjectiveSetDefs` (a completed mission names its last set), 11 `GameStage`; 8 and 10 read as
//   `bNeedsRewards` and `bHeardKickoff` (UNVERIFIED pairing: 8 is 0 on every mission, 10 is 1 on about half), 3 and 4
//   are 0 on every mission (taken as DLC fields, kept as they are).
pub const MISSION_PLAYTHROUGHS: u32 = 18;
pub const CURRENCY_ON_HAND: u32 = 6;
pub const SKILL_DATA: u32 = 8;
pub const RESOURCE_DATA: u32 = 11;
pub const INVENTORY_SLOT_DATA: u32 = 13;

pub const CLASS: u32 = 1;
pub const EXP_LEVEL: u32 = 2;
pub const EXP_POINTS: u32 = 3;
pub const PLAYTHROUGHS_COMPLETED: u32 = 7;
/// The stations the character has visited, one name per field (repeated; read in both of the maintainer's saves:
/// a list of station names, the last-visited one among them).
pub const VISITED_TELEPORTERS: u32 = 16;
pub const LAST_VISITED_TELEPORTER: u32 = 17;
/// The world discovery areas the character has been in, one message per field (repeated: 1 the area's name, 2 a flag
/// the game names `HasBeenUncovered`; read in the maintainer's save: names like `SANCTUARY_PWDA_0`, the flag 0 in all).
pub const WORLD_DISCOVERY_LIST: u32 = 30;
/// The playthrough the character last played (0 normal, 1 True Vault Hunter Mode, 2 Ultimate; a varint; read in the
/// maintainer's save as 1, the playthrough whose mission record holds the tracked mission). Its neighbours there agree
/// with this numbering: 46 holds map names (`FullyExploredAreas`), 56 a bank size, 53/54 the packed items.
pub const LAST_PLAYTHROUGH_NUMBER: u32 = 49;
pub const UI_PREFERENCES: u32 = 19;
pub const UI_CHARACTER_NAME: u32 = 1;
pub const SAVE_GAME_ID: u32 = 20;
pub const TOTAL_PLAY_TIME: u32 = 25;
pub const LAST_SAVED_DATE: u32 = 26;
/// BL2_MMO fork (decision 2026-12-15-09): 36, `BlackMarketUpgrades`, packed varints, one level per upgrade in the
/// globals' `BlackMarketUpgrades` order (in the maintainer's save nine values whose first seven are the seven
/// ammo levels the resource entries carry, in the black market's assault rifle, pistol, SMG, shotgun, rocket launcher,
/// sniper, grenade order).
pub const BLACK_MARKET_UPGRADES: u32 = 36;

/// What the character list shows of one save (module notes for each field's evidence).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveSummary {
    pub class: String,
    pub level: i32,
    pub exp: i32,
    pub playthroughs_completed: i32,
    pub name: String,
    pub save_id: i32,
    pub last_saved: String,
    /// UNVERIFIED reading.
    pub play_time: i32,
    /// UNVERIFIED reading.
    pub teleporter: String,
}

fn int(m: &Message, n: u32) -> i32 {
    m.varint(n).map_or(0, |v| v as i64 as i32)
}

impl SaveSummary {
    /// The summary of a save message; a field the message lacks gives its zero.
    pub fn of(m: &Message) -> SaveSummary {
        SaveSummary {
            class: m.text(CLASS).unwrap_or_default(),
            level: int(m, EXP_LEVEL),
            exp: int(m, EXP_POINTS),
            playthroughs_completed: int(m, PLAYTHROUGHS_COMPLETED),
            name: m.message(UI_PREFERENCES).and_then(|p| p.text(UI_CHARACTER_NAME)).unwrap_or_default(),
            save_id: int(m, SAVE_GAME_ID),
            last_saved: m.text(LAST_SAVED_DATE).unwrap_or_default(),
            play_time: int(m, TOTAL_PLAY_TIME),
            teleporter: m.text(LAST_VISITED_TELEPORTER).unwrap_or_default(),
        }
    }
}

/// BL2_MMO fork (decision 2026-12-14-07): field 53, the packed items, and field 54, the packed weapons. Each is a
/// message: 1 the serial number (`crate::sav::serial`), 2 the quick slot (0 the backpack, 1-4 the equipped slots, by
/// the maintainer's save: four weapons hold 1 to 4), 3 the mark (UNVERIFIED by name).
pub const PACKED_ITEMS: u32 = 53;
pub const PACKED_WEAPONS: u32 = 54;

/// One packed weapon or item of a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packed {
    pub serial: Vec<u8>,
    pub quick_slot: u32,
    pub mark: u32,
}

/// The packed entries of field `field` ([`PACKED_ITEMS`] or [`PACKED_WEAPONS`]); an entry that is not a message is
/// left out.
pub fn packed(m: &Message, field: u32) -> Vec<Packed> {
    m.all(field)
        .filter_map(|w| match w {
            Wire::Bytes(b) => Message::parse(b).ok(),
            _ => None,
        })
        .map(|e| Packed {
            serial: match e.get(1) {
                Some(Wire::Bytes(s)) => s.clone(),
                _ => Vec::new(),
            },
            quick_slot: match e.get(2) {
                Some(Wire::Varint(v)) => *v as u32,
                _ => 0,
            },
            mark: match e.get(3) {
                Some(Wire::Varint(v)) => *v as u32,
                _ => 0,
            },
        })
        .collect()
}

/// BL2_MMO fork (decision 2026-12-14-12): one packed item (field 53). Its message differs from a weapon's: 1 the serial,
/// 2 the quantity (signed; the maintainer's saves hold entries with a negative one, which are not backpack items), 3
/// equipped (1 or 0), 4 the mark. Read from the maintainer's saves: four entries equipped, one per gear slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedItem {
    pub serial: Vec<u8>,
    pub quantity: i64,
    pub equipped: bool,
    pub mark: u32,
}

/// The packed items of field 53 ([`PackedItem`]); an entry that is not a message is left out.
pub fn packed_items(m: &Message) -> Vec<PackedItem> {
    m.all(PACKED_ITEMS)
        .filter_map(|w| match w {
            Wire::Bytes(b) => Message::parse(b).ok(),
            _ => None,
        })
        .map(|e| {
            let int = |n: u32| match e.get(n) {
                Some(Wire::Varint(v)) => *v,
                _ => 0,
            };
            PackedItem {
                serial: match e.get(1) {
                    Some(Wire::Bytes(s)) => s.clone(),
                    _ => Vec::new(),
                },
                quantity: int(2) as i64,
                equipped: int(3) != 0,
                mark: int(4) as u32,
            }
        })
        .collect()
}

/// BL2_MMO fork (decision 2026-12-14-05): field 35, the applied customization definitions (module notes).
pub const APPLIED_CUSTOMIZATIONS: u32 = 35;

/// The save's applied customization definition paths, empty slots (`"0"` or empty) left out.
pub fn applied_customizations(m: &Message) -> Vec<String> {
    m.texts(APPLIED_CUSTOMIZATIONS).into_iter().filter(|t| !t.is_empty() && t != "0").collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Wire;

    #[test]
    fn a_summary_reads_the_checked_fields() {
        let mut prefs = Message::default();
        prefs.set(UI_CHARACTER_NAME, Wire::Bytes(b"Invented".to_vec()));
        let mut m = Message::default();
        m.set(CLASS, Wire::Bytes(b"Pkg.Invented.Class".to_vec()));
        m.set(EXP_LEVEL, Wire::Varint(12));
        m.set(UI_PREFERENCES, Wire::Bytes(prefs.encode()));
        m.set(SAVE_GAME_ID, Wire::Varint(3));
        m.set(LAST_SAVED_DATE, Wire::Bytes(b"20000102030405".to_vec()));
        let s = SaveSummary::of(&m);
        assert_eq!((s.class.as_str(), s.level, s.name.as_str(), s.save_id), ("Pkg.Invented.Class", 12, "Invented", 3));
        assert_eq!(s.exp, 0);
    }

    #[test]
    fn applied_customizations_skip_empty_slots() {
        let mut m = Message::default();
        let v = ["Pkg.Invented.Head", "0", "", "Pkg.Invented.Skin"];
        m.set_all(APPLIED_CUSTOMIZATIONS, v.iter().map(|t| Wire::Bytes(t.as_bytes().to_vec())).collect());
        assert_eq!(applied_customizations(&m), ["Pkg.Invented.Head", "Pkg.Invented.Skin"]);
    }
}
