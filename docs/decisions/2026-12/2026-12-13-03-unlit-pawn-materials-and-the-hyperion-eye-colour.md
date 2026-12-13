## 2026-12-13: Unlit pawn materials and the Hyperion eye colour

AI-assisted (Claude Code).

**Context.** Claptrap's eye lens (`Char_ClapTrap.Materials.Mati_ClapTrapLensTeal`, parent
`Common_Materials.Hyperion.Master_HyperionEye`) was drawn in the pawn's flat dark colour: "no diffuse candidate".
His face therefore read as his back, and the decision 2026-12-13-01 note wrongly suggested that pawn meshes might
face backwards.

The facing was checked against the data instead:
- His mesh component has rotation 0.
- The component-then-actor composition is the one already checked for static meshes.
- His animation clips' root rotation equals the bind root (q and −q).
- The eye section's bind-pose centroid is at mesh +X (x 38.5, y ≈ 0, z 89), so his front is his actor's forward. His
  AnimTree pose keeps it there.
- In the intro clip his body turns to mesh +Y. Under the stage mark's yaw, that ends his clip facing the scene's snow
  clumps and snow-impact effects, his dig spot. This fits descriptions of the opening, in which Claptrap is digging
  in the snow when he finds the player.

So no pawn facing is changed. The open item in decision 2026-12-13-01 is closed by this reading. That BL2 applies
the stage mark's yaw unchanged is still UNVERIFIED.

**Decision (BL2_MMO fork; host code only).**

- **Unlit sections.** A pawn, weapon or item section whose material is unlit (`MLM_Unlit`) is drawn without
  lighting: its colour times its texture, with no exposure and with fog. This is the scene shader's rule for unlit
  materials, mirrored in the skin shader as a section flag (`SectionLook::unlit`, `Section.flags.z`).
  - It changes every unlit material drawn by the skin shader, not only the eye.
- **Unlit colour.** An unlit material with no texture candidate takes its colour from a named vector parameter of its
  chain (`look::UNLIT_COLOURS`): `p_EyeColorA`, the first and brightest of `Master_HyperionEye`'s five eye colours.
  For Claptrap that is linear (0.073, 1.35, 1.34), teal.
  - The master's graph is stripped: only its parameters survive, along with the flare and centre-fade textures in
    its cooked list. How the five colours and the textures combine (the lens's radial look) is not read, so the
    lens is drawn in one colour. This is a reading of the parameter name, UNVERIFIED.
- `OW_MATERIAL_TRACE=1` prints the library and chain readings of each material that has no diffuse candidate.

**Verified.** In the host (xvfb window):
- Claptrap's sections report `1 textured, 1 unlit colour (p_EyeColorA)`.
- In the Bullymong and Claptrap scene (`InterpData_11`, forced), the eye the Bullymong holds draws as a teal lens.
- `cargo test -p ow-host`: 716 passed.

**Not verified.** The lens's radial gradient, and the eye colours B to E. Nothing has been checked in the running
game.
