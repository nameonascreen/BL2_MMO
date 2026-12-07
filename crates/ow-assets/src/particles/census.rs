//! Owner: lane V4-PSYSREAD. The particle census of a map: its levels, the placed `ParticleSystemComponent`s and
//! their templates, every `ParticleSystem` export of the level packages read with [`super::read_system`], and the
//! classes, distribution kinds and failures counted. It reads; it writes nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

use ow_core::PackageName;
use ow_package::PackageId;

use super::tags::{Resolver, Value, class_name};
use super::{ParticleSystemDef, distribution, is_system_class, read_system};

/// The census of one map.
#[derive(Debug, Default)]
pub struct MapCensus {
    pub map: String,
    /// Levels read, in breadth-first streaming order.
    pub levels: Vec<String>,
    /// Levels named by a streaming object that did not load, with why.
    pub missing_levels: Vec<(String, String)>,
    /// Placed particle components (under `TheWorld.PersistentLevel.`), by the owner actor's class.
    pub components_by_owner: BTreeMap<String, usize>,
    /// Placed components whose effective `Template` is None.
    pub components_without_template: usize,
    /// Components whose tags did not read, with the reason.
    pub component_failures: Vec<String>,
    /// Templates the placed components name that resolve nowhere, with counts.
    pub unresolved_templates: BTreeMap<String, usize>,
    /// Distinct templates of placed components (resolved paths).
    pub placed_templates: BTreeSet<String>,
    /// `ParticleSystem` exports of the level packages.
    pub level_systems: usize,
    /// Systems read (level exports and placed templates, each once).
    pub systems: Vec<ParticleSystemDef>,
    /// Systems that did not read, with the reason.
    pub failures: Vec<(String, String)>,
}

/// The persistent level's package and its streamed levels, breadth first (`LevelStreaming*` exports' `PackageName`).
pub fn levels(r: &mut Resolver<'_>, map: &str) -> (Vec<(String, PackageId)>, Vec<(String, String)>) {
    let mut out = Vec::new();
    let mut missing = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([map.to_string()]);
    while let Some(name) = queue.pop_front() {
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        let id = match PackageName::parse(&name).map_err(|e| format!("{e:?}")).and_then(|n| r.store.load(&n).map_err(|e| e.to_string())) {
            Ok(id) => id,
            Err(e) => {
                missing.push((name, e));
                continue;
            }
        };
        out.push((name, id));
        let pkg = r.store.shared(id);
        for index in 1..=pkg.exports.len() as i32 {
            if !class_name(&pkg, index).starts_with("LevelStreaming") {
                continue;
            }
            if let Ok(tags) = r.own(id, index) {
                if let Some(level) = tags.fields.text("PackageName") {
                    if level != "None" {
                        queue.push_back(level.to_string());
                    }
                }
            }
        }
    }
    (out, missing)
}

/// Runs the census of `map`.
pub fn census_map(r: &mut Resolver<'_>, map: &str) -> MapCensus {
    let (levels, missing) = levels(r, map);
    census_levels(r, map, &levels, missing)
}

