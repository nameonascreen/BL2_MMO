//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-14-08; THIRD_PARTY.md "Steamworks redistributable"):
//! Steam, through the player's own copy of Valve's Steamworks redistributable, loaded at run time.
//!
//! **Why this crate exists.** The original game talks to Steam through `OnlineSubsystemSteamworks` and Valve's
//! `steam_api.dll` (32-bit; the host is 64-bit, so it needs `steam_api64.dll` from the Steamworks SDK). The
//! workspace forbids `unsafe` code; calling a C library loaded at run time cannot be done without it, so this crate
//! allows it (as `ow-ffmpeg` does) and keeps every `unsafe` block here, each with a SAFETY note. What it offers is
//! safe: [`Steam::load`] and the methods of [`Steam`].
//!
//! **What is called.** Only the SDK's flat C interface (`steam_api_flat.h`, SDK as shipped in `steamworks-sys`
//! 0.12.0; read, not copied): `SteamAPI_InitFlat`, `SteamAPI_RunCallbacks`, `SteamAPI_Shutdown`, the versioned
//! interface accessors (`SteamAPI_SteamUser_v023`, `SteamAPI_SteamFriends_v018`, `SteamAPI_SteamUtils_v010`,
//! `SteamAPI_SteamApps_v008`) and the methods declared below. A DLL without one of them is refused whole.
//!
//! **The app.** Borderlands 2 is Steam app 49520. The host is not the game's own executable in its Steam folder, so
//! it does not ask Steam to relaunch it (`SteamAPI_RestartAppIfNecessary` would start the original game instead);
//! it sets the documented `SteamAppId` / `SteamGameId` environment variables before initialising, as a game run
//! outside its Steam folder does. Steam then shows the player as playing Borderlands 2, as the original does. Steam
//! must be running and the player must own the game ([`Steam::owns_app`]).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};

/// Borderlands 2's Steam app id.
pub const BL2_APP_ID: u32 = 49520;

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
    const ALTERED_SEARCH_PATH: u32 = 0x0000_0008;
    pub const LIBRARY: &str = "steam_api64.dll";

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
    pub const LIBRARY: &str = "libsteam_api.so";

    pub fn open(path: &Path) -> Result<*mut c_void, String> {
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| "a NUL in the path".to_string())?;
        // SAFETY: `c` is a NUL-terminated path that outlives the call.
        let h = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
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

type P = *mut c_void;

macro_rules! functions {
    ($( $name:ident : fn($($arg:ty),*) $(-> $ret:ty)? ; )*) => {
        #[allow(non_snake_case)]
        struct Fns { $( $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?, )* }

        impl Fns {
            fn resolve(lib: P) -> Result<Fns, String> {
                Ok(Fns { $( $name: {
                    let s = os::symbol(lib, stringify!($name));
                    if s.is_null() {
                        return Err(format!("the Steam library has no function {}", stringify!($name)));
                    }
                    // SAFETY: the symbol is the named flat-API function, whose C signature (`steam_api_flat.h`,
                    // module notes) is the one declared here; the flat API uses the C calling convention.
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(s) }
                }, )* })
            }
        }
    };
}

