//! Matriks 4×4 (baris-mayor, vektor kolom) untuk transformasi node FBX.
use std::collections::HashMap;

pub type Matrix = [[f64; 4]; 4];

pub const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn translation(v: [f64; 3]) -> Matrix {
    let mut m = IDENTITY;
    for k in 0..3 {
        m[k][3] = v[k];
    }
    m
}

fn scaling(v: [f64; 3]) -> Matrix {
    let mut m = IDENTITY;
    for k in 0..3 {
        m[k][k] = v[k];
    }
    m
}

fn axis(axis: usize, degrees: f64) -> Matrix {
    let (s, c) = degrees.to_radians().sin_cos();
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = IDENTITY;
    m[a][a] = c;
    m[b][b] = c;
    m[a][b] = -s;
    m[b][a] = s;
    m
}

/// Sudut Euler dalam derajat; `order` mengikuti `RotationOrder` FBX (0 = XYZ, X diterapkan dulu).
fn rotation(v: [f64; 3], order: i64) -> Matrix {
    let sequence: [usize; 3] = match order {
        1 => [0, 2, 1],
        2 => [1, 2, 0],
        3 => [1, 0, 2],
        4 => [2, 0, 1],
        5 => [2, 1, 0],
        _ => [0, 1, 2],
    };
    sequence
        .iter()
        .fold(IDENTITY, |m, &k| multiply(&axis(k, v[k]), &m))
}

/// Kebalikan matriks rotasi murni.
fn transpose(m: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

type Properties<'a> = HashMap<&'a [u8], Vec<f64>>;

fn vector(p: &Properties, name: &str, default: f64) -> [f64; 3] {
    match p.get(name.as_bytes()).map(Vec::as_slice) {
        Some([x, y, z, ..]) => [*x, *y, *z],
        _ => [default; 3],
    }
}

/// Transformasi lokal menurut rumus FBX SDK:
/// T·Roff·Rp·Rpre·R·Rpost⁻¹·Rp⁻¹·Soff·Sp·S·Sp⁻¹.
pub fn local(p: &Properties) -> Matrix {
    let order = p
        .get(b"RotationOrder".as_slice())
        .and_then(|v| v.first())
        .map_or(0, |v| *v as i64);
    let rotation_pivot = vector(p, "RotationPivot", 0.0);
    let scaling_pivot = vector(p, "ScalingPivot", 0.0);
    [
        translation(vector(p, "Lcl Translation", 0.0)),
        translation(vector(p, "RotationOffset", 0.0)),
        translation(rotation_pivot),
        rotation(vector(p, "PreRotation", 0.0), 0),
        rotation(vector(p, "Lcl Rotation", 0.0), order),
        transpose(&rotation(vector(p, "PostRotation", 0.0), 0)),
        translation(rotation_pivot.map(|v| -v)),
        translation(vector(p, "ScalingOffset", 0.0)),
        translation(scaling_pivot),
        scaling(vector(p, "Lcl Scaling", 1.0)),
        translation(scaling_pivot.map(|v| -v)),
    ]
    .iter()
    .fold(IDENTITY, |m, next| multiply(&m, next))
}

/// Transformasi geometri hanya berlaku pada mesh milik node, tidak diwariskan ke anak.
pub fn geometric(p: &Properties) -> Matrix {
    let t = translation(vector(p, "GeometricTranslation", 0.0));
    let r = rotation(vector(p, "GeometricRotation", 0.0), 0);
    let s = scaling(vector(p, "GeometricScaling", 1.0));
    multiply(&multiply(&t, &r), &s)
}

pub fn point(m: &Matrix, p: [f64; 3]) -> [f32; 3] {
    std::array::from_fn(|r| (m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3]) as f32)
}

pub fn determinant(m: &Matrix) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// Invers-transpos bagian 3×3, untuk normal. `None` bila matriks singular.
pub fn normal_matrix(m: &Matrix) -> Option<[[f64; 3]; 3]> {
    let d = determinant(m);
    if !d.is_finite() || d.abs() < 1e-12 {
        return None;
    }
    Some(std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
            let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
            (m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]) / d
        })
    }))
}

pub fn direction(m: &[[f64; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    let out: [f64; 3] =
        std::array::from_fn(|r| (0..3).map(|c| m[r][c] * f64::from(v[c])).sum::<f64>());
    let length = out.iter().map(|x| x * x).sum::<f64>().sqrt();
    if length > 1e-12 {
        out.map(|x| (x / length) as f32)
    } else {
        v
    }
}
