## 2026-12-12: Shield pools refill over time

AI-assisted (Claude Code).

With the player's shield pool now created (decision 2026-12-12-03) it stayed at 0: a `ResourcePool`'s regeneration is
native and per tick, and has not been read (NATIVE_RESOURCE_POOL_IDLE.md, "Not read").

**What changed.** A host stand-in (`world::shield_regen`), run each world tick for every listed pawn's `ShieldArmor`
pool when it is a `ShieldResourcePool`: once the idle delay has passed (`HasIdleDelayPassed`'s rule from the note:
`PoolIdleDelayStartTime` at or below 0, or the world time at `PoolIdleDelayStartTime + OnIdleRegenerationDelay`),
the pool gains `OnIdleRegenerationRate` per second, plus `ActiveRegenerationRate` per second always, up to
`MaxValue`. The value is written to `CurrentValue` directly: `SetCurrentValue` would restart the idle timer.

**Not read:** how the game combines the rates, whether it pulses, whether a pool starts full, and health or other
pools' regeneration (left alone). UNVERIFIED in game.

**Seen (host, headless, Sanctuary, 15 s idle).** The player's shield goes from 0 to its maximum 53.18 at about 16 per
second; the HUD's readout says "shield 53.2/53.2". Unit test of the rule.
