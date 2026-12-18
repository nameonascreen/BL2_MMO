//! Owner: lane H4-PLAY. The play mode: walk a map in the window as the pawn, first person, with WASD, the mouse and
//! space, colliding with the world (`crate::movement`). `ow-host --game <install> --map Sanctuary --play`.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-57-*`.
//!
//! **Three parts, split along the host boundary (D18).**
//! - [`InputCollector`], host side: winit's keys and mouse motion become a [`PlayInput`] message per frame. Mouse
//!   pixels become whole rotator units here ([`TURN_PER_PIXEL`], the remainder carried to the next frame), so the
//!   message is integers and booleans only. Escape releases the cursor, a left click takes it again, F1 toggles the
//!   fly camera, losing focus releases everything. The cursor itself is grabbed by `crate::app` from
//!   [`InputCollector::wants_grab`].
//! - [`PlayWorld`], the simulation (`crate::sim::Simulation`): the mover at the fixed step of `--walk`
//!   ([`step_seconds`], decision D13's 1/60 s), on the event-loop thread, from an accumulator of real frame time,
//!   at most [`MAX_STEPS_PER_FRAME`] steps a frame (time beyond that is dropped and counted, so a stall does not
//!   fast-forward the pawn). Its snapshot carries the view: the eye interpolated between the last two steps by the
//!   accumulator's leftover, and the rotation of the last step plus the turn not yet stepped (so the mouse answers
//!   at the frame rate; the rotation is not interpolated). A script ([`ScriptCursor`]) replaces the player's input
//!   when given: one input per step, whatever the frame times, so a scripted run is a function of its script only.
//! - [`PlayDrawer`], the renderer: H2's [`SceneRenderer`] seen from the snapshot's view, with the matrices from
//!   `crate::frame`.
//! - The loaded world (lane H-WORLD, `crate::world`), when given: ticked once per step, after the mover, by the step's
//!   length, so `WorldInfo.TimeSeconds` and `DeltaSeconds` advance with the simulation and a scripted run's world is a
//!   function of its script too. Its pawns go out in the snapshot for the drawer; nothing the drawer does reaches the
//!   world or the mover. The world's state is folded into its own digest ([`WorldStats::digest`]), so the path
//!   digests mean what they meant before.
//!
//! **The view.** The eye is the pawn's centre plus `BaseEyeHeight` 70 (read live, `MovementParams::maya`, the same as
//! `--walk`'s [`Mover::eye`]); the game's eye-height easing and bob (`NATIVE_PLAYER_MOVEMENT.md` section 15) are not
//! applied (lane R3-MOVE: the eye height eases after a crouch or a stand-up, `Mover::eye`). The field of view is the record's default (section 19): 70 degrees horizontal at 16:9, which the game
//! stores as the vertical angle `2 atan(tan(35 deg) x 0.5625)`, 42.996 degrees ([`vertical_fov_deg`]); kept
//! vertical at other aspects. UNVERIFIED in the running game, as is everything about the pawn's movement.
//!
//! **Host choices, not the game's:** [`TURN_PER_PIXEL`] (the game's mouse sensitivity is not read), the bindings,
//! [`MAX_STEPS_PER_FRAME`], [`NEAR`], and the headless frame pattern [`HEADLESS_FRAMES`].

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ow_core::num::{atan_f64, tan_f64, trunc_i32_f64};
use ow_core::sim::DEFAULT_STEP_SECONDS;
use ow_core::units::Rotator;

use crate::camera::{Controls, FlyCamera, PITCH_LIMIT};
use crate::draw::DrawPlan;
use crate::frame::{self, Mat4};
use crate::movement::collide::CollisionWorld;
use crate::movement::geom::{V3, floor_index};
use crate::movement::mover::{MoveInput, Mover};
use crate::movement::walk::{PathDigest, ScriptCursor, Segment};
use crate::render::{DrawReport, Drawer, Lighting, SceneRenderer, TextureSource};
use crate::sim::{HostCommand, PlayInput, ShotView, SimError, Simulation, Snapshot, ViewPose};
use crate::weapon::{Gun, RangeSource, Shot};
use crate::world::{WorldFrame, WorldTick};

/// The simulation step: `--walk`'s, decision D13's default 1/60 s, as `f64`.
pub fn step_seconds() -> f64 {
    f64::from(DEFAULT_STEP_SECONDS)
}

/// The most steps one frame may take; frame time beyond them is dropped ([`PlayStats::dropped_steps`]).
pub const MAX_STEPS_PER_FRAME: u32 = 8;

/// BL2_MMO fork: the wall time an interactive frame may spend stepping the simulation before it drops the rest (a
/// host choice: two 60 Hz frames' worth, so stepping alone can't hold the window under 30 fps).
pub const STEP_BUDGET: Duration = Duration::from_millis(33);
/// Rotator units per pixel of mouse motion (a host choice, as `crate::camera`'s: about 0.11 degrees).
pub const TURN_PER_PIXEL: f64 = 20.0;
/// Lane R2-UPSTREAM (upstream 82a2c6ab): rotator units per second for held arrow-key look (about 110 degrees a
/// second; a host fallback, UNVERIFIED in game), and the longest frame it is scaled by, so a stall cannot spin the view.
pub const KEY_TURN_PER_SECOND: f64 = 20_000.0;
const MAX_KEY_TURN_DT_SECS: f64 = 0.1;
/// The most turn one frame's mouse motion may add, rotator units (four turns): a wild motion is clamped, not
/// wrapped through the int conversion.
pub const MAX_TURN_PER_FRAME: f64 = 4.0 * 65536.0;
/// The default field of view: 70 degrees horizontal at 16:9 (`NATIVE_PLAYER_MOVEMENT.md` sections 18-19).
pub const DEFAULT_FOV_DEG: f64 = 70.0;
/// The near plane, uu (the host's; the game's is not read).
pub const NEAR: f32 = 10.0;
/// The frame times the headless runner cycles through: uneven on purpose, one beyond [`MAX_STEPS_PER_FRAME`] steps, so
/// a test of "the same path whatever the frame times" sees short, long and dropped frames.
pub const HEADLESS_FRAMES: [Duration; 6] = [
    Duration::from_micros(16_667),
    Duration::from_millis(7),
    Duration::from_millis(33),
    Duration::from_millis(4),
    Duration::from_millis(250),
    Duration::from_millis(16),
];
/// A trace sample every this many steps (a quarter second).
pub const TRACE_EVERY: u64 = 15;

/// The vertical field of view of [`DEFAULT_FOV_DEG`] at 16:9: `ToVFOV` of section 18, `2 atan(tan(h / 2) x 0.5625)`.
pub fn vertical_fov_deg() -> f64 {
    // Lane R3-MENUBG: the front end's menu camera's FOV while its view is current (crate::menu::scene).
    if let Some(h) = crate::menu::scene::fov_override_h_deg() {
        return crate::world::fov::to_vfov(h);
    }
    // BL2_MMO fork (decision 2026-12-13-02): the director camera's FOV.
    if let Some(h) = crate::world::cinematic::current_camera().and_then(|c| c.fov_h_deg) {
        return crate::world::fov::to_vfov(f64::from(h));
    }
    // Lane V7-OPTIONS: the options menu's field of view once the host's settings were loaded (crate::settings).
    let half = crate::settings::loaded_fov_h_deg().unwrap_or(DEFAULT_FOV_DEG).to_radians() / 2.0;
    (2.0 * atan_f64(tan_f64(half) * 0.5625)).to_degrees()
}

/// Projection times view for `view` in a `width` x `height` drawable (reverse-Z, no far plane), through
/// `crate::frame`. `None` for a zero size or a view the boundary refuses.
pub fn view_projection(view: &ViewPose, width: u32, height: u32) -> Option<Mat4> {
    view_projection_near(view, width, height, NEAR)
}

/// [`view_projection`] with another near plane, uu (the first-person arms use their own: `crate::anim::arms`).
pub fn view_projection_near(view: &ViewPose, width: u32, height: u32, near: f32) -> Option<Mat4> {
    if width == 0 || height == 0 {
        return None;
    }
    let aspect = width as f32 / height as f32;
    // BL2_MMO fork (decision 2026-12-13-06): a director camera's FOV is horizontal, its frame constrained or not.
    let fov = crate::world::cinematic::current_camera()
        .and_then(|c| c.vertical_fov_deg(aspect))
        .unwrap_or(vertical_fov_deg() as f32);
    let projection = frame::perspective_reverse_z_infinite(fov, aspect, near)?;
    Some(projection.mul(&frame::view_matrix(view.eye, view.rotation)?))
}

// ------------------------------------------------------------------------------------------------------ input

/// Host-side input: winit events in, one [`PlayInput`] per frame out (module documentation).
#[derive(Debug, Clone, Default)]
pub struct InputCollector {
    /// The player drives the pawn (not a scripted run): movement keys count and the cursor is wanted at start.
    interactive: bool,
    held: PlayInput,
    jump: bool,
    toggle_fly: bool,
    /// Turn not yet sent, rotator units (yaw, pitch), with the fraction kept.
    turn: [f64; 2],
    want_grab: bool,
    /// BL2_MMO fork (decision 2026-12-15-02): keys pressed while no movie took the keys; their release does not go to
    /// a movie opened in between (Escape's release closed the pause menu it had just opened).
    pressed_outside: Vec<winit::keyboard::KeyCode>,
    /// Whether mouse motion turns the view: set by the host from the grab it got.
    look: bool,
    /// Lane R2-UPSTREAM (upstream 82a2c6ab): drag-look while the right button is held with the cursor let go, and the
    /// held arrow keys (look backup).
    drag_look: bool,
    arrows: [bool; 4],
    /// The trigger was pressed since the last message (a click shorter than a frame still counts).
    fire_press: bool,
    /// The window's inner size and the cursor's position in it, physical pixels (BL2_MMO fork: the UI movies' mouse).
    window_size: (f64, f64),
    cursor: (f64, f64),
}

/// The engine's name of a key (UE3's `Keys` names), for the UI movies; `None` for keys they do not need.
fn engine_key_name(code: winit::keyboard::KeyCode) -> Option<&'static str> {
    use winit::keyboard::KeyCode as K;
    Some(match code {
        K::Enter | K::NumpadEnter => "Enter",
        K::Escape => "Escape",
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::Space => "SpaceBar",
        K::Tab => "Tab",
        K::Backspace => "BackSpace",
        K::KeyA => "A",
        K::KeyD => "D",
        K::KeyE => "E",
        K::KeyQ => "Q",
        K::KeyS => "S",
        K::KeyW => "W",
        _ => return None,
    })
}

impl InputCollector {
    /// A collector for an interactive run (it wants the cursor at once) or a scripted one (keys other than Escape and
    /// F1 do nothing, and the cursor is left alone).
    pub fn new(interactive: bool) -> InputCollector {
        InputCollector { interactive, want_grab: interactive, ..InputCollector::default() }
    }

    /// BL2_MMO fork: while a UI movie is shown the cursor is the menu's, so it is not grabbed.
    pub fn wants_grab(&self) -> bool {
        self.want_grab && !crate::world::movies::captures_input()
    }

