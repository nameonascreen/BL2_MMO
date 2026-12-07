//! Owner: lane V4-PSYSREAD. Raw distributions (`RawDistributionFloat` / `RawDistributionVector`): the baked lookup
//! table with its header, the distribution object when the cooked package keeps one, the table's structural oracle,
//! and an evaluator. Notes on what is fitted and what is public UE3 behaviour are in `particles.rs`; all of it is
//! UNVERIFIED against the running game.

use super::tags::{Fields, Value};

/// Float or vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    Float,
    Vector,
}

impl Width {
    pub fn floats(self) -> usize {
        match self {
            Width::Float => 1,
            Width::Vector => 3,
        }
    }
}

/// UE3's `ERawDistributionOperation` (public UE3 names; the byte values observed in the packages are 1, 2 and 3,
/// research/particle_system.py). What 3 does differently from 2 in BL2 is UNVERIFIED.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Uninitialized,
    /// One value per entry.
    None,
    /// A low/high pair per entry, a random value between them.
    Random,
    /// A low/high pair per entry, one of the two (UE3's "extreme"; UNVERIFIED).
    Extreme,
    Other(u8),
}

impl Op {
    pub fn from_byte(b: u8) -> Op {
        match b {
            0 => Op::Uninitialized,
            1 => Op::None,
            2 => Op::Random,
            3 => Op::Extreme,
            b => Op::Other(b),
        }
    }
    fn from_value(v: Option<&Value>) -> Op {
        match v {
            Some(Value::Byte(b)) => Op::from_byte(*b),
            Some(Value::Enum(s)) => match s.as_str() {
                "RDO_Uninitialized" => Op::Uninitialized,
                "RDO_None" => Op::None,
                "RDO_Random" => Op::Random,
                "RDO_Extreme" => Op::Extreme,
                _ => Op::Other(255),
            },
            _ => Op::Uninitialized,
        }
    }
}

/// The table header and floats, as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct LookupTable {
    /// The `Type` byte, kept raw (bit 0x80 seen with pair tables whose range spans both halves; meaning UNVERIFIED).
    pub type_: u8,
    pub op: Op,
    pub elements: u8,
    pub chunk: u8,
    pub time_scale: f32,
    pub start_time: f32,
    pub values: Vec<f32>,
}

/// A curve point (`InterpCurvePointFloat` / `...Vector` / `...Vector2D` / `...TwoVectors`): the out value and
/// tangents are 1, 2, 3 or 6 floats.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvePoint {
    pub in_val: f32,
    pub out_val: Vec<f32>,
    pub arrive: Vec<f32>,
    pub leave: Vec<f32>,
    pub mode: String,
}

/// A distribution object's content, by class.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum DistributionObject {
    FloatConstant(f32),
    FloatUniform { min: f32, max: f32 },
    FloatConstantCurve(Vec<CurvePoint>),
    /// Points whose out value is (min, max).
    FloatUniformCurve(Vec<CurvePoint>),
    VectorConstant { value: [f32; 3], locked_axes: Option<String> },
    VectorUniform { min: [f32; 3], max: [f32; 3], locked_axes: Option<String>, use_extremes: bool },
    VectorConstantCurve { points: Vec<CurvePoint>, locked_axes: Option<String> },
    /// Points whose out value is (min xyz, max xyz).
    VectorUniformCurve { points: Vec<CurvePoint>, locked_axes: Option<String>, use_extremes: bool },
    /// `Distribution*ParticleParameter`: set by the owner at run time; `constant` when unset (UE3 behaviour,
    /// UNVERIFIED).
    Parameter { name: String, mode: String, input: [f32; 2], output: [[f32; 3]; 2], constant: [f32; 3] },
    /// A class this reader does not model.
    Other(String),
}