/// The census over already loaded level packages.
pub fn census_levels(
    r: &mut Resolver<'_>,
    map: &str,
    levels: &[(String, PackageId)],
    missing: Vec<(String, String)>,
) -> MapCensus {
    let mut c = MapCensus { map: map.to_string(), missing_levels: missing, ..MapCensus::default() };
    let mut wanted: Vec<(PackageId, i32)> = Vec::new();
    for (name, id) in levels {
        c.levels.push(name.clone());
        let pkg = r.store.shared(*id);
        for index in 1..=pkg.exports.len() as i32 {
            let class = class_name(&pkg, index);
            if is_system_class(&class) {
                c.level_systems += 1;
                wanted.push((*id, index));
                continue;
            }
            if !class.ends_with("ParticleSystemComponent") {
                continue;
            }
            let path = pkg.path_of(index).unwrap_or_default();
            if !path.starts_with("TheWorld.PersistentLevel.") {
                continue;
            }
            let outer = pkg.object(index).map(|o| o.outer).unwrap_or(0);
            let owner = if outer > 0 { class_name(&pkg, outer) } else { "<none>".into() };
            *c.components_by_owner.entry(owner).or_default() += 1;
            let fields = match r.effective(*id, index) {
                Ok(f) => f,
                Err(e) => {
                    c.component_failures.push(format!("{name}: {path}: {e}"));
                    continue;
                }
            };
            match fields.get("Template") {
                Some(Value::Object(Some(t))) => {
                    let t = t.clone();
                    match r.resolve(&t) {
                        Some(hit) => {
                            let p = r.store.shared(hit.0);
                            c.placed_templates.insert(p.path_of(hit.1).unwrap_or_default());
                            wanted.push(hit);
                        }
                        None => *c.unresolved_templates.entry(t.path).or_default() += 1,
                    }
                }
                _ => c.components_without_template += 1,
            }
        }
    }
    let mut done = BTreeSet::new();
    for (p, i) in wanted {
        if !done.insert((p, i)) {
            continue;
        }
        match read_system(r, p, i) {
            Ok(def) => c.systems.push(def),
            Err(e) => {
                let path = r.store.shared(p).path_of(i).unwrap_or_default();
                c.failures.push((path, e.to_string()));
            }
        }
    }
    c
}

fn table(out: &mut String, title: &str, counts: &BTreeMap<String, usize>) {
    let total: usize = counts.values().sum();
    let _ = writeln!(out, "  {title}: {} kinds, {total} total", counts.len());
    let mut rows: Vec<(&String, &usize)> = counts.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, n) in rows {
        let _ = writeln!(out, "    {n:>6}  {k}");
    }
}

