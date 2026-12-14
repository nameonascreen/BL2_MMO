//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-13; THIRD_PARTY.md "FFmpeg shared libraries"): the
//! game's Bink movies, decoded by the player's own FFmpeg shared libraries, loaded at run time.
//!
//! **Why this crate exists.** The workspace forbids `unsafe` code. Calling C functions in a library loaded at run time
//! cannot be done without it, so this one crate allows it (the maintainer's choice, 2026-12-12) and keeps every
//! `unsafe` block here, each with a SAFETY note. What it offers is safe: [`Ffmpeg::load`], [`Movie::open`] and
//! [`Movie::next`].
//!
//! **What is loaded.** The five libraries of an LGPL shared FFmpeg build, from one folder: `avutil`, `swresample`,
//! `swscale`, `avcodec`, `avformat`, in that order (each needs the ones before it). On Windows `avutil-60.dll` and the
//! rest (FFmpeg 8.1), `avutil-59.dll` and the rest (7.1) or `avutil-58.dll` and the rest (6.1); on Linux
//! `libavutil.so.60` / `.59` / `.58` and the rest. Each
//! library's own version function is asked, and anything but those three sets of major versions is refused: the few
//! struct fields read below sit at offsets that depend on the version.
//!
//! **What is read from FFmpeg's structs** (the public headers at tags `n6.1` and `n7.1`; offsets computed by compiling
//! `offsetof` for x86-64 Linux and for Windows with mingw-w64, which agreed on every one; see [`Layout`]):
//! `AVFormatContext.streams`, `AVStream.codecpar`, `.time_base` and `.avg_frame_rate`, `AVCodecParameters.width` and
//! `.height`, `AVPacket.stream_index`, and `AVFrame.data`, `.linesize`, `.width`, `.height`, `.nb_samples`, `.format`,
//! `.best_effort_timestamp`, `.sample_rate` and `.ch_layout`. Everything else goes through FFmpeg's functions.
//!
//! **What comes out.** [`Frame::Video`]: RGBA, `width * height * 4` bytes, with its presentation time in seconds.
//! [`Frame::Audio`]: interleaved stereo `f32` at the rate the caller asked for. Nothing is written to disk.

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;

// ------------------------------------------------------------------------------------------------- the OS loader

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetLastError() -> u32;
    }
    /// `LOAD_WITH_ALTERED_SEARCH_PATH`: a library's own dependencies are looked for in its folder.
    const ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; a null file handle is allowed.
        let h = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), ALTERED_SEARCH_PATH) };
        if h.is_null() {
            // SAFETY: no arguments; reads the calling thread's last error.
            let e = unsafe { GetLastError() };
            return Err(format!("LoadLibraryExW failed (error {e})"));
        }
        Ok(h)
    }

    pub fn symbol(lib: *mut c_void, name: &str) -> *mut c_void {
        let mut z = name.as_bytes().to_vec();
        z.push(0);
        // SAFETY: `lib` is a module handle from `open` (never freed); `z` is a NUL-terminated name.
        unsafe { GetProcAddress(lib, z.as_ptr()) }
    }
}

#[cfg(unix)]
mod os {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }
    const RTLD_NOW: c_int = 2;
    const RTLD_GLOBAL: c_int = 0x100;

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| "a NUL in the path".to_string())?;
        // SAFETY: `c` is a NUL-terminated path that outlives the call.
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW | RTLD_GLOBAL) };
        if h.is_null() {
            // SAFETY: dlerror returns null or a NUL-terminated message owned by the loader, read at once.
            let e = unsafe { dlerror() };
            let text = if e.is_null() { "unknown".into() } else { unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned() };
            return Err(format!("dlopen failed: {text}"));
        }
        Ok(h)
    }

    pub fn symbol(lib: *mut c_void, name: &str) -> *mut c_void {
        let Ok(c) = CString::new(name) else { return std::ptr::null_mut() };
        // SAFETY: `lib` is a handle from `open` (never closed); `c` is a NUL-terminated name.
        unsafe { dlsym(lib, c.as_ptr()) }
    }
}

