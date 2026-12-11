## 2026-12-11: Card stat rows for weapons outside the loadout

AI-assisted (Claude Code).

**Why.** The shop's item card showed the movie's placeholder stat lines ("Core Stat"). The card's rows come from
`WillowWeapon.GetInventoryStatNumberData`. Lane R8-UPINV's stand-in for that native gave rows only for weapons the
loadout file holds. A shop's weapons are not in the loadout, and neither are a drop's.

**What changed.**

- The stand-in now falls back to the weapon's own initialized fields: `InstantHitDamage[0]`, `FireInterval[0]`,
  `ProjectilesPerShot`, `ReloadTime` and `ClipSize`.
- From those it builds the same rows (Damage, Fire Rate, Reload Speed, Magazine Size), with the same rounding and
  compare arrows. The row code was moved into `inventory::model::stat_rows`, which both paths use.
- The native itself is still not read. The rows, labels and rounding stay UNVERIFIED.

**Seen (windowed host under xvfb, Sanctuary, the Marcus machine).**

- The selected shop gun's card shows Damage 36, Fire Rate 11.5, Reload Speed 2.5 and Magazine Size 12, in place of the
  placeholder lines.
- The backpack card reads 2/12, which is the fix of decision 2026-12-11-09.
