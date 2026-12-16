## 2026-12-15: Skills page natives and localized menu strings
AI-assisted (Claude Code).

The Status menu's skills page (K) stopped at `PlayerSkillTree.InitializeGFxHelper_ActionAbility`, then at
`SkillTreeGFxObject.GetSkillDescriptionForGrade`. The natives behind it are now in
`crates/ow-host/src/world/skill_tree_ui.rs`, written from own-words reading of the executable (listings stay under
ignored `local/analysis/`; the module notes hold the behaviour):

- `PlayerSkillTree.InitializeGFxHelper`, `InitializeGFxHelper_ActionAbility`, `UpdateBranchProgression`;
- `SkillTreeGFxObject.GetUICell`, `GetCellClip`, `GetHighlightClip`, `ClearCellMap` (was a host no-op, decision
  2026-12-15-05), `SetSkillIconVisibility`, `UpdateAllSkillIcons`, `UpdateAllSkillIcons_Branch`, `UpdateSkillIcon`,
  `PlaySpendFlourish`, `GetPlayerClassMod`, `Navigate`, `CellClicked`, `CellRolledOver`,
  `GetSkillDescriptionForGrade` (with the `AttributePresentationDefinition` translation it uses);
- `WillowClassMod.IsModifyingSkill`.

The page object's native skill-to-cell map (`SkillDefinitionToUICell`) is a host service. The vtable slots were
matched to the natives through their exec functions (each calls one slot), checked against field offsets the natives
read (`MovieDef` 0x120, `Movie` 0x124, `bOverviewMode` bit 4 of 0x154, the map at 0x1d8).

Three host-wide fixes the page needed:

1. **Local dynamic arrays grow typed** (`ow-vm`, `interp/aggregate.rs`, `frame_fill`). Outside `ParityMode::Reference`
   an array held in a declared local or parameter now grows with its element kind's zero, as a property array does.
   Before, script that set `args.Length = 2` and then `args[0].S = "..."` got `None` elements, so every script-built
   `GFxObject.Invoke` argument array reached the movie as `undefined` (the info box, `TweenZPos`, `gotoAndStop`).
   Reference keeps the C++ reference VM's None (its test is kept beside the new one).
2. **Localized strings of movie objects** (`movies.rs`, `localize_object`): a `GFxObject` the host makes for a movie
   gets its `localized` string properties (flag 0x8000) from `[<Class>]` of `<Package>.int`, root class first. The
   cooked class defaults hold none ("SKILL POINTS" read as undefined). UNVERIFIED that the game fills them at this
   point rather than in the class defaults; the values are the install's own.
3. **Movie images take texture exports only** (`movies.rs`, `Sources::image`): a skill icon package holds a `SwfMovie`
   and its `Texture2D` under the same path; the movie was found first, so every converted icon was a blank bitmap.

What is verified, in the host only (Sanctuary, Gaige's save, 800x450 window, screenshots): the three trees show their
names, icons, states (maxed, partial, locked) and points; the action skill and portrait show; the info box shows
"Summon Deathtrap" with its description and the cooldown number in colour; the remaining-points title reads
"SKILL POINTS". Not verified: anything against the running game; spending a point, navigation and clicks were not
exercised; the description keeps the game's `[skill]` and `<StringAliasMap:...>` markup unresolved (not ported);
`Flash_SendInitialSkillData`, `CalculateBranchProgression` and `PlayerSkillTree.GetTierLayout` stay unbound (not
reached); `IsModifyingSkill` does not compare the resolver's skill path form; the number decorators of
`TranslateValue` are read as "the number takes the colour" (the call's other two decorators are not followed).
