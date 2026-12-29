//! Pembaca FBX biner secukupnya untuk model pakaian jadi: posisi, normal, dan UV semua mesh.
//! Transformasi node tidak dipakai; hasilnya dipusatkan dan diskalakan ke `HEIGHT_MM` (sumbu Y ke atas).
//! Masukan dianggap tidak tepercaya: setiap panjang dan indeks diperiksa.

use std::collections::{HashMap, HashSet};

pub const HEIGHT_MM: f32 = 700.0;
const MAGIC: &[u8] = b"Kaydara FBX Binary  \x00";
/// Batas satu larik setelah dibuka, agar file rusak tidak menghabiskan memori.
const MAX_ARRAY_BYTES: usize = 256 << 20;
const MAX_DEPTH: usize = 16;

#[derive(Debug, Default)]
pub struct Model {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Koordinat tekstur dengan v ke bawah (baris pertama gambar = 0).
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Garis tepi pulau UV, untuk panduan desain.
    pub outline: Vec<[[f32; 2]; 2]>,
}

enum Prop {
    Text(Vec<u8>),
    Floats(Vec<f64>),
    Ints(Vec<i64>),
    Other,
}

struct Node {
    name: Vec<u8>,
    props: Vec<Prop>,
    children: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name.as_bytes())
    }
    fn floats(&self, name: &str) -> Option<&[f64]> {
        match self.child(name)?.props.first()? {
            Prop::Floats(v) => Some(v),
            _ => None,
        }
    }
    fn ints(&self, name: &str) -> Option<&[i64]> {
        match self.child(name)?.props.first()? {
            Prop::Ints(v) => Some(v),
            _ => None,
        }
    }
    fn text(&self, name: &str) -> Option<&[u8]> {
        match self.child(name)?.props.first()? {
            Prop::Text(v) => Some(v),
            _ => None,
        }
    }
}

const BROKEN: &str = "File FBX rusak atau terpotong";

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    wide: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos.checked_add(n).ok_or(BROKEN)?;
        let out = self.data.get(self.pos..end).ok_or(BROKEN)?;
        self.pos = end;
        Ok(out)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn word(&mut self) -> Result<usize, String> {
        let v = if self.wide {
            u64::from_le_bytes(self.array()?)
        } else {
            u64::from(self.u32()?)
        };
        usize::try_from(v).map_err(|_| BROKEN.into())
    }

    /// `Ok(None)` adalah penanda akhir daftar node.
    fn node(&mut self, depth: usize) -> Result<Option<Node>, String> {
        let start = self.pos;
        let end = self.word()?;
        let count = self.word()?;
        let _property_bytes = self.word()?;
        let len = self.array::<1>()?[0] as usize;
        let name = self.take(len)?.to_vec();
        if end == 0 {
            return Ok(None);
        }
        if end <= start || end > self.data.len() || depth > MAX_DEPTH {
            return Err(BROKEN.into());
        }
        let mut props = Vec::new();
        for _ in 0..count {
            props.push(self.property()?);
        }
        let mut children = Vec::new();
        while self.pos < end {
            match self.node(depth + 1)? {
                Some(child) => children.push(child),
                None => break,
            }
        }
        self.pos = end;
        Ok(Some(Node {
            name,
            props,
            children,
        }))
    }

    fn property(&mut self) -> Result<Prop, String> {
        let kind = self.array::<1>()?[0];
        Ok(match kind {
            b'C' => {
                self.take(1)?;
                Prop::Other
            }
            b'Y' => {
                self.take(2)?;
                Prop::Other
            }
            b'I' | b'F' => {
                self.take(4)?;
                Prop::Other
            }
            b'D' | b'L' => {
                self.take(8)?;
                Prop::Other
            }
            b'S' | b'R' => {
                let len = self.u32()? as usize;
                Prop::Text(self.take(len)?.to_vec())
            }
            b'd' | b'f' | b'i' | b'l' | b'b' | b'c' => {
                let count = self.u32()? as usize;
                let encoding = self.u32()?;
                let stored = self.u32()? as usize;
                let size = match kind {
                    b'd' | b'l' => 8,
                    b'f' | b'i' => 4,
                    _ => 1,
                };
                let bytes = count.checked_mul(size).ok_or(BROKEN)?;
                if bytes > MAX_ARRAY_BYTES {
                    return Err("Model terlalu besar".into());
                }
                let raw = self.take(stored)?;
                let unpacked;
                let raw = if encoding == 1 {
                    unpacked = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(raw, bytes)
                        .map_err(|_| BROKEN)?;
                    &unpacked[..]
                } else {
                    raw
                };
                if raw.len() != bytes {
                    return Err(BROKEN.into());
                }
                match kind {
                    b'd' => Prop::Floats(
                        raw.as_chunks::<8>()
                            .0
                            .iter()
                            .map(|c| f64::from_le_bytes(*c))
                            .collect(),
                    ),
                    b'f' => Prop::Floats(
                        raw.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| f64::from(f32::from_le_bytes(*c)))
                            .collect(),
                    ),
                    b'i' => Prop::Ints(
                        raw.as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| i64::from(i32::from_le_bytes(*c)))
                            .collect(),
                    ),
                    _ => Prop::Other,
                }
            }
            _ => return Err(BROKEN.into()),
        })
    }
}

/// Satu lapisan (normal atau UV): nilai langsung plus indeks opsional.
struct Layer<'a> {
    values: &'a [f64],
    index: Option<&'a [i64]>,
    by_corner: bool,
}

