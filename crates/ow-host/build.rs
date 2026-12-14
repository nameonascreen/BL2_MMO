//! BL2_MMO fork (decision 2026-12-13-22): embeds the exe's icon on Windows GNU builds. AI-assisted (Claude Code).
//!
//! The icon is the maintainer's own file, kept out of the repository under ignored `local/branding/icon.ico` (or the
//! path in `OW_ICON`). With no icon file, or a target that is not `windows`/`gnu`, nothing is embedded. The resource
//! is icon 1, which `app.rs` also gives the window. `windres` is `WINDRES`, else `x86_64-w64-mingw32-windres`, else
//! `windres`.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=OW_ICON");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon = std::env::var_os("OW_ICON")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../local/branding/icon.ico"));
    println!("cargo:rerun-if-changed={}", icon.display());
    let windows_gnu = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if !windows_gnu || !icon.is_file() {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let rc = out.join("icon.rc");
    let obj = out.join("icon.o");
    let path = icon.canonicalize().unwrap_or(icon).display().to_string().replace('\\', "/");
    if std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).is_err() {
        return;
    }
    let tools = std::env::var("WINDRES").map(|w| vec![w]).unwrap_or_else(|_| vec!["x86_64-w64-mingw32-windres".into(), "windres".into()]);
    for tool in tools {
        let ok = Command::new(&tool).arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status().is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
            return;
        }
    }
    println!("cargo:warning=the exe icon was not embedded: no windres ran");
}
