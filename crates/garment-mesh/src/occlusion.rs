//! Bayangan celah (ambient occlusion) per titik: seberapa banyak "langit" yang terlihat dari
//! tiap titik. Dihitung sekali saat model dimuat, tidak bergantung pada kamera, sehingga tidak
//! berkedip saat model diputar. Ini pendekatan visual, bukan simulasi cahaya.

use crate::fbx::Model;

/// Naikkan bila cara menghitung berubah, agar cache bayangan lama tidak dipakai.
pub const VERSION: u32 = 1;
const DIRECTIONS: usize = 32;
const SIDE: usize = 384;
/// Permukaan sedekat ini tidak dihitung menutupi (tebal kain, mm).
const BIAS_MM: f32 = 6.0;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Arah yang tersebar merata di bola.
fn direction(i: usize) -> [f32; 3] {
    let y = 1.0 - (i as f32 + 0.5) * 2.0 / DIRECTIONS as f32;
    let r = (1.0 - y * y).sqrt();
    let a = i as f32 * 2.399_963;
    [r * a.cos(), y, r * a.sin()]
}

/// Sumbu layar yang tegak lurus arah `d`.
fn basis(d: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let up = if d[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let u = cross(up, d);
    let k = dot(u, u).sqrt().recip();
    let u = u.map(|v| v * k);
    (u, cross(d, u))
}

/// Peta jarak dari arah `d`, lalu untuk tiap titik yang menghadap `d`: (bobot, terlihat).
fn one_side(model: &Model, center: [f32; 3], radius: f32, d: [f32; 3]) -> Vec<(f32, f32)> {
    let (u, v) = basis(d);
    let scale = (SIDE - 1) as f32 / (2.0 * radius);
    let screen: Vec<[f32; 3]> = model
        .positions
        .iter()
        .map(|p| {
            let q = [p[0] - center[0], p[1] - center[1], p[2] - center[2]];
            [
                (dot(q, u) + radius) * scale,
                (dot(q, v) + radius) * scale,
                dot(q, d),
            ]
        })
        .collect();
    let mut map = vec![f32::MIN; SIDE * SIDE];
    let put = |map: &mut Vec<f32>, x: usize, y: usize, z: f32| {
        let cell = &mut map[y.min(SIDE - 1) * SIDE + x.min(SIDE - 1)];
        *cell = cell.max(z);
    };
    // Titik ikut ditulis agar segitiga yang lebih kecil dari satu sel tidak bocor.
    for p in &screen {
        put(&mut map, p[0] as usize, p[1] as usize, p[2]);
    }
    for t in model.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| screen[i as usize]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let low = |k: usize| a[k].min(b[k]).min(c[k]).max(0.0) as usize;
        let high = |k: usize| (a[k].max(b[k]).max(c[k]) as usize + 1).min(SIDE);
        for y in low(1)..high(1) {
            for x in low(0)..high(0) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let edge = |m: [f32; 3], n: [f32; 3]| {
                    ((n[0] - m[0]) * (py - m[1]) - (n[1] - m[1]) * (px - m[0])) / area
                };
                let w = [edge(b, c), edge(c, a), edge(a, b)];
                if w.iter().all(|&w| w >= 0.0) {
                    put(&mut map, x, y, w[0] * a[2] + w[1] * b[2] + w[2] * c[2]);
                }
            }
        }
    }
    screen
        .iter()
        .zip(&model.normals)
        .map(|(p, &n)| {
            let facing = dot(n, d);
            if facing <= 0.1 {
                return (0.0, 0.0);
            }
            // Permukaan miring terhadap arah pandang butuh kelonggaran lebih.
            let slack = BIAS_MM + (1.0 - facing) * 1.5 / scale;
            let x = (p[0] as usize).min(SIDE - 1);
            let y = (p[1] as usize).min(SIDE - 1);
            let open = p[2] + slack >= map[y * SIDE + x];
            (facing, if open { facing } else { 0.0 })
        })
        .collect()
}

/// Satu nilai per titik: 255 terbuka penuh, 0 tertutup.
pub fn occlusion(model: &Model) -> Vec<u8> {
    let count = model.positions.len();
    if count == 0 || model.normals.len() != count {
        return vec![255; count];
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let center: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
    let size: [f32; 3] = std::array::from_fn(|k| hi[k] - lo[k]);
    let radius = (dot(size, size).sqrt() * 0.5).max(1.0);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    let mut total = vec![(0.0_f32, 0.0_f32); count];
    let all: Vec<usize> = (0..DIRECTIONS).collect();
    // Per gelombang agar memori sementara tetap kecil.
    for wave in all.chunks(threads) {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = wave
                .iter()
                .map(|&i| scope.spawn(move || one_side(model, center, radius, direction(i))))
                .collect();
            for job in jobs {
                if let Ok(side) = job.join() {
                    for (sum, add) in total.iter_mut().zip(side) {
                        sum.0 += add.0;
                        sum.1 += add.1;
                    }
                }
            }
        });
    }
    total
        .iter()
        .map(|&(weight, open)| {
            if weight <= 0.0 {
                255
            } else {
                // Permukaan rata yang terbuka sudah dianggap terang penuh pada 85%.
                ((open / weight / 0.85).min(1.0) * 255.0).round() as u8
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Persegi mendatar menghadap ke atas di ketinggian `y`, setengah lebar `half`.
    fn plate(model: &mut Model, y: f32, half: f32) {
        let first = model.positions.len() as u32;
        const N: u32 = 8;
        for j in 0..=N {
            for i in 0..=N {
                let at = |k: u32| -half + 2.0 * half * k as f32 / N as f32;
                model.positions.push([at(i), y, at(j)]);
                model.normals.push([0.0, 1.0, 0.0]);
            }
        }
        for j in 0..N {
            for i in 0..N {
                let a = first + j * (N + 1) + i;
                let (b, c, d) = (a + 1, a + N + 1, a + N + 2);
                model.indices.extend([a, b, d, a, d, c]);
            }
        }
    }

    #[test]
    fn covered_surfaces_are_darker_than_open_ones() {
        let mut model = Model::default();
        plate(&mut model, 0.0, 100.0);
        plate(&mut model, 60.0, 150.0);
        let open = occlusion(&model);
        let middle_below = open[40];
        let middle_top = open[81 + 40];
        assert_eq!(middle_top, 255);
        assert!(middle_below < 90, "{middle_below}");
    }

    #[test]
    fn a_single_plate_is_fully_open() {
        let mut model = Model::default();
        plate(&mut model, 0.0, 100.0);
        assert!(occlusion(&model).iter().all(|&v| v == 255));
    }
}
