//! Pemeriksaan model sebelum disimpan sebagai template, dan gambar kecil untuk Library.
use crate::fbx::{Facts, Model};
use std::collections::HashMap;

/// Sisi grid untuk memperkirakan tumpang-tindih UV.
const GRID: usize = 512;
/// Permukaan yang berbagi UV dalam jarak ini dianggap dua sisi kain tebal, bukan tumpang-tindih.
const THICKNESS_MM: f32 = 12.0;

#[derive(Debug, Clone)]
pub struct Island {
    /// Kotak batas dalam koordinat UV (v ke bawah).
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub triangles: usize,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub triangles: usize,
    pub vertices: usize,
    /// Pulau UV dari yang terbesar.
    pub islands: Vec<Island>,
    /// Bagian area UV terpakai yang dipakai dua tempat berjauhan pada model (0..1).
    pub overlap: f32,
    pub outside: usize,
    pub degenerate: usize,
    pub warnings: Vec<String>,
}

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        let up = parent[parent[i as usize] as usize];
        parent[i as usize] = up;
        i = up;
    }
    i
}

fn islands(model: &Model) -> Vec<Island> {
    let mut parent: Vec<u32> = (0..model.uvs.len() as u32).collect();
    let mut join = |a: u32, b: u32| {
        let (a, b) = (root(&mut parent, a), root(&mut parent, b));
        parent[a as usize] = b;
    };
    // Titik dengan UV sama (beda normal) tetap satu pulau.
    let mut at: HashMap<[u32; 2], u32> = HashMap::new();
    for (i, uv) in model.uvs.iter().enumerate() {
        let first = *at.entry(uv.map(f32::to_bits)).or_insert(i as u32);
        join(i as u32, first);
    }
    for t in model.indices.as_chunks::<3>().0 {
        join(t[0], t[1]);
        join(t[0], t[2]);
    }
    let mut found: HashMap<u32, Island> = HashMap::new();
    for t in model.indices.as_chunks::<3>().0 {
        let island = found.entry(root(&mut parent, t[0])).or_insert(Island {
            min: [f32::MAX; 2],
            max: [f32::MIN; 2],
            triangles: 0,
        });
        island.triangles += 1;
        for &i in t {
            for k in 0..2 {
                island.min[k] = island.min[k].min(model.uvs[i as usize][k]);
                island.max[k] = island.max[k].max(model.uvs[i as usize][k]);
            }
        }
    }
    let area = |i: &Island| (i.max[0] - i.min[0]) * (i.max[1] - i.min[1]);
    let mut out: Vec<Island> = found.into_values().collect();
    out.sort_by(|a, b| {
        area(b)
            .total_cmp(&area(a))
            .then(a.min[0].total_cmp(&b.min[0]))
            .then(a.min[1].total_cmp(&b.min[1]))
    });
    out
}

/// Panggil `paint(x, y, bobot)` untuk setiap piksel yang pusatnya di dalam segitiga.
fn raster(p: [[f32; 2]; 3], width: usize, mut paint: impl FnMut(usize, usize, [f32; 3])) {
    let edge = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let area = edge(p[0], p[1], p[2]);
    if area.abs() < 1e-9 || !area.is_finite() {
        return;
    }
    let bound = |k: usize, high: bool| {
        let v = p.map(|q| q[k]);
        let v = if high {
            v[0].max(v[1]).max(v[2]).ceil()
        } else {
            v[0].min(v[1]).min(v[2]).floor()
        };
        (v.max(0.0) as usize).min(width)
    };
    for y in bound(1, false)..bound(1, true) {
        for x in bound(0, false)..bound(0, true) {
            let c = [x as f32 + 0.5, y as f32 + 0.5];
            let w = [
                edge(p[1], p[2], c) / area,
                edge(p[2], p[0], c) / area,
                edge(p[0], p[1], c) / area,
            ];
            // Tepi yang dipakai bersama dua segitiga tidak dihitung ganda.
            if w.iter().all(|&v| v > 1e-5) {
                paint(x, y, w);
            }
        }
    }
}

