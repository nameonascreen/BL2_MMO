## 2026-12-12: Dialog lines through the host audio and the Kismet dialog action

AI-assisted (Claude Code).

**Context.** Glacial_P's opening scene stopped at its first `GearboxSeqAct_TriggerDialog`. This latent Kismet
action had no handler, so it never fired Finished. The world's dialog port (`ow_mission::dialog`, decision
2026-12-11-07) had no line player and no dialog globals. Without a player no line ever started. Without the
globals a talker searched only its body class's groups and never the globals' NPC and episode groups
(NATIVE_DIALOG_GROUPS.md).

**Decision (BL2_MMO fork; no parser change).**

- **Dialog globals.** The world's dialog system takes `GD_Globals.Dialog.DialogGlobals`, found by path
  (`DialogSystem::use_globals`, new). So `pawn_dialog` returns the note's full list: the body groups, the 125
  `NPCDialogGroups` when `bNPCDialog` is set, and the default template group. Claptrap's list is 128 entries, and
  his intro events are found in `DialogGroups_Episode2`.
- **Kismet action.** `GearboxSeqAct_TriggerDialog` and `..Name` follow NATIVE_DIALOG.md's note on the action. With
  `Group`, the group's event runs with the first target as instigator. Without it, the event is searched in the
  target's own dialog groups, or in the `NameTag` talker's (an echo caller) when there is no target. The action stays
  active while the event data is live and then fires its output; with nothing live it fires on the next update
  (`DialogSystem::trigger_for_kismet`, new). UNVERIFIED in the running game.
- **Line audio.** The world thread queues each started line's AkEvent. The play mode's audio bridge plays it at the
  voice-over volume (relative to the effects volume that the mixer's master gain already carries) and reports the
  clip's length. The world then calls `line_ended` after that much dialog time, so a line lasts as long as its audio,
  which is the note's rule. An event that does not resolve reports 0 and the line ends at once.
  - Line players are on only with a live output device, or with `OW_DIALOG_AUDIO=1` for a test window. Headless and
    scripted runs keep the previous behaviour: no player, so a line does not start and the dialog finishes at once
    (the port's rule for a Talk without an audio device).
  - The dialog clock now ticks with the world.
- **Screenshots follow cinematic mode.** A capture hides the first-person view, the overlay and a hidden HUD, and
  blends the fade in, as the window does (decision 2026-12-12-14).
- `OW_DIALOG_TRACE=1` prints each trigger, line and outcome.

**Verified.**
- In the host (xvfb window, silent mixer), Glacial_P's ClaptrapIntro starts line 1,
  `Ake_VO_Episode_02.Ak_Play_VO_Ep2_Pt1_01a_live_Claptrap` (talk act `DialogGroups_Episode2.TalkActs[275]`).
- The Kismet chain then continues through the later dialog ops, Matinees, cinematic Disable and the training
  messages.
- Sanctuary_P headless is unchanged (no halt, same Kismet counts).
- `cargo test -p ow-host -p ow-mission`: 713 and 305 passed.

**Not verified.**
- That the voice lines resolve and play: the cloud test data has no Wwise banks, so this needs the maintainer's PC.
- Line lengths against the game.
- Subtitles are not shown: `DisplaySubtitle` is not read.
- Nothing has been checked in the running game.
