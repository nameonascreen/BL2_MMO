//! Owner: lane V4-PSYSREAD (BL2_MMO fork, visual parity plan). The particle reader's command:
//! `ow-host --game DIR --particles MAP [MAP]... [--system NAME]...`.
//!
//! Without `--system` it prints the census of each map (`ow_assets::particles::census`): its levels, placed particle
//! components and their templates, every particle system of the level packages read, and the emitter, module and
//! distribution kinds with every failure and its reason. With `--system NAME` it prints instead every particle system
//! of the maps' level packages whose path ends with `NAME` (case folded; a full path works too), with every emitter,
//! LOD and module and their effective values (`ow_assets::particles::dump`). `MAP` can be any package name.
//!
//! It reads; it draws nothing and writes no file. What it prints is what the host read, not what the game shows.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use ow_assets::particles::{self, Resolver, census, tags::class_name};

/// `--particles`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleArgs {
    pub game: PathBuf,
    pub maps: Vec<String>,
    pub systems: Vec<String>,
}

/// Parses `--game DIR --particles MAP [MAP]... [--system NAME]...`; any other flag is refused.
pub fn parse_args(args: &[OsString]) -> Result<ParticleArgs, String> {
    let (mut game, mut maps, mut systems, mut seen) = (None, Vec::new(), Vec::new(), false);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let text = arg.to_str().ok_or_else(|| format!("unknown argument {}", arg.to_string_lossy()))?;
        match text {
            "--game" => {
                let value = it.next().and_then(|v| v.to_str()).ok_or("--game needs a folder")?;
                if game.replace(PathBuf::from(value)).is_some() {
                    return Err("--game given twice".into());
                }
            }
            "--particles" => seen = true,
            "--system" => systems.push(it.next().and_then(|v| v.to_str()).ok_or("--system needs a name")?.to_string()),
            flag if flag.starts_with("--") => return Err(format!("--particles takes --game, maps and --system, not {flag}")),
            map if seen => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--particles needs at least one map or package name".into());
    }
    Ok(ParticleArgs { game: game.ok_or("--game is required")?, maps, systems })
}

/// Runs the census or the dump. Exit 0 when every map loaded (and with `--system`, when some system matched).
pub fn run(args: &ParticleArgs) -> ExitCode {
    let install = match crate::find_install(&args.game) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("ow-host --particles: {e}");
            return ExitCode::from(1);
        }
    };
    let mut store = match ow_package::PackageStore::open(install.cooked.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ow-host --particles: {e}");
            return ExitCode::from(1);
        }
    };
    let mut r = Resolver::new(&mut store);
    let mut code = ExitCode::SUCCESS;
    for map in &args.maps {
        if args.systems.is_empty() {
            let c = census::census_map(&mut r, map);
            if c.levels.is_empty() {
                eprintln!("ow-host --particles: {map} did not load");
                code = ExitCode::from(1);
            }
            print!("{}", census::report(&c, &r));
            // Lane V4-PSYSTYPES hook: the type-data census over the distinct placed templates (each counted once).
            let placed: Vec<(&particles::ParticleSystemDef, usize)> =
                c.systems.iter().filter(|d| c.placed_templates.contains(&d.path)).map(|d| (d, 1)).collect();
            for line in crate::particles::types::census::lines(&format!("{map} placed (distinct templates)"), placed) {
                println!("{line}");
            }
            continue;
        }
        let (levels, _) = census::levels(&mut r, map);
        let mut found = 0;
        for (_, id) in levels {
            let pkg = r.store.shared(id);
            for index in 1..=pkg.exports.len() as i32 {
                if !particles::is_system_class(&class_name(&pkg, index)) {
                    continue;
                }
                let path = pkg.path_of(index).unwrap_or_default().to_ascii_lowercase();
                if !args.systems.iter().any(|s| path.ends_with(&s.to_ascii_lowercase())) {
                    continue;
                }
                found += 1;
                match particles::read_system(&mut r, id, index) {
                    Ok(def) => print!("{}", particles::dump(&def)),
                    Err(e) => println!("particle system {path}: {e}"),
                }
            }
        }
        if found == 0 {
            eprintln!("ow-host --particles: no particle system of {map} matches {:?}", args.systems);
            code = ExitCode::from(1);
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_parse_and_refuse_others() {
        let os = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            parse_args(&os(&["--game", "G", "--particles", "A_P", "--system", "Part_X"])),
            Ok(ParticleArgs { game: "G".into(), maps: vec!["A_P".into()], systems: vec!["Part_X".into()] })
        );
        assert!(parse_args(&os(&["--game", "G", "--particles"])).is_err());
        assert!(parse_args(&os(&["--particles", "A_P"])).is_err());
        assert!(parse_args(&os(&["--game", "G", "--particles", "A_P", "--window"])).is_err());
    }
}
