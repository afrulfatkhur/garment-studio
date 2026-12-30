//! Cache biner mesh hasil impor, agar template yang sama tidak di-parse ulang.
//! Cache boleh dihapus kapan saja: isi yang tidak cocok atau rusak diabaikan lalu dibuat ulang.

use crate::{
    fbx::{Model, Part},
    inspect::{Island, Report},
};
use std::{fs, io::Write, path::Path, time::UNIX_EPOCH};

/// Naikkan bila hasil parser atau inspeksi berubah, agar cache lama tidak dipakai.
const MAGIC: &[u8; 8] = b"GSMESH02";
const MAX_BYTES: u64 = 512 << 20;

/// Penanda file sumber yang menghasilkan cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    bytes: u64,
    modified_nanos: u64,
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
        })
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

fn encode(source: Stamp, model: &Model, report: &Report) -> Vec<u8> {
    let mut w = Writer(Vec::with_capacity(
        model.positions.len() * 32 + model.indices.len() * 4 + model.outline.len() * 16 + 4096,
    ));
    w.0.extend(MAGIC);
    w.u64(source.bytes);
    w.u64(source.modified_nanos);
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
    let sum = checksum(&w.0);
    w.u64(sum);
    w.0
}

fn decode(data: &[u8], source: Stamp) -> Option<(Model, Report)> {
    let (body, sum) = data.split_at_checked(data.len().checked_sub(8)?)?;
    if checksum(body) != u64::from_le_bytes(sum.try_into().ok()?) {
        return None;
    }
    let mut r = Reader(body);
    if r.take(8)? != MAGIC || r.u64()? != source.bytes || r.u64()? != source.modified_nanos {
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
    let report = Report {
        triangles: model.indices.len() / 3,
        vertices: count,
        islands,
        overlap,
        outside,
        degenerate,
        warnings,
    };
    Some((model, report))
}

/// `None` bila cache tidak ada, rusak, atau bukan dari file sumber ini.
pub fn load(path: &Path, source: Stamp) -> Option<(Model, Report)> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    decode(&fs::read(path).ok()?, source)
}

/// Tulis lewat file sementara agar cache setengah jadi tidak pernah terbaca.
pub fn store(path: &Path, source: Stamp, model: &Model, report: &Report) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&encode(source, model, report))?;
    drop(file);
    let renamed = fs::rename(&temporary, path);
    if renamed.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    renamed
}
