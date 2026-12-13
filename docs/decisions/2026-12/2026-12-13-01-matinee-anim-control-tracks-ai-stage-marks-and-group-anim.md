## 2026-12-13: Matinee anim-control tracks, AI stage marks and group anim sets

AI-assisted (Claude Code).

**Context.** Glacial_P's intro Matinee (`ClaptrapIntro.InterpData_2`) poses Claptrap through an `InterpGroupAI`
group with one `InterpTrackAnimControl` (clip `ClaptrapIntro`) and a stage mark (`ClaptrapIntro_StageMark`, a
`WillowAIMoveNode`). The host played no anim-control track. Claptrap's placed pawn stands 130 m from the player
start, and the clip is not in his own AnimSets.

**Decision (BL2_MMO fork; host code only, no parser change).**

- **Anim-control track.** Its `AnimSeqs` keys are read by property name (`StartTime`, `AnimSeqName`,
  `AnimStartOffset`, `AnimEndOffset`, `AnimPlayRate`, `bLooping`, `bReverse`).
  - Each Matinee update finds the key in effect (the last started, or the first before any) and records the clip
    and its elapsed time for the group's actor.
  - The world sends that with the pawn (`PawnActor::matinee_anim`). The pawn layer samples the clip at the time the
    Matinee position gives: held at the end of the offsets' window, looped inside it, or reversed. The sampled clip
    replaces the tree's pose; the slot blend is not read.
  - When the op deactivates, the pawn goes back to its tree.
  - This is public UE3's rule for the track; BL2's native is not read (UNVERIFIED).
- **Stage mark.** When the Matinee starts, an `InterpGroupAI` group's pawn takes the location and rotation of the
  actor bound to the group named by its `StageMarkGroup`. This is UE3's rule, read from the property names
  (UNVERIFIED).
- **Group anim sets.** At load, the drawer reads the `GroupAnimSets` of every Matinee group in each pawn's map file.
  It adds to a pawn's clips each set that tracks at least three quarters of that pawn's skeleton bones.
  - The threshold is a host choice. The game binds a group's sets to the group's actor, which the drawer does not
    know at load.
  - Claptrap gets `Anim_Glacial_Claptrap` and `Anim_Claptrap`. The Knuckledragger and barge sets are not added to
    him.
- `OW_MATINEE_TRACE=1` prints each Matinee pose (clip, time, root and first bone).

**Verified.**
- In the host (xvfb window), Claptrap stands on the stage mark beside the player start.
- His clip is sampled from the Matinee position: over the first 9 s his body bone travels about 4.7 m along the
  ground, then settles.
- The end-of-run screenshot shows him in the clip's pose.
- The anim key and clip-time rules have unit tests with invented values.
- `cargo test -p ow-host`: 715 passed. Sanctuary_P headless is unchanged.

**Not verified / open.**
- In the window Claptrap shows his back to the player. The stage mark's yaw (7392) points at the player, and his
  own AnimTree pose shows his back too. So the drawn pawn mesh likely faces away from its actor's forward: the
  pawn module already labels the skeletal component's placement UNVERIFIED. This may affect every pawn and needs a
  check against the game.
- The timed screenshots (`OW_PLAY_SHOTS`) of this scene do not show the pawn, though the end shot does; not looked
  into.
- Nothing has been checked in the running game.
