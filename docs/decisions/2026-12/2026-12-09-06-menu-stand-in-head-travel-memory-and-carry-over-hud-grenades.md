## 2026-12-09: Menu, stand-in head, travel memory and carry-over, HUD grenades and level loading art

AI-assisted (Claude Code). BL2_MMO fork. Lane R7-POLISH.

**Tools.** bl-sdk live reads and REA are not installed on this machine, and there is no Ghidra here: nothing was read
from the running game, decoded with REA or read from native code, and nothing stands in for them. Evidence: the
installed script (`research/script_disasm.py`, listings under ignored `local/analysis/r3-menubg/` and
`local/analysis/r7-polish/`), the front-end movie's ActionScript as converted locally (`local/analysis/r4-menufix/`),
the packages (`ow-package --def-dump`, `--exports`), and host runs. No listing is reproduced here. **Every rule below
is UNVERIFIED in the running game** unless it says otherwise.

### 1. The main menu's list under the Options page (fixed)

What the data says (own words):
- `GFxMoviePlayer.ApplyPriorityEffect(blur, hidden)` is a script event (called from native code): when the hidden
  state it is asked for differs from `bIsPriorityHidden`, and the movie does not ignore the visibility effect when
  asked to hide (`bIgnoreVisibilityEffect`), it calls `ApplyPriorityVisibilityEffect(!hidden)` and keeps the new
  state; the blur half is the same with `bIgnoreBlurEffect`, `ApplyPriorityBlurEffect` and `bIsPriorityBlurred`.
- `FrontendGFxMovie` overrides both and hands them to its `FrontendMenu` object, whose ActionScript functions set the
  menu clip's `inner._visible` to the argument (visibility) and its `_alpha` to 25 or 100 (blur).
- The class defaults: `OptionsGFxMovie` has `Priority` 3 and `bHideLesserMovies` true; `LobbyGFxMovie` (the main
  menu) has `Priority` 1. So opening Options asks the main menu to hide its list.
- R4-MENUFIX searched the script for a call that hides the list and found none, because the caller is native.

What the host does now (`world/movies.rs`, marked R7-POLISH): whenever a movie starts, closes or changes priority
(`SetPriority`, now bound: it writes `Priority` and runs the effects again), the open movies are ordered by
`Priority`, then by start order, and walked from the top down. Each is sent `ApplyPriorityEffect` with whether a movie
above it has `bHideLesserMovies` or `bBlurLesserMovies` set. The parameters are matched by name, so the package's
order is used. The native side of this rule is public UE3's `GFxMoviePlayer` behaviour, taken as a stand-in:
UNVERIFIED for BL2.

Seen in the host (xvfb, `OW_MENU_KEYS` to Options): the main menu's list and the party list are gone under the Options
page. Before, both were drawn under it (`local/visual/r7-polish/before|after/menu_options_open.png`). The report
counts `priority effect on WillowGame.FrontendGFxMovie: hidden true`. The scope movie, open under the menu on Menumap,
is hidden by the same rule. The list coming back when Options closes is the same code path, run on `Close`. It was
not seen in a run: neither Escape nor Enter on "PREVIOUS MENU" closed the Options page in the host's headless runs.
That close path is a separate open item, not traced here.

### 2. The stand-in figure's head (fixed for a class whose head package is installed)

The body composition's `CustomHead` entry (`ParentAttachmentIdentifier` "Parent", socket `Root`) holds a placeholder
component. The head the game shows is a customization applied by natives that were not read
(`PlayerStandIn.GetDesiredCustomizationOfType`, `AllowFallbackToDefaultCustomizations`,
`CustomizationData_Head.ApplyCustomizationToInstanceDataSet`). The save's applied customizations are not decoded:
`ow_save::model` has no such field yet.

What the host does now (`menu/scene.rs` `default_head`, `anim/pawns.rs` `follower_extra`):
- Among the `CustomizationDefinition` exports of `GD_DefaultCustoms_MainGame` (from the install's class index), it
  keeps those whose `CustomizationType` is `CustomizationType_Head` and whose `UsageFlags` hold one of the class's
  `EligibleUsage`. When several agree, it takes the one named `<CustomizationTypeName>_Default` ("Head_Default"). For
  Maya this is `GD_DefaultCustoms_MainGame.Siren.Head_Default`, 1 agreeing of the package's 10 definitions. Which
  definition the native fallback picks is not read: UNVERIFIED.
- The definition's data object is `<PackageName>.<CustomizationDataName>` (`CD_Siren_Head_Default.Default`, a
  `CustomizationData_Head` in its own `_SF` package). Its `InstanceDataName` must be `CustomHead`, and its `HeadMesh`
  (`Skel_Siren000`) is drawn.