    /// The window's inner size, for the cursor's place over the UI movies (BL2_MMO fork).
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.window_size = (f64::from(width.max(1)), f64::from(height.max(1)));
    }

    fn cursor_fraction(&self) -> (f64, f64) {
        let (w, h) = if self.window_size.0 > 0.0 { self.window_size } else { (1280.0, 720.0) };
        (self.cursor.0 / w, self.cursor.1 / h)
    }

    /// The host says whether mouse motion should turn the view (the cursor is grabbed, or grabbing was refused and
    /// the raw motion is used with a visible cursor).
    /// With the cursor let go (Escape, focus lost, a refused grab with no fallback) the trigger is let go too, so a
    /// held button does not keep firing behind the menu-less cursor (review r1 of PR #366).
    pub fn set_look(&mut self, look: bool) {
        self.look = look;
        if look {
            self.drag_look = false; // Lane R2-UPSTREAM
        } else {
            if !self.drag_look {
                self.turn = [0.0; 2];
            }
            self.held.fire = false;
            self.fire_press = false;
        }
    }

    /// Lane R2-UPSTREAM (upstream 82a2c6ab): whether right-button drag-look is on (the cursor let go).
    pub fn is_drag_looking(&self) -> bool {
        self.drag_look
    }

    /// Lane R2-UPSTREAM (upstream 82a2c6ab): the right button. With the cursor let go, holding it turns the view by
    /// the mouse without a grab (for remote desktops that refuse one); a release ends it.
    pub fn right_button(&mut self, down: bool) {
        if !down {
            if self.drag_look {
                self.drag_look = false;
                if !self.look {
                    self.turn = [0.0; 2];
                }
            }
        } else if self.interactive && !self.look && !crate::world::movies::captures_input() {
            self.drag_look = true;
        }
    }

    pub fn window_event(&mut self, event: &winit::event::WindowEvent) {
        use winit::event::{ElementState, MouseButton, WindowEvent};
        use winit::keyboard::PhysicalKey;
        match event {
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(code, event.state == ElementState::Pressed, event.repeat, *is_synthetic);
                }
            }
            WindowEvent::Resized(size) => self.set_window_size(size.width, size.height),
            // BL2_MMO fork: while a UI movie is shown, the cursor and the left button are the menu's.
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                if crate::world::movies::captures_input() {
                    let (fx, fy) = self.cursor_fraction();
                    crate::world::movies::push_window_mouse(0, fx, fy);
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if crate::world::movies::captures_input() => {
                let (fx, fy) = self.cursor_fraction();
                crate::world::movies::push_window_mouse(if *state == ElementState::Pressed { 1 } else { 2 }, fx, fy);
                self.held.fire = false;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.left_button(*state == ElementState::Pressed);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } => {
                self.right_button(*state == ElementState::Pressed); // Lane R2-UPSTREAM
            }
            WindowEvent::Focused(false) => self.focus_lost(),
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta), // Lane R4-LOADOUT hook
            _ => {}
        }
    }

    /// A key went down (`down`) or up; `repeat` for the system's auto-repeat of a held key; `synthetic` for the
    /// presses and releases winit makes up when the window gains or loses focus with keys held. A made-up press is
    /// ignored, so coming back to the window with W or space held neither walks nor jumps (review r1 of PR #355);
    /// a made-up release still releases.
    pub fn key(&mut self, code: winit::keyboard::KeyCode, down: bool, repeat: bool, synthetic: bool) {
        use winit::keyboard::KeyCode;
        if down && synthetic {
            return;
        }
        let press = down && !repeat;
        // BL2_MMO fork: while a UI movie plays, keys also go to it by the engine's key names (`world::movies`).
        let capturing = crate::world::movies::captures_input();
        let pressed_outside = self.pressed_outside.contains(&code);
        if !repeat {
            if down && !capturing && !pressed_outside {
                self.pressed_outside.push(code);
            } else if !down {
                self.pressed_outside.retain(|k| *k != code);
            }
        }
        if !repeat && capturing
            && !(!down && pressed_outside)
            && let Some(name) = engine_key_name(code)
        {
            crate::world::movies::push_window_key(name, if down { 0 } else { 1 });
        }
        // Lane R2-OPTIONS hook: with the game's bindings read (crate::settings::bindings), a key acts by the action
        // names it is bound to now (the options' rebinding applied); the host's own Escape, F1 and fly keys stay.
        if self.interactive
            && !matches!(code, KeyCode::Escape | KeyCode::F1)
            && crate::settings::bindings::have_bindings()
        {
            let actions = crate::settings::bindings::key_name(code)
                .map(crate::settings::bindings::actions_for_key)
                .unwrap_or_default();
            let mut handled = false;
            for action in &actions {
                handled |= match action.as_str() {
                    "MoveForward" => (self.held.forward = down, true).1,
                    "MoveBackward" => (self.held.back = down, true).1,
                    "StrafeLeft" => (self.held.left = down, true).1,
                    "StrafeRight" => (self.held.right = down, true).1,
                    "Sprint" => (self.held.fast = down, true).1,
                    "Jump" => {
                        if press {
                            self.jump = true;
                        }
                        true
                    }
                    "Use" => {
                        if press {
                            crate::world::touch::request_use();
                        }
                        true
                    }
                    // Lane R8-UPINV hook: the inventory's actions run the game's ShowStatusMenu_Inventory (crate::inventory).
                    // BL2_MMO fork (decision 2026-12-14-25): the other status menu screens by their own actions and
                    // the controller's own functions (Tab, K, L, M by default).
                    a @ ("Inventory" | "StatusMenu" | "Skills" | "Logs" | "Map" | "Challenges") => {
                        if press && !crate::world::movies::captures_input() {
                            crate::inventory::status_menu::request_screen(a);
                        }
                        true
                    }
                    // BL2_MMO fork: reload and crouch by their bound keys too.
                    "Reload" => {
                        if press {
                            self.held.reloads += 1;
                        }
                        true
                    }
                    a if crate::settings::bindings::is_crouch_action(a) || a == "Duck" => (self.held.crouch = down, true).1,
                    // Lane R5-PHASELOCK hook: the action skill's input action (its name read from the data).
                    a if crate::action_skill::is_action_skill_action(a) => {
                        if press {
                            self.held.action_skill += 1;
                        }
                        true
                    }
                    // Lane R5-MELEE-GRENADE hook: the melee and grenade actions' bound keys (crate::melee).
                    crate::melee::MELEE_ACTION | crate::melee::GRENADE_ACTION => {
                        if press {
                            if action.as_str() == crate::melee::MELEE_ACTION {
                                self.held.melees += 1;
                            } else {
                                self.held.grenades += 1;
                            }
                        }
                        true
                    }
                    // Lane R4-LOADOUT hook: the number keys' and the wheel's switch actions (crate::loadout).
                    a if crate::loadout::action_request(a).is_some() => {
                        if press {
                            self.held.weapon_switch.hear(a);
                        }
                        true
                    }
                    _ => false,
                };
            }
            // BL2_MMO fork: a key whose bound actions the host does not act on keeps the host's own default below
            // (so the walk keys still walk when the bindings' names are not the ones listed here), unless the
            // options moved its default action to another key.
            let moved_away = crate::settings::bindings::key_name(code)
                .is_some_and(|k| !crate::settings::bindings::actions_for_default_key_moved(k).is_empty());
            if handled || moved_away {
                match code {
                    KeyCode::KeyE => self.held.up = down,
                    KeyCode::KeyQ => self.held.down = down,
                    _ => {}
                }
                return;
            }
        }
        match code {
            KeyCode::Escape if press => {
                self.want_grab = false;
                if std::env::var_os("OW_MENU_TRACE").is_some() {
                    eprintln!(
                        "ow escape: interactive={} captures={} bound={:?}",
                        self.interactive,
                        crate::world::movies::captures_input(),
                        crate::settings::bindings::key_name(code).map(crate::settings::bindings::actions_for_key)
                    );
                }
                // BL2_MMO fork (decision 2026-12-14-25): Escape is bound to the game's `PauseMenu` action; with no
                // menu movie taking the key, the game's pause menu opens (the host still lets the cursor go).
                if self.interactive
                    && !crate::world::movies::captures_input()
                    && crate::settings::bindings::key_name(code)
                        .map(crate::settings::bindings::actions_for_key)
                        .is_some_and(|a| a.iter().any(|x| x == "PauseMenu"))
                {
                    crate::inventory::status_menu::request_pause();
                }
            }
            KeyCode::F1 if press => self.toggle_fly = true,
            _ if !self.interactive => {}
            KeyCode::KeyW => self.held.forward = down,
            KeyCode::KeyS => self.held.back = down,
            KeyCode::KeyA => self.held.left = down,
            KeyCode::KeyD => self.held.right = down,
            KeyCode::KeyE => {
                self.held.up = down;
                // BL2_MMO fork: E also uses what the player is at (world/touch.rs).
                if press {
                    crate::world::touch::request_use();
                }
            }
            KeyCode::KeyQ => self.held.down = down,
            // R3-MOVE: Shift is the fly camera's fast key and, walking, the sprint key; C and left Ctrl crouch.
            KeyCode::ShiftLeft | KeyCode::ShiftRight => self.held.fast = down,
            KeyCode::KeyC | KeyCode::ControlLeft => self.held.crouch = down,
            KeyCode::KeyR if press => self.held.reloads += 1,
            // Lane R5-PHASELOCK hook: without the game's bindings, F casts the action skill (F is the PC devices'
            // keyboard default for `ActionSkill`, read in a world run; once read, the binding above decides).
            KeyCode::KeyF if press => self.held.action_skill += 1,
            // Lane R5-MELEE-GRENADE hook: without the game's bindings, V melees and G throws.
            KeyCode::KeyV if press => self.held.melees += 1,
            // Lane R8-UPINV hook: without the game's bindings, I and Tab open the inventory (crate::inventory).
            KeyCode::KeyI | KeyCode::Tab if press => crate::inventory::status_menu::request_open(),
            KeyCode::KeyG if press => self.held.grenades += 1,
            KeyCode::Space if press => self.jump = true,
            // Lane R4-LOADOUT hook: without the game's bindings, 1 to 4 ask for the quick slots.
            KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 if press => {
                let n = match code {
                    KeyCode::Digit1 => 0,
                    KeyCode::Digit2 => 1,
                    KeyCode::Digit3 => 2,
                    _ => 3,
                };
                self.held.weapon_switch.slots[n] += 1;
            }
            // Lane R2-UPSTREAM (upstream 82a2c6ab): the arrow keys look (left, right, up, down); a release always
            // counts, a press only while no UI movie has the keys.
            KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let i = match code {
                    KeyCode::ArrowLeft => 0,
                    KeyCode::ArrowRight => 1,
                    KeyCode::ArrowUp => 2,
                    _ => 3,
                };
                self.arrows[i] = down && !crate::world::movies::captures_input();
            }
            _ => {}
        }
    }

    /// Lane R4-LOADOUT hook: the mouse wheel, by the actions the game binds to `MouseScrollUp` / `MouseScrollDown`
    /// (crate::settings::bindings); without the bindings, [`crate::loadout::wheel_fallback`]. Only while the view
    /// turns (the cursor is the game's) and no UI movie has the input.
    fn wheel(&mut self, delta: &winit::event::MouseScrollDelta) {
        let y = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
            winit::event::MouseScrollDelta::PixelDelta(p) => p.y,
        };
        if !self.interactive || !self.look || y == 0.0 || !y.is_finite() || crate::world::movies::captures_input() {
            return;
        }
        let key = if y > 0.0 { "MouseScrollUp" } else { "MouseScrollDown" };
        let actions = crate::settings::bindings::actions_for_key(key);
        if !actions.iter().any(|a| self.held.weapon_switch.hear(a)) && !crate::settings::bindings::have_bindings() {
            self.held.weapon_switch.hear(crate::loadout::wheel_fallback(y > 0.0));
        }
    }

    /// A left click in the window: an interactive run takes the cursor again.
    pub fn click(&mut self) {
        self.want_grab = self.interactive;
    }

    /// The left mouse button (lane H4-WEAPON): while the cursor is held (the view turns) it is the trigger; else a
    /// press only takes the cursor, so the click that takes it does not fire. A release always lets go of the
    /// trigger.
    pub fn left_button(&mut self, down: bool) {
        if !down {
            self.held.fire = false;
        } else if self.look && self.interactive {
            self.held.fire = true;
            self.fire_press = true;
        } else {
            self.click();
        }
    }

    /// The window lost focus: every key counts as released, a pending jump is dropped, the cursor is let go.
    pub fn focus_lost(&mut self) {
        // BL2_MMO fork: the reload count is a running total; a focus loss keeps it.
        // Lane R4-LOADOUT: the switch requests are running totals too.
        self.held = PlayInput {
            reloads: self.held.reloads,
            weapon_switch: self.held.weapon_switch,
            action_skill: self.held.action_skill, // R5-PHASELOCK
            melees: self.held.melees,     // Lane R5-MELEE-GRENADE: running totals too
            grenades: self.held.grenades, // Lane R5-MELEE-GRENADE
            ..PlayInput::default()
        };
        self.jump = false;
        self.want_grab = false;
        // Lane R2-UPSTREAM
        self.arrows = [false; 4];
        self.drag_look = false;
        self.turn = [0.0; 2];
    }

    /// Raw mouse motion, pixels (right and down positive); counted only while the host says the view turns.
    pub fn mouse_motion(&mut self, dx: f64, dy: f64) {
        if (!self.look && !self.drag_look) || !dx.is_finite() || !dy.is_finite() {
            return; // Lane R2-UPSTREAM: right-button drag-look counts too
        }
        let clamp = |v: f64| v.clamp(-MAX_TURN_PER_FRAME, MAX_TURN_PER_FRAME);
        let (scale, invert) = crate::settings::mouse(); // Lane V7-OPTIONS: sensitivity and invert
        self.turn[0] = clamp(self.turn[0] + dx * TURN_PER_PIXEL * scale);
        // Mouse down is positive; pitch up is positive.
        self.turn[1] = clamp(self.turn[1] - dy * TURN_PER_PIXEL * scale * if invert { -1.0 } else { 1.0 });
    }

    /// This frame's message: the held keys, the presses since the last one, and the whole rotator units turned (the
    /// fraction stays for the next frame).
    pub fn take(&mut self) -> PlayInput {
        self.take_with_dt(Duration::from_secs_f64(step_seconds()))
    }

    /// Lane R2-UPSTREAM (upstream 82a2c6ab): like [`Self::take`], with held arrow-key look scaled by the frame's
    /// length `dt` (at most 0.1 s). [`Self::take`] uses one step.
    pub fn take_with_dt(&mut self, dt: Duration) -> PlayInput {
        if self.interactive && self.look {
            let secs = dt.as_secs_f64().clamp(0.0, MAX_KEY_TURN_DT_SECS);
            let yaw_axis = i32::from(self.arrows[1]) - i32::from(self.arrows[0]);
            let pitch_axis = i32::from(self.arrows[2]) - i32::from(self.arrows[3]);
            let clamp = |v: f64| v.clamp(-MAX_TURN_PER_FRAME, MAX_TURN_PER_FRAME);
            self.turn[0] = clamp(self.turn[0] + f64::from(yaw_axis) * KEY_TURN_PER_SECOND * secs);
            self.turn[1] = clamp(self.turn[1] + f64::from(pitch_axis) * KEY_TURN_PER_SECOND * secs);
        }
        let whole = |v: f64| trunc_i32_f64(v.trunc());
        let (yaw, pitch) = (whole(self.turn[0]), whole(self.turn[1]));
        self.turn[0] -= f64::from(yaw);
        self.turn[1] -= f64::from(pitch);
        let mut out = self.held;
        // Held now, or pressed since the last message (review r1 of PR #366: a click shorter than a frame).
        // The latch is taken first: `held || take(..)` would skip the take while held and fire again next frame.
        let pressed = std::mem::take(&mut self.fire_press);
        out.fire = self.held.fire || pressed;
        out.jump = std::mem::take(&mut self.jump);
        out.toggle_fly = std::mem::take(&mut self.toggle_fly);
        out.yaw = yaw;
        out.pitch = pitch;
        out
    }
}

// ------------------------------------------------------------------------------------------------- simulation

/// What a play run did, shared with the caller.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayStats {
    pub steps: u64,
    pub frames: u64,
    /// Steps' worth of frame time dropped beyond [`MAX_STEPS_PER_FRAME`].
    pub dropped_steps: u64,
    pub max_steps_in_frame: u32,
    /// The path digest over every step's location (`crate::movement::walk::PathDigest`, the one `--walk` prints).
    pub digest: PathDigest,
    /// For a scripted run, one entry per script segment in script order, a segment of no tick included: its index
    /// in the script, its name, the steps and the digest at its end (for a segment of no tick, those before the next
    /// step, as `walk::run` records it).
    pub segments: Vec<(usize, String, u64, PathDigest)>,
    /// The pawn's location every [`TRACE_EVERY`] steps (step count, location).
    pub trace: Vec<(u64, V3)>,
    pub end: V3,
    /// The script ran to its end.
    pub finished: bool,
    pub fly_toggles: u32,
    /// Every shot of the weapon (lane H4-WEAPON), with the label of what it hit.
    pub shots: Vec<(Shot, String)>,
    /// A digest over every shot's step, end point and damage, so two runs that fire alike compare in one number.
    pub shot_digest: PathDigest,
    /// The loaded world's side of the run, when there is one (lane H-WORLD).
    pub world: Option<WorldStats>,
    /// The fork: where the mover was moved to when the game's player pawn first appeared.
    pub player_moved_to: Option<V3>,
    /// Lane R2-UPSTREAM: the mover collision toggle's summary line, when it runs (`crate::doors`).
    pub doors: Option<String>,
    /// Lane R2-UPSTREAM: the hidden levels' collision summary line (`crate::doors::LevelCollision`).
    pub level_collision: Option<String>,
    /// Lane R3-AMMO: the ammunition's event lines (at most [`AMMO_LOG_LIMIT`], the rest counted) and its summary,
    /// when the weapon's ammunition was read (`crate::ammo`).
    pub ammo_log: Vec<String>,
    pub ammo_log_dropped: u64,
    pub ammo: Option<String>,
    /// R3-MOVE: each change of the mover's stance: (step, crouched, sprinting, eye height above the centre).
    pub stances: Vec<(u64, bool, bool, f64)>,
    /// Lane R5-PHASELOCK: the action skill's event lines (at most [`AMMO_LOG_LIMIT`]) and its summary
    /// (`crate::action_skill`).
    pub phaselock_log: Vec<String>,
    pub phaselock: Option<String>,
    /// Lane R4-LOADOUT: the loadout's switch events (at most [`AMMO_LOG_LIMIT`], the rest counted), its summary and its
    /// pools' lines, when a loadout runs (`crate::loadout`).
    pub loadout_log: Vec<String>,
    pub loadout_log_dropped: u64,
    pub loadout: Option<String>,
    pub pools: Vec<String>,
    /// Lane R5-MELEE-GRENADE: the melee and grenade lines (at most [`AMMO_LOG_LIMIT`], the rest counted), the summary
    /// and what was read (`crate::melee`, `crate::grenade`).
    pub actions_log: Vec<String>,
    pub actions_log_dropped: u64,
    pub actions: Option<String>,
    pub actions_read: Vec<String>,
    /// Lane R6-DAMAGE: the hits sent to the world's pawns and what each did there (at most [`AMMO_LOG_LIMIT`], the
    /// rest counted), and the counts (`crate::world::damage`).
    pub damage_log: Vec<String>,
    pub damage_log_dropped: u64,
    pub damage: crate::world::damage::DamageCounts,
}

/// Lane R3-AMMO: the most ammunition event lines a run keeps.
pub const AMMO_LOG_LIMIT: usize = 4096;

/// What the loaded world did over a play run (lane H-WORLD).
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldStats {
    /// Ticks the play loop asked for (one per step).
    pub requested: u64,
    /// What the last tick left (its halt included).
    pub last: WorldFrame,
    /// A digest over, per step: the world's completed ticks, `TimeSeconds` and `DeltaSeconds` (their bits, -1 when
    /// absent), the pawn count and every pawn's location and rotation.
    pub digest: PathDigest,
    /// Every [`TRACE_EVERY`] steps: the step, the world's completed ticks and `TimeSeconds`.
    pub trace: Vec<(u64, u64, Option<f32>)>,
}

impl WorldStats {
    /// Folds step `step`'s frame in.
    pub fn record(&mut self, step: u64, frame: WorldFrame) {
        self.requested = self.requested.saturating_add(1);
        let bits = |v: Option<f32>| v.map_or(-1.0, |f| f64::from(f.to_bits()));
        self.digest.push([frame.ticks as f64, bits(frame.time_seconds), bits(frame.delta_seconds)]);
        self.digest.push([frame.pawns.len() as f64, 0.0, 0.0]);
        for p in &frame.pawns {
            self.digest.push(p.location.map(f64::from));
            self.digest.push([f64::from(p.rotation.pitch), f64::from(p.rotation.yaw), f64::from(p.rotation.roll)]);
        }
        if step.is_multiple_of(TRACE_EVERY) {
            self.trace.push((step, frame.ticks, frame.time_seconds));
        }
        self.last = frame;
    }
}

/// The play simulation (module documentation).
pub struct PlayWorld {
    world: CollisionWorld,
    mover: Mover,
    prev_eye: V3,
    accumulator: f64,
    script: Option<ScriptCursor>,
    held: PlayInput,
    jump: bool,
    /// Turn received and not yet stepped, rotator units (yaw, pitch).
    turn: (i32, i32),
    fly: Option<FlyCamera>,
    viewport: (u32, u32),
    sim_time: Duration,
    stats: Rc<RefCell<PlayStats>>,
    /// The next script segment to report in [`PlayStats::segments`].
    reported: usize,
    /// The held weapon (lane H4-WEAPON), the player's trigger, and the last shot (its step, impact, damage known).
    gun: Gun,
    fire: bool,
    /// The trigger came in a message since the last step: a press that ended before any step still fires one (latched
    /// as the jump is; review r1 of PR #366).
    fire_latched: bool,
    last_shot: Option<(u64, Option<V3>, bool)>,
    /// What each brush's placement is called (by `Brush::source`), for the shot log.
    labels: Vec<String>,
    /// Print each shot as it fires (an interactive run).
    echo: bool,
    /// The loaded world, ticked once per step (lane H-WORLD).
    loaded: Option<Box<dyn WorldTick>>,
    /// The fork: whether the mover has been moved to the game's player pawn (then it drives it).
    player_synced: bool,
    /// Lane R2-UPSTREAM: the movers' collision toggle (`crate::doors`) and this frame's door cues.
    doors: Option<crate::doors::MoverCollision>,
    door_cues: Vec<crate::doors::DoorAudioCue>,
    /// Lane R2-UPSTREAM: the collision of levels hidden at start, following streaming (`crate::doors::LevelCollision`).
    level_collision: Option<crate::doors::LevelCollision>,
    /// Lane R3-AMMO hook: the held weapon's ammunition (`crate::ammo`) when it was read, the R presses heard so far
    /// and the script segment last started (a segment named `reload` asks for one on its first tick).
    ammo: Option<crate::ammo::Ammo>,
    reloads_heard: u64,
    segment_started: Option<usize>,
    /// Lane R4-LOADOUT hook: the weapon loadout (`crate::loadout`), the switch requests heard so far and the script
    /// segment whose first tick was seen.
    loadout: Option<crate::loadout::Loadout>,
    switches_heard: crate::loadout::SwitchRequests,
    loadout_segment: Option<usize>,
    /// Lane R5-PHASELOCK hook: the action skill (`crate::action_skill`), the key presses heard so far and the script
    /// segment whose first tick was seen.
    action_skill: Option<crate::action_skill::ActionSkill>,
    action_skill_heard: u64,
    action_skill_segment: Option<usize>,
    inventory_segment: Option<usize>, // Lane R8-UPINV hook
    /// Lane R5-MELEE-GRENADE hook: melee and grenade (`crate::melee`), the presses heard so far and the segment whose
    /// first tick was seen.
    actions: Option<crate::melee::PlayActions>,
    actions_heard: (u64, u64),
    actions_segment: Option<usize>,
    /// Lane R6-TRAVEL hook: whether a travel is carried out in this process (`crate::level_load`) instead of by
    /// [`crate::world::travel::relaunch`], the travel asked for and not yet taken, the map this level is, and the script
    /// segment whose first tick was seen (a segment named `travel <map>` asks for one).
    in_process_travel: bool,
    pending_travel: Option<crate::world::travel::TravelTo>,
    level_map: String,
    travel_segment: Option<usize>,
    /// Lane R6-DAMAGE hook: hits on world pawns made this step, sent with the next world tick.
    pawn_hits: Vec<crate::world::damage::PawnHit>,
    /// Lane R6-DAMAGE hook: the pawn the last Phaselock lifted, for its release line.
    phaselock_target: Option<String>,
    /// Lane R7-POLISH: the action skill's cooldown carried over a travel (`crate::action_skill::Carried`).
    skill_carried: Option<crate::action_skill::Carried>,
}

