//! Owner: lane H4-MOVEMENT. The player mover: input to acceleration, the ground velocity step and braking, the
//! falling step, jump and landing, and a walking step with step-up, ramps, wall slides and a floor snap.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-52-*`. Rules from
//! `docs/verification/NATIVE_PLAYER_MOVEMENT.md` (sections named on each item) and the live values of
//! `COLLISION_WALKING_VERIFICATION.md` (2026-10-21); nothing here was compared with a measured movement trace.
//!
//! **Where each rule comes from.**
//! - Read from native code or script (UNVERIFIED in the running game): the input direction (section 9), the ground
//!   velocity step and braking (section 4), the falling step's air control, start kick, sub-steps, fluid friction
//!   and terminal velocity (section 7), the jump (section 13), the landing test on `WalkableFloorZ` (section 7.5).
//! - **Host stand-ins**, because the game's walking step, floor finding and step-up were not read (section 20, "Not
//!   read yet"): how a walking move is split into moves along the floor, up a ramp (the move is turned along the
//!   ramp plane), over a step (up by `MaxStepHeight`, across, back down onto a walkable floor), and along a wall
//!   (the horizontal wall normal removed), and the floor snap after a walking move (down by up to `MaxStepHeight`
//!   onto a walkable floor, else falling). How the falling step integrates a sub-step's move (the new velocity times
//!   the sub-step) and that a landing drops the rest of the sub-step are stand-ins too. Each is our choice; none is
//!   claimed as the game's.
//! - Lane R3-MOVE (BL2_MMO fork): sprint, crouch and the jump's crouch rule, in the order the script runs them
//!   (sections 10 to 13; the listings were read again locally with `research/script_disasm.py` on 2026-12-08), with
//!   the numbers read from the packages ([`super::pawn_data`]). See "Sprint and crouch" below.
//! - Not here: the walk key, ladders, swimming, falling damage (the landing speed is reported, not applied), the
//!   eye-height easing's on-ground shift, the eye-height modifier and bob (section 15), zoom, melee, injury, moving
//!   bases, and pawn-to-pawn collision.
//!
//! **Sprint and crouch (lane R3-MOVE).** Read from script, UNVERIFIED in the running game:
//! - Sprint is a **press, not a hold**: `SprintPressed` starts it (or, when the move input does not allow it yet,
//!   keeps the press pending until it does); `SprintReleased` only drops a pending press. A running sprint goes on
//!   after the key is let go, until the move input stops allowing it or `CanContinueSprinting` fails.
//! - The move input allows sprint when the normalised (strafe, forward) input is within 45 degrees of straight ahead
//!   (dot product with forward at least [`SPRINT_INPUT_DOT`]); no input does not allow it.
//! - A sprint press cancels crouch (`bDuck` 0). Crouch held (`bDuck` not 0) ends a sprint, firing ends it and blocks
//!   it (`CanSprint`, `CanContinueSprinting`). A sprint begins only on the ground or within [`SHORT_FALL`] s of
//!   leaving it (`IsOnGroundOrShortFall`); a jump sets the fall time to [`JUMP_FALL_DURATION`], so a sprint cannot
//!   begin in a jump but a running one goes on in the air.
//! - Sprinting scales `GroundSpeed` by the sprint definition's `FootSpeed` scale through the attribute stack
//!   formula (section 2), and the speed fraction by `SprintingPct` (section 3).
//! - Crouch: hold by default (`DuckPressed` sets `bDuck`, `DuckReleased` clears it); with the crouch toggle option
//!   a press flips it, a second press within `DoubleClickTime` ignored. Each move, unless falling, `bWantsToCrouch`
//!   follows `bDuck`. A jump press clears `bDuck` first and cannot jump while crouched or wanting to crouch
//!   (`CanJump`), so it only stands the pawn up.
//! - `StartCrouch` / `EndCrouch` move `EyeHeight` by the height change and set `BaseEyeHeight`
//!   (`SetBaseEyeheight`: crouched `min(0.8 CrouchHeight, CrouchHeight - 10)`, standing the class default).
//! - **Native, not read (public UE3 behaviour, UNVERIFIED for BL2):** the cylinder change itself. Crouching on the
//!   ground shrinks the cylinder to `CrouchRadius` and `CrouchHeight` and lowers the centre by the height change (the
//!   feet stay); standing up raises it again, and only when the standing cylinder fits there: under a ceiling the
//!   pawn stays crouched and tries again every tick. Here "fits" is our sweep's start-solid test.
//! - **Host stand-ins:** the fall time counts up while falling and is 0 while walking (where the game counts it
//!   was not read); "firing" is the trigger held with a weapon in hand (`Weapon.IsFiring` is the weapon's state).
//!
//! **Determinism.** The state is `f64` and every step is a pure function of the state, the input, the time step and
//! the collision world: the same sequence gives the same bits (tests). Rotations are rotator units (`i32`).