/// One raw distribution.
#[derive(Debug, Clone, PartialEq)]
pub struct RawDistribution {
    pub width: Width,
    pub table: LookupTable,
    /// The `Distribution` object's path and class, when the reference is set.
    pub object_path: Option<String>,
    pub object_class: Option<String>,
    /// Its content, when it resolved and read.
    pub object: Option<DistributionObject>,
    /// Why the object did not read, when set and unread.
    pub object_error: Option<String>,
}

/// Where a value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Table,
    Object,
    Nothing,
}

impl RawDistribution {
    /// The typed form of a `RawDistribution*` struct's merged fields (the object is filled in by the caller).
    pub fn from_fields(width: Width, f: &Fields) -> RawDistribution {
        let byte = |n: &str| match f.get(n) {
            Some(Value::Byte(b)) => *b,
            Some(Value::Int(i)) => *i as u8,
            _ => 0,
        };
        let values = match f.get("LookupTable") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_f32).collect(),
            _ => Vec::new(),
        };
        RawDistribution {
            width,
            table: LookupTable {
                type_: byte("Type"),
                op: Op::from_value(f.get("Op")),
                elements: byte("LookupTableNumElements"),
                chunk: byte("LookupTableChunkSize"),
                time_scale: f.f32("LookupTableTimeScale").unwrap_or(0.0),
                start_time: f.f32("LookupTableStartTime").unwrap_or(0.0),
                values,
            },
            object_path: f.object("Distribution").map(|o| o.path.clone()),
            object_class: None,
            object: None,
            object_error: None,
        }
    }

    /// Whether the baked table is present and meets [`check_layout`].
    pub fn table_usable(&self) -> bool {
        !self.table.values.is_empty() && check_layout(&self.table, self.width).is_empty()
    }

    /// What [`Self::eval`] reads: the table when usable, else a modelled object.
    pub fn source(&self) -> Source {
        if self.table_usable() {
            Source::Table
        } else if self.object.as_ref().is_some_and(|o| !matches!(o, DistributionObject::Other(_))) {
            Source::Object
        } else {
            Source::Nothing
        }
    }

    /// The value at time `t` (for a particle, its relative age 0..1; for an emitter, its time; which applies is
    /// the module's business), with `random` the per-axis random fractions in 0..1 for the random kinds (a float
    /// distribution uses `random[0]`). `None` when neither the table nor the object gives a value. Always 3 floats;
    /// a float distribution fills all three with its value.
    pub fn eval(&self, t: f32, random: [f32; 3]) -> Option<[f32; 3]> {
        let w = self.width.floats();
        let raw = match self.source() {
            Source::Table => table_value(&self.table, w, t, random)?,
            Source::Object => object_value(self.object.as_ref()?, t, random)?,
            Source::Nothing => return None,
        };
        Some(if w == 1 { [raw[0]; 3] } else { [raw[0], raw[1], raw[2]] })
    }

    pub fn eval_float(&self, t: f32, random: f32) -> Option<f32> {
        self.eval(t, [random; 3]).map(|v| v[0])
    }

    pub fn eval_vector(&self, t: f32, random: [f32; 3]) -> Option<[f32; 3]> {
        self.eval(t, random)
    }

    /// A short kind name for the census: `table:<op>:<constant|curve>` or `object:<class>` or `none`.
    pub fn kind(&self) -> String {
        match self.source() {
            Source::Table => {
                let n = entry_count(&self.table);
                let op = match self.table.op {
                    Op::None => "one".to_string(),
                    Op::Random => "random".into(),
                    Op::Extreme => "extreme".into(),
                    Op::Uninitialized => "op0".into(),
                    Op::Other(b) => format!("op{b}"),
                };
                let curve = if self.table.time_scale != 0.0 && n > 1 { "curve" } else { "constant" };
                format!("table:{op}:{curve}")
            }
            _ => match (&self.object_class, self.table.values.is_empty()) {
                (Some(c), _) => format!("object:{c}"),
                (None, true) => "none".into(),
                (None, false) => "table:failed-check".into(),
            },
        }
    }
}