// ------------------------------------------------------------------------------------------------- the functions

type P = *mut c_void;

macro_rules! functions {
    ($( $lib:ident { $( $name:ident : fn($($arg:ty),*) $(-> $ret:ty)? ; )* } )*) => {
        /// The FFmpeg functions this crate calls, resolved once.
        #[allow(non_snake_case)]
        struct Fns { $( $( $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?, )* )* }

        impl Fns {
            fn resolve(libs: &Libs) -> Result<Fns, String> {
                Ok(Fns { $( $( $name: {
                    let s = os::symbol(libs.$lib, stringify!($name));
                    if s.is_null() {
                        return Err(format!("{} has no function {}", stringify!($lib), stringify!($name)));
                    }
                    // SAFETY: the symbol is the named FFmpeg function, whose C signature (public headers at the
                    // tags named in the module notes) is the one declared here.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(s) }
                }, )* )* })
            }
        }
    };
}

functions! {
    avutil {
        avutil_version: fn() -> c_uint;
        av_frame_alloc: fn() -> P;
        av_frame_free: fn(*mut P);
        av_frame_unref: fn(P);
        av_channel_layout_default: fn(P, c_int);
        av_channel_layout_uninit: fn(P);
    }
    swresample {
        swresample_version: fn() -> c_uint;
        swr_alloc_set_opts2: fn(*mut P, *const c_void, c_int, c_int, *const c_void, c_int, c_int, c_int, P) -> c_int;
        swr_init: fn(P) -> c_int;
        swr_convert: fn(P, *const *mut u8, c_int, *const *const u8, c_int) -> c_int;
        swr_free: fn(*mut P);
    }
    swscale {
        swscale_version: fn() -> c_uint;
        sws_getContext: fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, P, P, *const f64) -> P;
        sws_scale: fn(P, *const *const u8, *const c_int, c_int, c_int, *const *mut u8, *const c_int) -> c_int;
        sws_freeContext: fn(P);
    }
    avcodec {
        avcodec_version: fn() -> c_uint;
        avcodec_alloc_context3: fn(*const c_void) -> P;
        avcodec_parameters_to_context: fn(P, *const c_void) -> c_int;
        avcodec_open2: fn(P, *const c_void, *mut P) -> c_int;
        avcodec_send_packet: fn(P, *const c_void) -> c_int;
        avcodec_receive_frame: fn(P, P) -> c_int;
        avcodec_free_context: fn(*mut P);
        av_packet_alloc: fn() -> P;
        av_packet_free: fn(*mut P);
        av_packet_unref: fn(P);
    }
    avformat {
        avformat_version: fn() -> c_uint;
        avformat_open_input: fn(*mut P, *const c_char, *const c_void, *mut P) -> c_int;
        avformat_find_stream_info: fn(P, *mut P) -> c_int;
        av_find_best_stream: fn(P, c_int, c_int, c_int, *mut *const c_void, c_int) -> c_int;
        av_read_frame: fn(P, P) -> c_int;
        avformat_close_input: fn(*mut P);
    }
}

struct Libs {
    avutil: P,
    swresample: P,
    swscale: P,
    avcodec: P,
    avformat: P,
}

// ------------------------------------------------------------------------------------------------- the layouts

/// Struct field offsets for one FFmpeg version (bytes, x86-64; Linux and Windows agree). Computed from the public
/// headers with `offsetof` (module notes); our own table.
#[derive(Debug, Clone, Copy)]
struct Layout {
    fmt_nb_streams: usize,
    fmt_streams: usize,
    st_codecpar: usize,
    st_time_base: usize,
    st_avg_frame_rate: usize,
    par_width: usize,
    par_height: usize,
    pkt_stream_index: usize,
    fr_data: usize,
    fr_linesize: usize,
    fr_width: usize,
    fr_height: usize,
    fr_nb_samples: usize,
    fr_format: usize,
    fr_best_effort_timestamp: usize,
    fr_sample_rate: usize,
    fr_ch_layout: usize,
}

