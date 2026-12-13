## 2026-12-12: Bink movies through the player's FFmpeg shared libraries (ow-ffmpeg)

AI-assisted (Claude Code).

## Problem

The game's full-screen movies (the startup movies, the New Game intro `MegaIntro`, the credits and the like) are Bink
files in the install's `WillowGame/Movies` folder, played by native code. The host had no Bink decoder, so every
`ClientPlayBinkMovie` was a counted no-op, `IsBinkMoviePlaying` answered false, and `IsAnyBinkMoviePlaying` /
`StopAnyBinkMovie` were unbound.

## Maintainer decisions (in chat, 2026-12-12)

- **FFmpeg loaded as DLLs** was chosen after comparing four options: `ffmpeg.exe` as a separate program, a decoder of
  our own, NihAV (Rust, AGPL-3.0), and the game's 32-bit `binkw32.dll`. The libraries come from an LGPL shared build
  that each player downloads. Nothing of FFmpeg is in the repository or linked at build time (THIRD_PARTY.md,
  "FFmpeg shared libraries").
- **One crate allows `unsafe`**: the new `crates/ow-ffmpeg`, with no dependencies, sets `unsafe_code = "allow"` in
  its own manifest. Every other crate keeps the workspace's `forbid`, and `tests/crate_edges_test.py` now checks that
  (the table has 23 crates; only `ow-host` may depend on `ow-ffmpeg`).

## Decision

- `ow-ffmpeg` loads `avutil`, `swresample`, `swscale`, `avcodec` and `avformat` at run time from one folder
  (`LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH` on Windows, `dlopen` on Linux). It accepts FFmpeg 7.1
  (majors 59/5/8/61/61) or 6.1 (58/4/7/60/60), checked against each library's own version function, and refuses
  anything else. It reads a few struct fields at offsets compiled from the public headers of each tag, for Linux and
  for Windows; the two agreed on every offset. Its safe API opens a movie and returns RGBA pictures with their time
  and interleaved stereo `f32` sound.
- `ow-host::bink` plays them:
  - a decoder thread keeps a short queue of pictures and feeds the movie's own cpal output;
  - the clock starts at the first picture;
  - the picture is drawn fitted into the window with black around it, through the loading picture's pass, which now
    rewrites one texture per frame;
  - Escape, Enter or Space skips (the host's choice of keys; the game's are not read);
  - the UI movies and thumbnails are not drawn over it;
  - the level does not step while a movie covers the window (a travel being built goes on behind it).
- The natives: `ClientPlayBinkMovie(Name)` queues the movie for the window, `IsBinkMoviePlaying(Name)` and
  `IsAnyBinkMoviePlaying` answer from the queue and the movie on screen, and `StopAnyBinkMovie` stops it and clears
  the queue. A movie that cannot play (headless, no such file, no FFmpeg) is skipped at once and is never
  "playing", so a script waiting on it goes on as before.
- Startup movies: the `StartupMovies` array of `[FullScreenMovie]` in the install's
  `WillowGame/Config/DefaultEngine.ini`, else `Engine/Config/BaseEngine.ini`, following UE3's `+` `-` `!` array
  rules. They are queued when a window opens, except in a scripted run or with `OW_NO_STARTUP_MOVIES`.
  `OW_PLAY_MOVIE=<name>` queues one by hand. Which file the game really reads them from is UNVERIFIED (my copy of the
  install here has no engine config).
- Not changed: the loading screen. On PC the game's loading movie is chosen natively between `Loading.bik` and the
  Scaleform `Generic.swf`, and the host already draws the level art and tips.

## Verified (here, against FFmpeg 6.1's Linux libraries and synthetic clips)

- `ow-ffmpeg` decodes a generated clip (MPEG-4 video, MP2 sound): frame 30 matches the FFmpeg command line's frame 30
  with no pixel different, and the sound comes out stereo at the asked rate.
- A GPU test on the software adapter (`bink::tests`, ignored by default) checks the drawing. A square frame in a
  wide target is centred with black bars, and a second frame rewrites the same texture.
- In a window: `OW_PLAY_MOVIE` plays a 4 s clip through (120 pictures) and the game comes back. In the front end,
  New Game asks for `MegaIntro`, and with a synthetic stand-in of that name it plays over the travel to Glacial_P.
  That run shows 150 pictures, then the level.
- Without a file (my copy has no `.bik`), New Game logs `MegaIntro ... skipped` and goes on.

Not verified: a real Bink file (none here: FFmpeg's Bink decoders are its own), the Windows DLLs (built for, not run
here), sound on a real device, and anything about the native player's own timing, keys or look.