- Composing the path from the usage name was tried first and was wrong. The Soldier's usage name is "Commando" but
  its default sits under `GD_DefaultCustoms_MainGame.Soldier`, so the host does not guess the path.
- The head is posed by the body's bones, as UE3's parent anim component is: each head bone takes the posed model
  matrix of the body bone with the same name, an unmatched bone keeps its bind offset from its parent, and the head
  is placed with the body's mesh component. The by-name match is public UE3: UNVERIFIED for BL2. 7 of the head's 7
  bones match.

Seen (capture `menu_t0`, a Maya save): the figure has its head, seated on the neck, textured with
`Mati_Siren_Head` (`local/visual/r7-polish/after/menu_t0_head.png`; before: `before/menu_t0_headless.png`). With no
save the menu shows Axton. This machine's install has no `CD_Soldier_Head_*` packages, so the report says the
definition names a package that is not installed, and the figure stays headless here. The maintainer's full install
has them. Not done: the skin customization (`CD_<class>_Skin_Default`: the head and body colours), and the head from
the save's own customization.

### 3. Memory after a travel round trip (cause found; one retainer freed; the rest is the allocator)

Headless `OW_TRAVEL_HEADLESS=1`, `MALLOC_ARENA_MAX=1 MALLOC_MMAP_THRESHOLD_=131072 MALLOC_TRIM_THRESHOLD_=131072`, the
script Menumap -> Glacial_P -> Menumap -> Glacial_P -> Menumap, run under gdb with a breakpoint on
`level_load::load`. That point comes after the old level has been dropped and before the next is read. At each stop,
glibc's `malloc_stats()` was called:

| Point | VmRSS | glibc system bytes | glibc in use |
|---|---|---|---|
| before this lane, after Menumap dropped | 1,257 MiB | 1,297 MB | 44.86 MB |
| before this lane, after Glacial_P dropped | 1,881 MiB | 1,958 MB | 44.91 MB |
| before this lane, after Menumap dropped again | 1,859 MiB | 1,954 MB | 44.87 MB |
| before this lane, after Glacial_P dropped again | 2,076 MiB | 2,166 MB | 44.91 MB |
| after, after Menumap dropped | 1,270 MiB | 1,311 MB | 0.30 MB |
| after, after Glacial_P dropped | 1,964 MiB | 2,038 MB | 0.34 MB |
| after, the same point after `malloc_trim(0)` | 25 MiB | | |
| after, after Menumap dropped again | 1,943 MiB | 2,033 MB | 0.30 MB |
| after, after Glacial_P dropped again | 2,069 MiB | 2,149 MB | 0.34 MB |

Resident memory in Menumap, first visit and after one round trip: 1,860 and 2,346 MiB before this lane; 1,880 and
2,364 MiB after.

What this shows:
- **No level is left alive.** Between levels the heap holds 0.3 MB in use, the same after every round trip. All the
  rest of the resident memory is freed heap that glibc keeps mapped: one `malloc_trim(0)` gave back all but 25 MiB.
- **The one retainer was the world thread's collision snapshot** (`world/damage.rs` `LEVEL_COLLISION`, lane
  R6-DAMAGE). It was set only when the first level joined play (`PlayWorld::with_world`) and never on a travel, so it
  held a clone of the first level's collision (the 44.6 MB above) for the whole run. It was also a correctness bug:
  after a travel, the AI's line of sight traced the first level's collision. `PlayWorld::leave_level` now empties it
  and `enter_level` sets it to the new level's (`play.rs`, marked R7-POLISH).
- **The ~490 MiB still there after a round trip is allocator fragmentation, not data.** A second run with the
  breakpoint on `level_load::assemble` (a level fully read, before it is entered) gives glibc's total in-use bytes for
  Menumap as 1,383.20 MB the first time, 1,383.24 MB after one round trip and 1,383.05 MB after two. Glacial_P gives
  1,909.5 and 1,908.4 MB. VmRSS at the same points was 1,909, 2,408 and 2,535 MiB for Menumap. In-use bytes are
  identical, but the arena's extent grows (1.3 to 2.0 to 2.1 GB). The second Menumap load lands its live data scattered over
  more pages. It reached 2,364 MiB even when started from a trimmed 25 MiB, so freeing more of the old level cannot
  lower it. Handing the free pages back needs `malloc_trim`. That is an `unsafe` FFI call, which the workspace forbids,
  or a new crate, which is a maintainer decision (rule 6). It is not done; it is proposed as an open item. The
  numbers are Linux glibc only. The maintainer's Windows heap returns memory by its own rules, and that is not
  measured.