functions! {
    SteamAPI_InitFlat: fn(*mut c_char) -> c_int;
    SteamAPI_RunCallbacks: fn();
    SteamAPI_Shutdown: fn();
    SteamAPI_SteamUser_v023: fn() -> P;
    SteamAPI_SteamFriends_v018: fn() -> P;
    SteamAPI_SteamUtils_v010: fn() -> P;
    SteamAPI_SteamApps_v008: fn() -> P;
    SteamAPI_SteamUserStats_v013: fn() -> P;
    SteamAPI_ISteamUser_BLoggedOn: fn(P) -> bool;
    SteamAPI_ISteamUser_GetSteamID: fn(P) -> u64;
    SteamAPI_ISteamUser_BIsBehindNAT: fn(P) -> bool;
    SteamAPI_ISteamFriends_GetPersonaName: fn(P) -> *const c_char;
    SteamAPI_ISteamFriends_GetPersonaState: fn(P) -> c_int;
    SteamAPI_ISteamFriends_GetFriendCount: fn(P, c_int) -> c_int;
    SteamAPI_ISteamFriends_GetFriendByIndex: fn(P, c_int, c_int) -> u64;
    SteamAPI_ISteamFriends_GetFriendPersonaName: fn(P, u64) -> *const c_char;
    SteamAPI_ISteamFriends_GetFriendPersonaState: fn(P, u64) -> c_int;
    SteamAPI_ISteamFriends_GetFriendGamePlayed: fn(P, u64, *mut FriendGameInfo) -> bool;
    SteamAPI_ISteamFriends_ActivateGameOverlay: fn(P, *const c_char);
    SteamAPI_ISteamFriends_ActivateGameOverlayToUser: fn(P, *const c_char, u64);
    SteamAPI_ISteamFriends_ActivateGameOverlayToStore: fn(P, u32, c_int);
    SteamAPI_ISteamFriends_SetRichPresence: fn(P, *const c_char, *const c_char) -> bool;
    SteamAPI_ISteamFriends_GetFriendRichPresence: fn(P, u64, *const c_char) -> *const c_char;
    SteamAPI_ISteamUtils_GetAppID: fn(P) -> u32;
    SteamAPI_ISteamUtils_GetIPCountry: fn(P) -> *const c_char;
    SteamAPI_ISteamFriends_GetFriendRelationship: fn(P, u64) -> c_int;
    SteamAPI_ISteamFriends_ActivateGameOverlayToWebPage: fn(P, *const c_char, c_int);
    SteamAPI_ISteamApps_BIsSubscribedApp: fn(P, u32) -> bool;
    SteamAPI_ISteamUserStats_GetNumAchievements: fn(P) -> u32;
    SteamAPI_ISteamUserStats_GetAchievementName: fn(P, u32) -> *const c_char;
    SteamAPI_ISteamUserStats_GetAchievement: fn(P, *const c_char, *mut bool) -> bool;
    SteamAPI_ISteamUserStats_SetAchievement: fn(P, *const c_char) -> bool;
    SteamAPI_ISteamUserStats_StoreStats: fn(P) -> bool;
    SteamAPI_ISteamUserStats_GetAchievementDisplayAttribute: fn(P, *const c_char, *const c_char) -> *const c_char;
    SteamAPI_ISteamUserStats_IndicateAchievementProgress: fn(P, *const c_char, u32, u32) -> bool;
}

/// `FriendGameInfo_t` (`isteamfriends.h`, packed as the SDK packs its callback structs on Windows: 8; the fields are
/// naturally aligned at 8 here, so the layout is the same): the game id (its low 24 bits the app id), IP, ports, lobby.
#[repr(C)]
#[derive(Default)]
struct FriendGameInfo {
    game_id: u64,
    game_ip: u32,
    game_port: u16,
    query_port: u16,
    lobby: u64,
}

/// `k_EFriendFlagImmediate`: a regular friend.
const FRIEND_FLAG_IMMEDIATE: c_int = 0x04;

/// One Steam friend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Friend {
    pub id: u64,
    pub name: String,
    /// `EPersonaState`: 0 offline, 1 online, 2 busy, 3 away, 4 snooze, 5 looking to trade, 6 looking to play,
    /// 7 invisible.
    pub state: i32,
    /// The Steam app the friend is in, if any.
    pub playing: Option<u32>,
    /// The lobby the friend is in for that game, if any.
    pub lobby: Option<u64>,
}

/// An initialised Steam client interface (one per process).
pub struct Steam {
    f: Fns,
    user: P,
    friends: P,
    utils: P,
    apps: P,
    stats: P,
    from: PathBuf,
}

// SAFETY: the Steam interfaces are process-wide; the flat API may be called from any thread (Steamworks docs), and
// the host calls it from its main thread only. The pointers are never freed while the process runs.
unsafe impl Send for Steam {}
unsafe impl Sync for Steam {}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: a non-null pointer the flat API returned, to a NUL-terminated UTF-8 string it owns and keeps valid until
    // the next call; it is copied at once.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