impl PlayWorld {
    /// The pawn `mover` in `world`; driven by `script` when given, else by [`HostCommand::Play`] messages.
    pub fn new(world: CollisionWorld, mover: Mover, script: Option<Vec<Segment>>, stats: Rc<RefCell<PlayStats>>) -> PlayWorld {
        let prev_eye = mover.eye();
        stats.borrow_mut().end = mover.location;
        PlayWorld {
            world,
            mover,
            prev_eye,
            accumulator: 0.0,
            script: script.map(|s| ScriptCursor::new(s, step_seconds())),
            held: PlayInput::default(),
            jump: false,
            turn: (0, 0),
            fly: None,
            viewport: (0, 0),
            sim_time: Duration::ZERO,
            stats,
            reported: 0,
            gun: Gun::new(Err(crate::weapon::equipped_weapon())),
            fire: false,
            fire_latched: false,
            last_shot: None,
            labels: Vec::new(),
            echo: false,
            loaded: None,
            player_synced: false,
            doors: None,
            door_cues: Vec::new(),
            level_collision: None,
            ammo: None,          // Lane R3-AMMO
            reloads_heard: 0,    // Lane R3-AMMO
            segment_started: None, // Lane R3-AMMO
            loadout: None,         // Lane R4-LOADOUT
            switches_heard: crate::loadout::SwitchRequests::default(),
            loadout_segment: None,
            action_skill: None, // Lane R5-PHASELOCK
            action_skill_heard: 0,
            action_skill_segment: None,
            inventory_segment: None, // Lane R8-UPINV hook
            actions: None, // Lane R5-MELEE-GRENADE
            actions_heard: (0, 0),
            actions_segment: None,
            in_process_travel: false, // Lane R6-TRAVEL
            pending_travel: None,
            level_map: String::new(),
            travel_segment: None,
            pawn_hits: Vec::new(), // Lane R6-DAMAGE
            phaselock_target: None,
            skill_carried: None, // Lane R7-POLISH
        }
    }

    /// Lane R6-TRAVEL hook: travels are carried out in this process (`crate::level_load`), the level being `map`; the
    /// run takes them with [`Self::take_travel`].
    pub fn with_in_process_travel(mut self, map: &str) -> PlayWorld {
        self.in_process_travel = true;
        self.level_map = map.to_string();
        self
    }

    /// Lane R6-TRAVEL hook: the travel asked for (by the game, or a `travel <map>` script segment), once.
    pub fn take_travel(&mut self) -> Option<crate::world::travel::TravelTo> {
        self.pending_travel.take()
    }

    /// Lane R6-TRAVEL hook: whether the game's player pawn has been found in the loaded world (the mover was moved to
    /// it); true at once without a world.
    pub fn player_placed(&self) -> bool {
        self.player_synced || self.loaded.is_none()
    }

    /// Lane R6-TRAVEL hook: drops this level's parts (the world and its thread, the collision, the doors and level
    /// collision, the action skill and the brush labels), so they are freed before the next level loads. What the
    /// player carries stays: the script and where it is, the weapons and their ammunition, melee and grenades, the
    /// simulated time and the run's stats.
    pub fn leave_level(&mut self) {
        self.loaded = None;
        self.world = CollisionWorld::new(Vec::new());
        // Lane R7-POLISH: the world thread's snapshot of the level collision goes with the level (it held the first
        // level's for the rest of the run: memory, and the next level's line of sight traced the wrong level).
        crate::world::damage::set_level_collision(&self.world);
        self.doors = None;
        self.door_cues.clear();
        self.level_collision = None;
        self.skill_carried = self.action_skill.as_ref().map(|s| s.carried()); // Lane R7-POLISH
        self.action_skill = None;
        crate::action_skill::set_hud(None);
        self.labels = Vec::new();
        self.player_synced = false;
        self.last_shot = None;
        self.pending_travel = None;
    }

    /// Lane R6-TRAVEL hook: enters the next level's parts after [`Self::leave_level`]. `stats` is the new level's stats
    /// (its drawer reads them); the run's stats so far move into it, and its world record starts again with `world`
    /// (ticked pipelined when `pipelined`, as the window's first world is).
    #[allow(clippy::too_many_arguments)]
    pub fn enter_level(
        &mut self,
        map: &str,
        world: CollisionWorld,
        mover: Mover,
        labels: Vec<String>,
        stats: Rc<RefCell<PlayStats>>,
        loaded: Option<LoadedWorld>,
        doors: Option<crate::doors::MoverCollision>,
        level_collision: Option<crate::doors::LevelCollision>,
        skill: Option<crate::action_skill::ActionSkill>,
        pipelined: bool,
    ) {
        let carried = std::mem::take(&mut *self.stats.borrow_mut());
        *stats.borrow_mut() = carried;
        self.stats = stats;
        {
            let mut s = self.stats.borrow_mut();
            s.world = None;
            s.doors = None;
            s.level_collision = None;
            s.player_moved_to = None;
            s.end = mover.location;
        }
        self.level_map = map.to_string();
        self.world = world;
        crate::world::damage::set_level_collision(&self.world); // Lane R7-POLISH: this level's, for the AI's line of sight
        self.prev_eye = mover.eye();
        self.mover = mover;
        self.labels = labels;
        self.accumulator = self.accumulator.min(step_seconds());
        if let Some((w, pawns)) = loaded {
            let mut w = w;
            w.set_pipelined(pipelined);
            self.loaded = Some(w);
            let last = WorldFrame { pawns, ..WorldFrame::default() };
            self.stats.borrow_mut().world = Some(WorldStats { last, ..WorldStats::default() });
        }
        if let Some(d) = doors {
            self.stats.borrow_mut().doors = Some(d.summary());
            self.doors = Some(d);
        }
        if let Some(l) = level_collision {
            self.stats.borrow_mut().level_collision = Some(l.summary());
            self.level_collision = Some(l);
        }
        let mut skill = skill;
        if let (Some(s), Some(c)) = (skill.as_mut(), self.skill_carried.take()) {
            s.carry_in(&c); // Lane R7-POLISH
        }
        if let Some(s) = &skill {
            self.stats.borrow_mut().phaselock = Some(s.summary());
            crate::action_skill::set_hud(Some(s.hud(0.0)));
        }
        self.action_skill = skill;
    }

    /// Lane R6-TRAVEL hook: a script segment named `travel <map>` asks, on its first tick, for a travel to `<map>`
    /// (a host test convention, not the game's: the game's own requests come from the world).
    fn travel_segment_step(&mut self, segment: Option<usize>) {
        let (Some(s), Some(cursor)) = (segment, &self.script) else { return };
        if self.travel_segment == Some(s) {
            return;
        }
        self.travel_segment = Some(s);
        let Some(map) = cursor.script().get(s).and_then(|seg| segment_asks_travel(&seg.name)) else { return };
        println!("travel: the play script asks for {map}");
        let from = (!self.level_map.is_empty()).then(|| self.level_map.clone());
        self.pending_travel = Some(crate::world::travel::TravelTo { map, character: None, save: None, from });
    }

    /// Lane R5-MELEE-GRENADE hook: melee and grenade throwing (`crate::melee`), from what was read.
    pub fn with_actions(mut self, read: crate::melee::ActionsRead) -> PlayWorld {
        {
            let mut stats = self.stats.borrow_mut();
            stats.actions_read = read.lines.clone();
        }
        let a = crate::melee::PlayActions::new(read);
        self.stats.borrow_mut().actions = Some(a.summary());
        crate::hud::set_play_grenades(grenade_hud(Some(&a))); // Lane R7-POLISH
        self.actions = Some(a);
        self
    }

    /// Lane R5-MELEE-GRENADE hook: one step of melee and grenades: new presses (or a script segment named `melee` /
    /// `grenade` on its first tick), the shared action, the grenades in flight. Returns the trigger the weapon may
    /// see (none during an action). Without actions the trigger passes unchanged.
    fn actions_step(&mut self, trigger: bool, segment: Option<usize>, dt: f64, step: u64) -> bool {
        if self.actions.is_none() {
            return trigger;
        }
        let (mut melee, mut grenade) = (self.held.melees > self.actions_heard.0, self.held.grenades > self.actions_heard.1);
        self.actions_heard = (self.held.melees, self.held.grenades);
        if let (Some(s), Some(cursor)) = (segment, &self.script)
            && self.actions_segment != Some(s)
        {
            self.actions_segment = Some(s);
            if let Some(seg) = cursor.script().get(s) {
                melee |= crate::melee::segment_asks_melee(&seg.name);
                grenade |= crate::grenade::segment_asks_grenade(&seg.name);
            }
        }
        let pawns = self.stats.borrow().world.as_ref().map(|w| w.last.pawns.clone()).unwrap_or_default();
        let inputs = crate::melee::StepInputs {
            melee_pressed: melee,
            grenade_pressed: grenade,
            trigger,
            eye: self.mover.eye(),
            view: self.mover.view,
            pawns: &pawns,
            world: &self.world,
            dt,
            step,
        };
        let Some(actions) = self.actions.as_mut() else { return trigger };
        let gate = actions.step(&inputs, &mut self.ammo, &mut self.loadout);
        self.pawn_hits.extend(actions.take_pawn_hits()); // Lane R6-DAMAGE hook
        let lines = actions.take_log();
        let summary = actions.summary();
        let mut stats = self.stats.borrow_mut();
        for line in lines {
            if self.echo {
                println!("{line}");
            }
            if stats.actions_log.len() < AMMO_LOG_LIMIT {
                stats.actions_log.push(line);
            } else {
                stats.actions_log_dropped = stats.actions_log_dropped.saturating_add(1);
            }
        }
        stats.actions = Some(summary);
        drop(stats);
        crate::hud::set_play_ammo(self.ammo.as_ref().map(crate::ammo::Ammo::hud));
        crate::hud::set_play_grenades(grenade_hud(self.actions.as_ref())); // Lane R7-POLISH
        self.loadout_log(step);
        gate
    }

    /// Lane R6-DAMAGE hook: the shot against the last world frame's pawns (`crate::world::damage::gun_hit`): the
    /// nearest pawn shape the line meets before the level does is queued as a hit for the next world tick.
    fn gun_pawn_hit(&mut self, shot: &Shot) {
        let weapon = self.loadout.as_ref().and_then(|l| l.weapons.get(l.held())).map(|w| w.label.clone());
        let pawns = self.stats.borrow().world.as_ref().map(|w| w.last.pawns.clone()).unwrap_or_default();
        let length = shot.hit.map_or(shot.range, |h| h.distance);
        let found = crate::world::damage::gun_hit(shot.step, shot.origin, shot.direction, length, &pawns, weapon);
        let mut stats = self.stats.borrow_mut();
        match found {
            Some(hit) => {
                stats.damage.shots_on_pawns += 1;
                self.pawn_hits.push(hit);
            }
            None => stats.damage.shots_missed += 1,
        }
    }

    /// Lane R6-DAMAGE hook: Phaselock and the target's health. The base skill lifts without damage, and a blocked target's
    /// `Phaselock_Impact` damage amount comes from a behaviour variable that is not decoded (PHASELOCK_STOCK_DATA.md),
    /// so no hit is sent; the target's health as the world holds it is logged at the cast and at the release.
    fn phaselock_damage_lines(&mut self, events: &[(u64, f64, crate::action_skill::Event)]) {
        use crate::action_skill::{Event, Outcome};
        for (at, _, e) in events {
            let (path, why) = match e {
                Event::Pressed(Outcome::Lifted { target, .. }) => {
                    self.phaselock_target = Some(target.clone());
                    (target.clone(), "lifted: the base skill sends no damage")
                }
                Event::Pressed(Outcome::Blocked { target }) => (
                    target.clone(),
                    "blocked: its Phaselock_Impact damage is not sent (the amount is not recovered, PHASELOCK_STOCK_DATA.md)",
                ),
                Event::Released | Event::Ended => match self.phaselock_target.take() {
                    Some(t) => (t, "released"),
                    None => continue,
                },
                _ => continue,
            };
            let health = self.stats.borrow().world.as_ref().and_then(|w| {
                w.last.pawns.iter().find(|p| p.path == path).map(|p| (p.vitals.health, p.vitals.state.clone()))
            });
            let health = match health {
                Some((Some((c, m)), state)) => format!("health {} of {}, state {}", c, m, state.as_deref().unwrap_or("none")),
                Some((None, _)) => "health not read".into(),
                None => "not in the world frame".into(),
            };
            let line = format!("damage (phaselock) step {at}: {path}: {why}; {health}");
            if self.echo {
                println!("{line}");
            }
            let mut stats = self.stats.borrow_mut();
            if stats.damage_log.len() < AMMO_LOG_LIMIT {
                stats.damage_log.push(line);
            }
        }
    }

    /// Lane R6-DAMAGE hook: the world's damage notes (the test enemy) into the run's log.
    fn damage_notes(&mut self, notes: &[String]) {
        for n in notes {
            let line = format!("damage: {n}");
            if self.echo {
                println!("{line}");
            }
            self.stats.borrow_mut().damage_log.push(line);
        }
    }

    /// Lane R6-DAMAGE hook: the world's answers to the hits, into the run's log (printed as they come in an
    /// interactive run) and counts.
    fn damage_outcomes(&mut self, outcomes: &[crate::world::damage::HitOutcome]) {
        if outcomes.is_empty() {
            return;
        }
        let mut stats = self.stats.borrow_mut();
        for o in outcomes {
            stats.damage.count(o);
            let line = o.text();
            if self.echo {
                println!("{line}");
            }
            if stats.damage_log.len() < AMMO_LOG_LIMIT {
                stats.damage_log.push(line);
            } else {
                stats.damage_log_dropped = stats.damage_log_dropped.saturating_add(1);
            }
        }
    }

    /// Lane R5-MELEE-GRENADE hook: a shared weapon action is running.
    fn action_busy(&self) -> bool {
        self.actions.as_ref().is_some_and(crate::melee::PlayActions::busy)
    }

    /// The same play run on a loaded world (lane H-WORLD): `world` is ticked once per step, after the mover, and
    /// `pawns` (the world as loaded) go out in the snapshots until the first tick.
    pub fn with_world(mut self, world: Box<dyn WorldTick>, pawns: Vec<crate::world::PawnActor>) -> PlayWorld {
        crate::world::damage::set_level_collision(&self.world); // Lane R6-DAMAGE hook: the AI's line of sight
        self.loaded = Some(world);
        let last = WorldFrame { pawns, ..WorldFrame::default() };
        self.stats.borrow_mut().world = Some(WorldStats { last, ..WorldStats::default() });
        self
    }

    /// Lane R2-UPSTREAM: switches the movers' collision as the world moves them (`crate::doors`).
    pub fn with_doors(mut self, doors: crate::doors::MoverCollision) -> PlayWorld {
        self.stats.borrow_mut().doors = Some(doors.summary());
        self.doors = Some(doors);
        self
    }

    /// Lane R2-UPSTREAM: the hidden levels' collision, already switched off in this run's world by
    /// [`crate::doors::LevelCollision::new`], follows streaming from here.
    pub fn with_level_collision(mut self, levels: crate::doors::LevelCollision) -> PlayWorld {
        self.stats.borrow_mut().level_collision = Some(levels.summary());
        self.level_collision = Some(levels);
        self
    }

    /// The same world with `gun` held, `labels` naming each brush's placement (by `Brush::source`) in the shot log,
    /// and each shot printed as it fires when `echo` is set.
    pub fn with_gun(mut self, gun: Gun, labels: Vec<String>, echo: bool) -> PlayWorld {
        self.gun = gun;
        self.labels = labels;
        self.echo = echo;
        // Lane R3-AMMO hook: the gun's ammunition, when read; the HUD shows it from the start.
        self.ammo = self.gun.stats().as_ref().ok().and_then(|s| s.ammo.as_ref().ok()).cloned().map(crate::ammo::Ammo::new);
        crate::hud::set_play_ammo(self.ammo.as_ref().map(crate::ammo::Ammo::hud));
        if let Some(a) = &self.ammo {
            self.stats.borrow_mut().ammo = Some(a.summary());
        }
        self
    }

    /// Lane R4-LOADOUT hook: the weapon loadout. Its held weapon's gun and ammunition become this world's (as
    /// [`Self::with_gun`] sets them); the other slots stay in the loadout until switched to.
    pub fn with_loadout(mut self, mut loadout: crate::loadout::Loadout, labels: Vec<String>, echo: bool) -> PlayWorld {
        let (gun, ammo) = loadout.take_held().unwrap_or_else(|| (Gun::new(Err(crate::weapon::equipped_weapon())), None));
        self = self.with_gun(gun, labels, echo);
        self.ammo = ammo;
        crate::hud::set_play_ammo(self.ammo.as_ref().map(crate::ammo::Ammo::hud));
        {
            let mut stats = self.stats.borrow_mut();
            stats.ammo = self.ammo.as_ref().map(crate::ammo::Ammo::summary);
            stats.loadout = Some(loadout.summary());
            stats.pools = loadout.pools.iter().map(|p| p.borrow().text()).collect();
        }
        self.loadout = Some(loadout);
        self
    }

