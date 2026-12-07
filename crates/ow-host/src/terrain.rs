//! Owner: BL2_MMO fork, visual parity lanes V2-TERRAIN*. Terrain drawing beyond the height-field mesh of
//! [`crate::draw::terrain_mesh`]: [`layers`] blends every layer by its weight maps (lane V2-TERRAINLAYERS);
//! [`light`] applies each component's light map and shadow map (lane V2-TERRAINLIGHT).
//!
//! AI-assisted (Claude Code). BL2_MMO fork.

pub mod layers;
pub mod light;
