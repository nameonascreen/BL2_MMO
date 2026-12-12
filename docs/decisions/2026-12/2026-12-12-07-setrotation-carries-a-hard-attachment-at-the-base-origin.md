## 2026-12-12: SetRotation carries a hard attachment at the base origin

AI-assisted (Claude Code).

## Problem

The first spawn's `ResurrectAtLocation` -> `ClientSetPawnLocation` stopped at `Actor.SetRotation`, which refused
any actor with a non-empty `Attached`. The player pawn carries one hard-attached `WillowGame.PawnInteractionProxy`,
so the rest of `SpawningProcessComplete` never ran (the cinematic-mode reset, the player events, the dialog event).
How UE3 carries attachments through a rotation is not recorded (`NATIVE_SHIELD_PENETRATION_AND_SETLOCATION.md`
covers the location move only).

## Decision

`Actor.SetRotation` (in `ow-combat` `bleed_natives.rs`) carries the attachments in one case only: every entry is a
live actor with `bHardAttach` set, no `Attached` of its own, standing at the base's `Location` (within 0.01 uu on each
axis; the observed proxy differed in the fourth decimal) with the base's current rotation. Rotating about the base's
own origin leaves such a child where it is, so it takes the new rotation, whatever the rule for offset children is.
Both writes happen after the same preflight. A `None` entry, a soft attachment, an offset child, a nested attachment,
a child or base whose fields do not read, or an encroacher keeps the write-free refusal. UNVERIFIED in the running
game.

The refusal's message now names the base's place and rotation, and each attached actor's class, hard flag, place and
rotation.

## Verified

- Host, Sanctuary_P, empty save folder: `SpawningProcessComplete` completes with no VM error. A windowed run walks
  away from the station, with the HUD showing.
- `cargo test -p ow-combat`: 809 passed, including a new synthetic test (soft and offset refused, nothing written;
  at the origin carried) and the existing refusal tests (5f, 10h).