/// Where both a usable table and a modelled distribution object are present (not a parameter): the largest
/// difference between the table's entries and the object evaluated at each entry's time, with random fractions 0 and
/// 1 (low and high of a pair). `None` when the pair is not both present. The research reader's oracle.
pub fn table_vs_object(d: &RawDistribution) -> Option<f32> {
    let o = d.object.as_ref()?;
    if !d.table_usable() || matches!(o, DistributionObject::Other(_) | DistributionObject::Parameter { .. }) {
        return None;
    }
    let t = &d.table;
    let n = entry_count(t);
    let mut worst = 0.0f32;
    for k in 0..n {
        let time = if t.time_scale != 0.0 { t.start_time + k as f32 / t.time_scale } else { 0.0 };
        for r in [0.0f32, 1.0] {
            let a = table_value(t, d.width.floats(), time, [r; 3])?;
            let b = object_value(o, time, [r; 3])?;
            for (x, y) in a.iter().zip(&b) {
                worst = worst.max((x - y).abs());
            }
        }
    }
    Some(worst)
}

/// The number of whole entries after the two range floats (0 when the chunk size is 0).
pub fn entry_count(t: &LookupTable) -> usize {
    let chunk = usize::from(t.chunk);
    if chunk == 0 || t.values.len() < 2 {
        0
    } else {
        (t.values.len() - 2) / chunk
    }
}

/// The structural oracle of one baked table (research/particle_system.py `check_table`, ported): the layout part
/// ([`check_layout`]) and the range header part ([`check_range`]). Empty: consistent.
pub fn check_table(t: &LookupTable, width: Width) -> Vec<String> {
    let mut fails = check_layout(t, width);
    if fails.is_empty() {
        fails.extend(check_range(t, width));
    }
    fails
}

/// The layout: the chunk is `elements x width`; the floats split into 2 range floats plus whole entries; more than
/// one entry needs a time scale, except the two-entry form constants and pairs are baked in. A table that fails
/// this is not evaluated.
pub fn check_layout(t: &LookupTable, width: Width) -> Vec<String> {
    let mut fails = Vec::new();
    let v = &t.values;
    let (chunk, elems, w) = (usize::from(t.chunk), usize::from(t.elements), width.floats());
    if v.is_empty() {
        return vec!["empty table".into()];
    }
    if chunk == 0 {
        return vec!["chunk size 0".into()];
    }
    if chunk != elems * w {
        fails.push(format!("chunk {chunk} is not elements {elems} x width {w}"));
    }
    if v.len() < 2 + chunk || (v.len() - 2) % chunk != 0 {
        fails.push(format!("{} values do not split into 2 + n x {chunk}", v.len()));
        return fails;
    }
    let count = (v.len() - 2) / chunk;
    if t.time_scale == 0.0 && count != 2 {
        fails.push(format!("{count} entries without a time scale"));
    }
    fails
}

/// The range header (call on a table that meets [`check_layout`]): for one value per entry the two range floats
/// bound the entries; for a pair they equal (min of the lows, max of the highs) or the span over both halves. A
/// pair whose range only bounds the entries is reported as `pair range wider than the entries` (seen in the census;
/// meaning UNVERIFIED). The evaluator does not read the range, so a failure here does not stop evaluation.
pub fn check_range(t: &LookupTable, width: Width) -> Vec<String> {
    let v = &t.values;
    let (chunk, elems, w) = (usize::from(t.chunk), usize::from(t.elements), width.floats());
    let count = entry_count(t);
    let body: Vec<&[f32]> = (0..count).map(|k| &v[2 + k * chunk..2 + (k + 1) * chunk]).collect();
    let eps = 1e-4 * v.iter().fold(1.0f32, |m, x| m.max(x.abs()));
    let all_min = body.iter().flat_map(|e| e.iter()).fold(f32::INFINITY, |m, x| m.min(*x));
    let all_max = body.iter().flat_map(|e| e.iter()).fold(f32::NEG_INFINITY, |m, x| m.max(*x));
    let bounds = v[0] <= all_min + eps && v[1] >= all_max - eps;
    if elems == 2 && chunk == 2 * w {
        let lo = body.iter().flat_map(|e| e[..w].iter()).fold(f32::INFINITY, |m, x| m.min(*x));
        let hi = body.iter().flat_map(|e| e[w..].iter()).fold(f32::NEG_INFINITY, |m, x| m.max(*x));
        let pair = (v[0] - lo).abs() <= eps && (v[1] - hi).abs() <= eps;
        let span = (v[0] - all_min).abs() <= eps && (v[1] - all_max).abs() <= eps;
        if pair || span {
            Vec::new()
        } else if bounds {
            vec![format!("pair range wider than the entries ({}, {} around {all_min}, {all_max})", v[0], v[1])]
        } else {
            vec![format!("pair range ({}, {}) is neither (min low {lo}, max high {hi}) nor the span", v[0], v[1])]
        }
    } else if !bounds {
        vec![format!("range ({}, {}) does not bound the entries ({all_min}, {all_max})", v[0], v[1])]
    } else {
        Vec::new()
    }
}