impl Steam {
    /// Loads the Steam library from `folder` (`steam_api64.dll` on Windows, `libsteam_api.so` elsewhere), sets the app
    /// id (module notes) and initialises Steam. Fails when the library is missing, Steam is not running or the player
    /// is not signed in.
    pub fn load(folder: &Path, app_id: u32) -> Result<Steam, String> {
        let path = folder.join(os::LIBRARY);
        if !path.is_file() {
            return Err(format!("no {} in {}", os::LIBRARY, folder.display()));
        }
        let lib = os::open(&path)?;
        let f = Fns::resolve(lib)?;
        let id = app_id.to_string();
        // SAFETY: the host sets these before any other thread reads the environment (at start-up, from the main
        // thread); Steam reads them during `SteamAPI_InitFlat` below.
        unsafe {
            std::env::set_var("SteamAppId", &id);
            std::env::set_var("SteamGameId", &id);
        }
        let mut err = vec![0 as c_char; 1024];
        // SAFETY: `err` is the 1024-byte `SteamErrMsg` buffer the function may write a NUL-terminated message into.
        let r = unsafe { (f.SteamAPI_InitFlat)(err.as_mut_ptr()) };
        if r != 0 {
            let msg = text(err.as_ptr());
            return Err(format!("SteamAPI_InitFlat returned {r}: {msg}"));
        }
        // SAFETY: Steam is initialised; each accessor returns the process-wide interface or null.
        let (user, friends, utils, apps, stats) = unsafe {
            (
                (f.SteamAPI_SteamUser_v023)(),
                (f.SteamAPI_SteamFriends_v018)(),
                (f.SteamAPI_SteamUtils_v010)(),
                (f.SteamAPI_SteamApps_v008)(),
                (f.SteamAPI_SteamUserStats_v013)(),
            )
        };
        if user.is_null() || friends.is_null() || utils.is_null() || apps.is_null() || stats.is_null() {
            // SAFETY: Steam was initialised above.
            unsafe { (f.SteamAPI_Shutdown)() };
            return Err("a Steam interface accessor returned null".into());
        }
        Ok(Steam { f, user, friends, utils, apps, stats, from: path })
    }

    /// The library file loaded.
    pub fn library(&self) -> &Path {
        &self.from
    }

    /// Dispatches Steam's queued callbacks (call once a frame).
    pub fn run_callbacks(&self) {
        // SAFETY: Steam is initialised for the life of `self`.
        unsafe { (self.f.SteamAPI_RunCallbacks)() }
    }

    /// Whether the player is signed in to Steam's servers.
    pub fn logged_on(&self) -> bool {
        // SAFETY: `self.user` is the live ISteamUser.
        unsafe { (self.f.SteamAPI_ISteamUser_BLoggedOn)(self.user) }
    }

    /// The player's 64-bit Steam id.
    /// `ISteamUser::BIsBehindNAT`: whether Steam sees the user behind a NAT.
    pub fn behind_nat(&self) -> bool {
        // SAFETY: `user` is the interface `SteamAPI_SteamUser_v023` returned, valid for the process.
        unsafe { (self.f.SteamAPI_ISteamUser_BIsBehindNAT)(self.user) }
    }

    pub fn steam_id(&self) -> u64 {
        // SAFETY: `self.user` is the live ISteamUser.
        unsafe { (self.f.SteamAPI_ISteamUser_GetSteamID)(self.user) }
    }

    /// The player's persona (display) name.
    pub fn persona_name(&self) -> String {
        // SAFETY: `self.friends` is the live ISteamFriends.
        text(unsafe { (self.f.SteamAPI_ISteamFriends_GetPersonaName)(self.friends) })
    }

    /// The player's own `EPersonaState`.
    pub fn persona_state(&self) -> i32 {
        // SAFETY: `self.friends` is the live ISteamFriends.
        unsafe { (self.f.SteamAPI_ISteamFriends_GetPersonaState)(self.friends) }
    }

    /// The app id Steam runs this process as.
    pub fn app_id(&self) -> u32 {
        // SAFETY: `self.utils` is the live ISteamUtils.
        unsafe { (self.f.SteamAPI_ISteamUtils_GetAppID)(self.utils) }
    }

    /// Whether the player owns `app`.
    pub fn owns_app(&self, app: u32) -> bool {
        // SAFETY: `self.apps` is the live ISteamApps.
        unsafe { (self.f.SteamAPI_ISteamApps_BIsSubscribedApp)(self.apps, app) }
    }

