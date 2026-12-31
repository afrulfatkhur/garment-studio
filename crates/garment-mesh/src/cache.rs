//! Cache biner mesh hasil impor, agar template yang sama tidak di-parse ulang.
//! Cache boleh dihapus kapan saja: isi yang tidak cocok atau rusak diabaikan lalu dibuat ulang.

use crate::{
    fbx::{Facts, Model, Part},
    inspect::{Island, Report},
    model::{MaterialInfo, Texture, TextureUse, UvSet},
    occlusion,
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::UNIX_EPOCH,
};

/// Naikkan bila hasil parser atau inspeksi berubah, agar cache lama tidak dipakai.
const MAGIC: &[u8; 8] = b"GSMESH04";
const MAX_BYTES: u64 = 512 << 20;
/// Cache bayangan celah; kuncinya isi geometri, jadi tidak bergantung pada nama file.
const SHADOW_MAGIC: &[u8; 8] = b"GSSHAD01";

/// Penanda file sumber yang menghasilkan cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    bytes: u64,
    modified_nanos: u64,
    /// Sidik isi: file yang diganti dengan ukuran dan waktu sama tetap terdeteksi.
    content: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let meta = fs::metadata(path)?;
        let modified = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Ok(Self {
            bytes: meta.len(),
            modified_nanos: modified,
            content: fingerprint(path)?,
        })
    }
}

/// Sidik seluruh isi file, dibaca per potongan agar memorinya kecil.
fn fingerprint(path: &Path) -> std::io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut block = vec![0u8; 1 << 20];
    let mut hash = 0u64;
    loop {
        // Isi potongan penuh agar hasilnya tidak bergantung pada ukuran tiap `read`.
        let mut filled = 0;
        while filled < block.len() {
            match file.read(&mut block[filled..])? {
                0 => break,
                n => filled += n,
            }
        }
        if filled == 0 {
            return Ok(hash);
        }
        hash = (hash.rotate_left(17) ^ checksum(&block[..filled])).wrapping_mul(0x100_0000_01b3);
    }
}

