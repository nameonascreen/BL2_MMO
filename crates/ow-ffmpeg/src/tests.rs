//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-13). The library tests need FFmpeg's shared libraries
//! and a movie, neither of which is in the repository: `OW_FFMPEG_DIR` names the libraries' folder and
//! `OW_FFMPEG_TEST_MOVIE` a movie (a synthetic one: for example `ffmpeg -f lavfi -i testsrc=size=320x240:rate=30
//! -f lavfi -i sine=frequency=440 -t 2 -c:v mpeg4 -c:a mp2 test.avi`). Without them those tests return early.

use super::*;

#[test]
fn file_names_follow_the_platform_and_the_majors() {
    let n = file_names([59, 5, 8, 61, 61]);
    if cfg!(windows) {
        assert_eq!(n[0], "avutil-59.dll");
        assert_eq!(n[4], "avformat-61.dll");
    } else {
        assert_eq!(n[0], "libavutil.so.59");
        assert_eq!(n[3], "libavcodec.so.61");
    }
}

#[test]
fn a_folder_without_the_libraries_is_refused_with_the_names_looked_for() {
    let e = Ffmpeg::load(Path::new("/nonexistent-ffmpeg-folder")).unwrap_err();
    assert!(e.contains("no FFmpeg 8.1, 7.1 or 6.1"), "{e}");
    assert!(e.contains("avutil"), "{e}");
}

#[test]
fn a_movie_decodes_to_rgba_pictures_and_stereo_sound() {
    let (Some(dir), Some(movie)) = (std::env::var_os("OW_FFMPEG_DIR"), std::env::var_os("OW_FFMPEG_TEST_MOVIE")) else {
        return;
    };
    let lib = Ffmpeg::load(Path::new(&dir)).expect("the libraries load");
    let mut m = Movie::open(&lib, Path::new(&movie), 48_000).expect("the movie opens");
    let (w, h) = m.size();
    assert!(w > 0 && h > 0);
    let (mut pictures, mut samples, mut last) = (0, 0usize, -1.0f64);
    while let Some(fr) = m.next().expect("decodes") {
        match fr {
            Frame::Video { time, width, height, rgba } => {
                assert_eq!((width, height), (w, h));
                assert_eq!(rgba.len(), w as usize * h as usize * 4);
                assert!(time >= last, "pictures come in time order");
                if pictures == 30
                    && let Some(out) = std::env::var_os("OW_FFMPEG_DUMP")
                {
                    let mut ppm = format!("P6 {w} {h} 255\n").into_bytes();
                    ppm.extend(rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
                    std::fs::write(out, ppm).expect("dump");
                }
                last = time;
                pictures += 1;
            }
            Frame::Audio { samples: s } => {
                assert_eq!(s.len() % 2, 0, "stereo");
                samples += s.len() / 2;
            }
        }
    }
    assert!(pictures > 10, "{pictures} pictures");
    if m.has_audio() {
        assert!(samples > 48_000 / 2, "{samples} sound frames");
    }
}
