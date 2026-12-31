//! Pose variant: model pakaian yang sama dalam pose lain. Desain mengikuti UV, jadi variant
//! hanya boleh dipakai bila layout UV-nya sama dengan model bawaan.

use crate::fbx::{Model, HEIGHT_MM};

/// Sisi raster pembanding layout UV.
const GRID: usize = 256;
const UV_TOLERANCE: f32 = 1.0e-4;
/// Bagian layout UV yang harus sama bila mesh variant dibuat ulang.
const LAYOUT_MATCH: f32 = 0.98;
/// Bagian piksel UV yang harus menunjuk sisi badan yang sama (kiri/kanan, depan/belakang).
const PLACEMENT_MATCH: f32 = 0.90;
const AREA_LIMIT: f32 = 0.10;
const HEIGHT_WARNING: f32 = 0.05;

/// Penempatan variant di ruang model bawaan: `titik * scale + offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub scale: f32,
    pub offset: [f32; 3],
}

impl Default for Fit {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: [0.0; 3],
        }
    }
}

impl Fit {
    pub fn apply(&self, model: &mut Model) {
        if *self == Self::default() {
            return;
        }
        for p in &mut model.positions {
            for k in 0..3 {
                p[k] = p[k] * self.scale + self.offset[k];
            }
        }
    }
}

