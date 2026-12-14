## 2026-12-13: FFmpeg 8.1 accepted, the play window requires FFmpeg, double-click runs log to a file

AI-assisted (Claude Code).

**Context.** The maintainer reported that the startup movie does not play from a double-click start, and asked
(in chat, 2026-12-13) that the game not start at all without the FFmpeg DLL. Their folder held no FFmpeg libraries.
BtbN, the publisher THIRD_PARTY.md names, no longer builds FFmpeg 7.1. Its "latest" release has 8.1 and 9.0.

**What changed.**
1. **FFmpeg 8.1 in `ow-ffmpeg`.** `ow-ffmpeg` accepts FFmpeg 8.1 (majors avutil 60, swresample 6, swscale 9, avcodec
   62, avformat 62), as well as 7.1 and 6.1.
   - Offsets: the struct offsets come from the public headers shipped in
     `ffmpeg-n8.1-latest-win64-lgpl-shared-8.1.zip` (`include/`), by `offsetof` compiled for x86-64 Linux (gcc) and
     Windows (mingw-w64, read from the compiled constant table). The two agreed on all 17. Changed from 7.1:
     `best_effort_timestamp` 304, `sample_rate` 180, `ch_layout` 384.
   - Constants: the ones the crate uses (`AV_PIX_FMT_RGBA` 26, `AV_SAMPLE_FMT_FLT` 3, the two media types,
     `SWS_BILINEAR` 2, `AVERROR_EOF`, `AVERROR(EAGAIN)`) are unchanged in those headers.
   - Functions: every function the crate calls is exported by the 8.1 DLLs.
   - Checked: with BtbN's Linux 8.1 LGPL shared build,
     `a_movie_decodes_to_rgba_pictures_and_stereo_sound` passes on a synthetic movie.
   - Zip SHA-256 (the copy given to the maintainer): `0406b07d83ae5c9450d2ee13251467359c23a0875b79b11cd112c7d318ebcd51`.
2. **The play window requires FFmpeg** (maintainer's ruling). A play window that is not scripted stops before loading
   anything, with exit code 3 and a message naming the five DLLs, when the FFmpeg libraries do not load. Scripted runs
   (the tests and screenshot runs, which play no movies) are exempt.
3. **Double-click runs log to a file.** A double-click start runs the game as a child process with its output in
   `Borderlands2-log.txt` next to the exe. A non-zero exit prints the log's last 25 lines and waits for Enter.
4. **Float functions.** The float functions added this session in `world/sound.rs`, `world/scripted_walk.rs`,
   `world/cinematic.rs` and `world/kismet.rs`'s look-at go through `ow_core::num`, as `tests/crate_edges_test.py`
   asks. That check still lists 280 older hits elsewhere.

**Open.**
- THIRD_PARTY.md's FFmpeg entry still names 7.1 as the intended build. Recording 8.1 and the zip hash there is the
  maintainer's edit (rule 6).
- New Game: the host follows the script's path (New Game → `HostOnlineGame` → `OnHostUpdateComplete` →
  `LaunchNewGame` → `StartNewGame`: the intro movie, the cached character's class, `DefaultMapName`). Where it
  differs from the real game was not observed.