/// The library major versions (avutil, swresample, swscale, avcodec, avformat) and their layout.
const VERSIONS: [([u32; 5], Layout); 3] = [
    // FFmpeg 8.1 (BL2_MMO fork, decision 2026-12-13-22): the public headers shipped in BtbN's
    // `ffmpeg-n8.1-latest-win64-lgpl-shared-8.1.zip` (`include/`), offsets by `offsetof` for x86-64 Linux (gcc) and
    // Windows (mingw-w64), which agreed on every one; the constants below (`AV_PIX_FMT_RGBA` and the rest) are the same
    // in those headers, and every function this crate calls is exported by its DLLs.
    (
        [60, 6, 9, 62, 62],
        Layout {
            fmt_nb_streams: 44,
            fmt_streams: 48,
            st_codecpar: 16,
            st_time_base: 32,
            st_avg_frame_rate: 88,
            par_width: 72,
            par_height: 76,
            pkt_stream_index: 36,
            fr_data: 0,
            fr_linesize: 64,
            fr_width: 104,
            fr_height: 108,
            fr_nb_samples: 112,
            fr_format: 116,
            fr_best_effort_timestamp: 304,
            fr_sample_rate: 180,
            fr_ch_layout: 384,
        },
    ),
    // FFmpeg 7.1 (tag n7.1).
    (
        [59, 5, 8, 61, 61],
        Layout {
            fmt_nb_streams: 44,
            fmt_streams: 48,
            st_codecpar: 16,
            st_time_base: 32,
            st_avg_frame_rate: 88,
            par_width: 72,
            par_height: 76,
            pkt_stream_index: 36,
            fr_data: 0,
            fr_linesize: 64,
            fr_width: 104,
            fr_height: 108,
            fr_nb_samples: 112,
            fr_format: 116,
            fr_best_effort_timestamp: 320,
            fr_sample_rate: 192,
            fr_ch_layout: 408,
        },
    ),
    // FFmpeg 6.1 (tag n6.1).
    (
        [58, 4, 7, 60, 60],
        Layout {
            fmt_nb_streams: 44,
            fmt_streams: 48,
            st_codecpar: 16,
            st_time_base: 32,
            st_avg_frame_rate: 88,
            par_width: 56,
            par_height: 60,
            pkt_stream_index: 36,
            fr_data: 0,
            fr_linesize: 64,
            fr_width: 104,
            fr_height: 108,
            fr_nb_samples: 112,
            fr_format: 116,
            fr_best_effort_timestamp: 344,
            fr_sample_rate: 208,
            fr_ch_layout: 448,
        },
    ),
];

/// The library file names for avutil, swresample, swscale, avcodec, avformat at those majors.
fn file_names(majors: [u32; 5]) -> [String; 5] {
    let names = ["avutil", "swresample", "swscale", "avcodec", "avformat"];
    std::array::from_fn(|i| {
        if cfg!(windows) { format!("{}-{}.dll", names[i], majors[i]) } else { format!("lib{}.so.{}", names[i], majors[i]) }
    })
}

/// Sizes FFmpeg's `AVChannelLayout` takes (24 bytes at both tags), with room to spare.
const CHANNEL_LAYOUT_BYTES: usize = 64;
const AVMEDIA_TYPE_VIDEO: c_int = 0;
const AVMEDIA_TYPE_AUDIO: c_int = 1;
const AV_PIX_FMT_RGBA: c_int = 26;
const AV_SAMPLE_FMT_FLT: c_int = 3;
const SWS_BILINEAR: c_int = 2;
const AVERROR_EOF: c_int = -541_478_725;
const AVERROR_EAGAIN: c_int = -11;

// ------------------------------------------------------------------------------------------------- the library

/// The loaded libraries. Load once and share ([`Ffmpeg::load`] returns an [`Arc`]).
pub struct Ffmpeg {
    fns: Fns,
    layout: Layout,
    folder: PathBuf,
    version: String,
}

// SAFETY: the struct holds only function pointers into libraries that are never unloaded, and plain data; the
// functions it calls are thread-safe for separate contexts (FFmpeg's documented model: one context per thread).
unsafe impl Send for Ffmpeg {}
unsafe impl Sync for Ffmpeg {}