    /// Lane R4-LOADOUT hook: one step of the loadout: the switch requests (new number keys or wheel, or the first tick
    /// of a script segment named `switch ...`), the put-down and equip timers, then the trigger the ammunition may see
    /// (none while switching; `crate::loadout`, "Switching"). Without a loadout the trigger passes unchanged.
    fn loadout_step(&mut self, trigger: bool, segment: Option<usize>, dt: f64, step: u64) -> bool {
        let busy = self.action_busy(); // Lane R5-MELEE-GRENADE hook
        let Some(loadout) = self.loadout.as_mut() else { return trigger };
        let mut requests = self.held.weapon_switch.since(&self.switches_heard);
        self.switches_heard = self.held.weapon_switch;
        if let (Some(s), Some(cursor)) = (segment, &self.script)
            && self.loadout_segment != Some(s)
        {
            self.loadout_segment = Some(s);
            requests.extend(cursor.script().get(s).and_then(|seg| crate::loadout::segment_request(&seg.name)));
        }
        // Lane R9-INVENTORY hook: the world's inventory (the StatusMenu's equip, swap, drop) moves the loadout's weapons
        // and asks for the weapon the world's pawn holds (crate::inventory::sync).
        if let Some(a) = crate::inventory::sync::apply(loadout) {
            a.moved.iter().for_each(|m| println!("inventory (R9-INVENTORY) step {step}: world moved {m}"));
            if let Some(r) = a.request {
                println!("inventory (R9-INVENTORY) step {step}: the world holds another weapon: {r:?}");
                requests.push(r);
            }
        }
        // Lane R5-MELEE-GRENADE hook: during a shared weapon action a switch is refused and the loadout waits.
        if busy {
            if let Some(a) = self.actions.as_mut() {
                for _ in &requests {
                    a.shared.refuse_other("weapon switch", step);
                }
            }
            return false;
        }
        let slot_before = loadout.held_slot();
        for r in requests {
            loadout.request(r, (&mut self.gun, &mut self.ammo), trigger, step);
        }
        let gate = loadout.step((&mut self.gun, &mut self.ammo), trigger, dt, step);
        if loadout.held_slot() != slot_before {
            crate::hud::set_play_ammo(self.ammo.as_ref().map(crate::ammo::Ammo::hud));
        }
        self.loadout_log(step);
        gate
    }

    /// Lane R4-LOADOUT hook: the loadout's events since the last call into the run's log (printed as they happen in an
    /// interactive run), its summary and its pools.
    fn loadout_log(&mut self, step: u64) {
        let Some(loadout) = self.loadout.as_mut() else { return };
        let events = loadout.take_events();
        if events.is_empty() {
            return;
        }
        let mut stats = self.stats.borrow_mut();
        for (at, e) in &events {
            let line = format!(
                "loadout step {at} t={}: {}",
                ow_core::fmt::fmt_f(*at as f64 * step_seconds(), 2),
                loadout.event_text(e)
            );
            if self.echo {
                println!("{line}");
            }
            if stats.loadout_log.len() < AMMO_LOG_LIMIT {
                stats.loadout_log.push(line);
            } else {
                stats.loadout_log_dropped = stats.loadout_log_dropped.saturating_add(1);
            }
        }
        let _ = step;
        stats.loadout = Some(loadout.summary());
        stats.pools = loadout.pools.iter().map(|p| p.borrow().text()).collect();
        stats.ammo = self.ammo.as_ref().map(crate::ammo::Ammo::summary);
    }

    /// Lane R5-PHASELOCK hook: the action skill (`crate::action_skill`); its summary goes into the run's stats.
    pub fn with_action_skill(mut self, skill: Option<crate::action_skill::ActionSkill>) -> PlayWorld {
        if let Some(s) = &skill {
            self.stats.borrow_mut().phaselock = Some(s.summary());
            crate::action_skill::set_hud(Some(s.hud(0.0)));
        }
        self.action_skill = skill;
        self
    }

    /// Lane R5-PHASELOCK hook: one step of the action skill: a press (a new key press, or the first tick of a script
    /// segment named `phaselock`), the cast, lift and cooldown, then the trigger the weapon may see (none while the
    /// cast move holds the weapons). Without the skill the trigger passes unchanged.
    fn action_skill_step(&mut self, trigger: bool, segment: Option<usize>, dt: f64, step: u64) -> bool {
        // Lane R8-UPINV hook: a script segment named `inventory` opens the inventory on its first tick.
        if let (Some(s), Some(cursor)) = (segment, &self.script)
            && self.inventory_segment != Some(s)
        {
            self.inventory_segment = Some(s);
            if cursor.script().get(s).is_some_and(|seg| seg.name.split_whitespace().next() == Some("inventory")) {
                crate::inventory::status_menu::request_open();
            }
            // Lane R9-INVENTORY hook: `inv key <Name>` segments press a key into the open menu (crate::inventory::actions).
            if let Some(seg) = cursor.script().get(s) {
                crate::inventory::actions::segment(&seg.name);
            }
        }
        if self.action_skill.is_none() {
            return trigger;
        }
        let mut pressed = self.held.action_skill > self.action_skill_heard;
        self.action_skill_heard = self.held.action_skill;
        if let (Some(s), Some(cursor)) = (segment, &self.script)
            && self.action_skill_segment != Some(s)
        {
            self.action_skill_segment = Some(s);
            pressed |= cursor.script().get(s).is_some_and(|seg| crate::action_skill::segment_asks_cast(&seg.name));
        }
        pressed &= self.fly.is_none();
        let (pawns, healthy) = {
            let stats = self.stats.borrow();
            let last = stats.world.as_ref().map(|w| &w.last);
            let pawns: Vec<crate::action_skill::Seen> = last
                .map(|f| {
                    f.pawns
                        .iter()
                        .map(|p| crate::action_skill::Seen {
                            path: p.path.clone(),
                            archetype: p.archetype.clone(),
                            location: [f64::from(p.location[0]), f64::from(p.location[1]), f64::from(p.location[2])],
                        })
                        .collect()
                })
                .unwrap_or_default();
            let healthy = last.and_then(|f| f.vitals.as_ref()).map(|v| !v.injured && v.health.is_none_or(|(c, _)| c > 0.0));
            (pawns, healthy)
        };
        let view = self.view(1.0);
        let eye = self.mover.eye();
        let now = step as f64 * dt;
        let input = crate::action_skill::StepIn {
            pressed,
            now,
            dt,
            step,
            eye,
            view: view.rotation,
            tan_half_fov: tan_f64((vertical_fov_deg() * 0.5).to_radians()),
            pawns: &pawns,
            world: Some(&self.world),
            // CanPerformWeaponAction: false while the weapon is put down (`crate::loadout`).
            weapon_action_available: self.loadout.as_ref().is_none_or(|l| !matches!(l.phase(), crate::loadout::Phase::PuttingDown { .. })),
            healthy,
            on_ladder: false,
            in_vehicle: false,
        };
        let Some(skill) = self.action_skill.as_mut() else { return trigger };
        let out = skill.step(&input);
        let mut events = skill.take_events();
        if let Some(line) = skill.key_line() {
            if self.echo {
                println!("{line}");
            }
            self.stats.borrow_mut().phaselock_log.push(line);
        }
        if out.abort_reload
            && let Some(a) = self.ammo.as_mut()
            && a.reloading()
        {
            a.stop_reloading(step);
            events.push((step, now, crate::action_skill::Event::ReloadAborted));
        }
        crate::action_skill::set_hud(Some(skill.hud(now)));
        if !events.is_empty() {
            let mut stats = self.stats.borrow_mut();
            for (at, t, e) in &events {
                let line = format!("phaselock step {at} t={}: {}", ow_core::fmt::fmt_f(*t, 2), skill.event_text(e));
                if self.echo {
                    println!("{line}");
                }
                if stats.phaselock_log.len() < AMMO_LOG_LIMIT {
                    stats.phaselock_log.push(line);
                }
            }
            stats.phaselock = Some(skill.summary());
        }
        self.phaselock_damage_lines(&events); // Lane R6-DAMAGE hook
        trigger && out.weapons_free
    }

    /// One step's trigger: the script segment's, else the player's, held or latched since the last step (never while
    /// the fly camera is on). The latch is used up by the step either way.
    fn trigger(&mut self, segment: Option<usize>) -> bool {
        let latched = std::mem::take(&mut self.fire_latched);
        match (&self.script, segment) {
            (Some(cursor), Some(s)) => cursor.script().get(s).is_some_and(|s| s.fire),
            (Some(_), None) => false,
            (None, _) => (self.fire || latched) && self.fly.is_none(),
        }
    }

    /// Lane R3-AMMO hook: one step of the ammunition (`crate::ammo`): R (a new press, or the first tick of a script
    /// segment named `reload`), then the trigger the gun may see. Without ammunition the trigger passes unchanged.
    fn ammo_step(&mut self, trigger: bool, segment: Option<usize>, dt: f64, step: u64) -> bool {
        let pressed = self.held.reloads > self.reloads_heard;
        self.reloads_heard = self.held.reloads;
        let scripted = match (segment, &self.script) {
            (Some(s), Some(cursor)) if self.segment_started != Some(s) => {
                self.segment_started = Some(s);
                cursor.script().get(s).is_some_and(|seg| crate::ammo::segment_asks_reload(&seg.name))
            }
            _ => false,
        };
        // Lane R5-MELEE-GRENADE hook: during a shared weapon action R is refused and the ammunition waits.
        if self.action_busy() {
            if (pressed || scripted)
                && let Some(a) = self.actions.as_mut()
            {
                a.shared.refuse_other("R", step);
            }
            return false;
        }
        // Lane R4-LOADOUT hook: while the loadout switches, R goes to it and the ammunition is not stepped.
        if let Some(loadout) = self.loadout.as_mut().filter(|l| l.switching()) {
            if pressed || scripted {
                loadout.reload_while_switching(&mut self.ammo, step);
                self.loadout_log(step);
            }
            if self.loadout.as_ref().is_some_and(|l| l.switching()) {
                return false;
            }
            return self.ammo.as_mut().map_or(trigger, |a| a.step(trigger, false, dt, step));
        }
        match self.ammo.as_mut() {
            Some(ammo) => ammo.step(trigger, pressed || scripted, dt, step),
            None => trigger,
        }
    }

    /// Lane R3-AMMO hook: after the gun's step: the shot spends ammunition, and the step's events are logged (printed
    /// as they happen in an interactive run) and fed to the HUD.
    fn ammo_after(&mut self, fired: bool, step: u64) {
        let Some(ammo) = self.ammo.as_mut() else { return };
        if fired {
            let interval = self
                .gun
                .stats()
                .as_ref()
                .map_or(0.0, |s| ow_combat::firing::fire_interval(s.fire_interval, false, 1.0, 0.0));
            ammo.on_shot(interval, step);
        }
        let events = ammo.take_events();
        if events.is_empty() {
            return;
        }
        let mut stats = self.stats.borrow_mut();
        for e in &events {
            let line = format!(
                "ammo step {} t={}: {}; magazine {}/{}, reserve {}",
                e.step,
                ow_core::fmt::fmt_f(e.step as f64 * step_seconds(), 2),
                ammo.event_text(&e.event),
                e.magazine,
                ammo.spec().clip_size,
                e.reserve
            );
            if self.echo {
                println!("{line}");
            }
            if stats.ammo_log.len() < AMMO_LOG_LIMIT {
                stats.ammo_log.push(line);
            } else {
                stats.ammo_log_dropped = stats.ammo_log_dropped.saturating_add(1);
            }
        }
        stats.ammo = Some(ammo.summary());
        crate::hud::set_play_ammo(Some(ammo.hud()));
        if let Some(l) = &self.loadout {
            stats.pools = l.pools.iter().map(|p| p.borrow().text()).collect(); // Lane R4-LOADOUT hook
        }
    }

    /// The label of brush `brush`'s placement.
    fn label(&self, brush: u32) -> String {
        self.world
            .brushes()
            .get(brush as usize)
            .and_then(|b| self.labels.get(b.source as usize))
            .cloned()
            .unwrap_or_else(|| format!("brush {brush}"))
    }

    /// Reports every script segment before `limit` not reported yet, at the steps and digest so far.
    fn report_segments_before(&mut self, limit: usize) {
        let Some(cursor) = &self.script else { return };
        let mut stats = self.stats.borrow_mut();
        while self.reported < limit {
            let Some(s) = cursor.script().get(self.reported) else { break };
            let (steps, digest) = (stats.steps, stats.digest);
            stats.segments.push((self.reported, s.name.to_string(), steps, digest));
            self.reported = self.reported.saturating_add(1);
        }
    }

    pub fn mover(&self) -> &Mover {
        &self.mover
    }

    /// The next step's input and, for a script, the segment it comes from: the script's, or the player's (nothing
    /// while the fly camera is on). `None`: the script is done.
    fn next_input(&mut self) -> Option<(Option<usize>, MoveInput)> {
        if let Some(cursor) = self.script.as_mut() {
            return cursor.next_input().map(|(segment, input)| (Some(segment), input));
        }
        if self.fly.is_some() {
            return Some((None, MoveInput::default()));
        }
        let axis = |plus: bool, minus: bool| f64::from(u8::from(plus)) - f64::from(u8::from(minus));
        let (yaw, pitch) = std::mem::take(&mut self.turn);
        Some((
            None,
            MoveInput::new(
                axis(self.held.forward, self.held.back),
                axis(self.held.right, self.held.left),
                std::mem::take(&mut self.jump),
                yaw,
                pitch,
            )
            // R3-MOVE: walking, the fast key (Shift, or the key bound to Sprint) is the sprint key; firing is the
            // trigger with a weapon in hand.
            .with_keys(self.held.fast, self.held.crouch, (self.fire || self.fire_latched) && self.gun.stats().is_ok()),
        ))
    }

    /// BL2_MMO fork (decision 2026-12-12-14): the input with what the game's cinematic mode holds taken out
    /// (`crate::world::cinematic`): movement, look, and buttons (the press counters keep their last values, so nothing
    /// pressed during the mode fires after it).
    fn cinematic_mask(&self, input: &PlayInput) -> PlayInput {
        let c = self.stats.borrow().world.as_ref().and_then(|w| w.last.cinematic);
        let Some(c) = c.filter(|c| c.on) else { return *input };
        let mut i = *input;
        if c.no_move {
            (i.forward, i.back, i.left, i.right, i.up, i.down, i.fast, i.jump, i.crouch) = (false, false, false, false, false, false, false, false, false);
        }
        if c.no_look {
            (i.yaw, i.pitch) = (0, 0);
        }
        if c.no_buttons {
            i.fire = false;
            i.jump = false;
            i.reloads = self.held.reloads;
            i.weapon_switch = self.held.weapon_switch;
            i.action_skill = self.held.action_skill;
            i.melees = self.held.melees;
            i.grenades = self.held.grenades;
        }
        i
    }

    fn hear(&mut self, input: &PlayInput) {
        let masked = self.cinematic_mask(input);
        let input = &masked;
        if input.toggle_fly {
            self.stats.borrow_mut().fly_toggles += 1;
            self.fly = match self.fly {
                Some(_) => None,
                None => Some(FlyCamera::at(self.view(1.0).eye, self.view(1.0).rotation)),
            };
        }
        self.held = *input;
        self.fire = input.fire;
        self.fire_latched |= input.fire;
        match self.fly.as_mut() {
            Some(fly) => {
                fly.yaw = (f64::from(fly.yaw) + f64::from(input.yaw)).rem_euclid(65536.0) as f32;
                fly.pitch = (fly.pitch + input.pitch as f32).clamp(-PITCH_LIMIT, PITCH_LIMIT);
            }
            None if self.script.is_none() => {
                self.jump |= input.jump;
                self.turn = (self.turn.0.saturating_add(input.yaw), self.turn.1.saturating_add(input.pitch));
            }
            None => {}
        }
    }

    /// The view at `alpha` (0: the step before the last, 1: the last) of the way between the last two steps.
    fn view(&self, alpha: f64) -> ViewPose {
        if let Some(fly) = &self.fly {
            return ViewPose { eye: fly.position, rotation: fly.rotation(), fly: true, bob: Default::default() };
        }
        // Lane R3-MENUBG: the front end's menu camera while the menu Matinee plays (crate::menu::scene).
        if let Some(v) = crate::menu::scene::current_view() {
            return ViewPose { eye: v.eye, rotation: v.rotation, fly: false, bob: Default::default() };
        }
        // BL2_MMO fork (decision 2026-12-13-02): a Matinee director's camera while its cut names one.
        if let Some(v) = crate::world::cinematic::current_camera() {
            return ViewPose { eye: v.eye, rotation: v.rotation, fly: false, bob: Default::default() };
        }
        let eye = self.mover.eye();
        let a = alpha.clamp(0.0, 1.0);
        let lerp = |i: usize| (self.prev_eye[i] + (eye[i] - self.prev_eye[i]) * a) as f32;
        let p = &self.mover.params;
        let pitch = self.mover.view.pitch.saturating_add(self.turn.1).clamp(p.view_pitch_min, p.view_pitch_max);
        let yaw = frame::normalize_axis(self.mover.view.yaw.wrapping_add(self.turn.0));
        let bob = crate::sim::BobPose {
            walk: self.mover.walk_bob.map(|v| v as f32),
            rise: self.mover.velocity[2] as f32,
        };
        ViewPose { eye: [lerp(0), lerp(1), lerp(2)], rotation: Rotator::new(pitch, yaw, 0), fly: false, bob }
    }