pub fn inspect(model: &Model) -> Report {
    // Posisi 3D pertama tiap sel, dan apakah sel itu juga dipakai tempat lain yang jauh.
    let mut covered: Vec<Option<([f32; 3], bool)>> = vec![None; GRID * GRID];
    let mut degenerate = 0;
    for t in model.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| model.positions[i as usize]);
        let (u, v): ([f32; 3], [f32; 3]) = (
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        );
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        if cross.iter().map(|x| x * x).sum::<f32>() < 1e-12 {
            degenerate += 1;
        }
        let uv = t.map(|i| model.uvs[i as usize].map(|x| x * GRID as f32));
        raster(uv, GRID, |x, y, w| {
            let here: [f32; 3] = std::array::from_fn(|k| w[0] * a[k] + w[1] * b[k] + w[2] * c[k]);
            match &mut covered[y * GRID + x] {
                Some((first, shared)) => {
                    let far: f32 = (0..3).map(|k| (here[k] - first[k]).powi(2)).sum();
                    *shared |= far > THICKNESS_MM * THICKNESS_MM;
                }
                empty => *empty = Some((here, false)),
            }
        });
    }
    let used = covered.iter().flatten().count();
    let doubled = covered.iter().flatten().filter(|c| c.1).count();
    let overlap = doubled as f32 / used.max(1) as f32;
    let outside = model
        .uvs
        .iter()
        .filter(|uv| uv.iter().any(|&x| !(-0.001..=1.001).contains(&x)))
        .count();
    let islands = islands(model);

    let mut warnings = Vec::new();
    if used == 0 {
        warnings.push("UV kosong: semua segitiga tidak punya luas di layout UV".into());
    }
    if outside > 0 {
        warnings.push(format!(
            "{outside} titik UV di luar kotak 0–1; desain tidak menutupi bagian itu"
        ));
    }
    if overlap > 0.02 {
        warnings.push(format!(
            "Sekitar {:.0}% area UV bertumpuk; desain akan tampil ganda di bagian itu",
            overlap * 100.0
        ));
    }
    if degenerate > 0 {
        warnings.push(format!("{degenerate} segitiga tanpa luas"));
    }
    let height = model.size_cm[1];
    if !(20.0..=250.0).contains(&height) {
        warnings.push(format!(
            "Tinggi model menurut file {height:.1} cm; periksa satuan ekspor"
        ));
    }
    if model.materials.len() > 1 {
        warnings.push(format!(
            "{} material; satu gambar desain diterapkan ke semuanya",
            model.materials.len()
        ));
    }
    if model.mirrored {
        warnings.push("Ada node berskala negatif (mesh tercermin)".into());
    }
    warnings.extend(model.notes.iter().cloned());
    if model.indices.len() / 3 > 2_000_000 {
        warnings.push("Lebih dari 2 juta segitiga; berat untuk GPU lama".into());
    }
    Report {
        triangles: model.indices.len() / 3,
        vertices: model.positions.len(),
        islands,
        overlap,
        outside,
        degenerate,
        warnings,
    }
}

/// Tingkat satu baris laporan validasi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    /// Tidak bisa dipastikan otomatis; admin perlu melihat sendiri.
    Unverified,
    Warn,
    /// Data tidak bisa dipakai.
    Error,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Ok => "Valid",
            Level::Unverified => "Tidak dapat diverifikasi",
            Level::Warn => "Peringatan",
            Level::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub label: &'static str,
    pub level: Level,
    pub detail: String,
}

