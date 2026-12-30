//! Permukaan sisi dalam pakaian pada ekspor "thick": dua lapis kain yang berbagi UV.
//!
//! CLO memisahkan titik lapisan luar dan lapisan dalam, jadi tiap permukaan adalah segitiga
//! yang berbagi indeks titik. Permukaan yang normalnya menghadap ke pusat bagiannya (badan,
//! lengan, kerah) adalah sisi dalam. Kain satu lapis tidak ditandai; sisi belakangnya dikenali
//! shader saat menggambar.

use crate::{fbx::Model, stitch::Stitches};
use std::collections::HashMap;

/// Rata-rata minimum menghadap ke pusat agar sebuah permukaan dianggap sisi dalam.
const INWARD: f64 = 0.2;

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

fn join(parent: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(parent, a), root(parent, b));
    parent[a as usize] = b;
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `true` untuk titik yang berada di sisi dalam.
pub fn inner(model: &Model, stitches: &Stitches) -> Vec<bool> {
    let count = model.positions.len();
    let thread = |i: u32| stitches.vertex.get(i as usize).is_some_and(|&s| s != 0);
    // Titik kembar (beda normal atau UV) disatukan menurut posisinya.
    let mut at = HashMap::new();
    let welded: Vec<u32> = (0..count)
        .map(|i| {
            let next = at.len() as u32;
            *at.entry(model.positions[i].map(f32::to_bits))
                .or_insert(next)
        })
        .collect();
    let triangles: Vec<[u32; 3]> = model
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .copied()
        .filter(|t| !thread(t[0]))
        .collect();
    // Normal searah luas, mengikuti urutan titik.
    let normals: Vec<[f32; 3]> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| model.positions[i as usize]);
            let (u, v) = (sub(b, a), sub(c, a));
            [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
        })
        .collect();
    // `body` tersambung menurut posisi; `surface` hanya lewat indeks titik yang sama.
    let mut body: Vec<u32> = (0..at.len() as u32).collect();
    let mut surface: Vec<u32> = (0..count as u32).collect();
    for t in &triangles {
        let w = t.map(|i| welded[i as usize]);
        join(&mut body, w[0], w[1]);
        join(&mut body, w[0], w[2]);
        join(&mut surface, t[0], t[1]);
        join(&mut surface, t[0], t[2]);
    }
    // Pusat tiap bagian tersambung (badan, tiap lengan, kerah), ditimbang luas.
    let mut centres: HashMap<u32, ([f64; 3], f64)> = HashMap::new();
    let middle = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| model.positions[i as usize]);
        std::array::from_fn::<f32, 3, _>(|k| (a[k] + b[k] + c[k]) / 3.0)
    };
    for (t, n) in triangles.iter().zip(&normals) {
        let area = f64::from(dot(*n, *n).sqrt());
        let entry = centres
            .entry(root(&mut body, welded[t[0] as usize]))
            .or_default();
        for (sum, value) in entry.0.iter_mut().zip(middle(t)) {
            *sum += f64::from(value) * area;
        }
        entry.1 += area;
    }
    // Per permukaan: (jumlah searah keluar, luas).
    let mut score = vec![(0.0f64, 0.0f64); count];
    for (t, n) in triangles.iter().zip(&normals) {
        let (sum, area) = centres[&root(&mut body, welded[t[0] as usize])];
        let centre = sum.map(|v| (v / area.max(f64::EPSILON)) as f32);
        let out = sub(middle(t), centre);
        let length = dot(out, out).sqrt().max(f32::EPSILON);
        let entry = &mut score[root(&mut surface, t[0]) as usize];
        entry.0 += f64::from(dot(*n, out) / length);
        entry.1 += f64::from(dot(*n, *n).sqrt());
    }
    (0..count as u32)
        .map(|i| {
            let (out, area) = score[root(&mut surface, i) as usize];
            area > 0.0 && out < -INWARD * area
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabung terbuka menghadap ke luar (`out`) atau ke dalam.
    fn tube(model: &mut Model, radius: f32, out: bool) {
        let first = model.positions.len() as u32;
        const SIDES: u32 = 24;
        for i in 0..SIDES {
            let (s, c) = (i as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
            model.positions.push([radius * s, -100.0, radius * c]);
            model.positions.push([radius * s, 100.0, radius * c]);
        }
        for i in 0..SIDES {
            let (a, b) = (first + 2 * i, first + 2 * ((i + 1) % SIDES));
            let quad = [[a, b, a + 1], [b, b + 1, a + 1]];
            for mut t in quad {
                if !out {
                    t.swap(1, 2);
                }
                model.indices.extend(t);
            }
        }
    }

    #[test]
    fn the_surface_facing_the_body_is_inside() {
        let mut model = Model::default();
        tube(&mut model, 100.0, true);
        let outer = model.positions.len();
        tube(&mut model, 98.0, false);
        let found = inner(&model, &Stitches::default());
        assert!(found[..outer].iter().all(|&i| !i));
        assert!(found[outer..].iter().all(|&i| i));
    }
}