use super::collide::{CollisionWorld, Hit, SKIN, Shape};
use super::geom::{V3, ZERO, add, along_plane, dot, horizontal, length, normalize, scale, sub};
use crate::placement::rotator_axes;
use ow_core::units::Rotator;

/// The pawn's movement numbers, uu and seconds.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementParams {
    /// The pawn's collision shape.
    pub shape: Shape,
    /// `MaxStepHeight`.
    pub max_step_height: f64,
    /// `WalkableFloorZ`: the least floor normal Z that is walkable.
    pub walkable_floor_z: f64,
    /// `GroundSpeed`.
    pub ground_speed: f64,
    /// `AccelRate`.
    pub accel_rate: f64,
    /// The pawn speed fraction (section 3): 1 for Maya running on the keyboard.
    pub speed_fraction: f64,
    /// The physics volume's `GroundFriction`.
    pub ground_friction: f64,
    /// Braking: friction factor 2, sub-steps of at most 0.03 s, stop below 10 uu/s (section 4).
    pub braking_friction_factor: f64,
    pub braking_substep: f64,
    pub stop_speed: f64,
    /// `JumpZ`.
    pub jump_z: f64,
    /// `AirControl` (the player's, `PlayerAirControl`).
    pub air_control: f64,
    /// `bLimitFallAccel`.
    pub limit_fall_accel: bool,
    /// The start kick's speed threshold, uu/s (section 7.1).
    pub air_kick_speed: f64,
    /// The pawn's gravity Z, uu/s squared.
    pub gravity_z: f64,
    /// The physics volume's `FluidFriction` and `TerminalVelocity`.
    pub fluid_friction: f64,
    pub terminal_velocity: f64,
    /// Falling sub-steps: at most this long, at most this many per tick (section 7.3).
    pub fall_substep: f64,
    pub max_fall_substeps: u32,
    /// `BaseEyeHeight`, above the shape's centre.
    pub base_eye_height: f64,
    /// `ViewPitchMin`, `ViewPitchMax` (rotator units).
    pub view_pitch_min: i32,
    pub view_pitch_max: i32,
    /// Lane R3-MOVE: the crouched cylinder (`CrouchRadius`, `CrouchHeight`, a half height).
    pub crouch_shape: Shape,
    /// Lane R3-MOVE: `bCanCrouch`.
    pub can_crouch: bool,
    /// Lane R3-MOVE: `BaseEyeHeight` after standing up (`SetBaseEyeheight`: the pawn class default's).
    pub standing_eye_height: f64,
    /// Lane R3-MOVE: the speed fraction's crouched and sprinting factors (`CrouchedPct`, `SprintingPct`).
    pub crouched_pct: f64,
    pub sprinting_pct: f64,
    /// Lane R3-MOVE: the class has sprint settings (`DoSprint` refuses without them).
    pub can_sprint: bool,
    /// Lane R3-MOVE: the sprint definition's `FootSpeed` modifiers of type scale, summed: positive and non-positive
    /// apart, for the attribute stack formula (section 2).
    pub sprint_foot_speed_scale_up: f64,
    pub sprint_foot_speed_scale_down: f64,
    /// Lane R3-MOVE: the crouch toggle option (profile 134; off: hold to crouch) and `DoubleClickTime`.
    pub crouch_toggle: bool,
    pub double_click_time: f64,
    /// BL2_MMO fork: the bob amplitude `Bob`, the sprint's base `BobBaseValue` and the sprint definition's
    /// `BobScalar` (`NATIVE_PLAYER_MOVEMENT.md` section 15 step 5).
    pub bob: f64,
    pub bob_base_value: f64,
    pub sprint_bob_scalar: f64,
}