    /// The player's regular friends.
    pub fn friends(&self) -> Vec<Friend> {
        // SAFETY: `self.friends` is the live ISteamFriends.
        let n = unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendCount)(self.friends, FRIEND_FLAG_IMMEDIATE) };
        (0..n.max(0))
            .map(|i| {
                // SAFETY: `i` is below the count Steam just gave; the id it returns is then passed back.
                let id = unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendByIndex)(self.friends, i, FRIEND_FLAG_IMMEDIATE) };
                // SAFETY: as above.
                let name = text(unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendPersonaName)(self.friends, id) });
                // SAFETY: as above.
                let state = unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendPersonaState)(self.friends, id) };
                let mut info = FriendGameInfo::default();
                // SAFETY: `info` is a writable FriendGameInfo_t-shaped struct that outlives the call.
                let playing = unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendGamePlayed)(self.friends, id, &mut info) };
                let app = playing.then_some((info.game_id & 0x00ff_ffff) as u32);
                let lobby = (playing && info.lobby != 0).then_some(info.lobby);
                Friend { id, name, state, playing: app, lobby }
            })
            .collect()
    }

    /// A friend's rich presence value for `key` (`ISteamFriends::GetFriendRichPresence`; empty when unset).
    pub fn friend_rich_presence(&self, id: u64, key: &str) -> String {
        let Ok(k) = std::ffi::CString::new(key) else { return String::new() };
        // SAFETY: `self.friends` is the live ISteamFriends and `k` a NUL-terminated string that outlives the call;
        // the returned text is copied at once.
        text(unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendRichPresence)(self.friends, id, k.as_ptr()) })
    }

    /// Opens the Steam overlay at `dialog` for the user `id` (`"steamid"`, `"chat"`, ...).
    pub fn open_overlay_to_user(&self, dialog: &str, id: u64) {
        let Ok(d) = std::ffi::CString::new(dialog) else { return };
        // SAFETY: `self.friends` is the live ISteamFriends; `d` outlives the call.
        unsafe { (self.f.SteamAPI_ISteamFriends_ActivateGameOverlayToUser)(self.friends, d.as_ptr(), id) }
    }

    /// Opens the Steam overlay at the store page of `app` (flag 0: no "add to cart").
    pub fn open_overlay_to_store(&self, app: u32) {
        // SAFETY: `self.friends` is the live ISteamFriends.
        unsafe { (self.f.SteamAPI_ISteamFriends_ActivateGameOverlayToStore)(self.friends, app, 0) }
    }

    /// Opens the Steam overlay at `dialog` (`"Friends"`, `"Community"`, `"Players"`, `"Settings"`,
    /// `"OfficialGameGroup"`, `"Stats"`, `"Achievements"`).
    pub fn open_overlay(&self, dialog: &str) {
        let Ok(c) = CString::new(dialog) else { return };
        // SAFETY: `c` is NUL-terminated and outlives the call.
        unsafe { (self.f.SteamAPI_ISteamFriends_ActivateGameOverlay)(self.friends, c.as_ptr()) }
    }

    /// Sets a rich presence key for the player.
    pub fn set_rich_presence(&self, key: &str, value: &str) -> bool {
        let (Ok(k), Ok(v)) = (CString::new(key), CString::new(value)) else { return false };
        // SAFETY: both are NUL-terminated and outlive the call.
        unsafe { (self.f.SteamAPI_ISteamFriends_SetRichPresence)(self.friends, k.as_ptr(), v.as_ptr()) }
    }
}

impl Steam {
    /// The game's achievements' API names (`ISteamUserStats::GetNumAchievements` / `GetAchievementName`; Steam fetches
    /// the player's stats itself at start-up in this SDK, so the list can be empty for a moment).
    pub fn achievement_names(&self) -> Vec<String> {
        // SAFETY: `self.stats` is the live ISteamUserStats.
        let n = unsafe { (self.f.SteamAPI_ISteamUserStats_GetNumAchievements)(self.stats) };
        // SAFETY: `i` is below the count Steam just gave; the name is copied at once.
        (0..n).map(|i| text(unsafe { (self.f.SteamAPI_ISteamUserStats_GetAchievementName)(self.stats, i) })).collect()
    }