impl Layer<'_> {
    fn of<'a>(node: &'a Node, values: &str, index: &str) -> Option<Layer<'a>> {
        let by_corner = match node.text("MappingInformationType")? {
            b"ByPolygonVertex" => true,
            b"ByVertice" | b"ByVertex" => false,
            _ => return None,
        };
        let indexed = node.text("ReferenceInformationType")? == b"IndexToDirect";
        Some(Layer {
            values: node.floats(values)?,
            index: if indexed { node.ints(index) } else { None },
            by_corner,
        })
    }

    fn slot(&self, corner: usize, vertex: usize) -> Option<usize> {
        let at = if self.by_corner { corner } else { vertex };
        match self.index {
            Some(index) => usize::try_from(*index.get(at)?).ok(),
            None => Some(at),
        }
    }

    fn get<const N: usize>(&self, slot: usize) -> Option<[f32; N]> {
        let from = slot.checked_mul(N)?;
        let values = self.values.get(from..from.checked_add(N)?)?;
        Some(std::array::from_fn(|k| values[k] as f32))
    }
}

/// Sisi UV → (jumlah pemakaian, titik ujungnya). Kunci: pasangan (titik, indeks UV).
type Edges = HashMap<[(usize, usize); 2], (u32, [u32; 2])>;

fn geometry(node: &Node, model: &mut Model) -> Result<(), String> {
    let (Some(points), Some(corners)) = (node.floats("Vertices"), node.ints("PolygonVertexIndex"))
    else {
        return Ok(());
    };
    let normals = node
        .child("LayerElementNormal")
        .and_then(|n| Layer::of(n, "Normals", "NormalsIndex"))
        .ok_or("Model tidak punya normal yang bisa dibaca")?;
    let uvs = node
        .child("LayerElementUV")
        .and_then(|n| Layer::of(n, "UV", "UVIndex"))
        .ok_or("Model tidak punya UV; desain tidak bisa ditempel")?;
    let mut unique: HashMap<(usize, usize, usize), u32> = HashMap::new();
    let mut edges: Edges = HashMap::new();
    let mut polygon: Vec<(u32, (usize, usize))> = Vec::new();
    for (corner, &raw) in corners.iter().enumerate() {
        // Indeks terakhir tiap poligon disimpan sebagai bit-komplemen.
        let last = raw < 0;
        let vertex = usize::try_from(if last { !raw } else { raw }).map_err(|_| BROKEN)?;
        let n = normals.slot(corner, vertex).ok_or(BROKEN)?;
        let t = uvs.slot(corner, vertex).ok_or(BROKEN)?;
        let id = match unique.get(&(vertex, n, t)) {
            Some(&id) => id,
            None => {
                let from = vertex.checked_mul(3).ok_or(BROKEN)?;
                let p = points.get(from..from + 3).ok_or(BROKEN)?;
                let normal: [f32; 3] = normals.get(n).ok_or(BROKEN)?;
                let [u, v]: [f32; 2] = uvs.get(t).ok_or(BROKEN)?;
                let position = [p[0] as f32, p[1] as f32, p[2] as f32];
                if !position
                    .iter()
                    .chain(&normal)
                    .chain(&[u, v])
                    .all(|x| x.is_finite())
                {
                    return Err(BROKEN.into());
                }
                let id = u32::try_from(model.positions.len()).map_err(|_| BROKEN)?;
                model.positions.push(position);
                model.normals.push(normal);
                model.uvs.push([u, 1.0 - v]);
                unique.insert((vertex, n, t), id);
                id
            }
        };
        polygon.push((id, (vertex, t)));
        if !last {
            continue;
        }
        for k in 2..polygon.len() {
            model
                .indices
                .extend([polygon[0].0, polygon[k - 1].0, polygon[k].0]);
        }
        for k in 0..polygon.len() {
            let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
            let key = if a.1 < b.1 { [a.1, b.1] } else { [b.1, a.1] };
            edges.entry(key).or_insert((0, [a.0, b.0])).0 += 1;
        }
        polygon.clear();
    }
    let mut open: Vec<[u32; 2]> = edges
        .into_values()
        .filter(|(count, _)| *count == 1)
        .map(|(_, ends)| ends)
        .collect();
    open.sort_unstable();
    model
        .outline
        .extend(open.iter().map(|e| e.map(|i| model.uvs[i as usize])));
    Ok(())
}

/// Baca model dari isi file FBX biner.
pub fn parse(data: &[u8]) -> Result<Model, String> {
    if !data.starts_with(MAGIC) {
        return Err("Bukan FBX biner. Ekspor ulang sebagai FBX (Binary).".into());
    }
    let mut reader = Reader {
        data,
        pos: 23,
        wide: false,
    };
    reader.wide = reader.u32()? >= 7500;
    let mut model = Model::default();
    let mut seen = HashSet::new();
    while reader.pos < data.len() {
        let Some(node) = reader.node(0)? else { break };
        if node.name != b"Objects" {
            continue;
        }
        for (i, child) in node.children.iter().enumerate() {
            if child.name == b"Geometry" && seen.insert(i) {
                geometry(child, &mut model)?;
            }
        }
    }
    if model.indices.is_empty() {
        return Err("Tidak ada mesh di dalam file FBX".into());
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if hi[1] - lo[1] <= f32::EPSILON {
        return Err("Ukuran model tidak masuk akal".into());
    }
    let scale = HEIGHT_MM / (hi[1] - lo[1]);
    for p in &mut model.positions {
        for k in 0..3 {
            p[k] = (p[k] - (lo[k] + hi[k]) * 0.5) * scale;
        }
    }
    Ok(model)
}
