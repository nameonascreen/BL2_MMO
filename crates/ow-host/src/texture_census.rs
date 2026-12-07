//! Owner: lane V0-TEXFMT (BL2_MMO fork, visual parity plan). The texture census:
//! `ow-host --game DIR --texture-census MAP [MAP]...` loads each map as `--map` and `--capture` do, decodes every
//! texture its scene and material library name through the renderer's own decode path
//! ([`crate::material::decode_texture`]), and prints the textures by pixel format, each counted as decoded at its top
//! mip (the largest the export serializes), decoded at a lower mip only (a streamed top mip whose cache bytes could
//! not be had; the reason is printed), or failed (each failure printed with its reason). The counts are given for
//! every named texture and for the draw plan's candidates (the diffuse candidates and sky inputs the renderer tries).
//!
//! It reads; it draws nothing and writes no file. What the counts say is what the host decoded, not what the game
//! shows (rule 7).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use ow_core::{DetSet, PackageName, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::prefix::PropertyPrefix;

use crate::draw::DrawPlan;
use crate::lighting::SceneLights;
use crate::lightmap::SceneLighting;
use crate::material::{MaterialLibrary, decode_texture};
use crate::scene::{Scene, SceneAssets};

/// `--texture-census`'s arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusArgs {
    pub game: PathBuf,
    pub maps: Vec<String>,
}

/// Parses `--game DIR --texture-census MAP [MAP]...`; any other flag is refused.
pub fn parse_args(args: &[OsString]) -> Result<CensusArgs, String> {
    let mut game = None;
    let mut maps = Vec::new();
    let mut census = false;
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
            "--texture-census" => census = true,
            flag if flag.starts_with("--") => {
                return Err(format!("--texture-census takes --game and map names only, not {flag}"));
            }
            map if census => maps.push(map.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if maps.is_empty() {
        return Err("--texture-census needs at least one map name".into());
    }
    Ok(CensusArgs { game: game.ok_or("--game is required")?, maps })
}

/// How one texture came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Decoded with its largest serialized mip.
    Top,
    /// Decoded, but only from a lower mip: the reason the larger ones were left out.
    Lower(String),
    /// Not decoded, with why.
    Failed(String),
}

/// One texture's census row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    /// The pixel format tag (or `<class X>` for a class ow-assets does not read, `<unknown>` when unreadable).
    pub format: String,
    pub candidate: bool,
    /// The decoded top resident mip's size, when decoded.
    pub size: Option<(u32, u32)>,
    /// How many mips with data were left out (cache bytes not had).
    pub lost: usize,
    /// Whether the largest decoded mip came from a texture cache (a TFC file) rather than the package.
    pub streamed: bool,
    pub outcome: Outcome,
}

/// Counts of one format: top, lower, failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub top: usize,
    pub lower: usize,
    pub failed: usize,
}

impl Counts {
    fn add(&mut self, outcome: &Outcome) {
        match outcome {
            Outcome::Top => self.top += 1,
            Outcome::Lower(_) => self.lower += 1,
            Outcome::Failed(_) => self.failed += 1,
        }
    }
}

/// The census table: per format, (all, candidates).
pub fn tally(rows: &[Row]) -> BTreeMap<String, (Counts, Counts)> {
    let mut table: BTreeMap<String, (Counts, Counts)> = BTreeMap::new();
    for row in rows {
        let entry = table.entry(row.format.clone()).or_default();
        entry.0.add(&row.outcome);
        if row.candidate {
            entry.1.add(&row.outcome);
        }
    }
    table
}

