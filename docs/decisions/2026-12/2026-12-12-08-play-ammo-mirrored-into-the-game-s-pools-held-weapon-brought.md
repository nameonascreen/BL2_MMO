## 2026-12-12: Play ammo mirrored into the game's pools; held weapon brought up after the loadout

AI-assisted (Claude Code).

## Problem

Two mismatches in the ammo the player sees:

- The inventory's ammo panel (`AmmoPanelGFxObject.SetAmmoCount`) reads the local player controller's own pool for
  each ammo resource. The play mode runs the gun and the grenades from its own pools (built in the loadout's VM), and
  nothing carried those rounds into the game, so the panel showed the game's pool (0 of 200 pistol) while the HUD
  showed the play gun's.
- The HUD's reserve is the held weapon's `AmmoNotInClip`. The script sets it only at bring-up, a shot, a reload and a
  refill. The host readied the held pistol before the second pistol added its starting rounds to the shared pool, so
  the HUD said 6 / 24 while the pool held 60.

## Decision

- New `crates/ow-host/src/world/ammo_mirror.rs`: each tick play sends `(resource path, GetAmmoCount)` for every pool it
  owns (the loadout's and the grenades'), and the world writes each count into the controller's pool of that
  resource through the pool native's `SetCurrentValue` rule (`ow_world::pools::set_current`), only when it differs.
  This is a host bridge between two copies, not a game rule. Not done: the other direction (a game script that changes
  a pool is not carried back to the play gun).
- `Loadout::take_held` runs the held weapon's `InitializeAmmoAfterBringUp` (`Ammo::bring_up`) once the whole loadout
  is given, as the game brings the held weapon up after the inventory is given. UNVERIFIED order in the running game.

## Verified (host)

Windowed Sanctuary run, R10 test loadout (two pistols, one SMG):
- the panel shows pistol 60/200 and SMG 30/360 at the start;
- after three shots (2 rounds each) and the automatic reload, the play pool is 54 and the HUD shows 6 / 48. The panel
  shows 54/200.

`cargo test -p ow-host` green.