impl std::fmt::Debug for Ffmpeg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ffmpeg {} from {}", self.version, self.folder.display())
    }
}

impl Ffmpeg {
    /// Loads the five libraries from `folder`, trying FFmpeg 7.1's file names, then 6.1's. The libraries stay loaded
    /// for the life of the process.
    pub fn load(folder: &Path) -> Result<Arc<Ffmpeg>, String> {
        let mut tried = Vec::new();
        for (majors, layout) in VERSIONS {
            let names = file_names(majors);
            if !folder.join(&names[0]).exists() {
                tried.push(names[0].clone());
                continue;
            }
            let mut handles = Vec::new();
            for n in &names {
                handles.push(os::open(&folder.join(n)).map_err(|e| format!("{n}: {e}"))?);
            }
            let libs = Libs { avutil: handles[0], swresample: handles[1], swscale: handles[2], avcodec: handles[3], avformat: handles[4] };
            let fns = Fns::resolve(&libs)?;
            // SAFETY: the version functions take no arguments and return a packed integer.
            let got = unsafe {
                [
                    (fns.avutil_version)() >> 16,
                    (fns.swresample_version)() >> 16,
                    (fns.swscale_version)() >> 16,
                    (fns.avcodec_version)() >> 16,
                    (fns.avformat_version)() >> 16,
                ]
            };
            if got != majors {
                return Err(format!("the libraries report major versions {got:?}, not the {majors:?} their names promise"));
            }
            let version = format!("avutil {} / avcodec {} / avformat {}", got[0], got[3], got[4]);
            return Ok(Arc::new(Ffmpeg { fns, layout, folder: folder.to_path_buf(), version }));
        }
        Err(format!("no FFmpeg 8.1, 7.1 or 6.1 shared libraries in {} (looked for {})", folder.display(), tried.join(", ")))
    }

    /// The versions found, for a report line.
    pub fn version(&self) -> &str {
        &self.version
    }
}

// ------------------------------------------------------------------------------------------------- a movie

/// One decoded piece of a movie.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// A picture: RGBA rows, top first, `width * height * 4` bytes; `time` in seconds from the start.
    Video { time: f64, width: u32, height: u32, rgba: Vec<u8> },
    /// Sound: interleaved stereo `f32` at the movie's output rate ([`Movie::open`]).
    Audio { samples: Vec<f32> },
}

/// An open movie. Not shared between threads: open and read it on one thread (it is `Send`, so it can be moved to
/// the thread that reads it).
pub struct Movie {
    lib: Arc<Ffmpeg>,
    fmt: P,
    video: P,
    audio: P,
    video_index: c_int,
    audio_index: c_int,
    time_base: f64,
    width: u32,
    height: u32,
    frame_rate: f64,
    packet: P,
    frame: P,
    sws: P,
    sws_for: (c_int, c_int, c_int),
    swr: P,
    out_rate: c_int,
    /// Video frames already decoded and not yet returned (a packet can give more than one frame).
    pending: std::collections::VecDeque<Frame>,
    drained: bool,
}

// SAFETY: every pointer is owned by this movie alone and used only through `&mut self`; FFmpeg contexts may move
// between threads when not used concurrently.
unsafe impl Send for Movie {}

impl std::fmt::Debug for Movie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Movie {}x{} at {} fps, audio {}", self.width, self.height, self.frame_rate, !self.audio.is_null())
    }
}

/// Reads a value of type `T` at `base + off`.
///
/// # Safety
/// `base + off` must point to a readable, properly aligned `T` inside a live FFmpeg struct.
unsafe fn at<T: Copy>(base: *const c_void, off: usize) -> T {
    // SAFETY: the caller's contract.
    unsafe { *(base.cast::<u8>().add(off).cast::<T>()) }
}