/// The entry-sized value of a table at `t`: linear between neighbouring entries, clamped at both ends (UE3's
/// lookup, public behaviour; UNVERIFIED for BL2), then the pair resolved by `op`.
fn table_value(t: &LookupTable, w: usize, time: f32, random: [f32; 3]) -> Option<Vec<f32>> {
    let chunk = usize::from(t.chunk);
    let n = entry_count(t);
    if n == 0 {
        return None;
    }
    let entry = |k: usize| &t.values[2 + k * chunk..2 + (k + 1) * chunk];
    let raw: Vec<f32> = if n == 1 || t.time_scale == 0.0 {
        entry(0).to_vec()
    } else {
        let x = ((time - t.start_time) * t.time_scale).max(0.0);
        let i = (x.floor() as usize).min(n - 1);
        if i >= n - 1 {
            entry(n - 1).to_vec()
        } else {
            let a = x - i as f32;
            entry(i).iter().zip(entry(i + 1)).map(|(p, q)| p + (q - p) * a).collect()
        }
    };
    if raw.len() >= 2 * w && t.elements == 2 {
        let (lo, hi) = raw.split_at(w);
        return Some(pick(lo, &hi[..w], random, t.op == Op::Extreme));
    }
    Some(raw[..w.min(raw.len())].to_vec())
}

fn pick(lo: &[f32], hi: &[f32], random: [f32; 3], extreme: bool) -> Vec<f32> {
    lo.iter()
        .zip(hi)
        .enumerate()
        .map(|(k, (a, b))| {
            let r = random[k.min(2)];
            if extreme {
                if r > 0.5 { *b } else { *a }
            } else {
                a + (b - a) * r
            }
        })
        .collect()
}

/// An `InterpCurve`'s value at `x`: clamped at the ends; constant, linear or cubic Hermite with the stored tangents
/// (UE3's curve modes, public behaviour; every `CIM_Curve*` mode is evaluated as Hermite with its stored tangents).
pub fn eval_curve(points: &[CurvePoint], x: f32) -> Option<Vec<f32>> {
    let first = points.first()?;
    if points.len() == 1 || x <= first.in_val {
        return Some(first.out_val.clone());
    }
    let last = points.last()?;
    if x >= last.in_val {
        return Some(last.out_val.clone());
    }
    for pair in points.windows(2) {
        let (p, q) = (&pair[0], &pair[1]);
        if x >= p.in_val && x < q.in_val {
            let d = q.in_val - p.in_val;
            if d <= 0.0 {
                return Some(q.out_val.clone());
            }
            let a = (x - p.in_val) / d;
            return Some(match p.mode.as_str() {
                "CIM_Constant" => p.out_val.clone(),
                "CIM_Linear" => p.out_val.iter().zip(&q.out_val).map(|(y0, y1)| y0 + (y1 - y0) * a).collect(),
                _ => {
                    let (a2, a3) = (a * a, a * a * a);
                    let (h00, h10, h01, h11) = (2.0 * a3 - 3.0 * a2 + 1.0, a3 - 2.0 * a2 + a, -2.0 * a3 + 3.0 * a2, a3 - a2);
                    (0..p.out_val.len())
                        .map(|k| {
                            let t0 = p.leave.get(k).copied().unwrap_or(0.0);
                            let t1 = q.arrive.get(k).copied().unwrap_or(0.0);
                            h00 * p.out_val[k] + h10 * d * t0 + h01 * q.out_val.get(k).copied().unwrap_or(0.0) + h11 * d * t1
                        })
                        .collect()
                }
            });
        }
    }
    Some(last.out_val.clone())
}

