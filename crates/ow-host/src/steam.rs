//! BL2_MMO fork (decision 2026-12-14-08): the process's Steam client, loaded once at start-up through `ow-steam`
//! (the player's own `steam_api64.dll`, next to the executable or in `OW_STEAM_DIR`), as Borderlands 2 (app 49520).
//! The original game initialises Steam before its engine and its online subsystem
//! (`OnlineSubsystemSteamworks`, see `crate::world::steam_online`) reads the player's sign-in, name and friends from
//! it.
//!
//! **Without Steam** (no library, Steam not running, not signed in) the host plays offline, as the original does
//! when its subsystem fails to initialise: the engine's online subsystem slot stays empty.
//!
//! **The stand-in.** `OW_STEAM_STAND_IN=<name>` makes a signed-in stand-in with that persona name and no friends,
//! in place of Steam, for runs where no Steam client exists (the cloud test machine). It is a test aid: it is never
//! used unless that variable is set, and every line the host prints about it says "stand-in".

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The Steam client the host plays with.
pub enum Client {
    Real(ow_steam::Steam),
    /// A test aid (module notes).
    StandIn { name: String },
}

/// The stand-in's Steam id: an invented individual-account id (universe 1, type 1), never a real account's.
pub const STAND_IN_ID: u64 = 0x0110_0001_0000_0001;

impl Client {
    pub fn logged_on(&self) -> bool {
        match self {
            Client::Real(s) => s.logged_on(),
            Client::StandIn { .. } => true,
        }
    }
    pub fn persona_name(&self) -> String {
        match self {
            Client::Real(s) => s.persona_name(),
            Client::StandIn { name } => name.clone(),
        }
    }
    /// Whether Steam sees the user behind a NAT (the stand-in: no).
    pub fn behind_nat(&self) -> bool {
        match self {
            Client::Real(s) => s.behind_nat(),
            Client::StandIn { .. } => false,
        }
    }
    pub fn steam_id(&self) -> u64 {
        match self {
            Client::Real(s) => s.steam_id(),
            Client::StandIn { .. } => STAND_IN_ID,
        }
    }
    pub fn friends(&self) -> Vec<ow_steam::Friend> {
        match self {
            Client::Real(s) => s.friends(),
            Client::StandIn { .. } => Vec::new(),
        }
    }
    pub fn run_callbacks(&self) {
        if let Client::Real(s) = self {
            s.run_callbacks();
        }
    }
    pub fn open_overlay(&self, dialog: &str) {
        if let Client::Real(s) = self {
            s.open_overlay(dialog);
        }
    }
    /// `ISteamFriends::SetRichPresence` (the stand-in keeps nothing).
    pub fn set_rich_presence(&self, key: &str, value: &str) {
        if let Client::Real(s) = self {
            let _ = s.set_rich_presence(key, value);
        }
    }
    /// A friend's rich presence value (the stand-in has no friends).
    pub fn friend_rich_presence(&self, id: u64, key: &str) -> String {
        match self {
            Client::Real(s) => s.friend_rich_presence(id, key),
            Client::StandIn { .. } => String::new(),
        }
    }
    pub fn open_overlay_to_user(&self, dialog: &str, id: u64) {
        if let Client::Real(s) = self {
            s.open_overlay_to_user(dialog, id);
        }
    }
    pub fn open_overlay_to_store(&self, app: u32) {
        if let Client::Real(s) = self {
            s.open_overlay_to_store(app);
        }
    }
    /// Whether achievement `name` is unlocked (`None`: Steam has no such achievement, or the stats have not arrived).
    /// The stand-in keeps its unlocks for the process only.
    pub fn achievement(&self, name: &str) -> Option<bool> {
        match self {
            Client::Real(s) => s.achievement(name),
            Client::StandIn { .. } => Some(stand_in_unlocks().lock().is_ok_and(|u| u.iter().any(|n| n == name))),
        }
    }
    /// Sets achievement `name` and sends it to Steam: (set, store started).
    pub fn unlock_achievement(&self, name: &str) -> (bool, bool) {
        match self {
            Client::Real(s) => {
                let set = s.set_achievement(name);
                (set, set && s.store_stats())
            }
            Client::StandIn { .. } => {
                if let Ok(mut u) = stand_in_unlocks().lock() {
                    u.push(name.to_string());
                }
                (true, true)
            }
        }
    }
    /// The game's achievements' API names (the stand-in: none).
    pub fn achievement_names(&self) -> Vec<String> {
        match self {
            Client::Real(s) => s.achievement_names(),
            Client::StandIn { .. } => Vec::new(),
        }
    }
    /// An achievement's display attribute (`"name"`, `"desc"`, `"hidden"`; the stand-in: empty).
    pub fn achievement_display(&self, name: &str, key: &str) -> String {
        match self {
            Client::Real(s) => s.achievement_display(name, key),
            Client::StandIn { .. } => String::new(),
        }
    }
    /// Steam's achievement progress pop-up (the stand-in shows nothing).
    pub fn indicate_achievement_progress(&self, name: &str, current: u32, max: u32) -> bool {
        match self {
            Client::Real(s) => s.indicate_achievement_progress(name, current, max),
            Client::StandIn { .. } => false,
        }
    }
    /// The player's own Steam overlay page `dialog` (`"achievements"`, ...).
    pub fn open_own_overlay(&self, dialog: &str) {
        if let Client::Real(s) = self {
            s.open_overlay_to_user(dialog, s.steam_id());
        }
    }
    /// The player's IP country code (the stand-in: empty).
    pub fn ip_country(&self) -> String {
        match self {
            Client::Real(s) => s.ip_country(),
            Client::StandIn { .. } => String::new(),
        }
    }
    /// Whether `id` is the player's Steam friend (`EFriendRelationship` 3; the stand-in has none).
    pub fn is_friend(&self, id: u64) -> bool {
        match self {
            Client::Real(s) => s.friend_relationship(id) == 3,
            Client::StandIn { .. } => false,
        }
    }
    /// The persona name Steam knows for `id` (the stand-in: its own name for its own id, else empty).
    pub fn persona_name_of(&self, id: u64) -> String {
        match self {
            Client::Real(s) => s.persona_name_of(id),
            Client::StandIn { name } => if id == STAND_IN_ID { name.clone() } else { String::new() },
        }
    }
    /// Opens the overlay's web browser at `url`.
    pub fn open_overlay_web_page(&self, url: &str) {
        if let Client::Real(s) = self {
            s.open_overlay_web_page(url);
        }
    }
    pub fn is_stand_in(&self) -> bool {
        matches!(self, Client::StandIn { .. })
    }
    /// One line for the run report.
    pub fn line(&self) -> String {
        match self {
            Client::Real(s) => {
                let names = s.achievement_names();
                format!(
                    "steam: {} (app {}), signed in {}, persona \"{}\", {} friends, {} achievements known yet{}",
                    s.library().display(),
                    s.app_id(),
                    s.logged_on(),
                    s.persona_name(),
                    s.friends().len(),
                    names.len(),
                    names.first().map(|n| format!(" (the first: {n})")).unwrap_or_default()
                )
            }
            Client::StandIn { name } => format!("steam: stand-in (OW_STEAM_STAND_IN), persona \"{name}\", signed in, no friends"),
        }
    }
}

