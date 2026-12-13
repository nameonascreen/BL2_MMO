## 2026-12-13: Cutscene camera aspect ratio and FOV

AI-assisted (Claude Code).

**Context.** A Matinee director's camera (decision 2026-12-13-02) was drawn with the host's usual vertical FOV,
which is derived at 16:9, across the whole window, whatever the window's shape. Glacial's cutscene cameras are
`CameraActor`s with `bConstrainAspectRatio` set and `AspectRatio` 1.77778.

**Decision (BL2_MMO fork; host code only).** Public UE3's camera rule (UNVERIFIED for BL2):

- A director camera's `FOVAngle` is horizontal.
- When its `bConstrainAspectRatio` is set, its frame keeps `AspectRatio`:
  - in a window wider than that, the frame takes the window's height and is pillarboxed;
  - in a narrower one, it takes the window's width and is letterboxed.
- The bars are opaque black (scissored full-screen draws), drawn under the colour scale and the fade, and on
  screenshots the same way.
- An unconstrained director camera keeps its horizontal FOV across the whole window.
- The player's own view is unchanged.
- `CameraView::vertical_fov_deg` and `CameraView::frame_rect` hold the rule. Unit test: a 2:1 frame in 4:1 and 1:1
  windows, a matching window, and an unconstrained camera.

**Verified.** In the host:
- In a 960x720 (4:3) xvfb window, Knuckledragger's intro (forced) draws with bars top and bottom and the same 16:9
  framing as in a 1280x720 window.
- In 1280x720 there are no bars.
- `cargo test -p ow-host` passes (the new test included).

**Not verified.** That BL2's cameras letterbox this way, and its bars' colour. Nothing has been checked in the
running game.