/// UE3's `EDistributionVectorLockFlags` applied to a vector (public behaviour; UNVERIFIED for BL2).
fn lock(v: [f32; 3], axes: Option<&str>) -> [f32; 3] {
    match axes {
        Some("EDVLF_XY") => [v[0], v[0], v[2]],
        Some("EDVLF_XZ") => [v[0], v[1], v[0]],
        Some("EDVLF_YZ") => [v[0], v[1], v[1]],
        Some("EDVLF_XYZ") => [v[0], v[0], v[0]],
        _ => v,
    }
}

fn v3(s: &[f32]) -> [f32; 3] {
    [s.first().copied().unwrap_or(0.0), s.get(1).copied().unwrap_or(0.0), s.get(2).copied().unwrap_or(0.0)]
}

fn object_value(o: &DistributionObject, t: f32, random: [f32; 3]) -> Option<Vec<f32>> {
    use DistributionObject as D;
    Some(match o {
        D::FloatConstant(c) => vec![*c],
        D::FloatUniform { min, max } => vec![min + (max - min) * random[0]],
        D::FloatConstantCurve(points) => eval_curve(points, t)?[..1].to_vec(),
        D::FloatUniformCurve(points) => {
            let v = eval_curve(points, t)?;
            pick(&v[..1], &v[1..2], random, false)
        }
        D::VectorConstant { value, locked_axes } => lock(*value, locked_axes.as_deref()).to_vec(),
        D::VectorUniform { min, max, locked_axes, use_extremes } => {
            let r = lock(random, locked_axes.as_deref());
            lock(v3(&pick(min, max, r, *use_extremes)), locked_axes.as_deref()).to_vec()
        }
        D::VectorConstantCurve { points, locked_axes } => lock(v3(&eval_curve(points, t)?), locked_axes.as_deref()).to_vec(),
        D::VectorUniformCurve { points, locked_axes, use_extremes } => {
            let v = eval_curve(points, t)?;
            if v.len() < 6 {
                return None;
            }
            let r = lock(random, locked_axes.as_deref());
            lock(v3(&pick(&v[..3], &v[3..6], r, *use_extremes)), locked_axes.as_deref()).to_vec()
        }
        D::Parameter { constant, .. } => constant.to_vec(),
        D::Other(_) => return None,
    })
}

fn floats_of(v: Option<&Value>) -> Vec<f32> {
    match v {
        Some(Value::Float(f)) => vec![*f],
        Some(Value::Struct { ty, fields }) => match ty.as_str() {
            "Vector" => fields.get("X").map(|_| vec![fields.f32("X").unwrap_or(0.0), fields.f32("Y").unwrap_or(0.0), fields.f32("Z").unwrap_or(0.0)]).unwrap_or_default(),
            "Vector2D" => vec![fields.f32("X").unwrap_or(0.0), fields.f32("Y").unwrap_or(0.0)],
            // TwoVectors: tagged v1, v2 when not a fixed layout.
            _ => {
                let mut out = floats_of(fields.get("v1"));
                out.extend(floats_of(fields.get("v2")));
                out
            }
        },
        _ => Vec::new(),
    }
}