    fn finished(&self) -> bool {
        self.script.as_ref().is_some_and(ScriptCursor::done)
    }
}

impl Simulation for PlayWorld {
    fn step(&mut self, commands: &[HostCommand], real_dt: Duration) -> Result<Snapshot, SimError> {
        for command in commands {
            match command {
                HostCommand::Resized { width, height } => self.viewport = (*width, *height),
                HostCommand::Play(input) => self.hear(input),
                _ => {}
            }
        }
        let dt = step_seconds();
        self.sim_time = self.sim_time.saturating_add(real_dt);
        self.accumulator += real_dt.as_secs_f64();
        let mut taken = 0u32;
        let shots_before = self.stats.borrow().shots.len();
        // BL2_MMO fork: an interactive run stops stepping once this frame has spent STEP_BUDGET on the simulation, so
        // a slow tick cannot make every later frame slower (the catch-up spiral); the time left over is dropped and
        // counted like the time beyond MAX_STEPS_PER_FRAME. Headless runs keep the fixed rule (they stay
        // deterministic).
        let stepping_since = Instant::now();
        let mut over_budget = false;
        while self.accumulator >= dt && taken < MAX_STEPS_PER_FRAME && !self.finished() {
            if self.pending_travel.is_some() {
                break; // Lane R6-TRAVEL hook: this level steps no more once a travel is asked for
            }
            if self.echo && taken > 0 && stepping_since.elapsed() >= STEP_BUDGET {
                over_budget = true;
                break;
            }
            let Some((segment, mut input)) = self.next_input() else { break };
            // R3-MOVE: a script's trigger counts as firing only with a weapon in hand; the crouch toggle option
            // (profile 134, applied on the options' close as `SetSettingsFromProfile` does) is followed live.
            input.firing &= self.gun.stats().is_ok();
            self.mover.params.crouch_toggle = crouch_toggle_now();
            // Segments the cursor passed without a tick end where the previous one did.
            if let Some(segment) = segment {
                self.report_segments_before(segment);
            }
            if self.in_process_travel {
                self.travel_segment_step(segment); // Lane R6-TRAVEL hook
            }
            self.prev_eye = self.mover.eye();
            {
                let _p = crate::profile::scope("sim: player mover");
                self.mover.tick(&self.world, &input, dt);
            }
            self.accumulator -= dt;
            taken += 1;
            let mut stats = self.stats.borrow_mut();
            stats.steps = stats.steps.saturating_add(1);
            stats.digest.push(self.mover.location);
            stats.end = self.mover.location;
            if stats.steps.is_multiple_of(TRACE_EVERY) {
                let step = stats.steps;
                stats.trace.push((step, self.mover.location));
            }
            // R3-MOVE: the stance changes, for the report.
            let stance = (self.mover.crouched, self.mover.sprinting);
            if stats.stances.last().map_or(stance != (false, false), |l| (l.1, l.2) != stance) {
                let step = stats.steps;
                stats.stances.push((step, stance.0, stance.1, self.mover.eye_height));
            }
            let step = stats.steps;
            drop(stats);
            let ammo_counts = self.ammo_counts(); // BL2_MMO fork (`crate::world::ammo_mirror`)
            if let Some(world) = self.loaded.as_mut() {
                // The fork's bridge (`crate::world::apply_player_pose`): once the game's own player pawn exists, the
                // mover starts where it was placed, then drives it every step.
                if self.player_synced {
                    world.set_player(crate::world::PlayerPose {
                        location: self.mover.location,
                        yaw: self.mover.view.yaw,
                        pitch: self.mover.view.pitch,
                    });
                }
                // BL2_MMO fork: the play side's ammo pools go with this tick (`crate::world::ammo_mirror`).
                world.set_ammo(ammo_counts);
                // Lane R6-DAMAGE hook: last step's hits on world pawns go with this tick.
                world.queue_hits(std::mem::take(&mut self.pawn_hits));
                let frame = {
                    let _p = crate::profile::scope("sim: world tick (VM, actors)");
                    world.tick(DEFAULT_STEP_SECONDS)
                };
                self.damage_notes(&frame.damage_notes); // Lane R6-DAMAGE hook
                self.damage_outcomes(&frame.hit_outcomes); // Lane R6-DAMAGE hook
                for (name, took) in &frame.timings {
                    crate::profile::add(name, *took); // BL2_MMO fork: the world thread's stages
                }
                for line in &frame.profile_lines {
                    println!("{line}"); // BL2_MMO fork: the world's class profile (`crate::world::PROFILE_EVERY`)
                }
                // The fork's map travel (`crate::world::travel`). Lane R6-TRAVEL: with in-process travel the request
                // is kept for the run to take (`crate::level_load`); otherwise an interactive run starts itself again
                // on the destination and exits, and a headless run only reports it.
                if self.in_process_travel
                    && self.pending_travel.is_none()
                    && let Some(t) = &frame.travel
                {
                    println!("travel: the game asked for {}", t.map);
                    self.pending_travel = Some(t.clone());
                } else if self.echo
                    && !self.in_process_travel
                    && let Some(t) = &frame.travel
                {
                    println!("travel: the game asked for {}; starting again there", t.map);
                    match crate::world::travel::relaunch(t) {
                        Ok(()) => std::process::exit(0),
                        Err(e) => eprintln!("ow-host: travel to {}: {e}", t.map),
                    }
                }
                if !self.player_synced && let Some(p) = frame.player {
                    self.mover.location = p.location;
                    // BL2_MMO fork: a headless test input, `OW_SPAWN_AT=x,y,z`, puts the player there instead (for
                    // walking into a chosen trigger without a long script).
                    if let Ok(at) = std::env::var("OW_SPAWN_AT") {
                        let v: Vec<f64> = at.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                        if v.len() == 3 {
                            self.mover.location = [v[0], v[1], v[2]];
                        }
                    }
                    self.mover.view.yaw = p.yaw;
                    // R12-POPULATION: a headless test input beside it, `OW_SPAWN_YAW=<rotator units>`, the view's yaw.
                    if let Some(y) = std::env::var("OW_SPAWN_YAW").ok().and_then(|y| y.trim().parse::<i32>().ok()) {
                        self.mover.view.yaw = y;
                    }
                    // Lane R13-LOOT: a test input beside it, `OW_SPAWN_PITCH=<rotator units>`, the view's pitch (to look
                    // down at a loot container below the eye in a screenshot).
                    if let Some(p) = std::env::var("OW_SPAWN_PITCH").ok().and_then(|p| p.trim().parse::<i32>().ok()) {
                        self.mover.view.pitch = p;
                    }
                    self.mover.velocity = [0.0; 3];
                    // BL2_MMO fork: the world's pawn stands where the player start is (the world places it without
                    // level geometry), which can be inside the floor: the spawn's own lift out of solid (host
                    // stand-in, `Mover::lift_out_of_solid`) runs again here, or the mover starts stuck and cannot walk.
                    if let Some(lift) = self.mover.lift_out_of_solid(&self.world)
                        && lift > 0.0
                    {
                        println!("play: lifted {lift:.0} uu out of solid at the game's player pawn (host stand-in)");
                    }
                    self.player_synced = true;
                    self.stats.borrow_mut().player_moved_to = Some(p.location);
                }
                // Lane R2-UPSTREAM: the hidden levels' collision follows the streaming decision.
                if let Some(levels) = self.level_collision.as_mut() {
                    let before = levels.stats();
                    levels.update(&mut self.world, dt, self.mover.eye(), &frame.level_requests);
                    if levels.stats() != before {
                        self.stats.borrow_mut().level_collision = Some(levels.summary());
                    }
                }
                // Lane R2-UPSTREAM: the movers' collision follows the world's read-back.
                if let Some(doors) = self.doors.as_mut() {
                    let cues = doors.hear(&mut self.world, &frame.movers);
                    if !cues.is_empty() {
                        self.door_cues.extend(cues);
                        self.stats.borrow_mut().doors = Some(doors.summary());
                    }
                }
                if let Some(w) = self.stats.borrow_mut().world.as_mut() {
                    w.record(step, frame);
                }
            }
            let held = self.trigger(segment);
            let held = self.actions_step(held, segment, dt, step); // Lane R5-MELEE-GRENADE hook
            let held = self.loadout_step(held, segment, dt, step); // Lane R4-LOADOUT hook
            let held = self.ammo_step(held, segment, dt, step); // Lane R3-AMMO hook
            let held = self.action_skill_step(held, segment, dt, step); // Lane R5-PHASELOCK hook
            let fired = self.gun.step(&self.world, held, self.mover.eye(), self.mover.view, dt, step);
            self.ammo_after(fired.is_some(), step); // Lane R3-AMMO hook
            if let Some(shot) = &fired {
                self.gun_pawn_hit(shot); // Lane R6-DAMAGE hook: the shot against the world pawns' shapes
            }
            if let Some(shot) = fired {
                let label = shot.hit.map_or_else(String::new, |h| self.label(h.brush));
                let mut stats = self.stats.borrow_mut();
                let end = shot.hit.map_or_else(|| add_v(shot.origin, shot.direction, shot.range), |h| h.point);
                stats.shot_digest.push(end);
                stats.shot_digest.push([shot.step as f64, *shot.damage.as_ref().unwrap_or(&-1.0), shot.range]);
                self.last_shot = Some((shot.step, shot.hit.map(|h| h.point), shot.damage.is_ok()));
                if self.echo {
                    println!("{}", shot_text(stats.shots.len(), &shot, &label));
                }
                stats.shots.push((shot, label));
            }
            if let (Some(segment), Some(cursor)) = (segment, &self.script)
                && cursor.at_segment_end()
            {
                self.report_segments_before(segment.saturating_add(1));
            }
        }
        let finished = self.finished();
        if finished {
            // Trailing segments of no tick.
            let total = self.script.as_ref().map_or(0, |c| c.script().len());
            self.report_segments_before(total);
        }
        {
            let mut stats = self.stats.borrow_mut();
            stats.frames = stats.frames.saturating_add(1);
            stats.max_steps_in_frame = stats.max_steps_in_frame.max(taken);
            stats.finished = finished;
            crate::profile::count("sim steps", u64::from(taken));
            if (taken == MAX_STEPS_PER_FRAME || over_budget) && self.accumulator >= dt {
                let whole = floor_index(self.accumulator / dt, i32::MAX as usize);
                stats.dropped_steps = stats.dropped_steps.saturating_add(whole as u64);
                self.accumulator -= whole as f64 * dt;
            }
        }
        if finished {
            self.accumulator = self.accumulator.min(dt);
        }
        if let Some(fly) = self.fly.as_mut() {
            let h = self.held;
            let controls = Controls {
                forward: h.forward,
                back: h.back,
                left: h.left,
                right: h.right,
                down: h.down,
                up: h.up,
                fast: h.fast,
                look: true,
            };
            fly.advance(&controls, real_dt.as_secs_f32());
        }
        Ok(Snapshot {
            step: self.stats.borrow().steps,
            sim_time: self.sim_time,
            viewport: self.viewport,
            clear: crate::sim::STUB_CLEAR,
            view: Some(self.view(self.accumulator / dt)),
            finished,
            shot: self.last_shot.map(|(step, impact, damage_known)| ShotView {
                impact: impact.map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]),
                age_steps: self.stats.borrow().steps.saturating_sub(step),
                this_frame: self.stats.borrow().shots.len() > shots_before,
                damage_known,
            }),
            pawns: self.stats.borrow().world.as_ref().map(|w| {
                let mut p = w.last.pawns.clone();
                if let Some(s) = &self.action_skill {
                    s.lift_pawns(&mut p); // Lane R5-PHASELOCK hook: the held pawn where the lift puts it
                }
                p
            }),
            arms: crate::sim::ArmsCues {
                // Lane R3-AMMO hook: reloads that started; R presses when the ammunition was not read.
                reloads: self.ammo.as_ref().map_or(self.held.reloads, |a| a.counts.reloads_started()),
                reload_seconds: self.ammo.as_ref().map(|a| Duration::from_secs_f64(a.spec().reload_time)),
                // R3-MOVE: the mover's state, not the raw keys.
                crouched: self.fly.is_none() && self.mover.crouched,
                sprinting: self.fly.is_none() && self.mover.sprinting,
                airborne: self.fly.is_none() && matches!(self.mover.physics, ow_assets::movement::mover::Physics::Falling),
                // Lane R4-LOADOUT hook: the slot in hand and the put-downs and equips started.
                held_slot: self.loadout.as_ref().map_or(0, crate::loadout::Loadout::held_id), // R9-INVENTORY: the view model's id
                put_downs: self.loadout.as_ref().map_or(0, |l| l.counts.put_downs),
                put_down_seconds: self.loadout.as_ref().and_then(|l| l.last_put_down).map(Duration::from_secs_f64),
                equips: self.loadout.as_ref().map_or(0, |l| l.counts.equips_started),
                equip_seconds: self.loadout.as_ref().and_then(|l| l.last_equip).map(Duration::from_secs_f64),
                // Lane R5-PHASELOCK hook: the casts and which move the last played.
                action_skill_casts: self.action_skill.as_ref().map_or(0, |s| s.counts.moves),
                action_skill_hit: self.action_skill.as_ref().is_some_and(|s| s.last_cast_hit),
                // Lane R5-MELEE-GRENADE hook: the melees and throws started, and the last one's length.
                melees: self.actions.as_ref().map_or(0, |a| a.shared.counts.melees),
                throws: self.actions.as_ref().map_or(0, |a| a.shared.counts.throws),
                action_seconds: self.actions.as_ref().and_then(|a| a.shared.last_seconds).map(Duration::from_secs_f64),
            },
            door_audio_cues: std::mem::take(&mut self.door_cues), // Lane R2-UPSTREAM
            lifted: self.action_skill.as_ref().and_then(crate::action_skill::ActionSkill::lift_view), // Lane R5-PHASELOCK
            explosions: self.actions.as_mut().map_or_else(Vec::new, crate::melee::PlayActions::take_explosions), // Lane R5-MELEE-GRENADE
        })
    }
}

impl PlayWorld {
    /// BL2_MMO fork: `(resource path, GetAmmoCount)` of every ammo pool the play side owns: the loadout's and the
    /// grenades' (`crate::world::ammo_mirror`).
    fn ammo_counts(&self) -> Vec<(String, i32)> {
        let loadout = self.loadout.iter().flat_map(|l| l.pools.iter());
        let grenade = self.actions.as_ref().and_then(|a| a.pool.as_ref());
        loadout
            .chain(grenade)
            .map(|p| {
                let p = p.borrow();
                (p.def.resource.clone(), p.count())
            })
            .collect()
    }
}

/// Lane R7-POLISH: the HUD's grenade count: the grenade pool's `GetAmmoCount` and maximum (`crate::hud`).
fn grenade_hud(a: Option<&crate::melee::PlayActions>) -> Option<(i32, f64)> {
    a.and_then(|a| a.pool.as_ref()).map(|p| {
        let p = p.borrow();
        (p.count(), p.max)
    })
}

/// Lane R6-TRAVEL hook: the map a script segment named `travel <map>` asks for, if the name is one.
pub fn segment_asks_travel(name: &str) -> Option<String> {
    let mut words = name.split_whitespace();
    (words.next() == Some("travel")).then(|| words.next().map(str::to_string)).flatten()
}

/// R3-MOVE: the crouch toggle option (profile 134) as of the options' last close; off (hold) when the settings file
/// was not loaded, as in scripted runs.
fn crouch_toggle_now() -> bool {
    crate::settings::with_live(|l| l.loaded && l.closed.profile_int(134) == Some(1))
}

/// Runs `script` from `mover` in `world` through [`PlayWorld`] with no window, the frame times cycling through
/// `frames` (each frame one [`Simulation::step`] with no messages), until the script is done. The weapon is the
/// player's equipped one, which is `NotYet` ([`crate::weapon::equipped_weapon`]); [`run_headless_with`] gives one.
pub fn run_headless(world: CollisionWorld, mover: Mover, script: Vec<Segment>, frames: &[Duration]) -> Result<PlayStats, SimError> {
    run_headless_with(world, mover, script, frames, Gun::new(Err(crate::weapon::equipped_weapon())), Vec::new())
}

/// [`run_headless`] with `gun` held and `labels` naming each brush's placement in the shot log.
pub fn run_headless_with(
    world: CollisionWorld,
    mover: Mover,
    script: Vec<Segment>,
    frames: &[Duration],
    gun: Gun,
    labels: Vec<String>,
) -> Result<PlayStats, SimError> {
    run_headless_on(world, mover, script, frames, gun, labels, None)
}

/// A loaded world for a play run (lane H-WORLD): the world and its pawns as loaded.
pub type LoadedWorld = (Box<dyn WorldTick>, Vec<crate::world::PawnActor>);

/// [`run_headless_with`] on a loaded world when `loaded` gives one (lane H-WORLD).
pub fn run_headless_on(
    world: CollisionWorld,
    mover: Mover,
    script: Vec<Segment>,
    frames: &[Duration],
    gun: Gun,
    labels: Vec<String>,
    loaded: Option<LoadedWorld>,
) -> Result<PlayStats, SimError> {
    let stats = Rc::new(RefCell::new(PlayStats::default()));
    let sim = PlayWorld::new(world, mover, Some(script), Rc::clone(&stats)).with_gun(gun, labels, false);
    drive_headless(sim, stats, frames, loaded)
}

