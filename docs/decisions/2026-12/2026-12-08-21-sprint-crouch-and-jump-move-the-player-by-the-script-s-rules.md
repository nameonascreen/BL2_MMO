## 2026-12-08: Sprint, crouch and jump move the player by the script's rules and the packages' numbers

AI-assisted (Claude Code). BL2_MMO fork.

Lane R3-MOVE of the visual parity plan, round 3. Code: `crates/ow-assets/src/movement/mover.rs`, `walk.rs`, the new
`pawn_data.rs` and `stance_tests.rs`, one line in `movement/sanctuary.rs` (`spawn_with`); marked R3-MOVE hooks in
`crates/ow-host/src/play.rs` and `main.rs`; the crouch action name in `settings/bindings.rs`.

Tools: bl-sdk and REA are not installed on this machine, so nothing was read from the running game or decoded with
REA, and nothing stands in for them. Evidence: the installed script, disassembled locally with
`research/script_disasm.py` (listings under ignored `local/analysis/r3-move/`, none reproduced here), the own-words
record `docs/verification/NATIVE_PLAYER_MOVEMENT.md` (sections 1 to 3 and 10 to 15), the cooked values read by the new
reader, and headless host runs. The executable was not analysed. **Every rule below is UNVERIFIED in the running
game.**

### The numbers (read from the installed packages at play start)

`movement::pawn_data::read_player` reads, for Maya (`GD_Siren.Character.CharClass_Siren`), 17 values, 0 kept at the
fallback on this install: `GroundSpeed` 440, `JumpZ` 630, `CrouchedPct` 0.5, `SprintingPct` 1 (class); the sprint
definition `SprintDefinition_Default`'s one `FootSpeed` effect of type `MT_Scale`, +0.35 (so sprint 594 uu/s by the
attribute stack formula); from the pawn archetype `GD_Siren_Streaming.Pawn_Siren`: `BaseEyeHeight` 70, `AccelRate`
2048, `MaxStepHeight` 35, `WalkableFloorZ` 0.7, cylinder radius 42 and half height 80, `CrouchRadius` 21,
`CrouchHeight` 50, `bCanCrouch` true; `Default__WillowPlayerPawn.BaseEyeHeight` 75; `PlayerAirControl` 0.11
(globals); `Default__WillowPlayerInput.DoubleClickTime` 0.25. The play mode prints one `movement data:` line per value.
Taking the class's speeds and jump over the pawn's own is the record's reading (how the class reaches the pawn is
native, not found). `MovementParams::maya()` keeps the same numbers as a fallback for runs without the packages (the
suite); `--walk` and the slice gate keep it unchanged.

### The rules (read from script)

- **Sprint is a press, not a hold.** `SprintPressed` starts it when the move input allows sprint, else keeps it
  pending (`bTryToSprint`) until it does; `SprintReleased` only drops a pending press. A running sprint goes on after
  the key is let go.
- **Forward input:** allowed when the normalised (strafe, forward) input has a dot product of at least 0.7071 with
  straight ahead; no input does not allow it. Losing it ends a sprint.
- **Crouch and firing:** a sprint press clears `bDuck`; `bDuck` set (the crouch key) ends a sprint; firing ends one
  and keeps one from beginning (`CanSprint`, `CanContinueSprinting`). A sprint begins only walking or within 0.3 s of
  leaving the ground; a jump sets the fall time to 0.5 s, so a sprint is not begun in a jump, but a running one goes on
  in the air.
- **Speed:** sprinting scales `GroundSpeed` by the attribute stack formula on the definition's `FootSpeed` scale; the
  speed fraction (max speed and acceleration) is `CrouchedPct` crouched, else `SprintingPct` sprinting.