/// Laporan validasi dalam bahasa sehari-hari, hanya dari data yang benar-benar dibaca.
pub fn checklist(model: &Model, report: &Report, facts: Option<&Facts>) -> Vec<Check> {
    let check = |label, level, detail: String| Check {
        label,
        level,
        detail,
    };
    let warn_if = |bad: bool| if bad { Level::Warn } else { Level::Ok };
    let [w, h, d] = model.size_cm;
    let mut names: Vec<&str> = model.parts.iter().map(|p| p.name.trim()).collect();
    names.sort_unstable();
    let empty = names.iter().filter(|n| n.is_empty()).count();
    let repeated = names.windows(2).filter(|w| w[0] == w[1]).count();
    let vertices = model.positions.len();
    let bad_normals = model
        .normals
        .iter()
        .filter(|n| {
            let length = n.iter().map(|v| v * v).sum::<f32>();
            !(0.25..=2.25).contains(&length)
        })
        .count();
    let normal_level = if model.normals.len() != vertices || bad_normals >= vertices {
        Level::Error
    } else {
        warn_if(bad_normals > 0)
    };
    let flat_uv = model.uvs.windows(2).all(|p| p[0] == p[1]);
    let uv_level = if model.uvs.len() != vertices || flat_uv {
        Level::Error
    } else {
        warn_if(report.overlap > 0.02 || report.outside > 0)
    };
    let mesh_level = if report.triangles == 0 || report.degenerate >= report.triangles {
        Level::Error
    } else {
        warn_if(report.degenerate > 0)
    };
    let mut list = vec![
        check(
            "Mesh",
            mesh_level,
            format!(
                "{} mesh, {} segitiga, {} tanpa luas",
                model.parts.len(),
                report.triangles,
                report.degenerate
            ),
        ),
        check(
            "UV",
            uv_level,
            format!(
                "{} pulau, {:.1}% bertumpuk, {} titik di luar 0–1",
                report.islands.len(),
                report.overlap * 100.0,
                report.outside
            ),
        ),
        check(
            "Normal",
            normal_level,
            format!(
                "{} terbaca, {bad_normals} panjangnya tidak wajar",
                model.normals.len()
            ),
        ),
        check(
            "Material",
            warn_if(model.materials.is_empty()),
            if model.materials.is_empty() {
                "Tidak ada; semua bagian jadi satu kain".into()
            } else {
                model.materials.join(", ")
            },
        ),
        check(
            "Skala",
            warn_if(!(20.0..=250.0).contains(&h)),
            format!("Tinggi {h:.1} cm menurut satuan file"),
        ),
        check(
            "Kotak batas",
            Level::Ok,
            format!("{w:.1} × {h:.1} × {d:.1} cm"),
        ),
        check(
            "Arah depan",
            Level::Unverified,
            "Aplikasi menganggap depan menghadap +Z. Pastikan pratinjau menampilkan sisi depan."
                .into(),
        ),
        check(
            "Nama mesh",
            warn_if(empty + repeated > 0),
            if empty + repeated > 0 {
                format!("{empty} tanpa nama, {repeated} nama kembar")
            } else {
                "Semua bernama dan tidak kembar".into()
            },
        ),
    ];
    if model.uv_set_count() > 1 {
        let names: Vec<String> = (0..model.uv_set_count())
            .map(|i| model.uv_set_name(i))
            .collect();
        list.push(check("Set UV", Level::Ok, names.join(", ")));
    }
    if !model.textures.is_empty() {
        let unread = model.textures.iter().filter(|t| t.size == [0, 0]).count();
        let detail: Vec<String> = model
            .textures
            .iter()
            .map(|t| match t.size {
                [0, 0] => format!("{} (gagal dibaca)", t.name),
                [w, h] => format!("{} {w}×{h}", t.name),
            })
            .collect();
        list.push(check(
            "Tekstur tertanam",
            warn_if(unread > 0),
            detail.join(", "),
        ));
    }
    match facts {
        Some(facts) => {
            list.push(check(
                "Tangen",
                Level::Ok,
                if facts.tangents {
                    "Ada di file, tidak dipakai (dihitung saat render)".into()
                } else {
                    "Tidak ada di file; dihitung saat render".into()
                },
            ));
            // Tekstur tertanam sudah punya barisnya sendiri.
            if model.textures.is_empty() {
                list.push(if facts.textures.is_empty() {
                    check("Referensi tekstur", Level::Ok, "Tidak ada di file".into())
                } else {
                    // Hanya nama yang tercatat di FBX; file gambarnya tidak dibuka.
                    check(
                        "Referensi tekstur",
                        Level::Unverified,
                        format!(
                            "{} — hanya referensi; file teksturnya tidak dibaca",
                            facts.textures.join(", ")
                        ),
                    )
                });
            }
        }
        None => {
            for label in ["Tangen", "Referensi tekstur"] {
                list.push(check(label, Level::Unverified, "File tidak dibaca".into()));
            }
        }
    }
    list
}

/// Tampak depan ortografis (RGBA, latar transparan), untuk kartu Library.
pub fn thumbnail(model: &Model, side: usize, color: [u8; 3]) -> Vec<u8> {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // Digambar dua kali lebih besar lalu dirata-rata agar tepinya halus.
    let big = side * 2;
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(f32::EPSILON);
    let scale = big as f32 * 0.92 / span;
    let project = |p: [f32; 3]| {
        [
            (p[0] - (lo[0] + hi[0]) * 0.5) * scale + big as f32 * 0.5,
            ((lo[1] + hi[1]) * 0.5 - p[1]) * scale + big as f32 * 0.5,
        ]
    };
    let mut depth = vec![f32::MIN; big * big];
    let mut shade = vec![0.0f32; big * big];
    for t in model.indices.as_chunks::<3>().0 {
        let p = t.map(|i| model.positions[i as usize]);
        let n = t.map(|i| model.normals[i as usize]);
        raster(p.map(project), big, |x, y, w| {
            let z: f32 = (0..3).map(|i| w[i] * p[i][2]).sum();
            let at = y * big + x;
            if z > depth[at] {
                depth[at] = z;
                let nz: f32 = (0..3).map(|i| w[i] * n[i][2]).sum();
                let ny: f32 = (0..3).map(|i| w[i] * n[i][1]).sum();
                shade[at] = 0.45 + 0.45 * nz.abs().min(1.0) + 0.1 * ny.max(0.0);
            }
        });
    }
    let mut out = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let cells =
                [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| (y * 2 + dy) * big + x * 2 + dx);
            let hit: Vec<f32> = cells
                .iter()
                .filter(|&&c| depth[c] > f32::MIN)
                .map(|&c| shade[c])
                .collect();
            if hit.is_empty() {
                continue;
            }
            let light = hit.iter().sum::<f32>() / hit.len() as f32;
            let at = (y * side + x) * 4;
            for k in 0..3 {
                out[at + k] = (f32::from(color[k]) * light).min(255.0) as u8;
            }
            out[at + 3] = (hit.len() * 255 / 4) as u8;
        }
    }
    out
}