### 4. Phaselock cooldown, ammunition and loadout across a travel

- The cooldown pool is the player controller's (`WillowPlayerController.SkillCooldownPool`; the script reads and
  refills it there). Public UE3 keeps the player controller over a seamless travel such as the loader map's, so the
  pool is taken to survive. `PlayWorld::leave_level` keeps the skill's pool value (`action_skill::Carried`), and
  `enter_level` puts it into the next level's skill, kept within its maximum (`ActionSkill::carry_in`). A skill active
  at the travel ends with the old level; its timers and target are not carried. UNVERIFIED in the running game.
- Ammunition, the loadout and the grenade pool are not part of a level (`crate::loadout`, `crate::ammo`,
  `crate::melee` are built once by `main.rs` and `leave_level` does not touch them). Checked in the code; no run
  compared their counts across a travel.

### 5. The HUD's grenade panel

The panel is `p1.grenades`. It is set to the bar frame of count over maximum (frame 1 full, as the other bars), and
`grenades.grenadesDisp` to `<count> / <max>` with no-break spaces. These are the clip names and text rule the retired
host used, read in its Ruffle bench and live (HUD_PARITY.md). It is fed from the grenade resource pool the throw
spends from (`crate::melee` `PlayActions::pool`: the save's `ResourceData` entry, else the resource's default pool) and
hidden without a pool or with a maximum of 0. `grenades` left `HIDDEN_WITHOUT_INPUT`. The native feeder
(`WillowHUDGFxMovie.UpdateGrenades`) is not read: UNVERIFIED.

Seen (headless Glacial_P with `OW_MENU_SHOTS`, no save, so the pool comes from the resource's default definition,
max 3; `OW_GRENADE_COUNT=2`, a host test input): the panel is drawn bottom right with `2 / 3`. The movie read back
`grenades visible true, frame 34, text "2 / 3"` (`local/visual/r7-polish/after/hud_grenades_glacial.png`; before,
hidden: `before/hud_glacial.png`).

**The mod icon** (`grenades.protean.payload`: none, standard, transfusion, mirv, bouncing, area, singularity) is not
driven. It needs the equipped grenade mod's delivery part. That is in the save's item serial, which the fork does not
decode yet (`crate::grenade` throws a stock mod as a labelled stand-in). Once item serials are ported, the mod's part
list gives the delivery definition, and its frame can be set.

### 6. The level's loading picture and tip (coordinator's added item)

The install holds a loading picture per level: `LT_<level>_SF.upk`, 38 packages, each one `Texture2D` (2048 x 1024,
top mip resident), plus `LT_Generic_SF`. It also holds a tip list per level next to the cooked folder,
`Movies/<level>.txt`: a first line `1`, then `0,0,TIP_<n>` lines, with `Loading_Generic.txt` as the fallback. The
tips' texts are `TIP_<n>` of `[Subtitles]` in `Localization/INT/Subtitles.int`. `crate::loading_screen::level_art`
takes the package and list named after the level. Failing that, it takes one whose name matches with the underscores
and case ignored (`LT_Sanctuary_Hole_P` for `SanctuaryHole_P`, `LT_SanctuaryAir_P` for `Sanctuary_Air_P`), else the
generic one. The picture is decoded with the host's texture reader, fitted whole into the window (aspect kept,
centred, black around it) by a textured pass, with the loading text, one tip and the bar drawn over its black lower
part in the host's block letters. The tip is chosen by the level's name and the travel count (the host's choice). The
old black stand-in draws only when no picture reads.

UNVERIFIED: which picture and list the native loading movie takes for a level (the name rule above), and the layout
(where the tip and text sit, their font, any fade): none of it is readable here.

Seen: travel loading screens into Sanctuary_P ("SANCTUARY" art, tip TIP_21 of 116) and Glacial_P ("WINDSHEAR WASTE",
TIP_16 of 35), `local/visual/r7-polish/after/loading_Sanctuary_P.png` and `loading_Glacial_P.png`. These are the
screenshot path's CPU paint of the same layout. The window's GPU pass ran for the presented frames, but its frames
were not read back.

### Files

Owned: `menu/scene.rs`, `level_load.rs`, `loading_screen.rs`, `action_skill.rs` (+ tests), `hud.rs` (+ tests).
Shared, marked R7-POLISH: `play.rs` (carry-over, collision snapshot, grenade feed), `world/movies.rs` (priority
effects, `SetPriority`), `anim/pawns.rs` (`ExtraMesh::follow`, `follow_map`, `follower_skin`, `follower_extra`).
