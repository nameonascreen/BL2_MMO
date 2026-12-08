//! Owner: lane V5-OUTLINE (BL2_MMO fork, visual parity plan). The module root of the host's post-process passes:
//! passes that run over what the scene pass drew, as the entries of UE3's post-process chain run over the scene.
//! Lane V5-CHAIN: [`chain`] is the framework: the game's chain and the levels' post-process settings read, blended
//! for the camera, and the ordered passes on the HDR scene target; BL2's edge detection, the black ink outlines
//! ([`outline`]), is its first ported entry. Lane V5-GRADE (joined with V5-CHAIN): the colour grade ([`grade`]), a
//! pass in the chain's Uber slot.
//!
//! AI-assisted (Claude Code). Decisions: `docs/decisions/2026-12/2026-12-06-10-ink-outlines-*`, the V5-CHAIN one and
//! the V5-GRADE ones.

pub mod bloom; // Lane V5-BLOOM: the Uber entry's bloom
pub mod aa; // Lane V5-AA: the chain's FXAA entry (crate::post::aa)
pub mod chain;
pub mod dof; // Lane V5-DOF: depth of field and ambient occlusion (crate::post::dof)
pub mod grade; // Lane V5-GRADE: the colour grade (crate::post::grade)
pub mod outline;
pub mod screen; // Lane V5-SCREENFX: screen overlays (crate::post::screen)
