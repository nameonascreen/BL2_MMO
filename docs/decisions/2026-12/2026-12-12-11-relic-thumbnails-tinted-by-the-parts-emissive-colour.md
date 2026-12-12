## 2026-12-12: Relic thumbnails tinted by the parts' emissive colour

AI-assisted (Claude Code).

## Problem

The relic thumbnail (decision 2026-12-12-10) drew plain grey. Its gestalt mesh's material,
`Item_Artifacts.Materials.Mat_ItemArtifact`, references no texture: its diffuse is a 128-grey constant, and its two
vector-parameter expressions are set from the parts. `GD_Artifacts.Body.Body_Aggression` sets `p_EmissiveColor`
(orange) and `Ring_ScaleSpeedOffset`.

## Decision

In the view model, a drawn part's `p_EmissiveColor` (clamped to 0..1) becomes the tint of the gun piece's untextured
sections. This approximates the material's emissive look with a flat colour. UNVERIFIED: the material's real shading
(and the ring animation the second parameter drives) is not built. Guns are unchanged: their parts set no
`p_EmissiveColor`, and their sections are textured.

## Verified (host)

Windowed Sanctuary run, R10 loadout: the Aggression relic in the equipped slot draws orange. The other gear and the
guns look as before.