/// The report text of `rows` for `map`.
pub fn report(map: &str, rows: &[Row]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let candidates = rows.iter().filter(|r| r.candidate).count();
    let _ = writeln!(out, "texture census {map}: {} textures named, {candidates} draw-plan candidates", rows.len());
    let _ = writeln!(
        out,
        "  {:<24} {:>6} {:>6} {:>6}   {:>6} {:>6} {:>6}",
        "format", "top", "lower", "failed", "c.top", "c.low", "c.fail"
    );
    let (mut all, mut cand) = (Counts::default(), Counts::default());
    for (format, (a, c)) in tally(rows) {
        let _ = writeln!(
            out,
            "  {format:<24} {:>6} {:>6} {:>6}   {:>6} {:>6} {:>6}",
            a.top, a.lower, a.failed, c.top, c.lower, c.failed
        );
        for (sum, part) in [(&mut all, a), (&mut cand, c)] {
            sum.top += part.top;
            sum.lower += part.lower;
            sum.failed += part.failed;
        }
    }
    let _ = writeln!(
        out,
        "  {:<24} {:>6} {:>6} {:>6}   {:>6} {:>6} {:>6}",
        "total", all.top, all.lower, all.failed, cand.top, cand.lower, cand.failed
    );
    let top_streamed = rows.iter().filter(|r| r.outcome == Outcome::Top && r.streamed).count();
    let _ = writeln!(out, "  top mip read from a texture cache (TFC): {top_streamed}");
    let mut lower: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for row in rows {
        if let Outcome::Lower(reason) = &row.outcome {
            let e = lower.entry(reason).or_default();
            e.0 += 1;
            e.1 += usize::from(row.candidate);
        }
    }
    for (reason, (n, c)) in &lower {
        let _ = writeln!(out, "  lower mip only {n} ({c} candidates): {reason}");
    }
    let mut lost: BTreeMap<usize, usize> = BTreeMap::new();
    for row in rows.iter().filter(|r| matches!(r.outcome, Outcome::Lower(_))) {
        *lost.entry(row.lost).or_default() += 1;
    }
    if !lost.is_empty() {
        let text: Vec<String> = lost.iter().map(|(k, n)| format!("{k} mips: {n}")).collect();
        let _ = writeln!(out, "  lower mip only, top mips lost: {}", text.join(", "));
    }
    for row in rows {
        if let Outcome::Failed(reason) = &row.outcome {
            let mark = if row.candidate { " candidate" } else { "" };
            let _ = writeln!(out, "  failed{mark}: {} ({}): {reason}", row.path, row.format);
        }
    }
    out
}

/// `--texture-census`: each map in turn. Exit 0 when every map loaded (failed textures are reported, not an error),
/// 1 when one did not.
pub fn run(args: &CensusArgs) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    for map in &args.maps {
        match census(args, map) {
            Ok((rows, lighting)) => {
                print!("{}", report(map, &rows));
                print!("{}", report(&format!("{map} lighting"), &lighting));
            }
            Err(e) => {
                eprintln!("ow-host --texture-census: {map}: {e}");
                code = ExitCode::from(1);
            }
        }
    }
    code
}