/// The points of an `InterpCurve*` struct value (its `Points` array).
pub fn curve_points(curve: Option<&Value>, width: usize) -> Vec<CurvePoint> {
    let Some(Value::Array(items)) = curve.and_then(Value::as_fields).and_then(|f| f.get("Points")) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(Value::as_fields)
        .map(|p| {
            let pad = |mut v: Vec<f32>| {
                v.resize(width, 0.0);
                v
            };
            CurvePoint {
                in_val: p.f32("InVal").unwrap_or(0.0),
                out_val: pad(floats_of(p.get("OutVal"))),
                arrive: pad(floats_of(p.get("ArriveTangent"))),
                leave: pad(floats_of(p.get("LeaveTangent"))),
                mode: p.text("InterpMode").unwrap_or("CIM_Linear").to_string(),
            }
        })
        .collect()
}

/// The typed content of a distribution object of `class` with effective values `f`.
pub fn object_from(class: &str, f: &Fields) -> DistributionObject {
    use DistributionObject as D;
    let vec_of = |n: &str| f.get(n).and_then(Value::as_vector).unwrap_or([0.0; 3]);
    let locked = || {
        if f.bool("bLockAxes").unwrap_or(false) {
            f.text("LockedAxes").map(str::to_string)
        } else {
            None
        }
    };
    let extremes = f.bool("bUseExtremes").unwrap_or(false);
    match class {
        "DistributionFloatConstant" => D::FloatConstant(f.f32("Constant").unwrap_or(0.0)),
        "DistributionFloatUniform" => D::FloatUniform { min: f.f32("Min").unwrap_or(0.0), max: f.f32("Max").unwrap_or(0.0) },
        "DistributionFloatConstantCurve" => D::FloatConstantCurve(curve_points(f.get("ConstantCurve"), 1)),
        "DistributionFloatUniformCurve" => D::FloatUniformCurve(curve_points(f.get("ConstantCurve"), 2)),
        "DistributionVectorConstant" => D::VectorConstant { value: vec_of("Constant"), locked_axes: locked() },
        "DistributionVectorUniform" => D::VectorUniform { min: vec_of("Min"), max: vec_of("Max"), locked_axes: locked(), use_extremes: extremes },
        "DistributionVectorConstantCurve" => D::VectorConstantCurve { points: curve_points(f.get("ConstantCurve"), 3), locked_axes: locked() },
        "DistributionVectorUniformCurve" => D::VectorUniformCurve { points: curve_points(f.get("ConstantCurve"), 6), locked_axes: locked(), use_extremes: extremes },
        "DistributionFloatParticleParameter" | "DistributionVectorParticleParameter" => {
            let vector = class.contains("Vector");
            let three = |n: &str| if vector { vec_of(n) } else { [f.f32(n).unwrap_or(0.0); 3] };
            let mode = if vector {
                f.text("ParamModes").or(f.text("ParamMode")).unwrap_or("DPM_Normal")
            } else {
                f.text("ParamMode").unwrap_or("DPM_Normal")
            };
            D::Parameter {
                name: f.text("ParameterName").unwrap_or("None").to_string(),
                mode: mode.to_string(),
                input: [f.f32("MinInput").unwrap_or(0.0), f.f32("MaxInput").unwrap_or(0.0)],
                output: [three("MinOutput"), three("MaxOutput")],
                constant: three("Constant"),
            }
        }
        other => D::Other(other.to_string()),
    }
}

/// A deterministic random fraction in `[0, 1)` for seed and stream (SplitMix32-style mixing; the host's own, not the
/// game's random stream).
pub fn seeded_random(seed: u32, stream: u32) -> f32 {
    let mut z = seed.wrapping_mul(0x9E37_79B9) ^ stream.wrapping_mul(0x85EB_CA6B).rotate_left(13);
    z = (z ^ (z >> 16)).wrapping_mul(0x7FEB_352D);
    z = (z ^ (z >> 15)).wrapping_mul(0x846C_A68B);
    z ^= z >> 16;
    (z >> 8) as f32 / (1u32 << 24) as f32
}
