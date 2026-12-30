//! Panduan desain dari layout UV: garis tepi pulau menjadi polyline bersih, plus perkiraan
//! ukuran fisik tekstur. Model ekspor CLO sering membawa geometri benang yang UV-nya
//! menumpuk di petak kecil; petak seperti itu tidak berguna untuk desain dan dibuang.
use crate::fbx::Model;
use std::collections::{HashMap, HashSet};

/// Garis lebih panjang dari ini kali keliling kotaknya dianggap tumpukan, bukan tepi pola.
const CLUTTER: f32 = 6.0;
/// Sebaran skala antar segitiga yang masih dianggap seragam (kuartil atas / bawah).
const UNIFORM: f64 = 1.2;

#[derive(Debug, Clone, Default)]
pub struct Guide {
    /// Koordinat UV; v ke bawah seperti gambar.
    pub paths: Vec<Vec<[f32; 2]>>,
    /// Panjang sisi tekstur di dunia nyata (mm), bila skala model konsisten.
    pub side_mm: Option<f32>,
}

type Key = (u32, u32);

fn key(p: [f32; 2]) -> Key {
    (p[0].to_bits(), p[1].to_bits())
}

fn root(parent: &mut [usize], mut a: usize) -> usize {
    while parent[a] != a {
        parent[a] = parent[parent[a]];
        a = parent[a];
    }
    a
}

pub fn guide(model: &Model) -> Guide {
    // Titik unik dan segmen unik.
    let mut ids: HashMap<Key, usize> = HashMap::new();
    let mut points = Vec::new();
    let mut seen = HashSet::new();
    let mut edges = Vec::new();
    for segment in &model.outline {
        let [a, b] = segment.map(|p| {
            *ids.entry(key(p)).or_insert_with(|| {
                points.push(p);
                points.len() - 1
            })
        });
        if a != b && seen.insert((a.min(b), a.max(b))) {
            edges.push((a, b));
        }
    }
    let mut parent: Vec<usize> = (0..points.len()).collect();
    for &(a, b) in &edges {
        let (x, y) = (root(&mut parent, a), root(&mut parent, b));
        parent[x] = y;
    }
    // Kotak dan panjang garis tiap komponen tersambung.
    let mut boxes: HashMap<usize, ([f32; 4], f32)> = HashMap::new();
    for &(a, b) in &edges {
        let entry = boxes
            .entry(root(&mut parent, a))
            .or_insert(([f32::MAX, f32::MAX, f32::MIN, f32::MIN], 0.0));
        let (p, q) = (points[a], points[b]);
        entry.1 += (p[0] - q[0]).hypot(p[1] - q[1]);
        for v in [p, q] {
            entry.0 = [
                entry.0[0].min(v[0]),
                entry.0[1].min(v[1]),
                entry.0[2].max(v[0]),
                entry.0[3].max(v[1]),
            ];
        }
    }
    let dense = |b: &([f32; 4], f32)| {
        let around = 2.0 * ((b.0[2] - b.0[0]) + (b.0[3] - b.0[1]));
        b.1 > CLUTTER * around
    };
    let clutter: Vec<[f32; 4]> = boxes.values().filter(|b| dense(b)).map(|b| b.0).collect();
    edges.retain(|&(a, _)| !dense(&boxes[&root(&mut parent, a)]));

    Guide {
        paths: chain(&points, &edges),
        side_mm: scale(model, &clutter),
    }
}

/// Sambung segmen menjadi polyline sepanjang mungkin.
fn chain(points: &[[f32; 2]], edges: &[(usize, usize)]) -> Vec<Vec<[f32; 2]>> {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (i, &(a, b)) in edges.iter().enumerate() {
        at[a].push(i);
        at[b].push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut next = vec![0; points.len()];
    let mut paths = Vec::new();
    // Ujung dan percabangan lebih dulu, sisanya lingkaran tertutup.
    let starts = (0..points.len())
        .filter(|&p| at[p].len() != 2)
        .chain(0..points.len());
    for start in starts {
        loop {
            let mut here = start;
            let mut path = vec![points[here]];
            loop {
                while at[here].get(next[here]).is_some_and(|&e| used[e]) {
                    next[here] += 1;
                }
                let Some(&e) = at[here].get(next[here]) else {
                    break;
                };
                used[e] = true;
                here = if edges[e].0 == here {
                    edges[e].1
                } else {
                    edges[e].0
                };
                path.push(points[here]);
            }
            if path.len() < 2 {
                break;
            }
            paths.push(path);
        }
    }
    paths
}

/// Median (berbobot luas 3D, agar geometri benang yang kecil tidak mendominasi) dari panjang 3D per satuan UV, dikembalikan ke ukuran asli.
fn scale(model: &Model, clutter: &[[f32; 4]]) -> Option<f32> {
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for p in &model.positions {
        lo = lo.min(p[1]);
        hi = hi.max(p[1]);
    }
    let real_mm = model.size_cm[1] * 10.0;
    if hi <= lo || real_mm.is_nan() || real_mm <= 0.0 {
        return None;
    }
    let to_real = f64::from(real_mm / (hi - lo));
    let mut ratios = Vec::new();
    for tri in model.indices.as_chunks::<3>().0 {
        let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| i as usize);
        let [u, v, w] = [a, b, c].map(|i| model.uvs[i]);
        let centre = [(u[0] + v[0] + w[0]) / 3.0, (u[1] + v[1] + w[1]) / 3.0];
        if clutter.iter().any(|r| {
            centre[0] >= r[0] && centre[0] <= r[2] && centre[1] >= r[1] && centre[1] <= r[3]
        }) {
            continue;
        }
        let flat =
            f64::from(((v[0] - u[0]) * (w[1] - u[1]) - (w[0] - u[0]) * (v[1] - u[1])).abs() / 2.0);
        let [p, q, r] = [a, b, c].map(|i| model.positions[i].map(f64::from));
        let e: [f64; 3] = std::array::from_fn(|k| q[k] - p[k]);
        let f: [f64; 3] = std::array::from_fn(|k| r[k] - p[k]);
        let cross = [
            e[1] * f[2] - e[2] * f[1],
            e[2] * f[0] - e[0] * f[2],
            e[0] * f[1] - e[1] * f[0],
        ];
        let area = cross.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0;
        if flat > 1e-12 && area > 0.0 {
            ratios.push(((area / flat).sqrt(), area));
        }
    }
    ratios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = ratios.iter().map(|r| r.1).sum();
    let quantile = |q: f64| {
        let mut sum = 0.0;
        ratios
            .iter()
            .find(|r| {
                sum += r.1;
                sum >= q * total
            })
            .map(|r| r.0)
    };
    let (low, mid, high) = (quantile(0.25)?, quantile(0.5)?, quantile(0.75)?);
    (high <= low * UNIFORM).then_some((mid * to_real) as f32)
}