/// Lane R4-LOADOUT hook: [`run_headless_on`] with a weapon loadout (`crate::loadout`) in place of one gun.
pub fn run_headless_loadout(
    world: CollisionWorld,
    mover: Mover,
    script: Vec<Segment>,
    frames: &[Duration],
    loadout: crate::loadout::Loadout,
    labels: Vec<String>,
    loaded: Option<LoadedWorld>,
) -> Result<PlayStats, SimError> {
    let stats = Rc::new(RefCell::new(PlayStats::default()));
    let sim = PlayWorld::new(world, mover, Some(script), Rc::clone(&stats)).with_loadout(loadout, labels, false);
    drive_headless(sim, stats, frames, loaded)
}

/// Lane R5-PHASELOCK hook: [`run_headless_on`] or [`run_headless_loadout`] (with `loadout`), with the action skill.
#[allow(clippy::too_many_arguments)]
pub fn run_headless_skill(
    world: CollisionWorld,
    mover: Mover,
    script: Vec<Segment>,
    frames: &[Duration],
    gun: Gun,
    loadout: Option<crate::loadout::Loadout>,
    labels: Vec<String>,
    loaded: Option<LoadedWorld>,
    skill: Option<crate::action_skill::ActionSkill>,
) -> Result<PlayStats, SimError> {
    let stats = Rc::new(RefCell::new(PlayStats::default()));
    let sim = PlayWorld::new(world, mover, Some(script), Rc::clone(&stats));
    let sim = match loadout {
        Some(l) => sim.with_loadout(l, labels, false),
        None => sim.with_gun(gun, labels, false),
    };
    drive_headless(sim.with_action_skill(skill), stats, frames, loaded)
}

/// The headless loop of [`run_headless_on`] (lane R4-LOADOUT: shared with [`run_headless_loadout`]).
fn drive_headless(
    mut sim: PlayWorld,
    stats: Rc<RefCell<PlayStats>>,
    frames: &[Duration],
    loaded: Option<LoadedWorld>,
) -> Result<PlayStats, SimError> {
    if let Some((w, pawns)) = loaded {
        sim = sim.with_world(w, pawns);
    }
    if let Some(a) = crate::melee::take_pending() {
        sim = sim.with_actions(a); // Lane R5-MELEE-GRENADE hook
    }
    let frames = if frames.is_empty() { &HEADLESS_FRAMES[..] } else { frames };
    // Ten million frames at the shortest pattern frame is hours of game time: a guard, not a limit anyone meets.
    for i in 0..10_000_000usize {
        let snapshot = sim.step(&[], frames[i % frames.len()])?;
        if snapshot.finished {
            break;
        }
    }
    let out = stats.borrow().clone();
    Ok(out)
}

/// `origin + direction x length`.
fn add_v(origin: V3, direction: V3, length: f64) -> V3 {
    [origin[0] + direction[0] * length, origin[1] + direction[1] * length, origin[2] + direction[2] * length]
}

/// One shot's log line: where it went, what it hit, and its damage number or why there is none.
pub fn shot_text(n: usize, shot: &Shot, label: &str) -> String {
    let f = |x: f64| ow_core::fmt::fmt_f(x, 2);
    let p3 = |v: V3| format!("{} {} {}", f(v[0]), f(v[1]), f(v[2]));
    let range = match shot.range_source {
        RangeSource::Weapon => format!("{} uu (WeaponRange)", f(shot.range)),
        _ => format!("{} uu (host probe range, no weapon range)", f(shot.range)),
    };
    let hit = match &shot.hit {
        Some(h) => format!("hit {} (normal {}) on {label} after {} uu", p3(h.point), p3(h.normal), f(h.distance)),
        None => "no hit".to_string(),
    };
    let damage = match &shot.damage {
        Ok(d) => {
            let pellets = shot.projectiles.map_or_else(String::new, |p| format!(" x{} projectiles", f(p)));
            // Lane R6-DAMAGE: a shot that meets a world pawn is applied there (the `play damage` lines).
            format!("damage {} per projectile{pellets} (WeaponDamage)", f(*d))
        }
        Err(e) => format!("damage: {e}"),
    };
    format!(
        "shot {n} step {} t={}: from {} along {} for {range}: {hit}; {damage}",
        shot.step,
        f(shot.step as f64 * step_seconds()),
        p3(shot.origin),
        p3(shot.direction),
    )
}

/// The text of a play run's stats: steps, frames, drops, each segment's digest (the same digests `--walk` prints for
/// the same script), the end and the whole path's digest.
pub fn stats_text(s: &PlayStats) -> String {
    use std::fmt::Write as _;
    let p3 = |v: V3| {
        format!(
            "{} {} {}",
            ow_core::fmt::fmt_f(v[0], 2),
            ow_core::fmt::fmt_f(v[1], 2),
            ow_core::fmt::fmt_f(v[2], 2)
        )
    };
    let mut out = String::new();
    for (step, at) in &s.trace {
        let _ = writeln!(out, "play t={} at {}", ow_core::fmt::fmt_f(*step as f64 * step_seconds(), 2), p3(*at));
    }
    for (i, (shot, label)) in s.shots.iter().enumerate() {
        let _ = writeln!(out, "play {}", shot_text(i, shot, label));
    }
    for (i, name, steps, digest) in &s.segments {
        let _ = writeln!(out, "play segment {i} {name}: steps {steps}, digest {:016x}", digest.0);
    }
    for (step, crouched, sprinting, eye) in &s.stances {
        let _ = writeln!(
            out,
            "play stance t={}: crouched {crouched}, sprinting {sprinting}, eye height {}",
            ow_core::fmt::fmt_f(*step as f64 * step_seconds(), 2),
            ow_core::fmt::fmt_f(*eye, 2)
        ); // R3-MOVE
    }
    let _ = writeln!(
        out,
        "play: {} steps over {} frames, at most {} steps in a frame, {} steps' time dropped, script finished: {}, \
         fly toggles {}, end {}, digest {:016x}",
        s.steps,
        s.frames,
        s.max_steps_in_frame,
        s.dropped_steps,
        s.finished,
        s.fly_toggles,
        p3(s.end),
        s.digest.0
    );
    let _ = writeln!(out, "play shots: {}, shot digest {:016x}", s.shots.len(), s.shot_digest.0);
    // Lane R3-AMMO: the ammunition's events and summary, when the weapon's ammunition was read.
    for line in &s.ammo_log {
        let _ = writeln!(out, "play {line}");
    }
    if s.ammo_log_dropped > 0 {
        let _ = writeln!(out, "play ammo: {} more event lines not kept", s.ammo_log_dropped);
    }
    if let Some(a) = &s.ammo {
        let _ = writeln!(out, "play ammo: {a}");
    }
    // Lane R4-LOADOUT: the loadout's switch events, summary and pools.
    for line in &s.loadout_log {
        let _ = writeln!(out, "play {line}");
    }
    if s.loadout_log_dropped > 0 {
        let _ = writeln!(out, "play loadout: {} more event lines not kept", s.loadout_log_dropped);
    }
    if let Some(l) = &s.loadout {
        let _ = writeln!(out, "play loadout: {l}");
    }
    for p in &s.pools {
        let _ = writeln!(out, "play loadout {p}");
    }
    // Lane R5-PHASELOCK: the action skill's events and summary.
    for line in &s.phaselock_log {
        let _ = writeln!(out, "play {line}");
    }
    if let Some(p) = &s.phaselock {
        let _ = writeln!(out, "play {p}");
    }
    // Lane R6-DAMAGE: the hits on world pawns and what each did.
    for line in &s.damage_log {
        let _ = writeln!(out, "play {line}");
    }
    if s.damage_log_dropped > 0 {
        let _ = writeln!(out, "play damage: {} more lines not kept", s.damage_log_dropped);
    }
    let _ = writeln!(out, "play damage: {}", s.damage.text());
    // Lane R5-MELEE-GRENADE: what was read, the melee and grenade lines and the summary.
    for line in s.actions_read.iter().chain(&s.actions_log) {
        let _ = writeln!(out, "play {line}");
    }
    if s.actions_log_dropped > 0 {
        let _ = writeln!(out, "play actions: {} more lines not kept", s.actions_log_dropped);
    }
    if let Some(a) = &s.actions {
        let _ = writeln!(out, "play actions: {a}");
    }
    // BL2_MMO fork: the frame profiler's table for the whole run (empty in headless runs, where it is off).
    for line in crate::profile::report() {
        let _ = writeln!(out, "{line}");
    }
    if let Some(at) = s.player_moved_to {
        let _ = writeln!(out, "play: the mover was moved to the game's player pawn at {}", p3(at));
    }
    if let Some(d) = &s.doors {
        let _ = writeln!(out, "play {d}"); // Lane R2-UPSTREAM
    }
    if let Some(l) = &s.level_collision {
        let _ = writeln!(out, "play {l}"); // Lane R2-UPSTREAM
    }
    if let Some(w) = &s.world {
        out.push_str(&world_text(w));
    }
    out
}

/// The loaded world's lines of a play run's stats (lane H-WORLD): the trace, the pawns, the clock and the digest, and
/// why the world halted if it did.
pub fn world_text(w: &WorldStats) -> String {
    use std::fmt::Write as _;
    let time = |t: Option<f32>| t.map_or_else(|| "none".to_string(), |t| ow_core::fmt::fmt_f(f64::from(t), 6));
    let mut out = String::new();
    for (step, ticks, t) in &w.trace {
        let _ = writeln!(out, "play world step {step}: {ticks} ticks, TimeSeconds {}", time(*t));
    }
    for p in &w.last.pawns {
        let _ = writeln!(out, "play world pawn {}", crate::world::pawn_text(p));
    }
    for p in &w.last.unplaced {
        let _ = writeln!(out, "play world pawn left out: {p}");
    }
    let _ = writeln!(
        out,
        "play world: {} ticks asked, {} completed, TimeSeconds {}, DeltaSeconds {}, {} pawns, world digest {:016x}",
        w.requested,
        w.last.ticks,
        time(w.last.time_seconds),
        time(w.last.delta_seconds),
        w.last.pawns.len(),
        w.digest.0
    );
    // Lane V2-MOVERS hook: the world's mover actors as the drawer reads them.
    let _ = writeln!(
        out,
        "play world movers: {} mover actors read back, {} hidden, {} changed pose or visibility since the first tick",
        w.last.movers.len(),
        w.last.movers.iter().filter(|m| m.hidden).count(),
        w.last.movers_changed
    );
    if let Some(t) = &w.last.travel {
        let _ = writeln!(out, "play world travel asked: to {} (character {})", t.map, t.character.as_deref().unwrap_or("not named"));
    }
    match &w.last.halted {
        Some(h) => {
            let kind = if h.not_yet { "NotYet" } else { "error" };
            let partial = if h.partial_writes { ", stopped after partial writes" } else { "" };
            let _ = writeln!(out, "play world halted at tick {} ({kind}{partial}): {}", h.tick, h.message);
        }
        None => {
            let _ = writeln!(out, "play world halted: no");
        }
    }
    for line in &w.last.kismet {
        let _ = writeln!(out, "play world {line}");
    }
    match &w.last.player {
        Some(p) => {
            let f = |x: f64| ow_core::fmt::fmt_f(x, 1);
            let _ = writeln!(
                out,
                "play world player pawn at {} {} {} yaw {} (driven by the host), class {}",
                f(p.location[0]),
                f(p.location[1]),
                f(p.location[2]),
                p.yaw,
                w.last.player_archetype.as_deref().unwrap_or("unknown")
            );
        }
        None => {
            let _ = writeln!(out, "play world player pawn: none");
        }
    }
    out
}

// --------------------------------------------------------------------------------------------------- drawing

/// Where the play drawer's screenshots went, or why they did not.
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct PlayDrawReport {
    pub draw: DrawReport,
    pub start_shot: Option<Result<PathBuf, String>>,
    pub end_shot: Option<Result<PathBuf, String>>,
    /// Lane R2-UPSTREAM: the audio router's counters, when attached (`crate::audio::cues`).
    pub audio: Option<crate::audio::cues::AudioBridgeStats>,
}

/// Whether the start screenshot (asked for at presented frame `frame`) is due at presented frame `presented`: at
/// that frame, or earlier when the run is finishing, so a script shorter than `frame` frames still gets one (it is
/// then the same frame as the end shot).
pub fn start_shot_due(frame: u64, presented: u64, finished: bool) -> bool {
    presented >= frame || finished
}

/// H2's scene renderer seen from the snapshot's view.
pub struct PlayDrawer {
    /// BL2_MMO fork (decision 2026-12-12-14): the cinematic screen fade, made on first use.
    fade: Option<crate::fade::FadePass>,
    plan: Option<DrawPlan>,
    lighting: Lighting,
    textures: TextureSource,
    renderer: Option<SceneRenderer>,
    /// The placeholder first-person overlay (lane H4-WEAPON) and the last shot it draws.
    overlay: Option<crate::overlay::Overlay>,
    shot: Option<ShotView>,
    view: Option<ViewPose>,
    finished: bool,
    size: Option<(u32, u32)>,
    window: Option<(u32, u32)>,
    /// The start screenshot after this many presented frames (or on the last frame, [`start_shot_due`]), and the
    /// end one when the snapshot says finished.
    start_shot: Option<(u64, PathBuf)>,
    end_shot: Option<PathBuf>,
    /// BL2_MMO fork: screenshots at simulated times (`OW_PLAY_SHOTS`, seconds), each beside the start shot as
    /// `<stem>_t<seconds>.png`, soonest first; and the simulated time the last snapshot gave.
    timed_shots: Vec<(Duration, PathBuf)>,
    drawn_sim_time: Duration,
    presented: u64,
    last_present: Option<Instant>,
    report: Rc<RefCell<PlayDrawReport>>,
    /// Maya's first-person arms, drawn over the scene when given (lane H6-SKIN, `crate::anim::arms`).
    arms: Option<crate::anim::arms::ArmsLayer>,
    /// Third-person skinned pawns drawn in the scene pass (lane H-PAWNS, `crate::anim::pawns`).
    pawns: Option<crate::anim::pawns::PawnLayer>,
    /// The target format, for screenshots that draw the arms too.
    format: Option<wgpu::TextureFormat>,
    /// Lane V2-MOVERS hook: the movers drawn at the world's poses (`crate::draw::movers`), the run's stats they are
    /// read from, and whether their summary was printed.
    movers: Option<crate::draw::movers::MoverAnimator>,
    mover_source: Option<Rc<RefCell<PlayStats>>>,
    movers_reported: bool,
    /// Lane V4-MAPFX hook: the world's latest emitter flags (`crate::particles::placed`).
    emitter_flags: Vec<(String, bool)>,
    /// Lane V2-STREAMING hook: the dynamic levels shown and hidden in play (`crate::streaming`), their instances, and
    /// the world's Kismet level requests so far.
    streamer: Option<crate::streaming::Streamer>,
    levels: crate::streaming::PlanLevels,
    level_requests: Vec<crate::streaming::KismetAction>,
    /// Lane V4-PSYSSIM hook: the placed particle systems, until `attach` hands them to the renderer.
    particles: Option<crate::particles::ParticleLayer>,
    /// Lane V3-DYNLIGHTS hook: the scene's lights and tracks, until `attach` hands them to the renderer.
    dynamic_lights: Option<crate::lighting::dynamic::DynamicLights>,
    shafts: Option<crate::flares::ShaftSource>, // Lane V4-FLARES hook
    /// Lane V3-SHADOWS hook: the dynamic shadow settings and casters, until `attach` hands them to the renderer.
    shadows: Option<crate::lighting::shadows::SceneShadows>,
    /// Lane V4-DECALS hook: the placed decals, until `attach` hands them to the renderer (`crate::decals`).
    decals: Option<crate::decals::DecalLayer>,
    /// Lane V4-COMBATFX hook: the combat effects, the run's stats whose shots drive them, and the shots handled.
    combat: Option<(crate::particles::combat::CombatFx, Rc<RefCell<PlayStats>>, usize)>,
    /// Lane R5-PHASELOCK hook: the lifted pawn's special moves (`crate::action_skill::TargetAnimator`).
    target_anim: crate::action_skill::TargetAnimator,
    /// Lane R7-ENEMY hook: each world pawn's death move, played once as its death begins.
    death_anim: crate::anim::pawns::enemy::DeathAnimator,
    /// Lane V2-VIEWMODEL hook: the first-person arms and weapon from the packages (`crate::weapon::view`), and whether
    /// its census was printed.
    view_model: Option<crate::weapon::view::ViewModel>,
    view_model_reported: bool,
    /// Lane R4-LOADOUT hook: the other slots' view models, preloaded (by quick slot), the slot whose view model is
    /// drawn, and the put-downs and equips already played (`crate::loadout`).
    slot_views: Vec<(u8, Option<crate::weapon::view::ViewModel>)>,
    /// Lane R5-MELEE-GRENADE hook: grenade explosions from the snapshots, waiting for the combat effects.
    explosions: Vec<crate::particles::combat::CombatEvent>,
    view_slot: u8,
    put_downs_seen: u64,
    equips_seen: u64,
    /// Lane V5-SCREENFX hook: the screen overlays (`crate::post::screen`), the run's stats whose world frames carry
    /// the player's vitals, and whether the census was printed.
    screen: Option<(crate::post::screen::ScreenFx, Rc<RefCell<PlayStats>>, bool)>,
    /// Lane R2-UPSTREAM (upstream A3): the Wwise audio router, the held weapon's audio key, and the previous
    /// snapshot's simulated time (the router's frame delta).
    audio: Option<(crate::audio::cues::PlayAudioBridge, Option<crate::audio::cues::WeaponAudioHud>, Option<Duration>)>,
    /// Lane R8-UPINV hook: the inventory's 3D weapon thumbnails (`crate::inventory::layer`).
    inventory_thumbs: crate::inventory::layer::Thumbs,
}

