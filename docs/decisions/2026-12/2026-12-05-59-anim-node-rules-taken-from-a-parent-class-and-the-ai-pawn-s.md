## 2026-12-05: Anim node rules taken from a parent class, and the AI pawn's components loaded first

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Every AI pawn (Sanctuary's NPCs, and any enemy a den would spawn) stopped in `PostBeginPlay` at
`CopyAnimTree`, because its tree holds node classes outside Maya's (`WillowAnimNodeSequence`, `WillowAnimNodeSlot`,
`WillowAnimNodeBlendByStance`, `AnimNodeRandom`, `WillowAnimNode_Audio`). Three notes map node classes to rules by
**exact class**, because the C++ inheritance was not visible to them:
- NATIVE_COPY_ANIM_TREE.md section 5, rule 2 (the link fix-up);
- NATIVE_ANIM_NODE_INIT.md section 2 (the per-node initialisation);
- the bone-transform note's `UpdateAnimations` per-node step (`tree_ticks.rs`).

Each note also says the rule is one virtual, which a class that does not override it inherits.

**What.** In `ParityMode::Off`, only with the fork's host counter installed (`anim_tree_copy::InheritedFixUps`;
upstream's tests and CLI keep the exact-class refusals), a node class outside a table takes its nearest ancestor's
entry in that table:
- the link fix-up: any checked class (all of them do nothing). The aim-offset classes keep their own rule.
- the per-node initialisation: the ancestor's implementation (A to H). For example, `WillowAnimNodeSequence` → D
  (`AnimNodeSequence`), `WillowAnimNodeBlendByStance` → C (`AnimNodeBlendList`).
- the `UpdateAnimations` step: the ancestor's empty step or plain-sequence step.

Each use is counted by class and reported as `anim node rule taken from a parent class: ...`. **UNVERIFIED:** a
subclass may override the virtual.

Also, `WillowPawn.InitializeRBPhysics`, in Off with the fork's host: before its write-free plan, each `Components`
entry the store has not loaded is loaded. An AI pawn's archetype components (its special-move component) come in as
handles. A failed load is left for the plan's refusal.

**Checks.**
- `cargo test -p ow-world -p ow-host`: 904 and 200 passed. Upstream's exact-class refusal tests run without the counter
  and are unchanged.
- Headless, Sanctuary_P with Save0006: the 11 AI pawns go through the tree copy, the initialisation, the first
  animation update and the rigid-body set-up, and 7 now stop at `Actor.GetBoundingCylinder` (component bounds, a layer
  the headless world lacks). 4 stop at a static mesh component's light-environment step. Failure totals are unchanged
  (Sanctuary 31, Glacial_P 3, SouthernShelf_P 14), since the same actors now stop later.
