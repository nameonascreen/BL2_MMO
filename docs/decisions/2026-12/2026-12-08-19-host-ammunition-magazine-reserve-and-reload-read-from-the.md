## 2026-12-08: Host ammunition: magazine, reserve and reload read from the weapon and its script (R3-AMMO)

AI-assisted (Claude Code). BL2_MMO fork.

Lane R3-AMMO of the visual parity plan, round 3. Before it, the play mode's held weapon (`--weapon FILE`, lane
H4-WEAPON) fired without ammunition, R only played the reload animation, and the HUD's ammo panel was hidden.

**Tools.** bl-sdk live reads and REA are not installed on this machine: nothing was read from the running game or
decoded with REA, and nothing was substituted for them. The executable was not analysed. Evidence: the installed
script, read locally with `research/script_disasm.py` (listings under ignored `local/analysis/r3-ammo/`, none
reproduced); the two natives involved (`GetAmmoCount`, `ShouldAutoReloadWhileFiring`) from the own-words note
`docs/verification/NATIVE_WEAPON_TRIGGER_AMMO.md`; the weapon's numbers read from the installed packages by the
host's own evaluation. **Every rule below is UNVERIFIED in the running game.**

**What is read** (`crates/ow-host/src/ammo.rs`, `read_spec`, called from `weapon::evaluate` in the same world that
gives the damage): from the weapon instance through `ow-attr`, `ClipSize` (`WeaponClipSize`), `ShotCost`
(`WeaponShotCost`) and `ReloadTime` (`WeaponReloadSpeed`, the attribute that resolves to it); from the weapon type,
`StartingAmmoCount`, `MaxStoredAmmo`, `ReloadCompletePercent`, `AmmoResource` and `bUseOverheatBehavior`. Nothing
is a host constant.

**Rules, each read from the script** (functions of `WillowWeapon` unless named): the start (`InitializeInternal`'s
`AddAmmo(StartingAmmoCount)`, `GivenTo`, `InitializeAmmoAfterBringUp`); each shot (`SharedFireAmmunition`,
`ConsumeAmmo`, `AddAmmo`); the trigger gate (`Active.BeginFire`, `Weapon.Active.BeginFire`, `Weapon.BeginFire`,
`Weapon.EndFire`, `Weapon.Active.BeginState`'s pending fire after a reload); the automatic reload
(`WeaponFiring.RefireCheckTimer`, `AbortRefireShared`, `ShouldRefire`, `HandleFinishedFiring`, `StartReload`); R
(`WillowPlayerController.PerformReload`, `CanPerformWeaponAction`, `NeedToReload`, `BeginReload`,
`BeginManualReload`); the reload's timing (`WeaponReloading.BeginState`, `TimeWeaponReload`, `AmmoReloaded`,
`ReloadDone`); the dry fires (`Active.BeginFire`, `WeaponFiring.EndState`); cancelling (`StopReloading`,
`TryPutDown`); and the predicates `HasAmmo`, `HasActiveAmmo`, `HasSpareAmmo`, `HasAnyAmmo`. The module documentation
of `ammo.rs` states each rule in our words.

**Decided, with what is not the game's:**
- No player ammo pool in play: the script's own no-pool path (`StoredAmmo`, capped by `MaxStoredAmmo`) holds the
  rounds. With a pool (the player's `ResourcePoolManager` and `D_Resourcepools.AmmoPools`, not ported into play) the
  cap and the starting count would be the pool's. Open.
- The refire tick is timed exactly as the gun times its refire, so an empty magazine starts the reload one fire
  interval after the last round, trigger held or not.
- A press during a reload does not restart it: UE3's `GotoState` to the current state runs no state change (public
  UE3 behaviour, UNVERIFIED for BL2).
- `SetTimer` with rate 0 cancels (the note's reading, UNVERIFIED): a reload stopped before `AmmoReloaded` leaves the
  magazine as it was. Play has no melee, grenade, action skill or weapon swap input yet, so nothing in play stops a
  reload; the rule is in place and tested.
- Two timers due on one step: the host refills first (only a `ReloadCompletePercent` of 1 or more meets it).
- The reload's duration reaches the view model (`ArmsCues::reload_seconds`): the arms' reload move and the gun's
  reload clip are stretched to `ReloadTime` (`PlayReloadAnim` passes `ReloadTime` as the duration; the rate as clip
  length over duration is public UE3's `PlayWeaponAnimation`, UNVERIFIED). `ArmsCues::reloads` now counts reloads
  that started (manual and automatic), not R presses; with no ammunition read it still counts R presses.
- The HUD's ammo input is fed from play (`hud::set_play_ammo`): magazine, `ClipSize`, and `AmmoNotInClip` as the
  reserve. The HUD runs on the world thread, so the value crosses through one process-wide slot.
- A script segment whose name starts with the word `reload` asks for one reload on its first tick (a host convention
  for scripted runs).

**Not modelled, named:** overheat weapons (`read_spec` answers `NotYet`; the gun then fires without ammunition, as
before, and the weapon line says so); bursts (`AutomaticBurstCount`; the gun does not model them either);
`ExtraShotChance`; Tediore's thrown reload; ammo pickups; infinite ammo (no inventory manager in play); the reload
and empty prompts of the HUD (native `UpdateAmmo`, not read); the weapon type key that would pick the crosshair and
ammo icon frames.

**Verified:** host tests with invented values (`ammo::tests`, 11), and a headless `--play-script ... --no-world` run
on the installed game with a level-5 uncommon Maliwan pistol `--weapon` file (kept under ignored `local/`). Read: clip
6, shot cost 2, starting 30, max stored 120, `ReloadTime` 2.1 s, `ReloadCompletePercent` 0.6 (the cost and the
percent agree with NATIVE_WEAPON_TRIGGER_AMMO.md's reading of that type). The run: 15 shots for the 30 rounds; 5
reloads started (1 by R, 4 automatic, each one 0.4 s fire interval after the last round), each refilled 76 steps
(1.27 s) and done 126 steps (2.1 s) after it started; R refused once, with a full magazine (an earlier version of the
script also showed R refused during a reload); 2 dry fires (stopping with no rounds, then a press). Before
the change the same weapon fired 12 shots on a shorter script with no ammunition. That is "the host did this", not a
comparison with the game. The cheapest check in the game: a
bl-sdk read of `ReloadCnt`, `AmmoNotInClip` and the state name around one emptied magazine and one R press.