impl MovementParams {
    /// Maya on the keyboard, running.
    ///
    /// Read in the running game (bl-sdk, 2026-10-21, one session, `COLLISION_WALKING_VERIFICATION.md`): cylinder
    /// radius 42 and half height 80, `MaxStepHeight` 35, `WalkableFloorZ` 0.70, `GroundSpeed` 440, `AccelRate` 2048,
    /// `AirControl` 0.11, `JumpZ` 630, gravity -500, `BaseEyeHeight` 70. These are live property reads, not measured
    /// motion.
    ///
    /// Cooked values or native constants, UNVERIFIED in the game (`NATIVE_PLAYER_MOVEMENT.md`): `GroundFriction` 8,
    /// `FluidFriction` 0.3, `TerminalVelocity` 4000 (section 1, `Default__PhysicsVolume`); braking factor 2, 0.03 s
    /// sub-steps, the 10 uu/s stop (section 4); the falling sub-steps of 0.05 s, at most 8, and the 10 uu/s kick
    /// (section 7); `bLimitFallAccel` true, `ViewPitchMin`/`Max` -16384/16383 and the speed fraction 1 (sections
    /// 1 and 3).
    pub fn maya() -> MovementParams {
        MovementParams {
            shape: Shape::Cylinder { radius: 42.0, half_height: 80.0 },
            max_step_height: 35.0,
            walkable_floor_z: 0.7,
            ground_speed: 440.0,
            accel_rate: 2048.0,
            speed_fraction: 1.0,
            ground_friction: 8.0,
            braking_friction_factor: 2.0,
            braking_substep: 0.03,
            stop_speed: 10.0,
            jump_z: 630.0,
            air_control: 0.11,
            limit_fall_accel: true,
            air_kick_speed: 10.0,
            gravity_z: -500.0,
            fluid_friction: 0.3,
            terminal_velocity: 4000.0,
            fall_substep: 0.05,
            max_fall_substeps: 8,
            base_eye_height: 70.0,
            view_pitch_min: -16384,
            view_pitch_max: 16383,
            // Lane R3-MOVE: the cooked values of `NATIVE_PLAYER_MOVEMENT.md` sections 1, 11 and 12 (UNVERIFIED in
            // the game). The play mode and `--walk` replace them with the values read from the installed packages
            // (`super::pawn_data`); these are what a run without the packages (the suite) uses.
            crouch_shape: Shape::Cylinder { radius: 21.0, half_height: 50.0 },
            can_crouch: true,
            standing_eye_height: 70.0,
            crouched_pct: 0.5,
            sprinting_pct: 1.0,
            can_sprint: true,
            sprint_foot_speed_scale_up: 0.35,
            sprint_foot_speed_scale_down: 0.0,
            crouch_toggle: false,
            double_click_time: 0.25,
            bob: 0.005,
            bob_base_value: 0.005,
            sprint_bob_scalar: 1.0,
        }
    }

    /// Lane R3-MOVE: `GroundSpeed` while sprinting: the attribute stack formula (section 2) on the sprint
    /// definition's `FootSpeed` scale modifiers, `base x (1 + up) / (1 - down)`.
    pub fn sprint_ground_speed(&self) -> f64 {
        let down = 1.0 - self.sprint_foot_speed_scale_down;
        if down <= 0.0 {
            return self.ground_speed;
        }
        self.ground_speed * (1.0 + self.sprint_foot_speed_scale_up) / down
    }

    /// Lane R3-MOVE: the crouched `BaseEyeHeight` (`SetBaseEyeheight`): `min(0.8 CrouchHeight, CrouchHeight - 10)`.
    pub fn crouched_eye_height(&self) -> f64 {
        let h = self.crouch_shape.half_height();
        (0.8 * h).min(h - 10.0)
    }
}

/// Lane R3-MOVE: the move input allows sprint at this dot product with straight ahead or more
/// (`WillowPlayerInput.PlayerInput`'s constant).
pub const SPRINT_INPUT_DOT: f64 = 0.7071;
/// Lane R3-MOVE: a sprint may begin within this long of leaving the ground, s (`IsOnGroundOrShortFall`).
pub const SHORT_FALL: f64 = 0.3;
/// Lane R3-MOVE: the fall time a jump sets, s (`WillowPlayerPawn.DoJump`, section 13).
pub const JUMP_FALL_DURATION: f64 = 0.5;
/// Lane R3-MOVE: the eye height eases toward `BaseEyeHeight` at this rate, per second (section 15 step 2).
pub const EYE_HEIGHT_SPEED: f64 = 10.0;

/// The physics mode.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Physics {
    Walking,
    Falling,
}

/// One tick's input.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MoveInput {
    /// Forward and strafe (right) input, each -1 to 1 (keyboard: -1, 0 or 1).
    pub forward: f64,
    pub strafe: f64,
    /// Jump pressed this tick.
    pub jump: bool,
    /// View turn this tick, rotator units.
    pub yaw: i32,
    pub pitch: i32,
    /// Lane R3-MOVE: the sprint key and the crouch key are held (the mover finds their presses and releases), and
    /// the weapon is firing (a host stand-in: the trigger held with a weapon in hand).
    pub sprint: bool,
    pub crouch: bool,
    pub firing: bool,
}

impl MoveInput {
    pub fn new(forward: f64, strafe: f64, jump: bool, yaw: i32, pitch: i32) -> MoveInput {
        MoveInput { forward, strafe, jump, yaw, pitch, sprint: false, crouch: false, firing: false }
    }

    /// Lane R3-MOVE: the same input with the sprint key, the crouch key and the firing state as given.
    pub fn with_keys(mut self, sprint: bool, crouch: bool, firing: bool) -> MoveInput {
        self.sprint = sprint;
        self.crouch = crouch;
        self.firing = firing;
        self
    }
}

