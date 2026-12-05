//! Saves: the `PlayerSaveGame` model, load order and save triggers (lane W7-SAVE). The on-disk format: the BL2_MMO
//! fork reads and writes the player's own PC `.sav` files (maintainer decision 2026-12-05-01, settling D9 for the
//! fork): [`sav`] is the file's layers, [`proto`] its message.
//!
//! Engine-agnostic gameplay rules. Each rule keeps the evidence label it has in `docs/verification/` (verified
//! how, or UNVERIFIED); porting a rule does not change what is known about it.
//!
//! Scaffold (W0-SCAFFOLD): every module file exists with its owner lane named in its header; lanes fill their
//! own files and never edit this `lib.rs` (architecture section 2.3).

pub mod model;
pub mod proto;
pub mod sav;