impl PlayDrawer {
    /// Lane R2-UPSTREAM (upstream A3): routes each snapshot's shot, movement and door cues to `audio`; `weapon` keys
    /// the per-weapon events (else the pistol's).
    pub fn with_audio(mut self, audio: crate::audio::cues::PlayAudioBridge, weapon: Option<crate::audio::cues::WeaponAudioHud>) -> PlayDrawer {
        self.report.borrow_mut().audio = Some(audio.stats());
        self.audio = Some((audio, weapon, None));
        self
    }

    /// Lane R6-TRAVEL hook: the audio router (and the held weapon's audio key), taken out to be kept across a level
    /// change, so the output device stays open.
    pub fn take_audio(&mut self) -> Option<(crate::audio::cues::PlayAudioBridge, Option<crate::audio::cues::WeaponAudioHud>)> {
        self.audio.take().map(|(a, w, _)| (a, w))
    }

    /// Lane R6-TRAVEL hook: drops the texture source (and with it the level's definition store and scene, which only
    /// the upload in [`Drawer::attach`] reads) once the drawer is attached. Before attaching it changes nothing.
    pub fn release_textures(&mut self) {
        if self.renderer.is_some() {
            self.textures = Box::new(|path: &str| Err(format!("{path}: the texture source was released after the upload")));
        }
    }

    /// Lane V5-SCREENFX hook: draws the screen overlays from the player's vitals in `stats`' world frames.
    pub fn with_screen(mut self, fx: Option<crate::post::screen::ScreenFx>, stats: Rc<RefCell<PlayStats>>) -> PlayDrawer {
        self.screen = fx.map(|fx| (fx, stats, false));
        self
    }

    /// Lane V2-VIEWMODEL hook: draws the first-person view model (`crate::weapon::view`) and gives the combat effects its
    /// muzzle.
    /// BL2_MMO fork: screenshots at the simulated times (seconds) listed in `OW_PLAY_SHOTS` (comma separated), each
    /// beside `base` as `<stem>_t<seconds>.png`; nothing without `base` or the variable.
    pub fn with_timed_shots(mut self, base: Option<&std::path::Path>) -> PlayDrawer {
        let (Some(base), Ok(list)) = (base, std::env::var("OW_PLAY_SHOTS")) else { return self };
        let stem = base.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut shots: Vec<(Duration, PathBuf)> = list
            .split(',')
            .filter_map(|t| t.trim().parse::<f64>().ok())
            .filter(|t| t.is_finite() && *t >= 0.0)
            .map(|t| (Duration::from_secs_f64(t), base.with_file_name(format!("{stem}_t{t}.png"))))
            .collect();
        shots.sort_by_key(|(t, _)| *t);
        self.timed_shots = shots;
        self
    }

    pub fn with_view_model(mut self, vm: Option<crate::weapon::view::ViewModel>) -> PlayDrawer {
        self.view_model = vm;
        self
    }

    /// Lane R4-LOADOUT hook: the loadout's other slots' view models (by quick slot, preloaded so a switch loads
    /// nothing), with `held` the slot of the one [`Self::with_view_model`] gave.
    pub fn with_slot_views(mut self, held: u8, views: Vec<(u8, Option<crate::weapon::view::ViewModel>)>) -> PlayDrawer {
        self.view_slot = held;
        self.slot_views = views;
        self
    }

    /// Lane R4-LOADOUT hook: a snapshot's switch cues: a new put-down holsters the drawn view model; a new slot in hand
    /// makes its view model the drawn one (from where its clock stands now); a new equip draws.
    fn switch_cues(&mut self, snapshot: &Snapshot) {
        let c = snapshot.arms;
        let secs = |d: Option<Duration>| d.map(|d| d.as_secs_f64());
        if c.put_downs > self.put_downs_seen {
            self.put_downs_seen = c.put_downs;
            if let Some(vm) = &mut self.view_model {
                vm.draw_timed(true, secs(c.put_down_seconds));
            }
        }
        if c.held_slot != 0 && c.held_slot != self.view_slot {
            if let Some(i) = self.slot_views.iter().position(|(s, _)| *s == c.held_slot) {
                let next = self.slot_views[i].1.take();
                let old = std::mem::replace(&mut self.view_model, next);
                self.slot_views[i].0 = self.view_slot;
                self.slot_views[i].1 = old;
                if let Some(vm) = &mut self.view_model {
                    vm.resume_at(snapshot.sim_time, c.reloads);
                    vm.actions_seen(c.melees, c.throws); // Lane R5-MELEE-GRENADE hook
                }
            }
            self.view_slot = c.held_slot;
        }
        if c.equips > self.equips_seen {
            self.equips_seen = c.equips;
            if let Some(vm) = &mut self.view_model {
                vm.draw_timed(false, secs(c.equip_seconds));
            }
        }
    }

    /// Lane V4-COMBATFX hook: spawns the combat effects of every shot `stats` records (`crate::particles::combat`).
    pub fn with_combat(mut self, fx: Option<crate::particles::combat::CombatFx>, stats: Rc<RefCell<PlayStats>>) -> PlayDrawer {
        self.combat = fx.map(|fx| (fx, stats, 0));
        self
    }

    /// Lane V3-DYNLIGHTS hook: the scene's lights, tracks and toggles (`crate::lighting::dynamic`).
    pub fn with_dynamic_lights(mut self, lights: crate::lighting::dynamic::DynamicLights) -> PlayDrawer {
        self.dynamic_lights = Some(lights);
        self
    }

    /// Lane V4-FLARES hook: the light shaft drawn (`crate::flares`).
    pub fn with_shafts(mut self, source: Option<crate::flares::ShaftSource>) -> PlayDrawer {
        self.shafts = source;
        self
    }

    /// Lane V3-SHADOWS hook: the dynamic shadow settings and casters (`crate::lighting::shadows`).
    pub fn with_shadows(mut self, shadows: crate::lighting::shadows::SceneShadows) -> PlayDrawer {
        self.shadows = Some(shadows);
        self
    }

    pub fn new(
        plan: DrawPlan,
        lighting: Lighting,
        textures: TextureSource,
        window: Option<(u32, u32)>,
        start_shot: Option<(u64, PathBuf)>,
        end_shot: Option<PathBuf>,
        report: Rc<RefCell<PlayDrawReport>>,
    ) -> PlayDrawer {
        PlayDrawer {
            plan: Some(plan),
            lighting,
            textures,
            renderer: None,
            overlay: None,
            shot: None,
            view: None,
            finished: false,
            size: None,
            window,
            start_shot,
            timed_shots: Vec::new(),
            drawn_sim_time: Duration::ZERO,
            end_shot,
            presented: 0,
            last_present: None,
            report,
            arms: None,
            pawns: None,
            format: None,
            movers: None,
            mover_source: None,
            movers_reported: false,
            audio: None, // Lane R2-UPSTREAM
            inventory_thumbs: Default::default(), // Lane R8-UPINV hook
            emitter_flags: Vec::new(),
            streamer: None,
            levels: Default::default(),
            level_requests: Vec::new(),
            particles: None, // Lane V4-PSYSSIM hook
            dynamic_lights: None, // Lane V3-DYNLIGHTS hook
            shafts: None, // Lane V4-FLARES hook
            shadows: None, // Lane V3-SHADOWS hook
            decals: None, // Lane V4-DECALS hook
            combat: None, // Lane V4-COMBATFX hook
            target_anim: Default::default(), // Lane R5-PHASELOCK hook
            death_anim: Default::default(), // Lane R7-ENEMY hook
            view_model: None, // Lane V2-VIEWMODEL hook
            view_model_reported: false,
            slot_views: Vec::new(), // Lane R4-LOADOUT hook
            explosions: Vec::new(), // Lane R5-MELEE-GRENADE hook
            view_slot: 0,
            put_downs_seen: 0,
            equips_seen: 0,
            screen: None, // Lane V5-SCREENFX hook
            fade: None,
        }
    }

    /// Lane V4-DECALS hook: draws the placed decals too (`crate::decals`).
    pub fn with_decals(mut self, decals: Option<crate::decals::DecalLayer>) -> PlayDrawer {
        self.decals = decals;
        self
    }

    /// Lane V4-PSYSSIM hook: draws the placed particle systems too (`crate::particles`), stepped by the frame time.
    pub fn with_particles(mut self, particles: Option<crate::particles::ParticleLayer>) -> PlayDrawer {
        self.particles = particles;
        self
    }

    /// Lane V2-MOVERS hook: draws the plan's movers at the poses of the world whose last frame `stats` holds.
    pub fn with_movers(mut self, stats: Rc<RefCell<PlayStats>>) -> PlayDrawer {
        self.mover_source = Some(stats);
        self
    }

    /// Draws the first-person arms too (lane H6-SKIN).
    /// Draws third-person pawns too (lane H-PAWNS).
    pub fn with_pawns(mut self, pawns: Option<crate::anim::pawns::PawnLayer>) -> PlayDrawer {
        self.pawns = pawns;
        self
    }

    pub fn with_arms(mut self, arms: Option<crate::anim::arms::ArmsLayer>) -> PlayDrawer {
        self.arms = arms;
        self
    }

    /// BL2_MMO fork (decision 2026-12-12-14): the world's cinematic state as of its last frame.
    fn cinematic_now(&self) -> Option<crate::world::cinematic::Cinematic> {
        let stats = self.mover_source.as_ref().or(self.screen.as_ref().map(|(_, stats, _)| stats))?;
        stats.borrow().world.as_ref().and_then(|w| w.last.cinematic)
    }

    fn shoot(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, path: &PathBuf) -> Result<PathBuf, String> {
        // BL2_MMO fork (decision 2026-12-12-14): the capture follows the window's cinematic rules (no first-person
        // view, overlay or hidden HUD; the fade over the frame).
        let cinematic = self.cinematic_now();
        let cine_on = cinematic.is_some_and(|c| c.on);
        let (view, size) = (self.view.ok_or("no view yet")?, self.size.ok_or("no frame yet")?);
        let vp = view_projection(&view, size.0, size.1).ok_or("the view's matrices are not finite")?;
        let renderer = self.renderer.as_mut().ok_or("the scene is not attached")?;
        let eye = view.eye;
        let lighting = self.lighting;
        let mut no_arms = None;
        let mut no_view_model = None;
        let (arms, pawns) = (if cine_on { &mut no_arms } else { &mut self.arms }, &mut self.pawns);
        let view_model = if cine_on { &mut no_view_model } else { &mut self.view_model }; // Lane V2-VIEWMODEL hook
        let (held_id, slot_views) = (self.view_slot, &mut self.slot_views); // Lane R11-INVENTORY hook
        let weapon_drawn = view_model.as_ref().is_some_and(|v| v.last.is_some()); // BL2_MMO fork (overlay::rects)
        let mut rgba = match self.format {
            Some(format) if arms.is_some() || pawns.is_some() || view_model.is_some() => {
                crate::anim::arms::capture_with(device, queue, format, size, &mut |encoder, target| {
                    let vm = view_model.as_mut().and_then(|v| v.last.map(|f| (v, f)));
                    draw_world(device, queue, encoder, target, size, &vp, eye, &lighting, renderer, arms, pawns, vm, (held_id, &mut slot_views[..]))
                })?
            }
            _ => renderer.capture(device, queue, size, &vp, eye)?,
        };
        // The capture draws the scene (with the pawns and the arms) only: the overlay is painted onto it.
        // Lane R4-MENUFIX: no first-person placeholder (crosshair, weapon block) while the menu camera is the view.
        if let Some(rect) = crate::world::cinematic::current_camera().and_then(|c| c.frame_rect(size.0, size.1)) {
            crate::fade::bars_rgba(&mut rgba, size, rect); // decision 2026-12-13-06
        }
        if let Some(scale) = crate::world::cinematic::colour_scale() {
            crate::fade::scale_rgba(&mut rgba, scale); // decision 2026-12-13-04
        }
        if let Some((amount, rgb)) = cinematic.and_then(|c| c.fade) {
            crate::fade::blend_rgba(&mut rgba, amount, rgb);
        }
        if !cine_on {
            let mut rects = if crate::menu::scene::current_view().is_some() { Vec::new() } else { crate::overlay::rects(size.0, size.1, self.shot.as_ref(), &vp, weapon_drawn) };
            rects.extend(crate::overlay::use_prompt(size.0, size.1, crate::world::touch::usable_nearby() && !crate::hud::movie_shown()));
            crate::overlay::paint(&mut rgba, size.0, size.1, &rects);
        }
        if !cinematic.is_some_and(|c| c.on && c.hide_hud) {
            crate::hud::composite_window_movie(&mut rgba, size.0, size.1); // Lane V7-HUD: the HUD movie, as the window shows it
        }
        self.inventory_thumbs.composite(&mut rgba, size.0, size.1); // Lane R8-UPINV hook: the thumbnails over the movie
        let png = ow_assets::png::encode(size.0, size.1, &rgba).map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, png).map_err(|e| e.to_string())?;
        Ok(path.clone())
    }
}

/// The scene with the pawns drawn inside its pass (skinned first), then the first-person arms over it: one frame's
/// world, the same for the window and the screenshots (lanes H6-SKIN and H-PAWNS).
#[allow(clippy::too_many_arguments)]
fn draw_world(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    size: (u32, u32),
    vp: &Mat4,
    eye: [f32; 3],
    _lighting: &crate::render::Lighting, // Lane V3-DYNLIGHTS hook: the renderer's frame lighting is used instead
    renderer: &mut SceneRenderer,
    arms: &mut Option<crate::anim::arms::ArmsLayer>,
    pawns: &mut Option<crate::anim::pawns::PawnLayer>,
    view_model: Option<(&mut crate::weapon::view::ViewModel, crate::weapon::view::ViewFrame)>, // Lane V2-VIEWMODEL hook
    world_guns: (u8, &mut [(u8, Option<crate::weapon::view::ViewModel>)]), // Lane R11-INVENTORY hook: dropped pickups
) -> Result<(), String> {
    // Lane V3-SHADOWS hook: this frame's pawn casters, before the frame's lighting fits the map to them.
    renderer.shadows.pawns = {
        let _p = crate::profile::scope("pawn shadow casters");
        pawns.as_ref().map(|p| p.shadow_casters()).unwrap_or_default()
    };
    // Lane V3-DYNLIGHTS hook: the pawns and arms take the frame's lighting (tracks and run-time lights applied).
    let (frame_lighting, _) = {
        let _p = crate::profile::scope("frame lighting (light list, tracks)");
        renderer.frame_lighting(vp, eye)
    };
    let lighting = &frame_lighting;
    // Lane R11-INVENTORY hook: the world's dropped pickups, each with its weapon's gun, in the world-object pass.
    let guns = crate::inventory::pickups::prepare_guns(queue, encoder, vp, lighting, world_guns.0, world_guns.1);
    // BL2_MMO fork: the dropped items that are not weapons, with their own meshes.
    {
        let _p = crate::profile::scope("item pickups");
        crate::inventory::item_draw::prepare(device, queue, encoder, renderer.scene_format(), vp, lighting);
    }
    // Lane V2-VIEWMODEL hook: the view model drawn on the HDR image before the after-scene post entries.
    let mut view_model = view_model;
    // Lane V5-DOF hook: the view model's depth, for the depth of field.
    renderer.post.foreground = view_model.as_mut().map(|(vm, _)| vm.post_depth(device, size));
    let mut fg_error = None;
    let mut foreground = |encoder: &mut wgpu::CommandEncoder, hdr: &wgpu::TextureView| {
        if let Some((vm, f)) = &mut view_model
            && let Err(e) = vm.encode(device, queue, encoder, hdr, size, f, lighting)
        {
            fg_error = Some(e);
        }
    };
    match pawns {
        Some(pawns) => {
            // Lane V3-LIGHTENV hook: each pawn lit by its own light environment, on the renderer's clock.
            {
                let _p = crate::profile::scope("pawns: animate, skin, light environments");
                pawns.prepare_lit(queue, encoder, vp, lighting, Some((&renderer.dynamic_lights, renderer.clock())))?;
            }
            let _p = crate::profile::scope("scene encode");
            renderer.encode_with_foreground(device, queue, encoder, target, size, vp, eye, &mut |pass| {
                pawns.draw(pass);
                guns.iter().for_each(|g| g.draw_gun_in(pass)); // Lane R11-INVENTORY hook
                crate::inventory::item_draw::draw_in(pass); // BL2_MMO fork
            }, &mut foreground);
        }
        None => {
            let _p = crate::profile::scope("scene encode");
            renderer.encode_with_foreground(device, queue, encoder, target, size, vp, eye, &mut |pass| {
                guns.iter().for_each(|g| g.draw_gun_in(pass));
                crate::inventory::item_draw::draw_in(pass); // BL2_MMO fork
            }, &mut foreground)
        }
    }
    if let Some(e) = fg_error {
        return Err(e);
    }
    if let Some(arms) = arms {
        let _p = crate::profile::scope("arms");
        arms.encode(device, queue, encoder, target, size, lighting)?;
    }
    Ok(())
}

impl Drawer for PlayDrawer {
    fn window_size(&self) -> Option<(u32, u32)> {
        self.window
    }