impl Movie {
    /// Opens `path` and its best video stream (and audio stream, if it has one), with sound converted to stereo at
    /// `out_rate` Hz.
    pub fn open(lib: &Arc<Ffmpeg>, path: &Path, out_rate: u32) -> Result<Movie, String> {
        let f = &lib.fns;
        let l = lib.layout;
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "a NUL in the path".to_string())?;
        let mut m = Movie {
            lib: lib.clone(),
            fmt: ptr::null_mut(),
            video: ptr::null_mut(),
            audio: ptr::null_mut(),
            video_index: -1,
            audio_index: -1,
            time_base: 0.0,
            width: 0,
            height: 0,
            frame_rate: 0.0,
            packet: ptr::null_mut(),
            frame: ptr::null_mut(),
            sws: ptr::null_mut(),
            sws_for: (0, 0, -1),
            swr: ptr::null_mut(),
            out_rate: out_rate as c_int,
            pending: Default::default(),
            drained: false,
        };
        // SAFETY: each call below follows FFmpeg's documented use; every pointer handed back is stored in `m`, whose
        // Drop frees it. Struct reads use the layout checked at load (version-matched offsets).
        unsafe {
            if (f.avformat_open_input)(&mut m.fmt, c.as_ptr(), ptr::null(), ptr::null_mut()) < 0 {
                m.fmt = ptr::null_mut();
                return Err(format!("FFmpeg could not open {}", path.display()));
            }
            if (f.avformat_find_stream_info)(m.fmt, ptr::null_mut()) < 0 {
                return Err("no stream information".into());
            }
            let nb: c_uint = at(m.fmt, l.fmt_nb_streams);
            let streams: *const P = at(m.fmt, l.fmt_streams);
            let mut vcodec: *const c_void = ptr::null();
            m.video_index = (f.av_find_best_stream)(m.fmt, AVMEDIA_TYPE_VIDEO, -1, -1, &mut vcodec, 0);
            if m.video_index < 0 || m.video_index as c_uint >= nb || vcodec.is_null() {
                return Err("no video stream FFmpeg can decode".into());
            }
            let st = *streams.add(m.video_index as usize);
            let par: *const c_void = at(st, l.st_codecpar);
            let (num, den): (c_int, c_int) = (at(st, l.st_time_base), at(st, l.st_time_base + 4));
            m.time_base = if den != 0 { f64::from(num) / f64::from(den) } else { 0.0 };
            let (fnum, fden): (c_int, c_int) = (at(st, l.st_avg_frame_rate), at(st, l.st_avg_frame_rate + 4));
            m.frame_rate = if fden != 0 { f64::from(fnum) / f64::from(fden) } else { 0.0 };
            m.width = at::<c_int>(par, l.par_width).max(0) as u32;
            m.height = at::<c_int>(par, l.par_height).max(0) as u32;
            m.video = open_codec(f, par, vcodec)?;

            let mut acodec: *const c_void = ptr::null();
            let ai = (f.av_find_best_stream)(m.fmt, AVMEDIA_TYPE_AUDIO, -1, m.video_index, &mut acodec, 0);
            if ai >= 0 && (ai as c_uint) < nb && !acodec.is_null() {
                let ast = *streams.add(ai as usize);
                let apar: *const c_void = at(ast, l.st_codecpar);
                if let Ok(ctx) = open_codec(f, apar, acodec) {
                    m.audio = ctx;
                    m.audio_index = ai;
                }
            }
            m.packet = (f.av_packet_alloc)();
            m.frame = (f.av_frame_alloc)();
            if m.packet.is_null() || m.frame.is_null() {
                return Err("out of memory".into());
            }
        }
        Ok(m)
    }

    /// The picture size the stream declares.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The stream's average frame rate (0 when it declares none).
    pub fn frame_rate(&self) -> f64 {
        self.frame_rate
    }

    /// Whether the movie has a sound stream FFmpeg can decode.
    pub fn has_audio(&self) -> bool {
        !self.audio.is_null()
    }

    /// The next decoded piece, in file order, or `None` at the end. An error ends the movie.
    pub fn next(&mut self) -> Result<Option<Frame>, String> {
        loop {
            if let Some(fr) = self.pending.pop_front() {
                return Ok(Some(fr));
            }
            if self.drained {
                return Ok(None);
            }
            self.read_one()?;
        }
    }

    /// Reads one packet and decodes it into [`Movie::pending`]; at the end of the file, flushes both decoders.
    fn read_one(&mut self) -> Result<(), String> {
        let lib = self.lib.clone();
        let f = &lib.fns;
        // SAFETY: `fmt` and `packet` are live; the packet is unreferenced after use.
        let r = unsafe { (f.av_read_frame)(self.fmt, self.packet) };
        if r < 0 {
            // The end (or a read error, treated as the end): flush both decoders with a null packet.
            for (ctx, video) in [(self.video, true), (self.audio, false)] {
                if !ctx.is_null() {
                    // SAFETY: a null packet asks the live decoder to flush.
                    unsafe { (f.avcodec_send_packet)(ctx, ptr::null()) };
                    self.receive(ctx, video)?;
                }
            }
            self.drained = true;
            return Ok(());
        }
        // SAFETY: the packet was just filled by av_read_frame.
        let index: c_int = unsafe { at(self.packet, lib.layout.pkt_stream_index) };
        let target = if index == self.video_index {
            Some((self.video, true))
        } else if index == self.audio_index && !self.audio.is_null() {
            Some((self.audio, false))
        } else {
            None
        };
        if let Some((ctx, video)) = target {
            // SAFETY: a live decoder and a filled packet. EAGAIN cannot happen here: every frame is received after
            // each packet.
            let s = unsafe { (f.avcodec_send_packet)(ctx, self.packet) };
            // SAFETY: the packet's data is no longer needed.
            unsafe { (f.av_packet_unref)(self.packet) };
            if s < 0 && s != AVERROR_EAGAIN {
                // A damaged packet: skip it, as players do.
                return Ok(());
            }
            self.receive(ctx, video)?;
        } else {
            // SAFETY: as above.
            unsafe { (f.av_packet_unref)(self.packet) };
        }
        Ok(())
    }

    /// Takes every frame the decoder `ctx` has ready.
    fn receive(&mut self, ctx: P, video: bool) -> Result<(), String> {
        loop {
            let f = &self.lib.fns;
            // SAFETY: a live decoder and frame.
            let r = unsafe { (f.avcodec_receive_frame)(ctx, self.frame) };
            if r == AVERROR_EAGAIN || r == AVERROR_EOF {
                return Ok(());
            }
            if r < 0 {
                return Err(format!("decoding failed ({r})"));
            }
            let out = if video { self.convert_video() } else { self.convert_audio() };
            // SAFETY: the frame's buffers are released; the frame itself is reused.
            unsafe { (self.lib.fns.av_frame_unref)(self.frame) };
            if let Some(o) = out? {
                self.pending.push_back(o);
            }
        }
    }

    fn convert_video(&mut self) -> Result<Option<Frame>, String> {
        let f = &self.lib.fns;
        let l = self.lib.layout;
        // SAFETY: `frame` holds a decoded picture: its fields are read at the version's offsets; `sws` is created for
        // its exact size and format, and writes `w * h * 4` bytes into `out`, which is that long.
        unsafe {
            let w: c_int = at(self.frame, l.fr_width);
            let h: c_int = at(self.frame, l.fr_height);
            let fmt: c_int = at(self.frame, l.fr_format);
            if w <= 0 || h <= 0 {
                return Ok(None);
            }
            if self.sws.is_null() || self.sws_for != (w, h, fmt) {
                if !self.sws.is_null() {
                    (f.sws_freeContext)(self.sws);
                }
                self.sws = (f.sws_getContext)(w, h, fmt, w, h, AV_PIX_FMT_RGBA, SWS_BILINEAR, ptr::null_mut(), ptr::null_mut(), ptr::null());
                if self.sws.is_null() {
                    return Err(format!("no conversion from pixel format {fmt}"));
                }
                self.sws_for = (w, h, fmt);
            }
            let mut out = vec![0u8; w as usize * h as usize * 4];
            let dst: [*mut u8; 4] = [out.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
            let stride: [c_int; 4] = [w * 4, 0, 0, 0];
            let src = self.frame.cast::<u8>().add(l.fr_data).cast::<*const u8>();
            let src_stride = self.frame.cast::<u8>().add(l.fr_linesize).cast::<c_int>();
            (f.sws_scale)(self.sws, src, src_stride, 0, h, dst.as_ptr(), stride.as_ptr());
            let ts: i64 = at(self.frame, l.fr_best_effort_timestamp);
            let time = if ts == i64::MIN { 0.0 } else { ts as f64 * self.time_base };
            Ok(Some(Frame::Video { time, width: w as u32, height: h as u32, rgba: out }))
        }
    }

    fn convert_audio(&mut self) -> Result<Option<Frame>, String> {
        let f = &self.lib.fns;
        let l = self.lib.layout;
        // SAFETY: `frame` holds decoded sound: its fields are read at the version's offsets. The resampler is made
        // once from the first frame's own layout, format and rate (FFmpeg copies the layout); `out` has room for the
        // count passed as the output capacity, two channels of f32.
        unsafe {
            let n: c_int = at(self.frame, l.fr_nb_samples);
            let in_rate: c_int = at(self.frame, l.fr_sample_rate);
            if n <= 0 || in_rate <= 0 {
                return Ok(None);
            }
            if self.swr.is_null() {
                let mut layout = [0u8; CHANNEL_LAYOUT_BYTES];
                (f.av_channel_layout_default)(layout.as_mut_ptr().cast(), 2);
                let in_fmt: c_int = at(self.frame, l.fr_format);
                let in_layout = self.frame.cast::<u8>().add(l.fr_ch_layout).cast::<c_void>();
                let r = (f.swr_alloc_set_opts2)(
                    &mut self.swr,
                    layout.as_ptr().cast(),
                    AV_SAMPLE_FMT_FLT,
                    self.out_rate,
                    in_layout,
                    in_fmt,
                    in_rate,
                    0,
                    ptr::null_mut(),
                );
                (f.av_channel_layout_uninit)(layout.as_mut_ptr().cast());
                if r < 0 || self.swr.is_null() || (f.swr_init)(self.swr) < 0 {
                    return Err("no sound conversion".into());
                }
            }
            let cap = (i64::from(n) * i64::from(self.out_rate) / i64::from(in_rate) + 256) as c_int;
            let mut out = vec![0f32; cap as usize * 2];
            let dst: [*mut u8; 1] = [out.as_mut_ptr().cast()];
            let src = self.frame.cast::<u8>().add(l.fr_data).cast::<*const u8>();
            let got = (f.swr_convert)(self.swr, dst.as_ptr(), cap, src, n);
            if got < 0 {
                return Err("sound conversion failed".into());
            }
            out.truncate(got as usize * 2);
            Ok(Some(Frame::Audio { samples: out }))
        }
    }
}

