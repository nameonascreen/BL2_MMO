## 2026-12-15: Additive sequence lookup matches link up instead of refusing

AI-assisted (Claude Code).

**What changed** (`crates/ow-world/src/world/additive_override.rs`, `tree_ticks.rs`, `anim_node_init.rs`). When
`WillowAnimNodeSequenceAdditiveBlend`'s additive lookup finds a sequence, the node now takes it: `AddAnimSeq` := the
found sequence, then `AddAnimLinkupIndex` := the index of the component's skeletal mesh in the anim set's link-up
cache (NATIVE_TREE_TICKS_AND_AIM_OFFSET_GAPS.md section 2.4: the entry already keyed by the mesh's full path name,
else a new entry appended). Before, a match stopped as `NotPorted(LINKUP)` in `UpdateAnimations` and
`NotRead(ADDITIVE_LINKUP)` in the node initialisation. Both preflights still run every check before any write; the
link-up index is assigned in the commit.

**What is modelled.** Only the index: a VM service (`LinkupCaches`) keeps, per anim set, the mesh paths in the order
they were first linked. The per-bone track table the native entry holds, and the set's translation-flag arrays, are
not built (the host's renderer maps bones to tracks itself). The anim set is the one the lookup found the sequence
in (in the game's packages, the sequence's outer). `find_sequence` now returns that set with the sequence.

**Why.** Every weapon the game's script gives (the save load's `ServerSetWeaponSaveGameData`, among others) runs
`UpdateAnimations` on the weapon's mesh, and its additive nodes match: the give stopped there.

**Verified.** `cargo test -p ow-world` (936 passed): the tests that pinned the refusal now pin the link (sequence held,
index 0), and the anim-tree-copy tests now meet their fixture's absent skeleton layer after the lookup. In a windowed
Sanctuary run, the save's weapons are given by the script without stopping. UNVERIFIED in game: the index values.
