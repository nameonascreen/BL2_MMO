//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). The inventory screen, ported from upstream BL2_ReBased's
//! inventory work (upstream commits credited in [`RECORD`]) and adapted to the fork: the game's own StatusMenu movie,
//! opened by the game's script ([`status_menu`]), the fork's loadout as the items it shows ([`model`]), and 3D weapon
//! thumbnails from the fork's own weapon view models ([`thumbs`]).
//!
//! Tools: bl-sdk live reads and REA are not installed on this machine, and there is no Ghidra here; nothing was read
//! from the running game or decoded with them, and nothing stands in for them. Every rule here is **UNVERIFIED** in
//! the running game.

pub mod actions; // Lane R9-INVENTORY: menu keys from headless play scripts
pub mod feed;
pub mod gear; // Lane R10-INVENTORY: shields, grenade mods, class mods and relics from the loadout file
pub mod layer;
pub mod list; // Lane R9-INVENTORY: the StatusMenu's backpack list natives
pub mod model;
pub mod status_menu;
pub mod sync; // Lane R9-INVENTORY: the world's inventory back into the play loadout
pub mod thumbs;
pub mod natives_r10; // Lane R10-INVENTORY: the natives the R10 paths stop at
pub mod natives_r11; // Lane R11-INVENTORY: the gear, drop and pick-up natives
pub mod pickups; // Lane R11-INVENTORY: the world's dropped pickups drawn in play
pub mod item_stats; // BL2_MMO fork: a shield's card rows (decision 2026-12-11-20)
pub mod item_draw; // BL2_MMO fork: dropped items that are not weapons drawn with their own mesh
pub mod natives; // Lane R9-INVENTORY: stand-ins for the natives the inventory's script paths stop at
pub mod world_items; // Lane R9-INVENTORY: the loadout's weapons in the world's inventory manager

/// The decision file of this lane.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-10-port-upstream-inventory-ui-onto-the-game-s-statusmenu.md";

/// Lane R9-INVENTORY: the decision file of the world inventory and the script-filled StatusMenu.
pub const RECORD_R9: &str = "docs/decisions/2026-12/2026-12-10-01-the-world-s-inventory-manager-holds-the-loadout-s-weapons.md";

/// Lane R11-INVENTORY: the decision file of the gear slots, drop and pick-up.
pub const RECORD_R11: &str = "docs/decisions/2026-12/2026-12-10-04-the-inventory-s-gear-slots-drop-and-pick-up.md";
/// Lane R10-INVENTORY: the decision file of the backpack list, unequip, names, drop and pick-up, and gear.
pub const RECORD_R10: &str = "docs/decisions/2026-12/2026-12-10-03-the-inventory-s-backpack-list-unequip-drop-names-and-gear.md";
