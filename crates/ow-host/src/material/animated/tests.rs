//! Lane V1-ANIM: synthetic tests (invented values only).

use super::*;

fn clock(start: f32, rate: f32, length: f32, looping: bool) -> Clock {
    Clock { start, rate, length, looping, normalize: false, pause_at: None }
}

fn linear(points: &[(f32, f32)]) -> Curve {
    Curve {
        keys: points
            .iter()
            .map(|&(t, v)| Key { time: t, value: [v, 0.0, 0.0], arrive: [0.0; 3], leave: [0.0; 3], mode: Mode::Linear })
            .collect(),
        broken: false,
    }
}

fn driver(parameter: &str, curve: Curve, clock: Clock) -> Driver {
    Driver {
        source: Source::TimeVarying { instance: "Pkg.Inst".into() },
        parameter: parameter.into(),
        vector: false,
        curve,
        clock,
        gate: None,
    }
}

#[test]
fn clock_wraps_when_looping_and_holds_otherwise() {
    let c = clock(10.0, 0.5, 40.0, true);
    assert_eq!(c.input(0.0), 10.0);
    assert!((c.input(100.0) - 20.0).abs() < 1e-4); // 10 + 50 = 60, wrapped by 40
    let held = clock(10.0, 0.5, 40.0, false);
    assert_eq!(held.input(100.0), 40.0);
    let normalized = Clock { normalize: true, ..clock(0.0, 1.0, 4.0, true) };
    assert!((normalized.input(5.0) - 0.25).abs() < 1e-6);
    let no_length = clock(2.0, 1.0, 0.0, true);
    assert_eq!(no_length.input(3.0), 5.0);
}

#[test]
fn gate_takes_the_last_key_round_the_loop() {
    let gate = Gate { master: clock(0.0, 1.0, 100.0, true), keys: vec![(60.0, false), (10.0, true)], by: "Op".into() };
    assert!(!gate.playing(0.0), "before the first key the last key of the loop holds");
    assert!(gate.playing(10.0));
    assert!(gate.playing(59.0));
    assert!(!gate.playing(75.0));
    let once = Gate { master: clock(0.0, 1.0, 100.0, false), keys: vec![(10.0, true)], by: "Op".into() };
    assert!(!once.playing(5.0));
    let mut d = driver("p", linear(&[(0.0, 3.0)]), clock(0.0, 1.0, 5.0, true));
    d.gate = Some(gate);
    assert_eq!(d.value(0.0), None);
    assert_eq!(d.value(20.0), Some([3.0, 0.0, 0.0]));
}

#[test]
fn curve_reads_from_package_props() {
    let point = |t: f32, v: f32, mode: &str| {
        PropValue::Struct {
            ty: "InterpCurvePointFloat".into(),
            fields: vec![
                PropEntry::new("InVal", 0, PropValue::Float(t), None),
                PropEntry::new("OutVal", 0, PropValue::Float(v), None),
                PropEntry::new("InterpMode", 0, PropValue::Enum(mode.into()), None),
            ],
            start: 0,
        }
    };
    let fields = vec![PropEntry::new("Points", 0, PropValue::Array(vec![point(0.0, 2.0, "CIM_Linear"), point(4.0, 6.0, "CIM_Constant")]), None)];
    let c = curve_from_props(&fields).expect("curve");
    assert_eq!(c.keys.len(), 2);
    assert!((c.eval(1.0)[0] - 3.0).abs() < 1e-6);
    assert_eq!(c.eval(9.0)[0], 6.0);
    let unordered = vec![PropEntry::new("Points", 0, PropValue::Array(vec![point(4.0, 1.0, "CIM_Linear"), point(1.0, 1.0, "CIM_Linear")]), None)];
    assert!(curve_from_props(&unordered).is_err());
    let no_mode = vec![PropEntry::new(
        "Points",
        0,
        PropValue::Array(vec![PropValue::Struct {
            ty: "InterpCurvePointFloat".into(),
            fields: vec![PropEntry::new("OutVal", 0, PropValue::Float(1.0), None)],
            start: 0,
        }]),
        None,
    )];
    assert!(curve_from_props(&no_mode).is_err());
    assert!(mode_of("CIM_Unknown").is_err());
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

#[test]
fn writes_cover_sky_tint_and_emissive() {
    let sky = SlotAnimation {
        writes: vec![
            (driver("Time_of_Day", linear(&[(0.0, 64.0), (10.0, 128.0)]), clock(0.0, 1.0, 10.0, true)), Target::Sky(0)),
            (driver("sky_brightness", linear(&[(0.0, 2.0)]), clock(0.0, 1.0, 10.0, true)), Target::Sky(1)),
        ],
        unused: Vec::new(),
    };
    let tinted = SlotAnimation {
        writes: vec![(
            driver("p_Tint", linear(&[(0.0, 1.0), (2.0, 3.0)]), clock(0.0, 1.0, 0.0, false)),
            Target::TintRatio { tint: [0.5, 0.5, 0.0], at: [1.0, 1.0, 1.0] },
        )],
        unused: Vec::new(),
    };
    let glowing = SlotAnimation {
        writes: vec![(
            driver("p_Glow", linear(&[(0.0, 0.0)]), clock(0.0, 1.0, 0.0, false)),
            Target::EmissiveRatio { at: [2.0; 3], scalar: true },
        )],
        unused: Vec::new(),
    };
    let plan = PlanAnimated { slots: vec![Some(sky), None, Some(tinted), Some(glowing)] };
    assert_eq!(plan.animated_slots(), 3);
    let writes = plan.writes_at(5.0, &|_| [1.0, 0.5, 0.25, 1.0, 0.0, 0.0, 0.0, 0.0]);
    let at = |slot: usize, offset: usize| writes.iter().find(|w| w.0 == slot && w.1 == offset).map(|w| floats(&w.2));
    assert_eq!(at(0, SKY_OFFSET), Some(vec![96.0 / super::super::SKY_TIME_AXIS]));
    assert_eq!(at(0, SKY_OFFSET + 4), Some(vec![2.0]));
    // t 5 is past the non-looping curve's last key (value 3): the tint triples where its static value was 1.
    assert_eq!(at(2, super::super::params::TINT_OFFSET), Some(vec![1.5, 1.5, 0.0, 1.0]));
    assert_eq!(at(3, super::super::emissive::EMISSIVE_OFFSET), Some(vec![0.0, 0.0, 0.0]));
    assert!(writes.iter().all(|w| w.0 != 1));
}

#[test]
fn motion_names_are_counted_not_panels() {
    assert!(is_motion_name("p_PanSpeed"));
    assert!(is_motion_name("Cloud_channel_A_Pan_Speed"));
    assert!(is_motion_name("p_moonRotation"));
    assert!(!is_motion_name("p_PanelBrightness"));
    assert!(!is_motion_name("p_DiffMod"));
}

/// BL2_MMO fork (decision 2026-12-14-02), invented values: a clock with a pause key stops there, also one loop later
/// when it starts past the key.
#[test]
fn a_day_night_clock_stops_at_its_pause_key() {
    let c = Clock { pause_at: Some(0.5), ..clock(0.0, 0.1, 200.0, true) };
    assert!((c.input(2.0) - 0.2).abs() < 1e-6);
    assert!((c.input(1000.0) - 0.5).abs() < 1e-6);
    let late = Clock { pause_at: Some(0.5), ..clock(150.0, 1.0, 200.0, true) };
    assert!((late.input(10.0) - 160.0).abs() < 1e-4);
    assert!((late.input(1000.0) - 0.5).abs() < 1e-4);
}
