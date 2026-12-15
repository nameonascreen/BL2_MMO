## 2026-12-15: Skill tree ClearCellMap is a no-op so the status menu closes from the skills page

AI-assisted (Claude Code).

**What changed** (`world/host_noops.rs`). `SkillTreeGFxObject.ClearCellMap()` is bound as a counted no-op.

**Why.** With the skills page open (K), Escape ran the status menu's close, which stopped on this unbound native: the
menu left the screen but its close never finished, the HUD stayed hidden and the next status menu key (L) did
nothing. The exec, read in the executable (Ghidra, listing under ignored `local/analysis/`), only calls one virtual
of the skill tree object, not followed here; by its name it empties the object's native map of skill cells. The host
never fills such a map (no skill cells are sent to the movie yet), so there is nothing to empty. UNVERIFIED beyond
that.

**Verified (host only).** Windowed Sanctuary run: K opens the skills page, Escape closes it and the HUD comes back,
L then opens the mission log.

**Open.** The skills page shows empty trees ("SKILL TREE NAME" placeholders): the natives that send the tree to the
movie (`Flash_SendInitialSkillData` and the icon updates) are not ported. The mission log shows "No Current
Missions" for a save that has missions. Both pages keep the movie's placeholder gamepad tooltips.