/// Lane R3-MOVE: the input and controller state sprint and crouch keep between ticks (the script's variables).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StanceState {
    /// `bDuck`, and the toggle mode's `bHoldDuck`.
    pub duck: bool,
    pub hold_duck: bool,
    /// `bWantsToCrouch`.
    pub wants_crouch: bool,
    /// `bTryToSprint` (a press waiting for the input to allow sprint) and `bWantsToSprint`.
    pub try_sprint: bool,
    pub wants_sprint: bool,
    /// `bCanSprint` from the last tick's input (what `SprintPressed` asks).
    pub input_allows_sprint: bool,
    /// The keys last tick, for their presses and releases.
    pub sprint_key: bool,
    pub crouch_key: bool,
    /// When the crouch key was last pressed in toggle mode (`LastDuckTime`), s of the mover's clock.
    pub last_duck_time: Option<f64>,
    /// `PlayerFallDuration`, s.
    pub fall_duration: f64,
    /// The mover's clock, s.
    pub time: f64,
}

/// What happened in a tick, besides the new state.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TickEvents {
    /// The pawn landed this tick, at this Z velocity (negative: down).
    pub landed: Option<f64>,
    /// The pawn left the ground this tick (a jump or a ledge).
    pub left_ground: bool,
    /// A walking step went up (uu climbed by step-ups this tick).
    pub stepped_up: f64,
    /// A trace started inside a brush this tick.
    pub start_solid: bool,
}

/// The pawn's movement state.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mover {
    pub params: MovementParams,
    /// The shape's centre, uu.
    pub location: V3,
    pub velocity: V3,
    pub physics: Physics,
    /// The view rotation (yaw drives the move; pitch only the view).
    pub view: Rotator,
    /// The floor's normal while walking.
    pub floor_normal: V3,
    /// Lane R3-MOVE: `bIsCrouched` and the sprint state (`bInSprintState`).
    pub crouched: bool,
    pub sprinting: bool,
    /// Lane R3-MOVE: `EyeHeight` and `BaseEyeHeight`, above the centre.
    pub eye_height: f64,
    pub base_eye_height: f64,
    /// Lane R3-MOVE: the script state behind sprint and crouch.
    pub stance: StanceState,
    /// BL2_MMO fork: `BobTime` and `WalkBob` (section 15 step 5).
    pub bob_time: f64,
    pub walk_bob: V3,
}

/// How many moves one walking or falling move may be split into (hits handled), before the rest is dropped.
const MAX_MOVE_PARTS: u32 = 4;

/// How far [`Mover::lift_out_of_solid`] searches upward, uu: the pawn's full height.
pub const SPAWN_LIFT: f64 = 160.0;

impl Mover {
    /// A pawn at `location`, falling (it settles onto the floor below, if any), facing `view`.
    pub fn spawn(params: MovementParams, location: V3, view: Rotator) -> Mover {
        Mover {
            params,
            location,
            velocity: ZERO,
            physics: Physics::Falling,
            view,
            floor_normal: [0.0, 0.0, 1.0],
            crouched: false,
            sprinting: false,
            eye_height: params.base_eye_height,
            base_eye_height: params.base_eye_height,
            stance: StanceState::default(),
            bob_time: 0.0,
            walk_bob: ZERO,
        }
    }

    /// Lane R3-MOVE: the collision shape now (standing or crouched).
    pub fn shape(&self) -> Shape {
        if self.crouched { self.params.crouch_shape } else { self.params.shape }
    }

    /// Lifts a pawn that starts inside a brush to the first free height up to [`SPAWN_LIFT`] uu above, in 1 uu steps,
    /// and returns how far it was lifted (`None`: no free height there, the pawn is left where it was). A **host
    /// stand-in**: how the game places a pawn at a player start (its spot search) was not read. Sanctuary's start is
    /// exactly half the cylinder's height above the floor under it, so the cylinder touches the floor, which the
    /// sweep counts as inside: the walk lifts it 1 uu.
    pub fn lift_out_of_solid(&mut self, world: &CollisionWorld) -> Option<f64> {
        let shape = self.shape();
        let mut lift = 0.0;
        while lift <= SPAWN_LIFT {
            let at = add(self.location, [0.0, 0.0, lift]);
            if !world.trace(&shape, at, at).start_solid {
                self.location = at;
                return Some(lift);
            }
            lift += 1.0;
        }
        None
    }

    /// The view location: the centre plus `EyeHeight` (section 17 without bob). Lane R3-MOVE: `EyeHeight` eases
    /// toward `BaseEyeHeight` (section 15 step 2 without its on-ground shift), so it differs from `BaseEyeHeight`
    /// only after a crouch or a stand-up; standing still it is `BaseEyeHeight` as before.
    pub fn eye(&self) -> V3 {
        add(add(self.location, self.walk_bob), [0.0, 0.0, self.eye_height])
    }

    /// BL2_MMO fork: the eye without `WalkBob` (the centre plus `EyeHeight`), where the arms are placed before
    /// [`Mover::weapon_bob`] is added (UNVERIFIED: the public UE3 weapon placement, not read for BL2).
    pub fn eye_unbobbed(&self) -> V3 {
        add(self.location, [0.0, 0.0, self.eye_height])
    }