fn bounds(model: &Model) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// Samakan skala fisik dengan model bawaan dan sejajarkan puncaknya (kerah), agar kamera tidak
/// perlu berubah saat pose diganti. Tinggi kotak batas bisa beda bila lengan menjulur ke bawah.
pub fn fit(base: &Model, variant: &Model) -> Fit {
    let scale = if base.size_cm[1] > 0.0 && variant.size_cm[1] > 0.0 {
        variant.size_cm[1] / base.size_cm[1]
    } else {
        1.0
    };
    let (_, top) = bounds(base);
    let (_, high) = bounds(variant);
    Fit {
        scale,
        offset: [0.0, top[1] - high[1] * scale, 0.0],
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compatibility {
    /// UV tiap sudut segitiga persis sama.
    pub same_mesh: bool,
    /// Alasan variant tidak boleh dipakai.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl Compatibility {
    pub fn usable(&self) -> bool {
        self.errors.is_empty()
    }
}

fn same_corners(a: &Model, b: &Model) -> bool {
    a.indices.len() == b.indices.len()
        && a.indices.iter().zip(&b.indices).all(|(&i, &j)| {
            let (u, v) = (a.uvs[i as usize], b.uvs[j as usize]);
            (u[0] - v[0]).abs() <= UV_TOLERANCE && (u[1] - v[1]).abs() <= UV_TOLERANCE
        })
}

/// Sisi badan yang ditunjuk tiap piksel UV: `[kiri/kanan, depan/belakang]`, 0 bila tidak jelas.
/// `None` bila piksel tidak dipakai. Kain tebal memakai UV yang sama di sisi luar dan dalam;
/// yang dicatat selalu permukaan terjauh dari sumbu badan, apa pun urutan segitiganya.
fn placement(model: &Model) -> Vec<Option<[i8; 2]>> {
    let mut grid = vec![None; GRID * GRID];
    let mut reach = vec![f32::MIN; GRID * GRID];
    let (lo, hi) = bounds(model);
    let middle = (lo[0] + hi[0]) * 0.5;
    let margin = HEIGHT_MM * 0.02;
    let sign = |v: f32, limit: f32| i8::from(v > limit) - i8::from(v < -limit);
    for tri in model.indices.as_chunks::<3>().0 {
        let points = tri.map(|i| {
            let uv = model.uvs[i as usize];
            [uv[0] * GRID as f32, uv[1] * GRID as f32]
        });
        let x = tri
            .iter()
            .map(|&i| model.positions[i as usize][0])
            .sum::<f32>()
            / 3.0;
        let z = tri
            .iter()
            .map(|&i| model.normals[i as usize][2])
            .sum::<f32>()
            / 3.0;
        let value = Some([sign(x - middle, margin), sign(z, 0.3)]);
        let depth = tri
            .iter()
            .map(|&i| model.positions[i as usize][2])
            .sum::<f32>()
            / 3.0
            - (lo[2] + hi[2]) * 0.5;
        let radius = (x - middle).hypot(depth);
        let [a, b, c] = points;
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1.0e-12 {
            continue;
        }
        let range = |k: usize| {
            let lo = a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize;
            let hi = a[k].max(b[k]).max(c[k]).ceil().min(GRID as f32) as usize;
            lo..hi
        };
        for py in range(1) {
            for px in range(0) {
                let p = [px as f32 + 0.5, py as f32 + 0.5];
                let edge = |u: [f32; 2], v: [f32; 2]| {
                    ((v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0])) / area
                };
                if edge(a, b) >= 0.0 && edge(b, c) >= 0.0 && edge(c, a) >= 0.0 {
                    let at = py * GRID + px;
                    if radius > reach[at] {
                        reach[at] = radius;
                        grid[at] = value;
                    }
                }
            }
        }
    }
    grid
}

/// Luas permukaan dalam cm². Hampir tidak berubah antar pose, jadi cocok untuk memeriksa skala.
fn area_cm2(model: &Model) -> f32 {
    let (lo, hi) = bounds(model);
    let per_unit = model.size_cm[1] / (hi[1] - lo[1]).max(f32::EPSILON);
    let total: f64 = model
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| model.positions[i as usize]);
            let u: [f32; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let v: [f32; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            f64::from((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()) * 0.5
        })
        .sum();
    total as f32 * per_unit * per_unit
}

/// Bandingkan variant dengan model bawaan. Keduanya hasil parser, sebelum `Fit` diterapkan.
pub fn compare(base: &Model, variant: &Model) -> Compatibility {
    let mut result = Compatibility {
        same_mesh: same_corners(base, variant),
        ..Compatibility::default()
    };
    let (a, b) = (placement(base), placement(variant));
    let used = a.iter().zip(&b).filter(|(x, y)| x.is_some() || y.is_some());
    let shared = a
        .iter()
        .zip(&b)
        .filter_map(|(x, y)| Some((*x.as_ref()?, *y.as_ref()?)));
    let (used, both) = (used.count(), shared.clone().count());
    let layout = both as f32 / used.max(1) as f32;
    if !result.same_mesh && layout < LAYOUT_MATCH {
        result.errors.push(format!(
            "Layout UV berbeda (hanya {:.0}% sama). Desain akan salah tempat.",
            layout * 100.0
        ));
    }
    for (axis, label) in [(0, "kiri/kanan"), (1, "depan/belakang")] {
        let clear = shared.clone().filter(|(x, y)| x[axis] != 0 && y[axis] != 0);
        let total = clear.clone().count();
        let agree = clear.filter(|(x, y)| x[axis] == y[axis]).count();
        if total > 0 && (agree as f32 / total as f32) < PLACEMENT_MATCH {
            result.errors.push(format!(
                "Pemetaan panel {label} tidak cocok; periksa arah hadap model dan susunan UV."
            ));
        }
    }
    let area = area_cm2(variant) / area_cm2(base).max(f32::EPSILON);
    if (area - 1.0).abs() > AREA_LIMIT {
        result.errors.push(format!(
            "Skala berbeda: luas permukaan {:.0}% dari model bawaan.",
            area * 100.0
        ));
    }
    let height = variant.size_cm[1] / base.size_cm[1].max(f32::EPSILON);
    if (height - 1.0).abs() > HEIGHT_WARNING {
        result.warnings.push(format!(
            "Tinggi {:.1} cm, model bawaan {:.1} cm. Periksa pratinjau.",
            variant.size_cm[1], base.size_cm[1]
        ));
    }
    if base.materials.len() != variant.materials.len() {
        result
            .warnings
            .push("Jumlah material berbeda dengan model bawaan.".into());
    } else if base.materials != variant.materials {
        result.warnings.push(
            "Nama material berbeda; warna dan kain per panel bisa tidak sama di pose ini.".into(),
        );
    }
    if !result.same_mesh && result.errors.is_empty() {
        result
            .warnings
            .push("Susunan mesh berbeda, tetapi layout UV cocok.".into());
    }
    result
}