/// Deteksi isi yang berubah di disk. Bukan pengaman terhadap pemalsuan.
fn checksum(data: &[u8]) -> u64 {
    let (words, rest) = data.as_chunks::<8>();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for word in words {
        hash = (hash.rotate_left(5) ^ u64::from_le_bytes(*word)).wrapping_mul(0x100_0000_01b3);
    }
    for &b in rest {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    hash
}

struct Writer(Vec<u8>);

impl Writer {
    fn u64(&mut self, v: u64) {
        self.0.extend(v.to_le_bytes());
    }
    fn f32s<'a>(&mut self, values: impl Iterator<Item = &'a f32>) {
        for v in values {
            self.0.extend(v.to_le_bytes());
        }
    }
    fn text(&mut self, text: &str) {
        self.u64(text.len() as u64);
        self.0.extend(text.as_bytes());
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    /// Jumlah elemen berukuran `size` byte yang masih mungkin ada.
    fn count(&mut self, size: usize) -> Option<usize> {
        let n = usize::try_from(self.u64()?).ok()?;
        (n.checked_mul(size)? <= self.0.len()).then_some(n)
    }
    fn floats<const N: usize>(&mut self, count: usize) -> Option<Vec<[f32; N]>> {
        let raw = self.take(count.checked_mul(N * 4)?)?;
        Some(
            raw.chunks_exact(N * 4)
                .map(|c| {
                    std::array::from_fn(|k| {
                        f32::from_le_bytes([c[k * 4], c[k * 4 + 1], c[k * 4 + 2], c[k * 4 + 3]])
                    })
                })
                .collect(),
        )
    }
    fn text(&mut self) -> Option<String> {
        let n = self.count(1)?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

fn encode(source: Stamp, model: &Model, report: &Report, facts: &Facts) -> Vec<u8> {
    let mut w = Writer(Vec::with_capacity(
        model.positions.len() * 32 + model.indices.len() * 4 + model.outline.len() * 16 + 4096,
    ));
    w.0.extend(MAGIC);
    w.u64(source.bytes);
    w.u64(source.modified_nanos);
    w.u64(source.content);
    w.u64(model.positions.len() as u64);
    w.f32s(model.positions.as_flattened().iter());
    w.f32s(model.normals.as_flattened().iter());
    w.f32s(model.uvs.as_flattened().iter());
    w.u64(model.indices.len() as u64);
    for i in &model.indices {
        w.0.extend(i.to_le_bytes());
    }
    w.u64(model.outline.len() as u64);
    w.f32s(model.outline.as_flattened().as_flattened().iter());
    w.u64(model.parts.len() as u64);
    for part in &model.parts {
        w.text(&part.name);
        w.u64(part.vertices as u64);
        w.u64(part.triangles as u64);
    }
    w.u64(model.materials.len() as u64);
    for name in &model.materials {
        w.text(name);
    }
    w.u64(model.vertex_material.len() as u64);
    w.0.extend(&model.vertex_material);
    w.f32s(model.size_cm.iter());
    w.u64(u64::from(model.mirrored));
    w.u64(model.uv_sets.len() as u64);
    for set in &model.uv_sets {
        w.text(&set.name);
        w.u64(set.uvs.len() as u64);
        w.f32s(set.uvs.as_flattened().iter());
        w.u64(set.outline.len() as u64);
        w.f32s(set.outline.as_flattened().as_flattened().iter());
    }
    w.u64(model.material_info.len() as u64);
    for info in &model.material_info {
        w.f32s(
            info.base_color
                .iter()
                .chain([&info.metallic, &info.roughness]),
        );
        for used in [
            info.base_color_texture,
            info.normal_texture,
            info.metallic_roughness_texture,
        ] {
            w.u64(used.map_or(u64::MAX, |u| u64::from(u.texture)));
            w.u64(used.map_or(0, |u| u64::from(u.uv_set)));
        }
    }
    w.u64(model.textures.len() as u64);
    for texture in &model.textures {
        w.text(&texture.name);
        w.text(&texture.mime);
        w.u64(texture.bytes.len() as u64);
        w.0.extend(&texture.bytes);
        w.u64(u64::from(texture.size[0]));
        w.u64(u64::from(texture.size[1]));
    }
    w.u64(model.notes.len() as u64);
    for note in &model.notes {
        w.text(note);
    }
    w.u64(report.islands.len() as u64);
    for island in &report.islands {
        w.f32s(island.min.iter().chain(&island.max));
        w.u64(island.triangles as u64);
    }
    w.f32s([report.overlap].iter());
    w.u64(report.outside as u64);
    w.u64(report.degenerate as u64);
    w.u64(report.warnings.len() as u64);
    for warning in &report.warnings {
        w.text(warning);
    }
    w.u64(u64::from(facts.tangents));
    w.u64(facts.textures.len() as u64);
    for name in &facts.textures {
        w.text(name);
    }
    let sum = checksum(&w.0);
    w.u64(sum);
    w.0
}

/// Isi cache tanpa jumlah periksa di akhir, bila cocok.
fn verified(data: &[u8]) -> Option<&[u8]> {
    let (body, sum) = data.split_at_checked(data.len().checked_sub(8)?)?;
    (checksum(body) == u64::from_le_bytes(sum.try_into().ok()?)).then_some(body)
}

fn decode(data: &[u8], source: Stamp) -> Option<(Model, Report, Facts)> {
    let mut r = Reader(verified(data)?);
    if r.take(8)? != MAGIC
        || r.u64()? != source.bytes
        || r.u64()? != source.modified_nanos
        || r.u64()? != source.content
    {
        return None;
    }
    let count = r.count(32)?;
    let mut model = Model {
        positions: r.floats(count)?,
        normals: r.floats(count)?,
        uvs: r.floats(count)?,
        ..Model::default()
    };
    let n = r.count(4)?;
    model.indices = r
        .take(n * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    // Indeks di luar jangkauan akan membuat aplikasi berhenti saat digambar.
    if n % 3 != 0 || model.indices.iter().any(|&i| i as usize >= count) {
        return None;
    }
    let n = r.count(16)?;
    model.outline = r
        .floats::<4>(n)?
        .into_iter()
        .map(|[a, b, c, d]| [[a, b], [c, d]])
        .collect();
    for _ in 0..r.count(24)? {
        model.parts.push(Part {
            name: r.text()?,
            vertices: r.u64()? as usize,
            triangles: r.u64()? as usize,
        });
    }
    for _ in 0..r.count(8)? {
        model.materials.push(r.text()?);
    }
    let n = r.count(1)?;
    if n != count {
        return None;
    }
    model.vertex_material = r.take(n)?.to_vec();
    model.size_cm = r.floats::<3>(1)?[0];
    model.mirrored = r.u64()? != 0;
    for _ in 0..r.count(24)? {
        let name = r.text()?;
        let n = r.count(8)?;
        if n != count {
            return None;
        }
        let uvs = r.floats(n)?;
        let n = r.count(16)?;
        let outline = r
            .floats::<4>(n)?
            .into_iter()
            .map(|[a, b, c, d]| [[a, b], [c, d]])
            .collect();
        model.uv_sets.push(UvSet { name, uvs, outline });
    }
    for _ in 0..r.count(72)? {
        let [a, b, c, d, metallic, roughness] = r.floats::<6>(1)?[0];
        let mut used = [None; 3];
        for slot in &mut used {
            let (texture, uv_set) = (r.u64()?, r.u64()?);
            *slot = u32::try_from(texture).ok().map(|texture| TextureUse {
                texture,
                uv_set: uv_set as u32,
            });
        }
        model.material_info.push(MaterialInfo {
            base_color: [a, b, c, d],
            metallic,
            roughness,
            base_color_texture: used[0],
            normal_texture: used[1],
            metallic_roughness_texture: used[2],
        });
    }
    for _ in 0..r.count(40)? {
        let name = r.text()?;
        let mime = r.text()?;
        let n = r.count(1)?;
        let bytes = r.take(n)?.to_vec();
        let size = [r.u64()? as u32, r.u64()? as u32];
        model.textures.push(Texture {
            name,
            mime,
            bytes,
            size,
        });
    }
    for _ in 0..r.count(8)? {
        model.notes.push(r.text()?);
    }
    let mut islands = Vec::new();
    for _ in 0..r.count(24)? {
        let [a, b, c, d] = r.floats::<4>(1)?[0];
        islands.push(Island {
            min: [a, b],
            max: [c, d],
            triangles: r.u64()? as usize,
        });
    }
    let overlap = r.floats::<1>(1)?[0][0];
    let outside = r.u64()? as usize;
    let degenerate = r.u64()? as usize;
    let mut warnings = Vec::new();
    for _ in 0..r.count(8)? {
        warnings.push(r.text()?);
    }
    let mut facts = Facts {
        tangents: r.u64()? != 0,
        ..Facts::default()
    };
    for _ in 0..r.count(8)? {
        facts.textures.push(r.text()?);
    }
    let report = Report {
        triangles: model.indices.len() / 3,
        vertices: count,
        islands,
        overlap,
        outside,
        degenerate,
        warnings,
    };
    Some((model, report, facts))
}

/// `None` bila cache tidak ada, rusak, atau bukan dari file sumber ini.
pub fn load(path: &Path, source: Stamp) -> Option<(Model, Report, Facts)> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    decode(&fs::read(path).ok()?, source)
}

/// Tulis lewat file sementara agar cache setengah jadi tidak pernah terbaca.
/// Nama sementaranya unik, jadi dua pemuatan bersamaan tidak saling menimpa.
fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_extension(format!("tmp-{}-{number}", std::process::id()));
    let mut file = fs::File::create(&temporary)?;
    let written = file.write_all(data);
    drop(file);
    let renamed = written.and_then(|()| fs::rename(&temporary, path));
    if renamed.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    renamed
}

pub fn store(
    path: &Path,
    source: Stamp,
    model: &Model,
    report: &Report,
    facts: &Facts,
) -> std::io::Result<()> {
    write(path, &encode(source, model, report, facts))
}

/// Penanda geometri yang menentukan bayangan celah: posisi, normal, dan segitiga.
fn geometry_key(model: &Model) -> [u64; 3] {
    let mut bytes = Vec::with_capacity(model.positions.len() * 24 + model.indices.len() * 4);
    for v in model
        .positions
        .as_flattened()
        .iter()
        .chain(model.normals.as_flattened())
    {
        bytes.extend(v.to_le_bytes());
    }
    for i in &model.indices {
        bytes.extend(i.to_le_bytes());
    }
    [
        model.positions.len() as u64,
        model.indices.len() as u64,
        checksum(&bytes),
    ]
}

pub struct Shadow {
    pub values: Vec<u8>,
    pub from_cache: bool,
    /// Gagal menulis cache; hasilnya tetap bisa dipakai.
    pub write_error: Option<std::io::Error>,
}

/// Bayangan celah dari cache bila geometri dan versi algoritmanya sama, selain itu dihitung
/// lalu disimpan.
pub fn occlusion(path: Option<&Path>, model: &Model) -> Shadow {
    let shadow = |values, from_cache, write_error| Shadow {
        values,
        from_cache,
        write_error,
    };
    let Some(path) = path else {
        return shadow(occlusion::occlusion(model), false, None);
    };
    let mut header = SHADOW_MAGIC.to_vec();
    header.extend(occlusion::VERSION.to_le_bytes());
    for part in geometry_key(model) {
        header.extend(part.to_le_bytes());
    }
    let count = model.positions.len();
    let size = (header.len() + count + 8) as u64;
    if fs::metadata(path).is_ok_and(|m| m.len() == size) {
        if let Ok(data) = fs::read(path) {
            if let Some(values) = verified(&data).and_then(|b| b.strip_prefix(&header[..])) {
                return shadow(values.to_vec(), true, None);
            }
        }
    }
    let values = occlusion::occlusion(model);
    let mut data = header;
    data.extend(&values);
    data.extend(checksum(&data).to_le_bytes());
    let failed = write(path, &data).err();
    shadow(values, false, failed)
}
