//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). The inventory screen, ported from upstream BL2_ReBased's
//! inventory work (upstream commits credited in [`RECORD`]) and adapted to the fork: the game's own StatusMenu movie,
//! opened by the game's script ([`status_menu`]), the fork's loadout as the items it shows ([`model`]), and 3D weapon
//! thumbnails from the fork's own weapon view models ([`thumbs`]).
//!
//! Tools: bl-sdk live reads and REA are not installed on this machine, and there is no Ghidra here; nothing was read
//! from the running game or decoded with them, and nothing stands in for them. Every rule here is **UNVERIFIED** in
//! the running game.

pub mod feed;
pub mod layer;
pub mod model;
pub mod status_menu;
pub mod thumbs;

/// The decision file of this lane.
pub const RECORD: &str = "docs/decisions/2026-12/2026-12-09-10-port-upstream-inventory-ui-onto-the-game-s-statusmenu.md";
