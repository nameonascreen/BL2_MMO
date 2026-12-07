## 2026-12-07: Combat effects from the definitions

AI-assisted (Claude Code). BL2_MMO fork.

Lane V4-COMBATFX of `docs/fork/VISUAL_PARITY_PLAN.md`. New module `crates/ow-host/src/particles/combat.rs` (with
`combat_tests.rs`); small marked hooks in `particles/mod.rs` (the module), `weapon.rs` (`ShotHit::source`, the hit
brush's placement ordinal), `play.rs` (`PlayDrawer::with_combat`: each recorded shot's events spawned after the
particles step; the census at the run's end), `main.rs` (the table read when a weapon is named: `--weapon` or
`OW_COMBAT_WEAPON`, a shield from `OW_COMBAT_SHIELD`) and `capture.rs` (`OW_CAPTURE_FX`).

Tools: bl-sdk live reads and REA are not installed on this machine, and no real-game session was asked for. The
evidence is the installed packages read with `ow-package --def-dump` / `--behavior-dump` and this repository's
readers, and the host's own tests and captures. **Everything below is UNVERIFIED against the running game** ("the host
drew this").

### What names what (read from the packages)

- **Muzzle flash**: `WeaponTypeDefinition.MuzzleFlashPSTemplates` is an `EffectCollectionDefinition`; its
  `ParticleEffects` entries are `{Expression, ParticleEffect}`. The test pistol type (Maliwan) has 6: corrosive,
  explosive, incendiary, shock and `_Is_Amp` (slag) entries, then a default with no expression. The host does not
  evaluate the expressions: it takes the entry whose evaluator's `Expression.AttributeOperand1` names the weapon's
  element (`WeaponDamage_Is_<E>`), else the default. The weapon's element is the elemental part's
  `CustomDamageTypeDefinition`, else the type's `DefaultDamageTypeDefinition`, by package name. `MuzzleFlashSocket` is
  read (`Muzzle`) but the play loop has no muzzle socket pose, so the flash goes at the eye plus the type's
  `PlayerViewOffset` (forward, right, up), facing the shot.
- **Tracer**: the firing mode's `PartSysTemplate` (barrel `CustomFiringModeDefinition`, else elemental part's, else the
  type's `DefaultFiringModeDefinition`): `FX_WEP_Trails.Particles.Part_Wep_Tracer_Default` on the test pistol.
- **Impact**: the type's `WeaponImpact` (elemental part's when set): `GD_Impacts.Bullets.Bullet_LargeCaliber`, whose
  `Parent` is `Bullet_Generic`. A `WillowPhysicalMaterialProperty` lists `ImpactResponses` `{ImpactType,
  ResponseEffect}`; a `ResponseEffect` names `ParticleTemplate`, `DecalMaterials`, `DecalWidth/Height`,
  `DecalMin/MaxScale`, `DecalDepth`, `DecalRandomRotation`. Sanctuary_P carries 18 physical materials (concrete,
  wood, metal, glass and others) with such lists; concrete's answers each bullet impact with a rock spark system and a
  rock decal. The host takes the first entry matching the impact or one of its parents, then the physical material's
  `Parent`'s list, then the impact's `FallbackEffect` (order inferred from the field names). The hit surface is the
  physical material (`PhysMaterial`, through the material `Parent` chain) of the hit placement's first section
  material; terrain, BSP and volumes have none and take the fallback. Which section a ray hit is not known.
- **Shield hit**: `ShieldDefinition.ShieldPhysicalMaterial` (`PhysMat_GenericShield` on the standard shield), whose
  responses name `Bullet_Generic` with a shield particle system and no decal.
- **Shield break**: no field naming a particle system or decal was found (the body class names `LostShieldAnim`;
  the globals name sounds). Counted as unresolved.
- **Status effects**: the elemental damage types' `StatusEffect` → `OnApplication` `Behavior_ActivateSkill` → the
  skill's behaviour provider → `Behavior_CoordinatedEffect` (Status 1) → `CoordinatedEffectDefinition` and its
  `NextEffect` chain. Read: 4 status effects, 10 coordinated effects, **0 particle systems**, 20 material parameters
  (`P_DeathsValue`, `p_ElementalDeathColor` and others; not drawn, the skin shader has no hook). The burning-pawn
  particles therefore come from somewhere this lane did not find (the `GetDefaultStatusEffectsParticleSystemTemplate`
  name exists in WillowGame; not traced). Counted as unresolved.
- **Explosions**: the firing mode's `ExplosionOverrideDefinition` (`Default_Elemental_Explosions`: corrosive,
  incendiary, shock, slag) by element, and `OnAnyImpact` `Behavior_Explode.Definition` (`Explosion_ExplosiveMaster`)
  otherwise; `ExplosionScale` bands `{MinRadius, MaxRadius, MinParticleScale, MaxParticleScale, ExplosionPSTemplate,
  ImpactEffect}`. The band holding the radius is used (else the nearest), its particle scale lerped across the band;
  its `ImpactEffect` is looked up on the surface like a bullet impact, for the scorch decal.

### Census (Sanctuary capture, Maliwan pistol type, standard shield)

`combat fx read`: 6 muzzle flash entries, 1 tracer, impact chain 2; 5 explosion definitions with 15 bands; 4 status
effects; 24 particle systems and 5 decal materials can spawn; 24 of 24 systems read, 0 refused. Physical materials
are read only for the placements a capture's ray hits (memory; play reads every placement's).

Views: `start_street` (fire, hit): systems spawned muzzle 1, tracer 1, impact 1; decal 1. `town_square` (fire
explosion, shield hit): explosion 1, shield hit 1; the scorch decal not drawn (its material has no drawable decal
look under lane V4-DECALS' rules), the explosion impact names no particle. Shield break and status effects stay
unresolved for the reasons above. The tracer's emitters are beam/trail types: on this branch the simulator skips them;
lane V4-PSYSTYPES (merged separately) draws them, and the Fire event's `end` is the beam target it will need.

### Spawning and play

`CombatFx::handle` spawns into the scene's `ParticleWorld` and `Decals`; a finished slot of a combat system is reused
so play does not grow the world. Decals live until the pool replaces them (lifetime 0; the game's decal life is not
read); their scale is a deterministic stream's value in `DecalMin..MaxScale`, the roll random when
`DecalRandomRotation`. The play mode's shots hit only the world (it has no pawns), so fire and hit are the only events
from play; shield, status and explosion events have no producer yet and are tested with synthetic events.

### Capture switch

`OW_CAPTURE_FX=<items>[@<view>]`: `fire`, `hit`, `shield-hit`, `shield-break`, `status:<element>`,
`explosion:<element>[:<radius>]` or a particle system path, at each view's hit (a ray along the view against the
collision, traced at load and dropped). `OW_CAPTURE_FX_FRAMES` (default 1) sets how many frames before the last they
spawn; `OW_CAPTURE_FX_SHOOTER=right,up,forward` moves the shot origin off the eye. The table is read after the map's
store is dropped, by a store of its own: captures run near the memory limit.
