## 2026-12-08: Weapon hold gates evaluated, and the option volumes reach the audio

AI-assisted (Claude Code). BL2_MMO fork.

Code: `crates/ow-host/src/weapon/view.rs` (`Reader::gate`, `Reader::attribute_value`), `capture.rs`, `main.rs`,
`play.rs`. Tools: bl-sdk and REA are not installed here; evidence is the packages (`ow-package --object-dump`).

**Gates.** The first-person hold's fire and reload entries (decision 2026-12-08-15) carry `Expression` gates; they
were skipped. They are now evaluated from the data:

- `ExpressionTree` evaluates its `RootChild`; `CompoundExpressionEvaluator` joins `Expression1` and `Expression2` by
  `Operator`, `ECExpressionOperatorType` 0 `CEOP_Or`, 1 `CEOP_And` (the enum as NATIVE_FLAG_EXPRESSION_EVALUATE.md
  reads it); `AttributeExpressionEvaluator` compares by `ComparisonOperator` (ow-attr's `Comparison`).
- Attribute values the view model can give: a `ManufacturerAttributeValueResolver`
  (`D_Attributes.WeaponManufacturer.Weapon_Is_<M>`) gives its `ValueIfMatched` when an `AssociatedManufacturerName`
  equals the manufacturer definition's object name, else 0 (UNVERIFIED); the type's `AnimThresholdValues` give their
  base constants (`WeaponMaxFastReloadAnimTime`, 1.1667 on the pistols); `WeaponReloadSpeed` is the type's base
  `ReloadTime` without part modifiers (UNVERIFIED). Any other attribute leaves the entry not passing.
- The manufacturer is the weapon file's `manufacturer`, else the balance's first `Manufacturers` entry.
- Read: the pistol hold's fan-fire recoil is gated on `Weapon_Is_Jakobs == 1`, its revolver recoil on Maliwan or
  Torgue. Host result: a Jakobs pistol fires `Fire_Fan_Recoil`, the Maliwan pistol `ADD_Fire_Revolver_Recoil`, a
  Bandit pistol the default hold's `ADD_Fire_Recoil`. Not checked in the running game.

**Volumes.** The options menu's master and effects volumes (`settings::audio`, value / 10) now set the audio mixer's
master gain live each frame (master times effects): every cue the ported router has is an effect or ambience. Music
and dialogue have no cues yet; mute on focus loss is not applied. UNVERIFIED mapping; not heard on this machine
(no sound device, no Wwise archives in this install copy).

**Sway and bob** stay unapplied: `WillowPawn.WeaponBob` is native, the type's `ViewModelRotationAmt`,
`ViewModelTranslationAmt`, `ViewModelLeadPivotName`, `ViewModelRotationOriginOffset` and `BobDamping` are read by
native code, and `Default__WillowPawn` and `Default__WillowPlayerPawn` set no bob values. Applying them needs the
executable's rule (local analysis with Ghidra on the maintainer's machine, `docs/NATIVE_ANALYSIS.md`).
