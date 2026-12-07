//! Owner: lane V5-OUTLINE (BL2_MMO fork, visual parity plan). The module root of the host's post-process passes:
//! passes that run over what the scene pass drew, as the entries of UE3's post-process chain run over the scene.
//! Today it holds BL2's edge detection, the black ink outlines ([`outline`]), and (lane V5-GRADE) the colour grade
//! ([`grade`]).
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-12/2026-12-06-10-ink-outlines-*`.

pub mod grade; // Lane V5-GRADE: the colour grade (crate::post::grade)
pub mod outline;
