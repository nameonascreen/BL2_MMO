## 2026-12-11: No placeholder weapon block over the real gun

AI-assisted (Claude Code).

The play overlay (`crate::overlay`, lane H4-WEAPON) drew a grey block and barrel at the lower right where the held
weapon would be, plus a flash on a shot's frame. It predates the first-person gun (`crate::weapon::view`) and kept
being drawn over it, in the window and in screenshots: two grey rectangles over the hand and the gun since the HUD
work.

**What changed.** `overlay::rects` takes whether the real gun is drawn; when it is, the block, the barrel and the
placeholder flash are left out. The crosshair and the impact marker stay (both host aids, not the game's HUD). With
no gun drawn (no view model loaded) the placeholder is drawn as before.

**Seen (host, windowed under xvfb, Sanctuary).** The grey rectangles at the lower right are gone and the hand and
gun show whole. Test: `overlay` tests, a new one for the drawn-gun case.
