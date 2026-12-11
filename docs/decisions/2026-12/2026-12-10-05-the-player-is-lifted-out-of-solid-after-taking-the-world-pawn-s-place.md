## 2026-12-10: The player is lifted out of solid after taking the world pawn's place

AI-assisted (Claude Code).

Lane R11-INVENTORY reported that the player cannot walk at Sanctuary_P's own spawn. A headless walk on kismet-runtime
(0fd9cbe7) confirmed it: 3 s of forward input ended at the start, 655.63 -6348.89 2800.00. The cause is in the
play loop.

- The host spawn lifts the mover 1 uu out of solid. The log line is "spawn: lifted 1 uu out of solid (host
  stand-in)".
- On the first world frame, the play loop then moves the mover to the world's player pawn. The world placed that
  pawn exactly at the player start, without level geometry, so the mover went back 1 uu into the floor and every
  move after that was blocked.

**What changed:** after taking the world pawn's place (or `OW_SPAWN_AT`'s), the play loop runs the spawn's own lift
out of solid again (`Mover::lift_out_of_solid`, the same host stand-in), and logs it when it lifts.

**Verified:** the same walk now ends at 1058.66 -5740.04 2800.03, after "play: lifted 1 uu out of solid at the game's
player pawn (host stand-in)".

**UNVERIFIED:** the lift is the host's stand-in as before. Where the real game's pawn stands after its own
placement is not compared.