    /// BL2_MMO fork: `WillowPawn.WeaponBob(Speed)` (`NATIVE_PLAYER_MOVEMENT.md` section 16), with `Speed` the
    /// weapon's `BobDamping`: X and Y are `WalkBob` times it, Z is `WalkBob.Z` times (0.55 x it + 0.45), lowered by
    /// min(vertical velocity, 300) x 0.005 while rising. An offset for the arms, not the camera.
    pub fn weapon_bob(&self, damping: f64) -> V3 {
        let mut z = (0.55 * damping + 0.45) * self.walk_bob[2];
        if self.velocity[2] > 0.0 {
            z -= self.velocity[2].min(300.0) * 0.005;
        }
        [damping * self.walk_bob[0], damping * self.walk_bob[1], z]
    }

    /// BL2_MMO fork: section 15 step 5, the bob, every tick after the eye height.
    fn update_bob(&mut self, dt: f64) {
        let p = &self.params;
        let b = if self.sprinting { p.bob_base_value * p.sprint_bob_scalar } else { p.bob.clamp(-0.05, 0.05) };
        if self.physics == Physics::Walking {
            let speed = (self.velocity[0] * self.velocity[0] + self.velocity[1] * self.velocity[1]).sqrt();
            let ground = self.ground_speed();
            if speed >= 10.0 && ground > 0.0 {
                self.bob_time += dt * ((speed * 0.7) / ground + 0.3);
            } else {
                self.bob_time += dt * 0.2;
            }
            if speed > 10.0 {
                let right = rotator_axes(Rotator::new(0, self.view.yaw, 0))[1];
                let side = b * speed * (8.0 * self.bob_time).sin();
                self.walk_bob = [right[0] * side, right[1] * side, b * 0.75 * speed * (16.0 * self.bob_time).sin()];
            }
        } else {
            self.bob_time = 0.0;
            let keep = 1.0 - (8.0 * dt).min(1.0);
            self.walk_bob = scale(self.walk_bob, keep);
        }
    }

    /// Advances by `dt` seconds.
    pub fn tick(&mut self, world: &CollisionWorld, input: &MoveInput, dt: f64) -> TickEvents {
        let mut events = TickEvents::default();
        if !(dt > 0.0 && dt.is_finite()) {
            return events;
        }
        self.look(input);
        let accel = self.acceleration(input);
        // Lane R3-MOVE: the script's input stage, `CheckJumpOrDuck` and the sprint state machine, in its order.
        self.stance.time += dt;
        self.input_stage(input);
        // `CheckJumpOrDuck`: the jump first (`CanJump`: not crouched, not wanting to crouch, walking) ...
        if input.jump && self.physics == Physics::Walking && !self.crouched && !self.stance.wants_crouch {
            // Section 13: walking, Z velocity becomes JumpZ and physics falling.
            self.velocity[2] = self.params.jump_z;
            self.physics = Physics::Falling;
            self.stance.fall_duration = JUMP_FALL_DURATION;
            events.left_ground = true;
        }
        // ... then, unless falling, `ShouldCrouch(bDuck != 0)` ...
        if self.physics != Physics::Falling && self.params.can_crouch {
            self.stance.wants_crouch = self.stance.duck;
        }
        self.sprint_stage(input);
        // The native crouch and stand-up, before the move (public UE3, UNVERIFIED: module documentation).
        self.update_crouch(world);
        match self.physics {
            Physics::Walking => self.walk(world, accel, dt, &mut events),
            Physics::Falling => self.fall(world, accel, dt, &mut events),
        }
        // Stand-in: the fall time counts while falling.
        if self.physics == Physics::Falling {
            self.stance.fall_duration += dt;
        } else {
            self.stance.fall_duration = 0.0;
        }
        self.ease_eye(dt);
        self.update_bob(dt);
        events
    }

    /// Lane R3-MOVE: the key events (`SprintPressed`, `SprintReleased`, `DuckPressed`, `DuckReleased`, the jump's
    /// crouch clear) and `WillowPlayerInput.PlayerInput`'s sprint check, for one tick.
    fn input_stage(&mut self, input: &MoveInput) {
        let toggle = self.params.crouch_toggle;
        let st = &mut self.stance;
        let cancel_duck = |st: &mut StanceState| {
            if st.duck {
                st.duck = false;
                if toggle {
                    st.hold_duck = false;
                }
            }
        };
        // `SprintPressed` asks the last tick's input; `SprintReleased` drops a pending press.
        let mut pressed_sprint = false;
        if input.sprint && !st.sprint_key {
            if st.input_allows_sprint {
                cancel_duck(st);
                pressed_sprint = true;
            } else {
                st.try_sprint = true;
            }
        } else if !input.sprint && st.sprint_key {
            st.try_sprint = false;
        }
        st.sprint_key = input.sprint;
        if input.crouch && !st.crouch_key {
            if toggle {
                let repeat = st.last_duck_time.is_some_and(|t| st.time - t < self.params.double_click_time);
                if !repeat {
                    st.hold_duck = !st.hold_duck;
                    st.duck = st.hold_duck;
                    st.last_duck_time = Some(st.time);
                }
            } else {
                st.duck = true;
            }
        } else if !input.crouch && st.crouch_key && !toggle {
            st.duck = false;
        }
        st.crouch_key = input.crouch;
        if input.jump {
            cancel_duck(st);
        }
        // `PlayerInput`: the input allows sprint within 45 degrees of ahead; a pending press then goes through.
        let dir = [input.strafe, input.forward, 0.0];
        st.input_allows_sprint = normalize(dir).is_some_and(|d| d[1] >= SPRINT_INPUT_DOT);
        if st.try_sprint && st.input_allows_sprint {
            cancel_duck(st);
            pressed_sprint = true;
            st.try_sprint = false;
        }
        if pressed_sprint {
            // `CheckJumpOrDuck` then `DoSprint`: wanted, begun now when it can and the pawn is on the ground.
            st.wants_sprint = true;
        }
    }

