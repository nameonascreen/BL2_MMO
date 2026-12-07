//! Owner: lane V5-OUTLINE (BL2_MMO fork, visual parity plan). The module root of the host's post-process passes:
//! passes that run over what the scene pass drew, as the entries of UE3's post-process chain run over the scene.
//! Lane V5-CHAIN: [`chain`] is the framework: the game's chain and the levels' post-process settings read, blended
//! for the camera, and the ordered passes on the HDR scene target; BL2's edge detection, the black ink outlines
//! ([`outline`]), is its one ported entry.
//!
//! AI-assisted (Claude Code). Decisions: `docs/decisions/2026-12/2026-12-06-10-ink-outlines-*` and the V5-CHAIN one.

pub mod bloom; // Lane V5-BLOOM: the Uber entry's bloom
pub mod chain;
pub mod outline;