- **Crouch:** hold by default (`DuckPressed` sets `bDuck`, `DuckReleased` clears it); with the crouch toggle option
  (profile 134, read as of the options' last close) a press flips it and a second press within `DoubleClickTime` is
  ignored. Each move, unless falling, `bWantsToCrouch` follows `bDuck`, so crouch neither starts nor ends in the air.
  A jump press clears `bDuck`, and `CanJump` refuses while crouched or wanting to crouch, so it only stands the pawn
  up.
- **Eye height:** `StartCrouch` adds the height change (30) to `EyeHeight`, `EndCrouch` takes it off, and
  `SetBaseEyeheight` sets `BaseEyeHeight` crouched to `min(0.8 CrouchHeight, CrouchHeight - 10)` = 40 and standing to
  `default.BaseEyeHeight`, the class default object's 75, not the archetype's 70. Followed as read: after the first
  stand-up the eye sits 75 above the centre. A live read (2026-10-21) gave 70, before any crouch; whether the game
  shows 75 after one is a question for a bl-sdk session.
- `EyeHeight` eases toward `BaseEyeHeight` by `min(1, 10 dt)` a tick and is clamped to the cylinder (section 15
  steps 2 and 4). The on-ground shift by the vertical move (stairs), the eye-height modifier and bob are still not
  applied, so standing still the eye is where it was.

### Native and host stand-ins (UNVERIFIED)

- The cylinder change is native and was not read; public UE3 behaviour stands in: crouching on the ground shrinks the
  cylinder and lowers the centre by the height change (feet stay); standing up raises it and happens only when the
  standing cylinder fits there (our sweep's start-solid test); otherwise the pawn stays crouched and tries again
  every tick.
- The fall time counts while falling and is 0 walking (where the game counts it was not read). "Firing" is the
  trigger held with a weapon in hand (`Weapon.IsFiring` is the weapon's state). No zoom, melee, injury, off-hand
  weapon or walk key in the host, so those conditions are absent. The sprint FOV, camera lurch, stance change and
  accuracy effects of `BeginSprint` / `EndSprint` are not applied.

### Input

- Walking, the host's `fast` flag (Shift, or the key bound to `Sprint`) is now the sprint key: real sprint replaces
  it. The fly camera (F1) and its fast key are unchanged.
- Crouch goes through the game's bindings by the action name `Crouch` (the `ActionName` of `InputAction_Duck`; the
  name table of `Startup.upk` holds `Crouch` and no `Duck`), alongside `MoveForward`, `Sprint`, `Jump` and `Use`; with
  no bindings read, C and left Ctrl stay.
- `ArmsCues.crouched` and `sprinting` are the mover's state, not the keys.
- Play scripts take `s` (sprint key held) and `c` (crouch key held) in the actions word; old scripts read the same.

### Shown (headless, `--no-world`, Sanctuary's player start, 2 s settle then 3 s forward)

Distances along the pawn's heading from t = 2.0 s, and the steady speed between t = 2.5 and 3.0 s (from the play
trace; the start faces a wall about 1.2 s of sprint away, so the windows end before it):

| script | 2.0 to 3.0 s | 2.5 to 3.0 s | stance lines |
|---|---|---|---|
| walk (`0`) | 396.4 uu | 440 uu/s | none |
| sprint (`s`) | 512.7 uu | 594 uu/s | sprinting from t = 2.02 |
| crouch (`c`) | 198.2 uu | 220 uu/s | crouched from t = 2.02; the centre 30 uu lower |

The walk run's path digest (`a999bd9bc25ae363`) is the same on the base commit and with this change: plain walking
did not move.

**Under something low:** a flat spot on Sanctuary's east side (around x 5260 to 5690, y -6000, floor at about z 2648)
where the collision leaves 120 uu of height: room for the crouched cylinder (100) and not the standing one (160).
Found with a scratch probe of the collision (not committed); run with the world, `OW_SPAWN_AT=5760,-6000,2730`. Walking
standing west stops at the edge (x 5690); crouched it goes in at 220 uu/s to the far wall (x 5262); with the key let
go under it the pawn stays crouched and a jump does nothing; walking back east with the key up it moves crouched and
stands at t = 10.00 s once clear (x about 5696), the eye height easing up from there. 0 world bring-up failures.

What object makes that low ceiling was not looked up; the spot is a test site, not a claim about the game's level.