    /// `IsOnGroundOrShortFall`.
    fn on_ground_or_short_fall(&self) -> bool {
        self.physics == Physics::Walking || self.stance.fall_duration < SHORT_FALL
    }

    /// `CanSprint` (no melee, zoom or off-hand weapon in the host).
    fn can_begin_sprint(&self, input: &MoveInput) -> bool {
        self.params.can_sprint && !self.sprinting && !input.firing
    }

    /// Lane R3-MOVE: `DoSprint` and `PlayerWalking.ProcessMove`'s sprint state machine.
    fn sprint_stage(&mut self, input: &MoveInput) {
        if !self.params.can_sprint {
            self.stance.wants_sprint = false;
        }
        if self.sprinting {
            // `CanContinueSprinting` (crouch key, firing) and the input.
            if self.stance.duck || input.firing || !self.stance.input_allows_sprint {
                self.sprinting = false;
            }
        } else if self.stance.wants_sprint {
            if !self.stance.input_allows_sprint {
                self.stance.wants_sprint = false;
            } else if self.on_ground_or_short_fall() && self.can_begin_sprint(input) {
                self.sprinting = true;
                self.stance.wants_sprint = false;
            }
        }
    }

    /// Lane R3-MOVE: the native crouch and stand-up (module documentation), with `StartCrouch` / `EndCrouch`.
    fn update_crouch(&mut self, world: &CollisionWorld) {
        let p = self.params;
        let adjust = p.shape.half_height() - p.crouch_shape.half_height();
        let want = self.stance.wants_crouch && p.can_crouch;
        if want && !self.crouched {
            if self.physics == Physics::Walking {
                self.location[2] -= adjust;
            }
            self.crouched = true;
            self.eye_height += adjust;
            self.base_eye_height = p.crouched_eye_height();
        } else if !want && self.crouched {
            let at = if self.physics == Physics::Walking { add(self.location, [0.0, 0.0, adjust]) } else { self.location };
            let hit = world.trace(&p.shape, at, at);
            if hit.start_solid {
                // No room: stay crouched, try again next tick.
                return;
            }
            self.location = at;
            self.crouched = false;
            self.eye_height -= adjust;
            self.base_eye_height = p.standing_eye_height;
        }
    }

    /// Lane R3-MOVE: section 15 steps 2 and 4 (without the on-ground shift): `EyeHeight` toward `BaseEyeHeight` by
    /// `min(1, dt x 10)`, then clamped between `-0.5` half height and half height plus `MaxStepHeight`.
    fn ease_eye(&mut self, dt: f64) {
        let alpha = (dt * EYE_HEIGHT_SPEED).min(1.0);
        self.eye_height += (self.base_eye_height - self.eye_height) * alpha;
        let h = self.shape().half_height();
        self.eye_height = self.eye_height.clamp(-0.5 * h, h + self.params.max_step_height);
    }

    fn look(&mut self, input: &MoveInput) {
        let yaw = self.view.yaw.wrapping_add(input.yaw);
        let pitch = self
            .view
            .pitch
            .saturating_add(input.pitch)
            .clamp(self.params.view_pitch_min, self.params.view_pitch_max);
        // Yaw wraps into one signed turn (`frame::normalize_axis`).
        self.view = Rotator::new(pitch, crate::placement::normalize_axis(yaw), self.view.roll);
    }

    /// Section 9: (forward input x the yaw-only forward vector) + (strafe input x its right vector), Z zeroed,
    /// normalised, times `AccelRate`.
    fn acceleration(&self, input: &MoveInput) -> V3 {
        let axes = rotator_axes(Rotator::new(0, self.view.yaw, 0));
        let dir = add(scale(axes[0], input.forward), scale(axes[1], input.strafe));
        match normalize(horizontal(dir)) {
            Some(d) => scale(d, self.params.accel_rate),
            None => ZERO,
        }
    }

