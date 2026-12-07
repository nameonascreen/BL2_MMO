//! Lane V4-PSYSTYPES: the census of type-data emitters over a set of templates: by type-data class, how many
//! emitters and placed (or spawned) instances, their key properties as a value histogram, and the other module
//! classes those emitters hold. It reads the reader's model only; it draws nothing.

use std::collections::BTreeMap;

use ow_assets::particles::{ModuleDef, ParticleSystemDef, Value, distribution};

/// Properties shown per type-data class (the module's own; every other field is counted by name only).
pub const KEY_PROPERTIES: &[(&str, &[&str])] = &[
    ("TypeDataMesh", &["Mesh", "CastShadows", "DoCollisions", "MeshAlignment", "bOverrideMaterial", "AxisLockOption", "bCameraFacing", "CameraFacingUpAxisOption", "CameraFacingOption", "bApplyParticleRotationAsSpin"]),
    ("TypeDataMeshPhysX", &["Mesh", "CastShadows", "DoCollisions", "MeshAlignment", "bOverrideMaterial", "AxisLockOption", "PhysXParSys"]),
    ("TypeDataPhysX", &["PhysXParSys"]),
    (
        "TypeDataBeam2",
        &[
            "BeamMethod",
            "TextureTile",
            "TextureTileDistance",
            "Sheets",
            "MaxBeamCount",
            "Speed",
            "InterpolationPoints",
            "bAlwaysOn",
            "UpVectorStepSize",
            "BranchParentName",
            "Distance",
            "TaperMethod",
            "TaperFactor",
            "TaperScale",
            "RenderGeometry",
            "RenderDirectLine",
            "RenderLines",
            "RenderTessellation",
        ],
    ),
    ("TypeDataTrail2", &["TessellationFactor", "TessellationFactorDistance", "TessellationStrength", "TextureTile", "Sheets", "MaxTrailCount", "MaxParticleInTrailCount", "bClipSourceSegement", "bRenderGeometry", "bRenderSpawnPoints", "bRenderTangents", "bRenderTessellation", "DistanceTessellationStepSize", "TangentTessellationScalar"]),
    ("TypeDataRibbon", &["MaxTessellationBetweenParticles", "SheetsPerTrail", "MaxTrailCount", "MaxParticleInTrailCount", "bDeadTrailsOnDeactivate", "bDeadTrailsOnSourceLoss", "bClipSourceSegement", "bEnablePreviousTangentRecalculation", "bTangentRecalculationEveryFrame", "bSpawnInitialParticle", "RenderAxis", "TangentSpawningScalar", "bRenderGeometry", "bRenderSpawnPoints", "bRenderTangents", "bRenderTessellation", "TilingDistance", "DistanceTessellationStepSize", "bEnableTangentDiffInterpScale", "TangentTessellationScalar"]),
    ("TypeDataAnimTrail", &["bDeadTrailsOnDeactivate", "bEnablePreviousTangentRecalculation", "bTangentRecalculationEveryFrame", "TilingDistance", "DistanceTessellationStepSize", "TangentTessellationScalar", "bClipSourceSegement"]),
];

/// Module classes (prefix left off) whose every field is shown in the histogram: the type-specific modules.
pub fn typed_module(short: &str) -> bool {
    ["Beam", "Trail", "Mesh", "AnimTrail"].iter().any(|p| short.starts_with(p))
}

fn short_value(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f}"),
        Value::Bool(b) => b.to_string(),
        Value::Byte(b) => b.to_string(),
        Value::Enum(s) | Value::Name(s) => s.clone(),
        Value::Str(s) => format!("{s:?}"),
        Value::Object(None) => "None".into(),
        Value::Object(Some(o)) => o.path.rsplit('.').next().unwrap_or(&o.path).to_string(),
        Value::Struct { ty, fields } => {
            let inner: Vec<String> = fields.0.iter().map(|(n, v)| format!("{n}={}", short_value(v))).collect();
            format!("{ty}({})", inner.join(","))
        }
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().take(4).map(short_value).collect();
            let more = if items.len() > 4 { format!(",..{}", items.len()) } else { String::new() };
            format!("[{}{more}]", inner.join(","))
        }
        Value::Raw(n) => format!("<{n} raw>"),
        Value::Distribution(d) => {
            if d.source() == distribution::Source::Nothing {
                return "dist(none)".into();
            }
            let lo = d.eval(0.0, [0.0; 3]).unwrap_or_default();
            let hi = d.eval(0.0, [1.0; 3]).unwrap_or_default();
            let end = d.eval(1.0, [0.5; 3]).unwrap_or_default();
            let f = |v: [f32; 3]| match d.width {
                distribution::Width::Float => format!("{}", v[0]),
                distribution::Width::Vector => format!("({},{},{})", v[0], v[1], v[2]),
            };
            if lo == hi && end == lo { f(lo) } else { format!("{}..{} t1 {}", f(lo), f(hi), f(end)) }
        }
        _ => "?".into(),
    }
}

