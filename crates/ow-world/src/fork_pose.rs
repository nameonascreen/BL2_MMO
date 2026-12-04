//! Owner: BL2_MMO fork. `SetBase`'s relative pose on a turned base (NATIVE_ACTOR_SETBASE.md section 3, step 8), which
//! upstream refuses (`HARD_ATTACH`, `TURNED`): the rigid transform maths of the stock engine (rotation matrices of
//! rotators in 65536 units per turn, `FMatrix::Rotator` back), the same maths as the fork's Matinee runtime. Only under
//! the host's fork switch (`crate::fork_spawn::SpawnFallbacks`) and only for a base whose `DrawScale x DrawScale3D` is
//! finite and non-zero on every axis (its `PrePivot` taken into the inverse); any other base keeps upstream's refusals. AI-assisted (Claude Code, BL2_MMO fork).
//! **UNVERIFIED**: the note reads the computation's shape ("the full inverse of the base's transform", "the rotation
//! expressed in the base's frame"), not its numbers.

use ow_core::num;
use ow_object::value::Value;
use ow_vm::api::Vm;

const UNIT: f64 = std::f64::consts::PI / 32768.0;

type M3 = [[f64; 3]; 3];

fn sin_cos(a: f64) -> (f64, f64) {
    (num::sin_f64(a), num::cos_f64(a))
}

/// The rotation matrix of a rotator (rows: the X, Y, Z axes), stock UE3 `FRotationMatrix`.
pub fn matrix(pitch: i32, yaw: i32, roll: i32) -> M3 {
    let (sp, cp) = sin_cos(f64::from(pitch) * UNIT);
    let (sy, cy) = sin_cos(f64::from(yaw) * UNIT);
    let (sr, cr) = sin_cos(f64::from(roll) * UNIT);
    [
        [cp * cy, cp * sy, sp],
        [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
        [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `a * b^T` (row-vector convention: the rotation `a` expressed in `b`'s frame).
fn mul_transpose(a: &M3, b: &M3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = dot(a[i], b[j]);
        }
    }
    m
}

/// The rotator of a rotation matrix (stock UE3 `FMatrix::Rotator`), rounded to rotator units.
pub fn rotator(m: &M3) -> (i32, i32, i32) {
    let (x, y, z) = (m[0], m[1], m[2]);
    let to_units = |rad: f64| num::trunc_i32_f64(num::round_half_even(rad / UNIT));
    let p = to_units(num::atan2_f64(x[2], num::sqrt_f64(x[0] * x[0] + x[1] * x[1])));
    let yw = to_units(num::atan2_f64(x[1], x[0]));
    let s = matrix(p, yw, 0);
    let r = to_units(num::atan2_f64(dot(z, s[1]), dot(y, s[1])));
    (p, yw, r)
}

/// The receiver's location in the base's frame: the inverse of the stock actor-to-world transform (translate by
/// `-PrePivot`, scale by `scale` per axis, rotate, translate by the base's `Location`), so
/// `((L - B) R^T) / scale + PrePivot`. `scale` is `DrawScale x DrawScale3D`; every part non-zero (the caller checks).
pub fn local_location(base_rot: (i32, i32, i32), base: [f64; 3], location: [f64; 3], scale: [f64; 3], pivot: [f64; 3]) -> [f64; 3] {
    let m = matrix(base_rot.0, base_rot.1, base_rot.2);
    let d = [location[0] - base[0], location[1] - base[1], location[2] - base[2]];
    let r = [dot(d, m[0]), dot(d, m[1]), dot(d, m[2])];
    [r[0] / scale[0] + pivot[0], r[1] / scale[1] + pivot[1], r[2] / scale[2] + pivot[2]]
}

/// The receiver's rotation in the base's frame.
pub fn local_rotation(base_rot: (i32, i32, i32), rot: (i32, i32, i32)) -> (i32, i32, i32) {
    let b = matrix(base_rot.0, base_rot.1, base_rot.2);
    let r = matrix(rot.0, rot.1, rot.2);
    rotator(&mul_transpose(&r, &b))
}

/// Whether the fork rule applies in `vm` (the host's switch).
pub fn on(vm: &Vm) -> bool {
    vm.parity == ow_core::ParityMode::Off && vm.service::<crate::fork_spawn::SpawnFallbacks>().is_some()
}

/// A vector struct's three floats.
pub fn vector(v: &Value) -> Option<[f64; 3]> {
    let s = v.as_struct()?;
    match s.fields.as_slice() {
        [Value::Float(x), Value::Float(y), Value::Float(z), ..] => Some([f64::from(*x), f64::from(*y), f64::from(*z)]),
        _ => None,
    }
}

/// A rotator struct's three ints (Pitch, Yaw, Roll in field order).
pub fn rotation(v: &Value) -> Option<(i32, i32, i32)> {
    let s = v.as_struct()?;
    match s.fields.as_slice() {
        [Value::Int(p), Value::Int(y), Value::Int(r), ..] => Some((*p, *y, *r)),
        _ => None,
    }
}

/// `v` (a vector struct value) with its three floats replaced.
pub fn with_vector(v: &Value, x: [f64; 3]) -> Value {
    let mut out = v.clone();
    if let Value::Struct(s) = &mut out {
        let s = std::rc::Rc::make_mut(s);
        for (k, f) in s.fields.iter_mut().take(3).enumerate() {
            #[allow(clippy::cast_possible_truncation)]
            {
                *f = Value::Float(x[k] as f32);
            }
        }
    }
    out
}

/// `v` (a rotator struct value) with its three ints replaced.
pub fn with_rotation(v: &Value, r: (i32, i32, i32)) -> Value {
    let mut out = v.clone();
    if let Value::Struct(s) = &mut out {
        let s = std::rc::Rc::make_mut(s);
        for (k, f) in s.fields.iter_mut().take(3).enumerate() {
            *f = Value::Int([r.0, r.1, r.2][k]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yawed_base_expresses_a_point_in_its_frame() {
        // A base turned a quarter turn left (yaw 16384): a point 10 units along world Y is 10 along its local X.
        let l = local_location((0, 16384, 0), [0.0; 3], [0.0, 10.0, 0.0], [1.0; 3], [0.0; 3]);
        assert!((l[0] - 10.0).abs() < 1e-6 && l[1].abs() < 1e-6, "{l:?}");
        assert_eq!(local_rotation((0, 16384, 0), (0, 16384, 0)), (0, 0, 0));
        assert_eq!(local_rotation((0, 8192, 0), (0, 16384, 0)), (0, 8192, 0));
    }
}
