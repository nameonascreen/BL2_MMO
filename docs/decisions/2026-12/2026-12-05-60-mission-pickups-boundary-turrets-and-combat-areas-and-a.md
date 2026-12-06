## 2026-12-05: Mission pickups, boundary turrets and combat areas, and a headless mouse input for the menu

AI-assisted (Claude Code). BL2_MMO fork.

**What.** All in `ParityMode::Off` (`crates/ow-host/src/world/actor_natives.rs`); every rule is UNVERIFIED in the
running game.

1. **`WillowItem.BuildCompositeMesh(Component, DefinitionData)`.** It answers None when the item definition is None
   or its `bUseMeshCompositing` is clear. The script reads it that way: `WillowItem.InitMeshes` takes the native's
   answer, and only when that is None and compositing is off does it fall back to the definition's non-composite static
   or skeletal mesh. A compositing item stays `NotYet` (the gestalt path is recorded for weapons only). An item
   definition the store has not loaded is loaded first.
2. **`StaticMeshComponent.SetStaticMesh(NewMesh, optional bForce)`** (stock UE3, no record). `StaticMesh` := the new
   mesh, answering true; the same mesh again without `bForce` writes nothing and answers false. The engine's reattach
   has no counterpart, since the host draws and collides from the loaded placements.
3. **`WillowGlobals.AddBoundaryTurret(OneTurret)`** appends the turret once to `BoundaryTurretList`.
4. **`WillowVehicleCombatArea.AddToList` / `RemoveFromList`.** The areas form a list through `NextVehicleCombatArea`,
   whose head no script field holds, so the host keeps the head (`CombatAreas`). An add goes at the front; a remove
   unlinks the area and clears its link.
5. **`OW_MENU_MOUSE`** (`movies.rs`): a headless test input like `OW_MENU_KEYS`. Left clicks at set times
   (`t:fx/fy`, fractions of the window) go through the same queue the window's mouse uses.

   Seen headless: a click on the main menu's OPTIONS (0.113, 0.369) opened the Options menu. That is the first check
   that the window's mouse reaches the menu (decision 53's addendum). It is the host's own path through Ruffle, not a
   comparison with the real game's hit-testing.

**Checks.**
- `cargo test -p ow-host`: 200 passed.
- Headless, the mission pickup spawners now stop later, at `WillowItem.BuildItemMaterial` (the item's material
  precedence is not recorded). The boundary turrets reach `ActorComponent.WorldBodyAttachComponent`, whose placement
  needs the bone-transform layer.
- Bring-up failures: Interlude_P 56 → 45; the others unchanged in total, with their actors stopping later.