fn census(args: &CensusArgs, map: &str) -> Result<(Vec<Row>, Vec<Row>), String> {
    let install = crate::find_install(&args.game).map_err(|e| e.to_string())?;
    let (map, map_file) =
        crate::movement::sanctuary::resolve_map(&install.cooked, map).map_err(|e| e.to_string())?;
    let name = PackageName::parse(&map).map_err(|_| format!("{map:?} is not a package name"))?;
    // As `--map` and `--capture` read it: ParityMode::Off, the materials, then the plan.
    let mut defs = DefStore::open(install.cooked.clone(), IdentityPolicy::FirstInScanOrder, ParityMode::Off)
        .map_err(|e| e.to_string())?;
    let mut space = ow_object::heap::ObjectSpace::new();
    let assets = SceneAssets::new(install.cooked.clone());
    let scene = Scene::load_at(&mut defs, &mut space, &assets, &name, map_file.as_deref())
        .map_err(|e| format!("loading {map}: {e}"))?;
    let library = MaterialLibrary::read(&mut defs, &mut space, &scene);
    let plan = DrawPlan::build_with(&scene, Some(&library));
    let mut candidates: DetSet<String> = DetSet::new();
    for slot in &plan.slots {
        candidates.extend(slot.diffuse.iter().map(|c| c.path.clone()));
        if let Some(sky) = &slot.sky {
            candidates.insert(sky.strip.clone());
            candidates.insert(sky.clouds.clone());
        }
    }
    // Lane V1-NORMAL hook: the normal census (slot sources, tangent oracles, normal textures' forms).
    print!(
        "{}",
        crate::material::normal::census_report(&map, &plan, &mut |p| decode_texture(&defs, &scene, &library, p))
    );
    // Lane V1-EMISSIVE hook: the emissive census.
    print!(
        "{}",
        crate::material::emissive::census_report(&map, &scene, &library, &plan, &mut |p| decode_texture(&defs, &scene, &library, p))
    );
    let mut paths: Vec<&String> = scene.textures.keys().chain(library.textures.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut rows = Vec::with_capacity(paths.len());
    for path in paths {
        let texture = scene.textures.get(path).or_else(|| library.textures.get(path));
        let format = match texture {
            Some(t) if !crate::scene::TEXTURE_CLASSES.contains(&t.class.as_str()) => format!("<class {}>", t.class),
            Some(t) => t
                .holder
                .as_ref()
                .and_then(|h| {
                    ow_assets::texture::format_tag(
                        defs.packages().get(h.package),
                        h.export,
                        PropertyPrefix::Ordinary.bytes(),
                    )
                    .ok()
                })
                .unwrap_or_else(|| "<unknown>".into()),
            None => "<unknown>".into(),
        };
        let (mut lost, mut streamed) = (0, false);
        let (size, outcome) = match decode_texture(&defs, &scene, &library, path) {
            Ok(asset) => {
                lost = asset.unavailable.len();
                streamed = asset.mips.first().is_some_and(|m| m.streamed());
                let size = asset.mips.first().map(|m| (m.width, m.height));
                if asset.has_top_mip() {
                    (size, Outcome::Top)
                } else {
                    (size, lower(&asset))
                }
            }
            Err(e) => (None, Outcome::Failed(e)),
        };
        rows.push(Row { path: path.clone(), format, candidate: candidates.contains(path), size, lost, streamed, outcome });
    }
    // The baked lighting textures (light and shadow maps), through the renderer's own path for them; every one is
    // drawn, so each counts as a candidate.
    let lights = SceneLights::read(&mut defs, &mut space, &scene);
    let baked = SceneLighting::read(&defs, &scene, lights.sun.as_ref().and_then(|s| s.light_guid));
    let mut lighting = Vec::with_capacity(baked.textures.len());
    for (key, (class, holder)) in baked.textures.iter() {
        let format = ow_assets::texture::format_tag(
            defs.packages().get(holder.package),
            holder.export,
            PropertyPrefix::Ordinary.bytes(),
        )
        .unwrap_or_else(|_| "<unknown>".into());
        let (mut lost, mut streamed) = (0, false);
        let (size, outcome) = match baked.decode(&defs, &scene, key) {
            Ok(asset) => {
                lost = asset.unavailable.len();
                streamed = asset.mips.first().is_some_and(|m| m.streamed());
                let size = asset.mips.first().map(|m| (m.width, m.height));
                (size, if asset.has_top_mip() { Outcome::Top } else { lower(&asset) })
            }
            Err(e) => (None, Outcome::Failed(e)),
        };
        lighting.push(Row { path: format!("{key} ({class})"), format, candidate: true, size, lost, streamed, outcome });
    }
    Ok((rows, lighting))
}

/// The [`Outcome::Lower`] of a texture decoded without its top mip: the cache and the reason of its first
/// unavailable mip (the mip count lost is counted by [`report`]).
fn lower(asset: &ow_assets::texture::TextureAsset) -> Outcome {
    let u = &asset.unavailable[0];
    Outcome::Lower(format!("streamed top mip(s) from {}.tfc: {}", u.cache_name, u.reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(format: &str, candidate: bool, outcome: Outcome) -> Row {
        Row { path: format!("P.{format}.{candidate}"), format: format.into(), candidate, size: None, lost: 1, streamed: false, outcome }
    }

    #[test]
    fn arguments_parse_and_refuse_others() {
        let os = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            parse_args(&os(&["--game", "G", "--texture-census", "A_P", "B_P"])),
            Ok(CensusArgs { game: "G".into(), maps: vec!["A_P".into(), "B_P".into()] })
        );
        assert!(parse_args(&os(&["--game", "G", "--texture-census"])).is_err());
        assert!(parse_args(&os(&["--texture-census", "A_P"])).is_err());
        assert!(parse_args(&os(&["--game", "G", "--texture-census", "A_P", "--window"])).is_err());
    }

    #[test]
    fn the_table_counts_all_and_candidates_by_format() {
        let rows = vec![
            row("PF_DXT1", true, Outcome::Top),
            row("PF_DXT1", false, Outcome::Lower("x".into())),
            row("PF_DXT5", true, Outcome::Failed("y".into())),
        ];
        let t = tally(&rows);
        assert_eq!(t["PF_DXT1"].0, Counts { top: 1, lower: 1, failed: 0 });
        assert_eq!(t["PF_DXT1"].1, Counts { top: 1, lower: 0, failed: 0 });
        assert_eq!(t["PF_DXT5"].1, Counts { top: 0, lower: 0, failed: 1 });
        let text = report("Test_P", &rows);
        assert!(text.contains("3 textures named, 2 draw-plan candidates"));
        assert!(text.contains("lower mip only 1 (0 candidates): x"));
        assert!(text.contains("failed candidate: P.PF_DXT5.true (PF_DXT5): y"));
    }
}