    /// Lane R3-MOVE: the speed fraction now (section 3, keyboard): crouched `CrouchedPct`, else sprinting
    /// `SprintingPct` (no walk key in the host).
    pub fn speed_fraction(&self) -> f64 {
        let p = &self.params;
        if self.crouched {
            p.speed_fraction * p.crouched_pct
        } else if self.sprinting {
            p.speed_fraction * p.sprinting_pct
        } else {
            p.speed_fraction
        }
    }

    /// Lane R3-MOVE: `GroundSpeed` now: the sprint definition's modifier applies while sprinting.
    pub fn ground_speed(&self) -> f64 {
        if self.sprinting { self.params.sprint_ground_speed() } else { self.params.ground_speed }
    }

    /// Section 4: the ground velocity step (with input) or braking (without).
    fn ground_velocity(&mut self, accel: V3, dt: f64) {
        let p = self.params;
        let f = self.speed_fraction();
        let max_accel = p.accel_rate * f;
        let max_speed = self.ground_speed() * f;
        let mut v = horizontal(self.velocity);
        match normalize(accel) {
            Some(dir) => {
                let a = scale(dir, max_accel);
                let speed = length(v);
                // V = V - (V - Dir |V|) dt Friction.
                v = sub(v, scale(sub(v, scale(dir, speed)), dt * p.ground_friction));
                v = add(v, scale(a, dt));
                let s = length(v);
                if s > max_speed {
                    v = scale(v, max_speed / s);
                }
            }
            None => {
                let start = v;
                let mut remaining = dt;
                let mut sum = ZERO;
                let mut forward_time = 0.0;
                while remaining > 0.0 {
                    let sub_dt = remaining.min(p.braking_substep);
                    v = sub(v, scale(v, p.braking_friction_factor * sub_dt * p.ground_friction));
                    if dot(v, start) > 0.0 {
                        sum = add(sum, scale(v, sub_dt));
                        forward_time += sub_dt;
                    }
                    remaining -= sub_dt;
                }
                v = if forward_time > 0.0 { scale(sum, 1.0 / forward_time) } else { ZERO };
                if dot(v, start) <= 0.0 || length(v) < p.stop_speed {
                    v = ZERO;
                }
            }
        }
        self.velocity = v;
    }

    fn walk(&mut self, world: &CollisionWorld, accel: V3, dt: f64, events: &mut TickEvents) {
        self.ground_velocity(accel, dt);
        let delta = scale(self.velocity, dt);
        let walls = self.move_along_floor(world, delta, events);
        // The velocity loses what pushed into the walls the move slid along (stand-in).
        for n in walls {
            let into = dot(self.velocity, n);
            if into < 0.0 {
                self.velocity = sub(self.velocity, scale(n, into));
            }
        }
        self.find_floor(world, events);
    }

    /// The walking move (stand-in, module documentation). Returns the horizontal wall normals it slid along.
    fn move_along_floor(&mut self, world: &CollisionWorld, delta: V3, events: &mut TickEvents) -> Vec<V3> {
        let p = self.params;
        let shape = self.shape();
        let mut remaining = delta;
        let mut walls: Vec<V3> = Vec::new();
        let mut stepped = false;
        for _ in 0..MAX_MOVE_PARTS {
            if length(remaining) < 1e-9 {
                break;
            }
            let hit = world.trace(&shape, self.location, add(self.location, remaining));
            events.start_solid |= hit.start_solid;
            self.location = hit.end;
            if !hit.blocked() {
                break;
            }
            let left = scale(remaining, 1.0 - hit.fraction);
            if hit.normal[2] >= p.walkable_floor_z {
                // A walkable ramp ahead: the rest of the horizontal move goes along its plane.
                let h = horizontal(left);
                let rise = -(hit.normal[0] * h[0] + hit.normal[1] * h[1]) / hit.normal[2];
                remaining = [h[0], h[1], rise];
                continue;
            }
            if !stepped {
                stepped = true;
                if let Some(climb) = self.step_up(world, horizontal(left), events) {
                    events.stepped_up += climb;
                    // The step took the whole horizontal rest of the move.
                    remaining = ZERO;
                    continue;
                }
            }
            // A wall: slide along it, horizontally.
            let Some(n) = normalize(horizontal(hit.normal)) else {
                break;
            };
            let mut slide = horizontal(along_plane(left, n));
            for w in &walls {
                // A slide back into an earlier wall: a corner, stop.
                if dot(slide, *w) < -1e-9 {
                    slide = ZERO;
                }
            }
            walls.push(n);
            remaining = slide;
        }
        walls
    }