    fn attach(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<(), String> {
        let started = Instant::now();
        crate::profile::enable(); // BL2_MMO fork: the frame profiler runs in every play window
        crate::world::set_report_every(30); // BL2_MMO fork: the world's report text twice a second, not every tick
        crate::world::set_profile(true); // BL2_MMO fork: Kismet op and actor class times every 5 s
        let mut plan = self.plan.take().ok_or("the scene is attached already")?;
        // Lane V2-MOVERS hook.
        if self.mover_source.is_some() {
            self.movers = Some(crate::draw::movers::MoverAnimator::new(&plan.movers));
            // Lane V2-STREAMING hook.
            self.levels = std::mem::take(&mut plan.movers.levels);
            self.streamer = Some(crate::streaming::Streamer::new(&self.levels.streaming));
        }
        let mut renderer = SceneRenderer::new(device, queue, format, &plan, self.lighting, &mut self.textures)?;
        // Lane V3-DYNLIGHTS hook: the scene's lights, tracks and toggles.
        if let Some(d) = self.dynamic_lights.take() {
            renderer.dynamic_lights = d;
        }
        renderer.shafts.set_source(self.shafts.take()); // Lane V4-FLARES hook
        // Lane V4-PSYSSIM hook: the particles' textures and pipelines, handed to the renderer.
        if let Some(mut particles) = self.particles.take() {
            particles.attach(device, queue);
            renderer.particles = Some(particles);
        }
        // Lane V4-DECALS hook: the decals' textures and pipelines, handed to the renderer.
        if let Some(mut decals) = self.decals.take() {
            decals.attach(device, queue);
            renderer.decals = Some(decals);
        }
        if let Some(arms) = &mut self.arms {
            arms.attach(device, format)?;
        }
        if let Some(vm) = &mut self.view_model {
            vm.attach(device, queue, renderer.scene_format())?; // Lane V2-VIEWMODEL hook: drawn on the HDR image
        }
        for vm in self.slot_views.iter_mut().filter_map(|(_, v)| v.as_mut()) {
            vm.attach(device, queue, renderer.scene_format())?; // Lane R4-LOADOUT hook: every slot uploaded at start
        }
        if let Some(pawns) = &mut self.pawns {
            // lane V2-PAWNS: textures upload through the queue; lane V5-CHAIN: drawn in the HDR scene pass.
            pawns.attach(device, queue, renderer.scene_format())?;
            pawns.set_shadow_map(device, &renderer.shadows.view, &renderer.shadows.sampler); // Lane V3-SHADOWS hook
        }
        // Lane V3-SHADOWS hook: the dynamic shadow settings and mover casters.
        if let Some(shadows) = self.shadows.take() {
            renderer.set_shadows(&shadows);
        }
        self.format = Some(format);
        let mut report = self.report.borrow_mut();
        report.draw.upload_time = started.elapsed();
        report.draw.upload = renderer.upload;
        report.draw.draw_calls = renderer.draw_calls();
        report.draw.blended_instances = renderer.blended_instances();
        // Lane V7-OPTIONS: the options menu drives the FXAA and depth of field / AO switches (crate::settings).
        crate::settings::register_renderer(crate::settings::RendererHandles { aa: renderer.aa.clone(), dof: renderer.dof.clone() });
        self.renderer = Some(renderer);
        self.overlay = Some(crate::overlay::Overlay::new(device, format));
        Ok(())
    }

    /// Input goes to the [`InputCollector`], not here.
    fn window_event(&mut self, _event: &winit::event::WindowEvent) {}

    fn snapshot(&mut self, snapshot: &Snapshot) {
        if snapshot.view.is_some() {
            self.view = snapshot.view;
        }
        self.drawn_sim_time = snapshot.sim_time; // BL2_MMO fork: for the timed screenshots
        if let Some(arms) = &mut self.arms {
            arms.snapshot(snapshot.view, snapshot.sim_time);
        }
        self.switch_cues(snapshot); // Lane R4-LOADOUT hook
        if self.combat.is_some() {
            self.explosions.extend(snapshot.explosions.iter().cloned()); // Lane R5-MELEE-GRENADE hook
        }
        if let Some(vm) = &mut self.view_model {
            vm.snapshot(snapshot.view, snapshot.sim_time); // Lane V2-VIEWMODEL hook
            vm.shot(snapshot.shot); // BL2_MMO fork: the recoil's start
            vm.cues(snapshot.arms); // BL2_MMO fork: reload, crouch, sprint and air for the arms
        }
        if let Some(pawns) = &mut self.pawns {
            pawns.snapshot(snapshot.sim_time);
            if let Some(actors) = &snapshot.pawns {
                pawns.place_world(actors);
                // Lane R7-ENEMY hook: a world pawn whose death began plays its death move.
                self.death_anim.update(actors, pawns);
                for l in self.death_anim.lines.drain(..) {
                    println!("{l}");
                }
            }
            // Lane R13-LOOT hook: the simple anims the world asked (a loot container's lid) pose their objects.
            for (actor, _tree, clip) in crate::population::natives::take_simple_anims() {
                let n = pawns.play_simple(&actor, &clip);
                println!("population simple anim {clip} on {actor}: {n} drawn component(s) posed");
            }
            // Lane R5-PHASELOCK hook: the held pawn's lift, loop and drop moves.
            self.target_anim.update(snapshot.lifted.as_ref(), snapshot.sim_time.as_secs_f64(), pawns);
            for l in self.target_anim.lines.drain(..) {
                println!("{l}");
            }
        }
        self.finished = snapshot.finished;
        self.shot = snapshot.shot;
        // Lane R2-UPSTREAM (upstream A3): the audio router, with the simulated time since the last snapshot (0 on the
        // first, at most 0.25 s, upstream's clamp).
        if let Some((bridge, weapon, last)) = &mut self.audio {
            let dt = match last.replace(snapshot.sim_time) {
                Some(prev) => {
                    let raw = snapshot.sim_time.saturating_sub(prev).as_secs_f32();
                    if raw.is_finite() && raw > 0.0 { raw.min(0.25) } else { 0.0 }
                }
                None => 0.0,
            };
            let mut frame = crate::audio::cues::AudioFrame::from_snapshot(snapshot, weapon.as_ref());
            frame.door_audio_cues.clone_from(&snapshot.door_audio_cues);
            // BL2_MMO fork: the options menu's volumes, live (`settings::audio`; value / 10 as the script sets
            // them). Every cue the router has is an effect or ambience, so master times effects scales them all;
            // music and dialogue have no cues yet, and mute on focus loss is not applied (UNVERIFIED mapping).
            let volumes = crate::settings::audio();
            bridge.engine_mut().set_master_gain(volumes.master * volumes.sfx);
            bridge.sync_snapshot(&frame, dt);
            // BL2_MMO fork (decision 2026-12-12-15): the dialog lines the world started, played at the voice-over
            // volume (relative to the effects volume the mixer's master gain already carries); each line's length goes
            // back to the world, which ends the line then (0: the event did not resolve, the line ends now).
            let voice = if volumes.sfx > 0.0 { (volumes.voice_over / volumes.sfx).min(4.0) } else { 0.0 };
            let listener = frame.view.map(|v| (v.eye, v.rotation));
            for (id, event, at) in crate::world::dialog::take_requests() {
                // A Matinee event (id -1, decision 2026-12-13-04) at the effects volume, a voice event (`_VO_` in its
                // name, a host reading of the naming) and a line at the voice volume.
                // A tracked Kismet event (decision 2026-12-13-10) is an effect too.
                let effect = id < 0 || id >= crate::world::dialog::TRACKED_EVENT_BASE;
                let gain = if effect && !event.contains("_VO_") { 1.0 } else { voice };
                // Decision 2026-12-13-07: a located event is panned toward it and scaled by distance.
                let (gain, pan) = match (at, listener) {
                    (Some((pos, radius)), Some((eye, rotation))) => match crate::world::sound::spatial(pos, radius, eye, rotation) {
                        Some((g, p)) => (gain * g, p),
                        // Out of earshot: not heard; a tracked event still plays, silent, so that its length (which
                        // a Kismet op waits for) is the clip's.
                        None if id >= crate::world::dialog::TRACKED_EVENT_BASE => (0.0, 0.0),
                        None => continue,
                    },
                    _ => (gain, 0.0),
                };
                let length = bridge.engine_mut().play_event_for_length_panned(&event, gain, pan);
                if std::env::var_os("OW_DIALOG_TRACE").is_some() {
                    eprintln!("dialog: line {id} {event}: {length:?} s");
                }
                crate::world::dialog::report_length(id, length.unwrap_or(0.0));
            }
            self.report.borrow_mut().audio = Some(bridge.stats());
        }
        // Lane V2-MOVERS hook: the world's latest mover poses, applied when the next frame is encoded.
        if let (Some(animator), Some(stats)) = (&mut self.movers, &self.mover_source)
            && let Some(w) = stats.borrow().world.as_ref()
        {
            animator.hear(&w.last.movers);
            self.emitter_flags.clone_from(&w.last.emitters); // Lane V4-MAPFX hook
            // Lane V2-STREAMING hook: the world's level requests (a list that only grows).
            if w.last.level_requests.len() != self.level_requests.len() {
                self.level_requests.clone_from(&w.last.level_requests);
            }
        }
    }

    fn mouse_motion(&mut self, _dx: f64, _dy: f64) {}

    fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        dt: Duration,
    ) -> Result<(), String> {
        self.size = Some(size);
        let view = self.view.ok_or("the simulation gave no view")?;
        let vp = view_projection(&view, size.0, size.1).ok_or("the view's matrices are not finite")?;
        let cinematic = self.cinematic_now(); // BL2_MMO fork (decision 2026-12-12-14)
        let renderer = self.renderer.as_mut().ok_or("the scene is not attached")?;
        renderer.advance_time(dt.as_secs_f64()); // Lane V2-FOLIAGE hook: the wind's clock
        // Lane V2-VIEWMODEL hook: the view model's pose and placements, and its muzzle for this frame's shots.
        let view_frame = match &mut self.view_model {
            Some(vm) => {
                let _p = crate::profile::scope("view model pose");
                Some(vm.frame(size, vertical_fov_deg() as f32)?)
            }
            None => None,
        };
        if let (Some(f), Some((fx, _, _))) = (&view_frame, &mut self.combat) {
            fx.muzzle = f.muzzle.map(|m| m.at);
        }
        // Lane V4-PSYSSIM hook: the particles step by the frame's interval (at most PLAY_MAX_STEP, a host limit).
        if let Some(particles) = &mut renderer.particles {
            let _p = crate::profile::scope("particles: simulate + combat fx");
            particles.hear_world(&self.emitter_flags); // Lane V4-MAPFX hook: the world's emitter flags
            particles.world.step(dt.as_secs_f32().min(crate::particles::PLAY_MAX_STEP));
            // Lane V4-COMBATFX hook: the effects of the shots fired since the last frame.
            if let Some((fx, stats, seen)) = &mut self.combat {
                let stats = stats.borrow();
                for (shot, _) in stats.shots.iter().skip(*seen) {
                    for event in crate::particles::combat::shot_events(shot) {
                        fx.handle(&event, &mut particles.world, renderer.decals.as_mut().map(|d| &mut d.decals));
                    }
                }
                *seen = stats.shots.len();
                // Lane R5-MELEE-GRENADE hook: the grenade explosions since the last frame.
                for event in self.explosions.drain(..) {
                    fx.handle(&event, &mut particles.world, renderer.decals.as_mut().map(|d| &mut d.decals));
                }
            }
        }
        // Lane V5-SCREENFX hook: the screen overlays from the player's vitals (crate::post::screen).
        if let Some((fx, stats, _)) = &mut self.screen {
            let vitals = stats.borrow().world.as_ref().and_then(|w| w.last.vitals.clone());
            let aspect = size.0 as f32 / size.1.max(1) as f32;
            let world = renderer.particles.as_mut().map(|p| &mut p.world);
            renderer.post.overlay =
                fx.frame(vitals.as_ref(), dt.as_secs_f32(), view.eye, view.rotation, vertical_fov_deg() as f32, aspect, world);
        }
        if let Some(streamer) = &mut self.streamer {
            let _p = crate::profile::scope("level streaming");
            // Lane V2-STREAMING hook: levels shown and hidden by the view and the world's Kismet.
            let eye = view.eye.map(f64::from);
            for (level, name, shown) in streamer.update(dt.as_secs_f64(), eye, &self.level_requests) {
                self.levels.show(level, shown, &mut crate::draw::movers::RenderSink { renderer, queue, missed: 0 });
                if let Some(animator) = &mut self.movers {
                    animator.set_level_hidden(&name, !shown);
                }
            }
        }
        if let Some(animator) = &mut self.movers {
            let _p = crate::profile::scope("movers");
            // Lane V2-MOVERS hook.
            animator.apply(&mut crate::draw::movers::RenderSink { renderer, queue, missed: 0 });
        }
        let lighting = self.lighting;
        // BL2_MMO fork (decision 2026-12-12-14): the game's cinematic mode hides the first-person view and the
        // crosshair; its camera fade is drawn over the frame.
        let cine_on = cinematic.is_some_and(|c| c.on);
        crate::world::cinematic::set_hud_hidden(cinematic.is_some_and(|c| c.on && c.hide_hud));
        let vm = if cine_on { None } else { self.view_model.as_mut().zip(view_frame) }; // Lane V2-VIEWMODEL hook
        let weapon_drawn = vm.is_some(); // BL2_MMO fork: the overlay's weapon block only stands in for a missing gun
        let mut no_arms = None;
        let arms = if cine_on { &mut no_arms } else { &mut self.arms };
        draw_world(device, queue, encoder, target, size, &vp, view.eye, &lighting, renderer, arms, &mut self.pawns, vm, (self.view_slot, &mut self.slot_views[..]))?; // Lane R11-INVENTORY hook: the pickups' guns
        // Decision 2026-12-13-06: a constrained director camera's bars.
        if let (Some(rect), Some(format)) = (crate::world::cinematic::current_camera().and_then(|c| c.frame_rect(size.0, size.1)), self.format) {
            self.fade.get_or_insert_with(|| crate::fade::FadePass::new(device, format)).encode_bars(queue, encoder, target, size, rect);
        }
        // Decision 2026-12-13-04: a Matinee's colour scale multiplies the frame, under the fade.
        if let (Some(scale), Some(format)) = (crate::world::cinematic::colour_scale(), self.format) {
            self.fade.get_or_insert_with(|| crate::fade::FadePass::new(device, format)).encode_scale(queue, encoder, target, scale);
        }
        if let (Some((amount, rgb)), Some(format)) = (cinematic.and_then(|c| c.fade), self.format) {
            self.fade.get_or_insert_with(|| crate::fade::FadePass::new(device, format)).encode(queue, encoder, target, amount, rgb);
        }
        if let Some(overlay) = &self.overlay
            && !cine_on
        {
            // Lane R4-MENUFIX: no first-person placeholder (crosshair, weapon block) while the menu camera is the view.
            let mut rects = if crate::menu::scene::current_view().is_some() { Vec::new() } else { crate::overlay::rects(size.0, size.1, self.shot.as_ref(), &vp, weapon_drawn) };
            rects.extend(crate::overlay::use_prompt(size.0, size.1, crate::world::touch::usable_nearby() && !crate::hud::movie_shown()));
            overlay.encode(queue, encoder, target, size, &rects);
        }
        Ok(())
    }

    fn presented(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let now = Instant::now();
        self.presented += 1;
        {
            let mut report = self.report.borrow_mut();
            if let Some(last) = self.last_present {
                report.draw.intervals.push(now.duration_since(last));
            }
            report.draw.size = self.size;
        }
        self.last_present = Some(now);
        // Lane V2-MOVERS hook: the movers' summary once the run finishes.
        if self.finished
            && !self.movers_reported
            && let Some(animator) = &self.movers
        {
            println!("{}", animator.summary());
            // Lane V4-MAPFX hook: what the world's emitter flags did to the placed particles.
            if let Some(p) = self.renderer.as_ref().and_then(|r| r.particles.as_ref()) {
                println!("play particles: {}", p.frame_line());
            }
            if let Some(streamer) = &self.streamer {
                println!("{}", streamer.summary()); // Lane V2-STREAMING hook
            }
            self.movers_reported = true;
        }
        // Lane V2-VIEWMODEL hook: the view model's census, once the run finishes.
        if self.finished
            && !self.view_model_reported
            && let Some(vm) = &self.view_model
        {
            vm.census_lines().iter().for_each(|l| println!("play {l}"));
            self.view_model_reported = true;
        }
        // Lane V4-COMBATFX hook: what the combat effects spawned, once the run finishes.
        if self.finished
            && let Some((fx, _, seen)) = &mut self.combat
            && *seen != usize::MAX
        {
            fx.census_lines().iter().for_each(|l| println!("play {l}"));
            *seen = usize::MAX;
        }
        // Lane V5-SCREENFX hook: the screen overlays' census, once the run finishes.
        if self.finished
            && let Some((fx, _, reported)) = &mut self.screen
            && !*reported
        {
            fx.census().iter().chain([&fx.frame_line()]).for_each(|l| println!("play {l}"));
            *reported = true;
        }
        // Lane R8-UPINV hook: the inventory's thumbnails, made once the StatusMenu is open, laid at its cells.
        {
            let format = self.renderer.as_ref().map(|r| r.scene_format());
            let held = (self.view_slot, self.view_model.as_mut());
            self.inventory_thumbs.update(device, queue, format, held, &mut self.slot_views);
        }
        match self.start_shot.take() {
            Some((frame, path)) if start_shot_due(frame, self.presented, self.finished) => {
                let shot = self.shoot(device, queue, &path);
                self.report.borrow_mut().start_shot = Some(shot);
            }
            other => self.start_shot = other,
        }
        // BL2_MMO fork: the timed screenshots that are due.
        while self.timed_shots.first().is_some_and(|(t, _)| self.drawn_sim_time >= *t) {
            let (_, path) = self.timed_shots.remove(0);
            match self.shoot(device, queue, &path) {
                Ok(p) => println!("play timed screenshot: {}", p.display()),
                Err(e) => println!("play timed screenshot failed: {e}"),
            }
        }
        if self.finished
            && let Some(path) = self.end_shot.take()
        {
            let shot = self.shoot(device, queue, &path);
            self.report.borrow_mut().end_shot = Some(shot);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
