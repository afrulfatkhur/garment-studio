//! Model pakaian di memori. Semua format impor (FBX, GLB) menghasilkan struktur yang sama:
//! dipusatkan, sumbu Y ke atas, diskalakan ke `HEIGHT_MM`, v tekstur ke bawah.

use std::collections::HashMap;

pub const HEIGHT_MM: f32 = 700.0;
pub const NO_MATERIAL: u8 = u8::MAX;
/// Set UV terbanyak yang disimpan per model.
pub const MAX_UV_SETS: usize = 8;

#[derive(Debug, Default)]
pub struct Model {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Set UV yang dipakai untuk desain, v ke bawah (baris pertama gambar = 0).
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Garis tepi pulau UV yang dipakai, untuk panduan desain.
    pub outline: Vec<[[f32; 2]; 2]>,
    pub parts: Vec<Part>,
    /// Nama material yang terpasang pada mesh; nama kembar diberi nomor agar tetap terpisah.
    pub materials: Vec<String>,
    /// Indeks `materials` tiap titik, atau `NO_MATERIAL`.
    pub vertex_material: Vec<u8>,
    /// Ukuran asli lebar, tinggi, tebal menurut satuan file.
    pub size_cm: [f32; 3],
    /// Ada transformasi yang mencerminkan mesh (urutan segitiga sudah dibalik).
    pub mirrored: bool,
    /// Semua set UV file, termasuk yang pertama. Kosong bila file hanya punya satu.
    pub uv_sets: Vec<UvSet>,
    /// Keterangan material sejajar dengan `materials`. Kosong bila format tidak membawanya.
    pub material_info: Vec<MaterialInfo>,
    /// Gambar yang tertanam di file model, byte aslinya.
    pub textures: Vec<Texture>,
    /// Isi file yang tidak didukung atau bermasalah; ditampilkan sebagai peringatan.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,
    pub vertices: usize,
    pub triangles: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UvSet {
    pub name: String,
    pub uvs: Vec<[f32; 2]>,
    pub outline: Vec<[[f32; 2]; 2]>,
}

/// Tekstur yang dipakai sebuah material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureUse {
    /// Indeks `Model::textures`.
    pub texture: u32,
    pub uv_set: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaterialInfo {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub base_color_texture: Option<TextureUse>,
    pub normal_texture: Option<TextureUse>,
    pub metallic_roughness_texture: Option<TextureUse>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Texture {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// Ukuran piksel; `[0, 0]` bila gambarnya tidak bisa dibaca.
    pub size: [u32; 2],
}

impl Model {
    pub fn uv_set_count(&self) -> usize {
        self.uv_sets.len().max(1)
    }

    pub fn uv_set_name(&self, index: usize) -> String {
        match self.uv_sets.get(index).map(|s| s.name.trim()) {
            Some(name) if !name.is_empty() => format!("{} · {name}", index + 1),
            _ => format!("Set {}", index + 1),
        }
    }

    /// Jadikan set UV ini yang dipakai desain. Set lain tetap tersimpan.
    pub fn use_uv_set(&mut self, index: usize) -> Result<(), String> {
        if index == 0 && self.uv_sets.is_empty() {
            return Ok(());
        }
        let set = self
            .uv_sets
            .get(index)
            .ok_or_else(|| format!("Model tidak punya UV set {}", index + 1))?;
        self.uvs.clone_from(&set.uvs);
        self.outline.clone_from(&set.outline);
        Ok(())
    }

    /// Peta normal tertanam untuk set UV itu; bila ada beberapa, milik material dengan
    /// segitiga terbanyak.
    pub fn embedded_normal(&self, uv_set: usize) -> Option<&Texture> {
        let mut triangles = vec![0usize; self.material_info.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let material = self.vertex_material.get(t[0] as usize);
            if let Some(count) = material.and_then(|&m| triangles.get_mut(usize::from(m))) {
                *count += 1;
            }
        }
        self.material_info
            .iter()
            .zip(triangles)
            .filter_map(|(info, count)| {
                let used = info.normal_texture?;
                let texture = self.textures.get(used.texture as usize)?;
                (used.uv_set as usize == uv_set && texture.size != [0, 0])
                    .then_some((count, texture))
            })
            .max_by_key(|(count, _)| *count)
            .map(|(_, texture)| texture)
    }
}

/// Tepi pulau UV: sisi segitiga yang semua segitiganya berada di satu sisi yang sama pada lembar
/// UV. Cara ini tidak bergantung pada pembagian titik di file, dan tetap benar bila sisi luar dan
/// dalam kain tebal memakai UV yang sama.
pub(crate) fn outline_of(indices: &[u32], uvs: &[[f32; 2]]) -> Vec<[[f32; 2]; 2]> {
    // Bit 1: ada segitiga di kiri tepi, bit 2: di kanan.
    let mut edges: HashMap<[[u32; 2]; 2], (u8, [u32; 2])> = HashMap::new();
    let key = |i: u32| uvs[i as usize].map(f32::to_bits);
    for t in indices.as_chunks::<3>().0 {
        for (a, b, c) in [(t[0], t[1], t[2]), (t[1], t[2], t[0]), (t[2], t[0], t[1])] {
            let (a, b) = if key(a) < key(b) { (a, b) } else { (b, a) };
            let [p, q, r] = [a, b, c].map(|i| uvs[i as usize].map(f64::from));
            let area = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
            // Dinding tebal kain yang tak punya luas di UV tidak menentukan apa-apa.
            if area.abs() < 1.0e-12 {
                continue;
            }
            let side = if area > 0.0 { 1 } else { 2 };
            edges.entry([key(a), key(b)]).or_insert((0, [a, b])).0 |= side;
        }
    }
    let mut open: Vec<[u32; 2]> = edges
        .into_values()
        .filter(|(sides, _)| *sides != 3)
        .map(|(_, ends)| ends)
        .collect();
    open.sort_unstable();
    open.iter().map(|e| e.map(|i| uvs[i as usize])).collect()
}

/// Langkah akhir semua format: catat ukuran asli, pusatkan, dan skalakan ke `HEIGHT_MM`.
/// `unit_cm` adalah panjang satu satuan file dalam cm.
pub(crate) fn finish(model: &mut Model, unit_cm: f32) -> Result<(), String> {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if hi[1] - lo[1] <= f32::EPSILON || !lo.iter().chain(&hi).all(|v| v.is_finite()) {
        return Err("Ukuran model tidak masuk akal".into());
    }
    model.size_cm = std::array::from_fn(|k| (hi[k] - lo[k]) * unit_cm);
    let scale = HEIGHT_MM / (hi[1] - lo[1]);
    for p in &mut model.positions {
        for k in 0..3 {
            p[k] = (p[k] - (lo[k] + hi[k]) * 0.5) * scale;
        }
    }
    Ok(())
}
