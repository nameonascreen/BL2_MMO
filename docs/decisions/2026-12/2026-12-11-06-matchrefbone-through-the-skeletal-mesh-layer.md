## 2026-12-11: MatchRefBone through the skeletal mesh layer

AI-assisted (Claude Code).

`Engine.SkeletalMeshComponent.MatchRefBone(BoneName)` was unbound. `WillowWeapon.InitVisibleAmmoBones` reaches it
for the visible-ammo bones of the weapon's first-person mesh. Because of that, one vending machine's pool roll in
Sanctuary stopped and left that shelf empty.

**What changed.** The host binds the native with the stock UE3 rule (public engine behaviour): the index of the named
bone in the reference skeleton of the component's `SkeletalMesh`, or INDEX_NONE (-1) when there is no mesh or no such
bone. Names are compared case-insensitively.

The skeleton comes from the world's skeletal mesh layer (`ow_world::world::skeletal::reference_skeleton`), whose
package reader is fitted (decision 2026-11-25-27) and UNVERIFIED. A mesh the store has not loaded is loaded first.
When the layer cannot answer, the call stops with the layer's own `NotYet`.

**What was seen (host, headless, Sanctuary).** The pool-roll stop is gone and all eight vending machines stock their
shelves. Bone indices were not compared with the running game.
