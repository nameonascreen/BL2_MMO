## 2026-12-15: Save loading gets past the skill tree and FixupSavedWeapons

AI-assisted (Claude Code).

**What changed.**

1. **`VehiclePassengerExpressionEvaluator`** (`crates/ow-skills/src/action_skill/evaluators.rs`): when no
   `GetVehicle` is declared on the pawn's class chain, the evaluator takes the rule `ow_combat::xp` already uses
   (NATIVE_KILL_XP_AND_MAYA_RESOLVERS.md section 2.2 step 3): the pawn itself when it is an `Engine.Vehicle`, else
   None. None of the code packages declares a `GetVehicle` function (checked over Core, Engine, GearboxFramework,
   WillowGame and the others with the package reader); it is the engine's own C++ virtual. The refusal therefore fired
   on every save load: `LoadPlayerSaveGame` stopped in `ApplySkillSaveGameData` and nothing after the skill tree was
   applied. A declared but unbound `GetVehicle` still refuses (the test world's case). This reverses review item MED-1
   ("no undocumented fallback") for the undeclared case only, on the evidence above; the test that pinned the refusal
   now pins the rule.
2. **`WillowPlayerController.FixupSavedWeapons(out Weapons)`** (`world/controller.rs`), read in the executable
   (Ghidra; listing under ignored `local/analysis/`), in own words: for each saved weapon, compare the object names of
   its `WeaponTypeDefinition` and `BalanceDefinition`. Balance `SR_Maliwan_4_Aquamarine` on type `WT_SMG_Maliwan`
   becomes balance `GD_Aster_Weapons.SMGs.SMG_Maliwan_4_Aquamarine` with material
   `GD_Aster_Weapons.ManufacturerMaterials.Mat_Malwan_4_Aquamarine_SMG` (only if both load). Balance
   `RL_<Maker>_4_VeryRare` (Bandit, Maliwan, Tediore, Torgue, Vladof) gets material
   `GD_Weap_Launchers.ManufacturerMaterials.Mat_<Maker>_4` (`Mat_BanditMade_4` for Bandit). Anything else is left as
   it is. Before, any non-empty list stopped as NotYet.

**Verified.** `cargo test -p ow-skills` (228 passed). Windowed Sanctuary run with the maintainer's save copy: the load
now gets past the skill tree and the fixup, and stops at the next unbound native, `ValidateWeaponDefinition`.

**Not done, on purpose.** `ValidateWeaponDefinition` / `ValidateItemDefinition` were read too (the native checks that
the definition and balance are set, that the manufacturer grade is in reach and that every part is one the balance
allows, with one fixup retry) but are left unbound for now: with them answered, the script's
`ApplyWeaponSaveGameData` spawned the save's weapons on top of the host's own loadout (a second rocket launcher in the
backpack) and then stopped in `UpdateAnimations` (the additive mesh link-up, NotPorted). Which side gives the save's
weapons has to be settled first.