    /// `ISteamUserStats::GetAchievement`: `Some(unlocked)`, or `None` when Steam has no such achievement or the
    /// player's stats have not arrived.
    pub fn achievement(&self, name: &str) -> Option<bool> {
        let c = CString::new(name).ok()?;
        let mut achieved = false;
        // SAFETY: `c` is NUL-terminated and `achieved` writable; both outlive the call.
        let ok = unsafe { (self.f.SteamAPI_ISteamUserStats_GetAchievement)(self.stats, c.as_ptr(), &mut achieved) };
        ok.then_some(achieved)
    }

    /// `ISteamUserStats::SetAchievement` (held locally until [`Steam::store_stats`]).
    pub fn set_achievement(&self, name: &str) -> bool {
        let Ok(c) = CString::new(name) else { return false };
        // SAFETY: `c` is NUL-terminated and outlives the call.
        unsafe { (self.f.SteamAPI_ISteamUserStats_SetAchievement)(self.stats, c.as_ptr()) }
    }

    /// `ISteamUserStats::GetAchievementDisplayAttribute`: `key` is `"name"`, `"desc"` or `"hidden"`; empty when Steam
    /// has no such achievement.
    pub fn achievement_display(&self, name: &str, key: &str) -> String {
        let (Ok(n), Ok(k)) = (CString::new(name), CString::new(key)) else { return String::new() };
        // SAFETY: both are NUL-terminated and outlive the call; the text is copied at once.
        text(unsafe { (self.f.SteamAPI_ISteamUserStats_GetAchievementDisplayAttribute)(self.stats, n.as_ptr(), k.as_ptr()) })
    }

    /// `ISteamUserStats::IndicateAchievementProgress`: Steam's progress pop-up (`current` of `max`).
    pub fn indicate_achievement_progress(&self, name: &str, current: u32, max: u32) -> bool {
        let Ok(n) = CString::new(name) else { return false };
        // SAFETY: `n` is NUL-terminated and outlives the call.
        unsafe { (self.f.SteamAPI_ISteamUserStats_IndicateAchievementProgress)(self.stats, n.as_ptr(), current, max) }
    }

    /// `ISteamUtils::GetIPCountry`: the two-letter country code of the player's IP address.
    pub fn ip_country(&self) -> String {
        // SAFETY: `self.utils` is the live ISteamUtils; the text is copied at once.
        text(unsafe { (self.f.SteamAPI_ISteamUtils_GetIPCountry)(self.utils) })
    }

    /// `ISteamFriends::GetFriendRelationship` (`EFriendRelationship`: 3 is a friend).
    pub fn friend_relationship(&self, id: u64) -> i32 {
        // SAFETY: `self.friends` is the live ISteamFriends.
        unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendRelationship)(self.friends, id) }
    }

    /// The persona name Steam knows for `id` (`ISteamFriends::GetFriendPersonaName`).
    pub fn persona_name_of(&self, id: u64) -> String {
        // SAFETY: `self.friends` is the live ISteamFriends; the text is copied at once.
        text(unsafe { (self.f.SteamAPI_ISteamFriends_GetFriendPersonaName)(self.friends, id) })
    }

    /// Opens the Steam overlay's web browser at `url` (mode 0: the default).
    pub fn open_overlay_web_page(&self, url: &str) {
        let Ok(u) = CString::new(url) else { return };
        // SAFETY: `u` is NUL-terminated and outlives the call.
        unsafe { (self.f.SteamAPI_ISteamFriends_ActivateGameOverlayToWebPage)(self.friends, u.as_ptr(), 0) }
    }

    /// `ISteamUserStats::StoreStats`: sends the changed stats and achievements to Steam (true when the send started).
    pub fn store_stats(&self) -> bool {
        // SAFETY: `self.stats` is the live ISteamUserStats.
        unsafe { (self.f.SteamAPI_ISteamUserStats_StoreStats)(self.stats) }
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        // SAFETY: Steam was initialised by `load` and is shut down once, here.
        unsafe { (self.f.SteamAPI_Shutdown)() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_the_library_is_refused_before_loading() {
        let e = Steam::load(Path::new("/nonexistent-ow-steam-test"), BL2_APP_ID).err().expect("refused");
        assert!(e.contains(os::LIBRARY), "{e}");
    }

    #[test]
    fn friend_game_info_has_the_sdk_layout() {
        assert_eq!(std::mem::size_of::<FriendGameInfo>(), 24);
    }
}
