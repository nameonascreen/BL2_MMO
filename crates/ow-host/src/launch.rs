//! BL2_MMO fork (decision 2026-12-13-20): starting the host with no arguments (a double-click on the exe) starts the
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

/// Set on the logged child of a double-click start (decision 2026-12-13-22).
pub const CHILD_ENV: &str = "OW_LAUNCH_CHILD";
/// The log of a double-click start, next to the exe.
pub const LOG_FILE: &str = "Borderlands2-log.txt";

/// Runs this program again with `args`, its output in [`LOG_FILE`] next to the exe; its exit code. A code other than
/// 0 prints the log's last lines here first.
pub fn run_logged(args: &[OsString]) -> Result<i32, String> {
    let exe = std::env::current_exe().map_err(|e| format!("this program's path: {e}"))?;
    let log_path = exe.parent().map(|d| d.join(LOG_FILE)).unwrap_or_else(|| PathBuf::from(LOG_FILE));
    let log = std::fs::File::create(&log_path).map_err(|e| format!("cannot write {}: {e}", log_path.display()))?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    println!("Starting Borderlands 2 (log: {}).", log_path.display());
    let status = std::process::Command::new(&exe)
        .args(args)
        .env(CHILD_ENV, "1")
        .stdout(log)
        .stderr(err)
        .status()
        .map_err(|e| format!("cannot start the game: {e}"))?;
    let code = status.code().unwrap_or(1);
    if code != 0
        && let Ok(text) = std::fs::read_to_string(&log_path)
    {
        let lines: Vec<&str> = text.lines().collect();
        for l in &lines[lines.len().saturating_sub(25)..] {
            eprintln!("{l}");
        }
    }
    Ok(code)
}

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

/// The original game's program as Steam passes it to a program in front of it (the game's Launch Options set to
/// `"<this exe>" %command%`): the first argument, an `.exe` that is not this program, inside an install (a folder up
/// to three levels above it holds `WillowGame/CookedPCConsole`). Its install folder with it.
pub fn steam_original(raw: &[OsString]) -> Option<(PathBuf, PathBuf)> {
    let first = PathBuf::from(raw.first()?);
    if !first.extension()?.to_string_lossy().eq_ignore_ascii_case("exe") {
        return None;
    }
    let it = first.canonicalize().ok()?;
    let me = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok());
    if me.as_ref() == Some(&it) {
        return None;
    }
    let install = it.ancestors().skip(1).take(3).find(|d| is_install(d))?.to_path_buf();
    Some((it, install))
}

/// BL2_MMO fork (decision 2026-12-14-08): started by Steam in front of the original game ([`steam_original`]). Asks
/// which game to play, as a Steam game with several launch options does: the original is started with Steam's
/// arguments, in its own folder, with the environment Steam gave this program, and waited for, so Steam sees one
/// session; this project starts as a double-click does, on that install. `None` when not started that way.
pub fn steam_front(raw: &[OsString]) -> Option<std::process::ExitCode> {
    use std::process::ExitCode;
    let (original, install) = steam_original(raw)?;
    let choice = ow_steam::ask_launch(
        "Borderlands 2",
        "Which game do you want to play?\n\nYes: BL2_MMO\nNo: Borderlands 2 (the original game)\nCancel: neither",
    );
    let code = match choice {
        ow_steam::LaunchChoice::Cancel => return Some(ExitCode::SUCCESS),
        ow_steam::LaunchChoice::Original => std::process::Command::new(&original)
            .args(&raw[1..])
            .current_dir(original.parent().unwrap_or(&install))
            .status()
            .map(|s| s.code().unwrap_or(1))
            .unwrap_or_else(|e| {
                eprintln!("cannot start {}: {e}", original.display());
                1
            }),
        ow_steam::LaunchChoice::Mod => {
            let _ = std::fs::write(
                std::env::current_exe().ok()?.parent()?.join(PATH_FILE),
                format!("{}\n", install.display()),
            );
            let args: Vec<OsString> = vec!["--game".into(), install.into_os_string(), "--map".into(), "Menumap".into(), "--play".into()];
            run_logged(&args).unwrap_or_else(|e| {
                eprintln!("{e}");
                1
            })
        }
    };
    Some(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

#[cfg(test)]
mod tests {
    /// Invented install (AGENTS.md rule 9): an exe two folders below an install is the original game Steam passes;
    /// a flag, or an exe outside any install, is not.
    #[test]
    fn steam_front_recognises_the_original_program() {
        let root = std::env::temp_dir().join(format!("ow-steam-front-{}", std::process::id()));
        let bin = root.join("Binaries/Win32");
        std::fs::create_dir_all(root.join("WillowGame/CookedPCConsole")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("Borderlands2.exe"), b"x").unwrap();
        std::fs::write(root.join("other.exe"), b"x").unwrap();
        let got = super::steam_original(&[bin.join("Borderlands2.exe").into_os_string(), "-NoLauncher".into()]);
        assert_eq!(got.map(|(_, i)| i), Some(root.canonicalize().unwrap()));
        assert!(super::steam_original(&["--map".into()]).is_none());
        let outside = std::env::temp_dir().join(format!("ow-steam-front-out-{}.exe", std::process::id()));
        std::fs::write(&outside, b"x").unwrap();
        assert!(super::steam_original(&[outside.clone().into_os_string()]).is_none());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
    }

    /// Invented paths (AGENTS.md rule 9): the `path` lines of a library file, unescaped; other keys ignored.
    #[test]
    fn library_paths_are_read_from_the_vdf_text() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"X:\\\\Lib\"\n\t}\n}\n";
        let got = super::vdf_library_paths(text);
        assert_eq!(got, vec![std::path::PathBuf::from("C:\\Steam"), std::path::PathBuf::from("X:\\Lib")]);
    }
}