/// Allocates and opens a decoder for `par` with `codec`.
///
/// # Safety
/// `par` must be a live `AVCodecParameters` and `codec` the decoder FFmpeg found for it.
unsafe fn open_codec(f: &Fns, par: *const c_void, codec: *const c_void) -> Result<P, String> {
    // SAFETY: the caller's contract; the context is freed on failure.
    unsafe {
        let mut ctx = (f.avcodec_alloc_context3)(codec);
        if ctx.is_null() {
            return Err("out of memory".into());
        }
        if (f.avcodec_parameters_to_context)(ctx, par) < 0 || (f.avcodec_open2)(ctx, codec, ptr::null_mut()) < 0 {
            (f.avcodec_free_context)(&mut ctx);
            return Err("the decoder would not open".into());
        }
        Ok(ctx)
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        let f = &self.lib.fns;
        // SAFETY: each pointer is owned by this movie, freed once with its matching function (each tolerates null).
        unsafe {
            if !self.sws.is_null() {
                (f.sws_freeContext)(self.sws);
            }
            (f.swr_free)(&mut self.swr);
            (f.av_frame_free)(&mut self.frame);
            (f.av_packet_free)(&mut self.packet);
            (f.avcodec_free_context)(&mut self.video);
            (f.avcodec_free_context)(&mut self.audio);
            if !self.fmt.is_null() {
                (f.avformat_close_input)(&mut self.fmt);
            }
        }
    }
}

#[cfg(test)]
mod tests;
