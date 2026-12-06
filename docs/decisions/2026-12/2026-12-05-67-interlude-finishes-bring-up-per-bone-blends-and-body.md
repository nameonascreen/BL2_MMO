## 2026-12-05: Interlude finishes bring-up: per-bone blends and body composition skips

AI-assisted (Claude Code). BL2_MMO fork.

**Why.** Interlude_P had three bring-up failures left after decision 66:
- a per-bone blend node's `SetBlendTarget`, then the not-rendered test inside it;
- a body composition's object or template attachment;
- a body composition's hit-region registration.

**What.** All of these apply only in a fork host, in `ParityMode::Off`, with its spawn-fallback service installed.
Everything here is UNVERIFIED in the running game.

1. **`AnimNodeBlendPerBone.SetBlendTarget`** (`ow-world` `blend_setters.rs`):
   - its key is bound to `AnimNodeBlend`'s rule;
   - the body check lets `Engine.AnimNodeBlendPerBone` take `AnimNodeBlend`'s body;
   - its own per-bone weight update, if it has one, is not read.
2. **The not-rendered test in `SetBlendTarget`.** When `bSkipBlendWhenNotRendered` is set and the skeletal component
   is not recently rendered, the engine-wide flag counts as clear, so the blend is immediate. This is what a running
   game does with an unrendered mesh. The host never sets `bRecentlyRendered`, so these blends are always immediate
   here.
3. **Body composition** (`body_composition.rs`):
   - an `IDT_Object` or `IDT_PickupTemplate` attachment makes nothing, and anything based on it is skipped;
   - a component with a `HitRegionDefinition` is attached without registering its hit region. The damage side keeps no
     region list.

**Checks.**
- `cargo test --workspace`: 4516 passed. The only failures are the 4 known numeric-oracle ones.
- Headless bring-up: Interlude_P went from 3 failures to 0. Sanctuary_P with the save stays at 0.
- Ice_P keeps 3 failures:
  - two placed `DynamicBlockingVolume`s whose objects are shorter than their class layout ("has no slot 120" when
    `SetCollision` reads their flags). This was there before decision 63, which only changed the refusal that followed;
  - an interactive object's encroachment check.

**Not yet.**
- Per-bone blend weights.
- Hit regions, which crits need.
- Object and pickup-template attachments.
- Why those two volumes load short.