/// One class's tallies.
#[derive(Debug, Default)]
struct ClassTally {
    emitters: usize,
    /// Emitters times the instances of their template.
    instances: usize,
    templates: usize,
    /// `Property` → value → emitters.
    values: BTreeMap<String, BTreeMap<String, usize>>,
    /// Other module classes in those emitters' LOD 0, with counts.
    modules: BTreeMap<String, usize>,
}

fn tally_module(t: &mut ClassTally, m: &ModuleDef, keys: Option<&[&str]>) {
    let role = m.short_class().to_string();
    for (n, v) in &m.fields.0 {
        if ow_assets::particles::EDITOR_ONLY.iter().any(|e| e.eq_ignore_ascii_case(n)) || n == "bEnabled" {
            continue;
        }
        let shown = keys.is_none_or(|k| k.contains(&n.as_str()));
        if !shown {
            continue;
        }
        *t.values.entry(format!("{role}.{n}")).or_default().entry(short_value(v)).or_default() += 1;
    }
}

/// The census lines (prefixed `particle types`) over `templates`, each with how many instances place or spawn it.
/// Only LOD 0 is read, the LOD the simulator runs.
pub fn lines<'a>(what: &str, templates: impl IntoIterator<Item = (&'a ParticleSystemDef, usize)>) -> Vec<String> {
    let mut by_class: BTreeMap<String, ClassTally> = BTreeMap::new();
    let mut sprites = (0usize, 0usize);
    let mut seen_templates: BTreeMap<String, ()> = BTreeMap::new();
    for (def, count) in templates {
        let mut classes_here: BTreeMap<String, ()> = BTreeMap::new();
        for e in &def.emitters {
            let Some(lod) = e.lods.first() else { continue };
            let Some(td) = &lod.type_data else {
                if !e.cooked_out {
                    sprites.0 += 1;
                    sprites.1 += count;
                }
                continue;
            };
            let class = td.short_class().to_string();
            let t = by_class.entry(class.clone()).or_default();
            t.emitters += 1;
            t.instances += count;
            classes_here.insert(class.clone(), ());
            let keys = KEY_PROPERTIES.iter().find(|(c, _)| *c == class).map(|(_, k)| *k);
            tally_module(t, td, keys);
            let flags = [
                ("cooked out", e.cooked_out),
                ("LOD 0 disabled", !lod.enabled),
            ];
            for (n, on) in flags {
                if on {
                    *t.values.entry("emitter".into()).or_default().entry(n.into()).or_default() += 1;
                }
            }
            if let Some(req) = &lod.required {
                for n in ["ScreenAlignment", "bUseLocalSpace", "Material", "SortMode"] {
                    if let Some(v) = req.fields.get(n) {
                        *t.values.entry(format!("Required.{n}")).or_default().entry(short_value(v)).or_default() += 1;
                    }
                }
            }
            for m in &lod.modules {
                let short = m.short_class().to_string();
                let on = m.fields.bool("bEnabled").unwrap_or(true);
                *t.modules.entry(if on { short.clone() } else { format!("{short}(disabled)") }).or_default() += 1;
                if typed_module(&short) {
                    tally_module(t, m, None);
                }
            }
        }
        for c in classes_here.keys() {
            if let Some(t) = by_class.get_mut(c) {
                t.templates += 1;
            }
        }
        seen_templates.insert(def.path.clone(), ());
    }
    let mut out = vec![format!(
        "particle types {what}: {} templates; sprite emitters (no type data, not cooked out) {} ({} instances); type-data emitters by class: {}",
        seen_templates.len(),
        sprites.0,
        sprites.1,
        by_class
            .iter()
            .map(|(c, t)| format!("{c} {} emitters in {} templates ({} instances)", t.emitters, t.templates, t.instances))
            .collect::<Vec<_>>()
            .join(", ")
    )];
    for (c, t) in &by_class {
        let mods: Vec<String> = t.modules.iter().map(|(m, n)| format!("{m} {n}")).collect();
        out.push(format!("particle types {what} {c}: modules {}", mods.join(", ")));
        for (p, vals) in &t.values {
            let mut v: Vec<(&String, &usize)> = vals.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let shown: Vec<String> = v.iter().take(6).map(|(k, n)| format!("{k} x{n}")).collect();
            let more = if v.len() > 6 { format!(" (+{} more values)", v.len() - 6) } else { String::new() };
            out.push(format!("particle types {what} {c} {p}: {}{more}", shown.join("; ")));
        }
    }
    out
}