    /// Up by `MaxStepHeight`, across by `across`, back down onto a walkable floor (stand-in). Returns how far up the
    /// pawn ended, or `None` (nothing moved) when the step does not land on a walkable floor or makes no progress. A
    /// down trace that finds no floor is no step: the pawn would otherwise be carried over the obstacle and off a
    /// ledge beyond it (review r1 of PR #349).
    pub(super) fn step_up(&mut self, world: &CollisionWorld, across: V3, events: &mut TickEvents) -> Option<f64> {
        let p = self.params;
        let shape = self.shape();
        let start = self.location;
        let up = world.trace(&shape, start, add(start, [0.0, 0.0, p.max_step_height]));
        events.start_solid |= up.start_solid;
        let lifted = up.end[2] - start[2];
        if lifted <= SKIN {
            return None;
        }
        let over = world.trace(&shape, up.end, add(up.end, across));
        events.start_solid |= over.start_solid;
        if length(horizontal(sub(over.end, up.end))) < 0.5 * length(across).min(1.0) {
            return None;
        }
        let down = world.trace(&shape, over.end, sub(over.end, [0.0, 0.0, lifted + 2.0 * SKIN]));
        events.start_solid |= down.start_solid;
        if down.start_solid || !down.blocked() || down.normal[2] < p.walkable_floor_z {
            return None;
        }
        self.location = down.end;
        self.floor_normal = down.normal;
        Some(down.end[2] - start[2])
    }

    /// After a walking move: down by up to `MaxStepHeight` onto a walkable floor, else falling (stand-in).
    fn find_floor(&mut self, world: &CollisionWorld, events: &mut TickEvents) {
        let p = self.params;
        let probe = p.max_step_height + 2.0 * SKIN;
        let down: Hit = world.trace(&self.shape(), self.location, sub(self.location, [0.0, 0.0, probe]));
        events.start_solid |= down.start_solid;
        if down.blocked() && down.normal[2] >= p.walkable_floor_z {
            self.location = down.end;
            self.floor_normal = down.normal;
            self.velocity[2] = 0.0;
        } else {
            self.physics = Physics::Falling;
            self.velocity[2] = 0.0;
            events.left_ground = true;
        }
    }

    /// Section 7: the falling step. Steps 1 and 2 (the air-control limit with its start kick, and the low-air-control
    /// speed cap) are worked out once per tick, from the frame's `dt` and the horizontal speed at the tick's start, as
    /// the record orders them before the sub-steps of step 3.
    fn fall(&mut self, world: &CollisionWorld, accel: V3, dt: f64, events: &mut TickEvents) {
        let p = self.params;
        let mut a = horizontal(accel);
        let old_h = length(horizontal(self.velocity));
        if p.limit_fall_accel {
            let mut limit = p.accel_rate * p.air_control;
            if old_h < p.air_kick_speed && p.air_control > 0.0 {
                limit += (p.air_kick_speed - old_h) / dt;
            }
            let m = length(a);
            if m > limit {
                a = scale(a, limit / m);
            }
        }
        a[2] += p.gravity_z;
        let cap_horizontal = p.air_control <= 0.05 && old_h >= self.ground_speed();
        let mut remaining = dt;
        let mut steps = 0u32;
        while remaining > 0.0 && steps < p.max_fall_substeps {
            steps = steps.saturating_add(1);
            let sub_dt = remaining.min(p.fall_substep);
            remaining -= sub_dt;
            self.velocity = add(scale(self.velocity, 1.0 - p.fluid_friction * sub_dt), scale(a, sub_dt));
            // Section 7.2: at low air control, horizontal speed already at GroundSpeed may not grow.
            if cap_horizontal {
                let h = horizontal(self.velocity);
                let s = length(h);
                if s > old_h {
                    let k = old_h / s;
                    self.velocity = [h[0] * k, h[1] * k, self.velocity[2]];
                }
            }
            let landed = self.fall_move(world, scale(self.velocity, sub_dt), events);
            let speed = length(self.velocity);
            if speed > p.terminal_velocity {
                self.velocity = scale(self.velocity, p.terminal_velocity / speed);
            }
            if landed {
                break;
            }
        }
    }

    /// One falling sub-step's move; true when it landed.
    fn fall_move(&mut self, world: &CollisionWorld, delta: V3, events: &mut TickEvents) -> bool {
        let p = self.params;
        let mut remaining = delta;
        for _ in 0..MAX_MOVE_PARTS {
            if length(remaining) < 1e-9 {
                break;
            }
            let hit = world.trace(&self.shape(), self.location, add(self.location, remaining));
            events.start_solid |= hit.start_solid;
            self.location = hit.end;
            if !hit.blocked() {
                break;
            }
            if hit.normal[2] >= p.walkable_floor_z {
                // Section 7.5: a walkable surface lands the pawn.
                events.landed = Some(self.velocity[2]);
                self.physics = Physics::Walking;
                self.floor_normal = hit.normal;
                self.velocity[2] = 0.0;
                return true;
            }
            // Otherwise it slides along the surface and goes on.
            let n = hit.normal;
            remaining = along_plane(scale(remaining, 1.0 - hit.fraction), n);
            let into = dot(self.velocity, n);
            if into < 0.0 {
                self.velocity = sub(self.velocity, scale(n, into));
            }
        }
        false
    }
}