/// The census report (counts and reasons; names of game objects only where something failed).
pub fn report(c: &MapCensus, r: &Resolver<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "particle census {}: {} levels: {}", c.map, c.levels.len(), c.levels.join(", "));
    for (name, why) in &c.missing_levels {
        let _ = writeln!(out, "  level not loaded: {name}: {why}");
    }
    let placed: usize = c.components_by_owner.values().sum();
    let _ = writeln!(
        out,
        "  placed particle components: {placed} ({} without a template, {} unreadable), {} distinct templates, {} unresolved",
        c.components_without_template,
        c.component_failures.len(),
        c.placed_templates.len(),
        c.unresolved_templates.values().sum::<usize>()
    );
    table(&mut out, "placed components by owner class", &c.components_by_owner);
    for f in &c.component_failures {
        let _ = writeln!(out, "    component failed: {f}");
    }
    for (t, n) in &c.unresolved_templates {
        let _ = writeln!(out, "    template unresolved x{n}: {t}");
    }
    let _ = writeln!(
        out,
        "  particle systems: {} exports in the level packages; {} read, {} failed",
        c.level_systems,
        c.systems.len(),
        c.failures.len()
    );
    for (p, e) in &c.failures {
        let _ = writeln!(out, "    system failed: {p}: {e}");
    }
    let (mut emitters, mut modules, mut type_data, mut dists, mut objects) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (mut raw, mut checks, mut ops) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (mut empty, mut spans, mut versus) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (mut lods, mut disabled_lods, mut cooked_out, mut module_errors) = (0usize, 0usize, 0usize, 0usize);
    let mut issues = 0usize;
    let mut issue_kinds: BTreeMap<String, usize> = BTreeMap::new();
    for s in &c.systems {
        issues += s.issues.len();
        for i in &s.issues {
            let kind = i.split_once(": ").map(|(_, k)| k).unwrap_or(i);
            let kind: String = kind.chars().take(60).collect();
            *issue_kinds.entry(kind).or_default() += 1;
        }
        for e in &s.emitters {
            *emitters.entry(e.class.clone()).or_insert(0usize) += 1;
            cooked_out += usize::from(e.cooked_out);
            lods += e.lods.len();
            disabled_lods += e.lods.iter().filter(|l| !l.enabled).count();
        }
        for (_, _, m) in s.modules() {
            *modules.entry(m.class.clone()).or_insert(0usize) += 1;
            module_errors += usize::from(m.error.is_some());
            if m.class.starts_with("ParticleModuleTypeData") {
                *type_data.entry(m.class.clone()).or_insert(0usize) += 1;
            }
            for (name, v) in &m.fields.0 {
                if let Value::Raw(n) = v {
                    if *n > 0 {
                        *raw.entry(format!("{}.{name}", m.class)).or_insert(0usize) += 1;
                    }
                }
            }
            for (name, d) in m.distributions() {
                *dists.entry(d.kind()).or_insert(0usize) += 1;
                if let Some(worst) = distribution::table_vs_object(d) {
                    let scale = d.table.values.iter().fold(1.0f32, |m, x| m.max(x.abs()));
                    let key = if worst <= 1e-4 * scale { "match" } else { "MISMATCH" };
                    *versus.entry(format!("{} {key}", d.object_class.as_deref().unwrap_or("?"))).or_insert(0usize) += 1;
                }
                if d.source() == distribution::Source::Nothing {
                    let prop = name.split('[').next().unwrap_or(&name);
                    *empty.entry(format!("{}.{prop}", m.class)).or_insert(0usize) += 1;
                }
                if d.table_usable() && d.table.time_scale != 0.0 && distribution::entry_count(&d.table) > 1 {
                    let n = distribution::entry_count(&d.table) as f32;
                    let end = d.table.start_time + (n - 1.0) / d.table.time_scale;
                    let key = if (end - 1.0).abs() < 1e-3 { "ends at 1.0" } else { "ends elsewhere" };
                    *spans.entry(key.to_string()).or_insert(0usize) += 1;
                }
                if let Some(cls) = &d.object_class {
                    let with = if d.table.values.is_empty() { "without a table" } else { "with a table" };
                    *objects.entry(format!("{cls} {with}")).or_insert(0usize) += 1;
                }
                if !d.table.values.is_empty() {
                    let fails = distribution::check_table(&d.table, d.width);
                    let key = fails.first().map(|f| f.split(" (").next().unwrap_or(f).to_string()).unwrap_or("ok".into());
                    *checks.entry(key).or_insert(0usize) += 1;
                    *ops.entry(format!("op {:?} elements {} type {}", d.table.op, d.table.elements, d.table.type_)).or_insert(0usize) += 1;
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "  emitters: {} ({cooked_out} cooked out), LODs: {lods} ({disabled_lods} disabled), modules with unreadable tags: {module_errors}, issues: {issues}",
        emitters.values().sum::<usize>()
    );
    table(&mut out, "emitter classes", &emitters);
    table(&mut out, "module classes (every LOD)", &modules);
    table(&mut out, "type-data classes", &type_data);
    table(&mut out, "distribution kinds (every LOD)", &dists);
    table(&mut out, "kept distribution objects", &objects);
    table(&mut out, "baked table check", &checks);
    table(&mut out, "baked table headers", &ops);
    table(&mut out, "baked table against its kept distribution object", &versus);
    table(&mut out, "curve table span (start + (entries - 1) / time scale)", &spans);
    table(&mut out, "distributions with no table and no object, by module property", &empty);
    table(&mut out, "module arrays kept raw (no element type)", &raw);
    table(&mut out, "issue kinds", &issue_kinds);
    let prefixes: BTreeMap<String, usize> = r.prefixes.iter().map(|(k, v)| (format!("{k} bytes"), *v)).collect();
    table(&mut out, "exports read, by tag prefix (cumulative)", &prefixes);
    let trailing: BTreeMap<String, usize> = r.trailing.iter().map(|(k, v)| (k.clone(), *v)).collect();
    table(&mut out, "exports with bytes after their tags, by class (cumulative)", &trailing);
    let missing: BTreeMap<String, usize> = r.missing_archetypes.iter().map(|(k, v)| (k.clone(), *v)).collect();
    table(&mut out, "archetypes not found (cumulative)", &missing);
    out
}