/// The stand-in's unlocked achievements (this process only).
fn stand_in_unlocks() -> &'static std::sync::Mutex<Vec<String>> {
    static UNLOCKS: OnceLock<std::sync::Mutex<Vec<String>>> = OnceLock::new();
    UNLOCKS.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn folder() -> PathBuf {
    match std::env::var_os("OW_STEAM_DIR") {
        Some(d) => PathBuf::from(d),
        None => std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from(".")),
    }
}

/// The process's Steam client, loaded on first use (call it early, before the window opens, as the original
/// initialises Steam before its renderer: the Steam overlay hooks the renderer it finds then). `None` plays offline.
pub fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            if let Some(name) = std::env::var("OW_STEAM_STAND_IN").ok().filter(|n| !n.is_empty()) {
                let c = Client::StandIn { name };
                eprintln!("{}", c.line());
                return Some(c);
            }
            let dir = folder();
            match ow_steam::Steam::load(&dir, ow_steam::BL2_APP_ID) {
                Ok(s) => {
                    if !s.owns_app(ow_steam::BL2_APP_ID) {
                        eprintln!("steam: this Steam account does not own Borderlands 2 (app {}); playing offline", ow_steam::BL2_APP_ID);
                        return None;
                    }
                    let c = Client::Real(s);
                    eprintln!("{}", c.line());
                    Some(c)
                }
                Err(e) => {
                    eprintln!("steam: not available, playing offline: {e}");
                    None
                }
            }
        })
        .as_ref()
}
