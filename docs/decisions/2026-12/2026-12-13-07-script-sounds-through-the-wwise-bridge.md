## 2026-12-13: Script sounds through the Wwise bridge

AI-assisted (Claude Code).

**Context.** The game's script plays sounds through four natives: `Actor.PlayAkEvent`, `Actor.PostAkEvent`,
`Weapon.WeaponPlayAkEvent` and `WorldSoundManager.StaticPlayWorldAkEvent`. In the host they were refused by
`ow_inventory::link6` ("no audio layer"), or were counted no-ops (lanes R10 and R11, `world::touch`). The host's own
audio router plays its fixed cues (weapons, footsteps, doors, ambience), but none of these script events.

**Decision (BL2_MMO fork; host code only).**

- The four natives are replaced at the end of world setup (`world::sound::register`). Each posts its AkEvent to the
  dialog audio queue (decision 2026-12-12-15, `dialog::play_event_at`):
  - an actor's event plays at the actor's `Location`;
  - a weapon's event plays at its instigator's location, or 2D when the instigator is the local player's pawn;
  - a world event plays at its `SoundLocation`.
- Each native returns its declared return type's default (no playing id).
- R11's `PlayAkEvent` stand-in stands down once the module is installed (it was re-applied whenever loot set itself
  up).
- **Spatial stand-in.** The bridge pans a located event by the listener's right axis and scales it linearly by
  distance up to the event's `MaxAttenuationRadius`. Past the radius it is not played; a radius of 0 is
  unattenuated. Wwise's attenuation curves, RTPCs, switches and stop events are not read (UNVERIFIED). This also
  applies to Matinee AkEvent keys (decision 2026-12-13-04), which stay 2D.
- With no live audio bridge (headless or scripted runs) the events are dropped, as before.
- `OW_SOUND_TRACE=1` prints each posted event.

**Verified.**
- In an xvfb window on Sanctuary_P (silent mixer, `OW_DIALOG_AUDIO=1`), the mission sequences post
  `Ak_Play_Seq_Ep03_Moonshot_Siren_Stop` at a dozen sirens' locations and `Ak_Play_Seq_Ep08_Shield_Gen_lp`.
- Firing the gun posts no script weapon event, so the router's gunfire is not doubled.
- No halt. `cargo test -p ow-host`: 718 passed (the spatial test included).

**Not verified.**
- The sounds themselves: the cloud test data has no Wwise banks.
- Looping events (`_lp`) play their clip once, and stop events resolve nothing; how the game holds and stops loops
  is not read.
- Nothing has been checked in the running game.
