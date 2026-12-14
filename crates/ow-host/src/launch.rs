//! BL2_MMO fork (decision 2026-12-13-21): starting the host with no arguments (a double-click on the exe) starts the
//! game as Borderlands 2 does: the install's startup movies, then the title screens of `Menumap`
//! (`--game <install> --map Menumap --play`). AI-assisted (Claude Code).
//!
//! The install is found, first match wins:
//! 1. `OW_GAME` (a path);
//! 2. `game-path.txt` next to the exe (its first line; written here after a successful search);
//! 3. the exe's own folder or one above it, when it holds `WillowGame/CookedPCConsole`;
//! 4. Steam: the library folders listed in `steamapps/libraryfolders.vdf` of the usual Steam folders, then the usual
//!    library folders on each drive, each with `steamapps/common/Borderlands 2`.
//!
//! The original game must be installed: nothing here works without it (AGENTS.md rule 11).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The file next to the exe that remembers the install.
pub const PATH_FILE: &str = "game-path.txt";

/// Whether `dir` looks like a Borderlands 2 install (its cooked packages folder exists).
pub fn is_install(dir: &Path) -> bool {
    dir.join("WillowGame").join("CookedPCConsole").is_dir()
}

/// The `"path"` values of a Steam `libraryfolders.vdf` text, with `\\` unescaped.
pub fn vdf_library_paths(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('"').collect();
        // `"path"  "E:\\SteamLibrary"` splits into ["", "path", "  ", "E:\\SteamLibrary", ""].
        if parts.len() >= 4 && parts[1].eq_ignore_ascii_case("path") {
            out.push(PathBuf::from(parts[3].replace("\\\\", "\\")));
        }
    }
    out
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Step 4's candidates, in order.
fn steam_candidates() -> Vec<PathBuf> {
    let mut steam_roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(p) = std::env::var_os(var) {
            steam_roots.push(PathBuf::from(p).join("Steam"));
        }
    }
    let drives: Vec<String> = ('C'..='Z').map(|d| format!("{d}:\\")).collect();
    for d in &drives {
        for sub in ["Steam", "SteamLibrary", "Games\\Steam", "Games\\SteamLibrary", "Program Files (x86)\\Steam", "Program Files\\Steam"] {
            steam_roots.push(PathBuf::from(d).join(sub));
        }
    }
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in &steam_roots {
        if let Ok(text) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libraries.extend(vdf_library_paths(&text));
        }
    }
    libraries.extend(steam_roots);
    libraries.into_iter().map(|l| l.join("steamapps").join("common").join("Borderlands 2")).collect()
}

/// The install, by the module's order.
pub fn find_install() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OW_GAME").map(PathBuf::from)
        && is_install(&p)
    {
        return Some(p);
    }
    let exe = exe_dir();
    if let Some(dir) = &exe
        && let Ok(text) = std::fs::read_to_string(dir.join(PATH_FILE))
        && let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty())
        && is_install(Path::new(line))
    {
        return Some(PathBuf::from(line));
    }
    if let Some(dir) = &exe
        && let Some(found) = dir.ancestors().take(4).find(|d| is_install(d))
    {
        return Some(found.to_path_buf());
    }
    let found = steam_candidates().into_iter().find(|c| is_install(c))?;
    if let Some(dir) = &exe {
        let _ = std::fs::write(dir.join(PATH_FILE), format!("{}\n", found.display()));
    }
    Some(found)
}

/// The arguments a no-argument start stands for, or why there are none.
pub fn default_args() -> Result<Vec<OsString>, String> {
    let game = find_install().ok_or_else(|| {
        format!(
            "Borderlands 2 was not found. Put its install folder (the one holding WillowGame) on the first line of {PATH_FILE} \
             next to this program, or set OW_GAME, then start it again."
        )
    })?;
    println!("Borderlands 2 install: {}", game.display());
    Ok(vec!["--game".into(), game.into_os_string(), "--map".into(), "Menumap".into(), "--play".into()])
}

#[cfg(test)]
mod tests {
    /// Invented paths (AGENTS.md rule 9): the `path` lines of a library file, unescaped; other keys ignored.
    #[test]
    fn library_paths_are_read_from_the_vdf_text() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"X:\\\\Lib\"\n\t}\n}\n";
        let got = super::vdf_library_paths(text);
        assert_eq!(got, vec![std::path::PathBuf::from("C:\\Steam"), std::path::PathBuf::from("X:\\Lib")]);
    }
}
