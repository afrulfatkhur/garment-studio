//! Pembaca FBX biner untuk model pakaian jadi: posisi, normal, UV, material, dan transformasi
//! node (termasuk induk, pivot, dan transformasi geometri). Skema `InheritType`, deformer,
//! animasi, dan FBX ASCII tidak didukung.
//! Hasilnya dipusatkan, sumbu Y ke atas, diskalakan ke `HEIGHT_MM`; ukuran asli dicatat.
//! Masukan dianggap tidak tepercaya: setiap panjang dan indeks diperiksa.

pub use crate::model::{Model, Part, HEIGHT_MM, NO_MATERIAL};
use crate::{
    model::{self, UvSet, MAX_UV_SETS},
    transform::{self, Matrix},
};
use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasherDefault, Hasher},
};

const MAGIC: &[u8] = b"Kaydara FBX Binary  \x00";
/// Batas satu larik setelah dibuka, agar file rusak tidak menghabiskan memori.
const MAX_ARRAY_BYTES: usize = 256 << 20;
const MAX_DEPTH: usize = 16;

pub(crate) enum Prop {
    Text(Vec<u8>),
    Floats(Vec<f64>),
    Ints(Vec<i64>),
    Int(i64),
    Float(f64),
    Other,
}

pub(crate) struct Node {
    pub(crate) name: Vec<u8>,
    pub(crate) props: Vec<Prop>,
    pub(crate) children: Vec<Node>,
}

impl Node {
    pub(crate) fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name.as_bytes())
    }
    pub(crate) fn floats(&self, name: &str) -> Option<&[f64]> {
        match self.child(name)?.props.first()? {
            Prop::Floats(v) => Some(v),
            _ => None,
        }
    }
    pub(crate) fn ints(&self, name: &str) -> Option<&[i64]> {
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
            b'I' => Prop::Int(i64::from(i32::from_le_bytes(self.array()?))),
            b'F' => Prop::Float(f64::from(f32::from_le_bytes(self.array()?))),
            b'D' => Prop::Float(f64::from_le_bytes(self.array()?)),
            b'L' => Prop::Int(i64::from_le_bytes(self.array()?)),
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
type Edges = FastMap<[(usize, usize); 2], (u32, [u32; 2])>;

/// Hash cepat untuk kunci indeks. Tabelnya hanya hidup selama satu file dibaca, jadi
/// ketahanan terhadap tabrakan yang disengaja tidak sepenting waktu muat.
#[derive(Default)]
struct IndexHasher(u64);

impl Hasher for IndexHasher {
    fn finish(&self) -> u64 {
        // Bit atas dan bawah sama-sama dipakai tabel hash.
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<IndexHasher>>;

/// `slots` memetakan nomor material lokal mesh ke indeks `Model::materials`.
fn geometry(
    node: &Node,
    matrix: &Matrix,
    slots: &[u8],
    set_count: usize,
    model: &mut Model,
    extra: &mut [Vec<[f32; 2]>],
) -> Result<bool, String> {
    let (Some(points), Some(corners)) = (node.floats("Vertices"), node.ints("PolygonVertexIndex"))
    else {
        return Ok(false);
    };
    let normal_matrix = transform::normal_matrix(matrix).ok_or("Skala node bernilai nol")?;
    let mirrored = transform::determinant(matrix) < 0.0;
    let normals = node
        .child("LayerElementNormal")
        .and_then(|n| Layer::of(n, "Normals", "NormalsIndex"))
        .ok_or("Model tidak punya normal yang bisa dibaca")?;
    let layers: Vec<Layer> = uv_nodes(node)
        .take(MAX_UV_SETS)
        .filter_map(|n| Layer::of(n, "UV", "UVIndex"))
        .collect();
    let uvs = layers
        .first()
        .ok_or("Model tidak punya UV; desain tidak bisa ditempel")?;
    let vertex_count = points.len() / 3;
    // Satu nilai per poligon, atau satu nilai untuk seluruh mesh.
    let layer = node.child("LayerElementMaterial");
    let by_polygon = layer.and_then(|n| n.ints("Materials")).unwrap_or_default();
    let slot_of = |polygon: usize| {
        let local = by_polygon.get(polygon).or(by_polygon.first()).copied();
        let local = local.and_then(|i| usize::try_from(i).ok()).unwrap_or(0);
        slots.get(local).copied().unwrap_or(NO_MATERIAL)
    };
    let mut polygon_index = 0;
    let mut unique: FastMap<(usize, usize, usize, u8, [usize; MAX_UV_SETS - 1]), u32> =
        FastMap::with_capacity_and_hasher(vertex_count, Default::default());
    let mut edges: Edges = FastMap::with_capacity_and_hasher(vertex_count * 2, Default::default());
    // Titik yang posisi, normal, dan UV-nya persis sama digabung walau indeks sumbernya beda.
    let mut welded: FastMap<[u32; 9 + 2 * (MAX_UV_SETS - 1)], u32> =
        FastMap::with_capacity_and_hasher(vertex_count, Default::default());
    let mut polygon: Vec<(u32, (usize, usize))> = Vec::new();
    for (corner, &raw) in corners.iter().enumerate() {
        // Indeks terakhir tiap poligon disimpan sebagai bit-komplemen.
        let last = raw < 0;
        let vertex = usize::try_from(if last { !raw } else { raw }).map_err(|_| BROKEN)?;
        let n = normals.slot(corner, vertex).ok_or(BROKEN)?;
        let t = uvs.slot(corner, vertex).ok_or(BROKEN)?;
        let material = slot_of(polygon_index);
        // Indeks set UV tambahan; nol bila file hanya punya satu set.
        let mut others = [0usize; MAX_UV_SETS - 1];
        for (other, layer) in others.iter_mut().zip(layers.iter().skip(1)) {
            *other = layer.slot(corner, vertex).ok_or(BROKEN)?;
        }
        let id = match unique.get(&(vertex, n, t, material, others)) {
            Some(&id) => id,
            None => {
                let from = vertex.checked_mul(3).ok_or(BROKEN)?;
                let p = points.get(from..from + 3).ok_or(BROKEN)?;
                let normal: [f32; 3] = normals.get(n).ok_or(BROKEN)?;
                let [u, v]: [f32; 2] = uvs.get(t).ok_or(BROKEN)?;
                let position = transform::point(matrix, [p[0], p[1], p[2]]);
                let normal = transform::direction(&normal_matrix, normal);
                if !position
                    .iter()
                    .chain(&normal)
                    .chain(&[u, v])
                    .all(|x| x.is_finite())
                {
                    return Err(BROKEN.into());
                }
                let next = u32::try_from(model.positions.len()).map_err(|_| BROKEN)?;
                let uv = [u, 1.0 - v];
                // Mesh yang tidak punya set itu memakai set pertama.
                let mut more = [[0.0f32; 2]; MAX_UV_SETS - 1];
                for (k, value) in more.iter_mut().enumerate().take(set_count - 1) {
                    *value = match layers.get(k + 1) {
                        Some(layer) => {
                            let [u, v]: [f32; 2] = layer.get(others[k]).ok_or(BROKEN)?;
                            [u, 1.0 - v]
                        }
                        None => uv,
                    };
                }
                if !more.as_flattened().iter().all(|x| x.is_finite()) {
                    return Err(BROKEN.into());
                }
                let base = [
                    position[0],
                    position[1],
                    position[2],
                    normal[0],
                    normal[1],
                    normal[2],
                    uv[0],
                    uv[1],
                    f32::from(material),
                ];
                let mut key = [0u32; 9 + 2 * (MAX_UV_SETS - 1)];
                for (k, v) in key.iter_mut().zip(base.iter().chain(more.as_flattened())) {
                    *k = v.to_bits();
                }
                let id = *welded.entry(key).or_insert(next);
                if id == next {
                    model.positions.push(position);
                    model.normals.push(normal);
                    model.uvs.push(uv);
                    model.vertex_material.push(material);
                    for (set, &value) in extra.iter_mut().zip(&more) {
                        set.push(value);
                    }
                }
                unique.insert((vertex, n, t, material, others), id);
                id
            }
        };
        polygon.push((id, (vertex, t)));
        if !last {
            continue;
        }
        for k in 2..polygon.len() {
            let (mut b, mut c) = (polygon[k - 1].0, polygon[k].0);
            if mirrored {
                std::mem::swap(&mut b, &mut c);
            }
            model.indices.extend([polygon[0].0, b, c]);
        }
        for k in 0..polygon.len() {
            let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
            let key = if a.1 < b.1 { [a.1, b.1] } else { [b.1, a.1] };
            edges.entry(key).or_insert((0, [a.0, b.0])).0 += 1;
        }
        polygon.clear();
        polygon_index += 1;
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
    model.mirrored |= mirrored;
    Ok(true)
}

fn uv_nodes(geometry: &Node) -> impl Iterator<Item = &Node> {
    geometry
        .children
        .iter()
        .filter(|c| c.name == b"LayerElementUV")
}

/// `Properties70` sebuah objek: nama → nilai angka.
pub(crate) fn properties(node: &Node) -> HashMap<&[u8], Vec<f64>> {
    let mut out = HashMap::new();
    let Some(list) = node.child("Properties70") else {
        return out;
    };
    for p in &list.children {
        let Some(Prop::Text(name)) = p.props.first() else {
            continue;
        };
        let values = p
            .props
            .iter()
            .skip(4)
            .filter_map(|v| match v {
                Prop::Float(f) => Some(*f),
                Prop::Int(i) => Some(*i as f64),
                _ => None,
            })
            .collect();
        out.insert(name.as_slice(), values);
    }
    out
}

pub(crate) fn id_of(node: &Node) -> Option<i64> {
    match node.props.first()? {
        Prop::Int(id) => Some(*id),
        _ => None,
    }
}

/// Nama objek FBX berbentuk `nama\0\x01Kelas`.
pub(crate) fn name_of(node: &Node) -> String {
    match node.props.get(1) {
        Some(Prop::Text(raw)) => {
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).into_owned()
        }
        _ => String::new(),
    }
}

/// Matriks dunia sebuah node `Model`, mengikuti rantai induknya.
pub(crate) fn world(
    id: i64,
    models: &HashMap<i64, &Node>,
    parent_of: &HashMap<i64, i64>,
) -> Result<Matrix, String> {
    let mut matrix = transform::IDENTITY;
    let mut current = Some(id);
    for _ in 0..64 {
        let Some(node) = current.and_then(|i| models.get(&i).map(|n| (i, *n))) else {
            return Ok(matrix);
        };
        matrix = transform::multiply(&transform::local(&properties(node.1)), &matrix);
        current = parent_of.get(&node.0).copied();
    }
    Err("Hierarki node FBX berputar".into())
}

/// Node tingkat atas sebuah file FBX biner.
pub(crate) fn nodes(data: &[u8]) -> Result<Vec<Node>, String> {
    if !data.starts_with(MAGIC) {
        return Err("Bukan FBX biner. Ekspor ulang sebagai FBX (Binary).".into());
    }
    let mut reader = Reader {
        data,
        pos: 23,
        wide: false,
    };
    reader.wide = reader.u32()? >= 7500;
    let mut top = Vec::new();
    // Daftar node teratas diakhiri node kosong; tanpanya file dianggap terpotong.
    while let Some(node) = reader.node(0)? {
        top.push(node);
    }
    Ok(top)
}

/// Baca model dari isi file FBX biner.
/// Keterangan file yang tidak disimpan di `Model`, untuk laporan validasi.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Facts {
    pub tangents: bool,
    /// Nama file tekstur yang dirujuk FBX. Aplikasi tidak memuatnya.
    pub textures: Vec<String>,
}

pub fn facts(data: &[u8]) -> Result<Facts, String> {
    Ok(facts_of(&nodes(data)?))
}

fn facts_of(top: &[Node]) -> Facts {
    fn walk(node: &Node, found: &mut Facts) {
        if node.name == b"LayerElementTangent" {
            found.tangents = true;
        }
        if node.name == b"RelativeFilename" || node.name == b"FileName" {
            if let Some(Prop::Text(text)) = node.props.first() {
                let path = String::from_utf8_lossy(text).replace('\\', "/");
                let name = path.rsplit('/').next().unwrap_or_default().to_owned();
                if !name.is_empty() && !found.textures.contains(&name) {
                    found.textures.push(name);
                }
            }
        }
        node.children.iter().for_each(|c| walk(c, found));
    }
    let mut found = Facts::default();
    top.iter().for_each(|n| walk(n, &mut found));
    found
}

pub fn parse(data: &[u8]) -> Result<Model, String> {
    build(&nodes(data)?)
}

/// Model dan fakta tambahan dengan sekali baca struktur file.
pub fn parse_with_facts(data: &[u8]) -> Result<(Model, Facts), String> {
    let top = nodes(data)?;
    Ok((build(&top)?, facts_of(&top)))
}

fn build(top: &[Node]) -> Result<Model, String> {
    let section = |name: &str| top.iter().find(|n| n.name == name.as_bytes());
    let objects = section("Objects").ok_or("Tidak ada mesh di dalam file FBX")?;
    let mut models = HashMap::new();
    let mut materials = HashMap::new();
    for child in &objects.children {
        let Some(id) = id_of(child) else { continue };
        if child.name == b"Model" {
            models.insert(id, child);
        } else if child.name == b"Material" {
            materials.insert(id, name_of(child));
        }
    }
    // Koneksi "OO": (anak, induk).
    let mut parent_of = HashMap::new();
    let mut used = HashSet::new();
    // Material tiap node menurut urutan koneksi; urutan itu yang dirujuk poligon.
    let mut attached: HashMap<i64, Vec<i64>> = HashMap::new();
    for c in section("Connections").map_or(&[][..], |c| &c.children) {
        let [Prop::Text(kind), Prop::Int(child), Prop::Int(parent), ..] = c.props.as_slice() else {
            continue;
        };
        if kind != b"OO" {
            continue;
        }
        if materials.contains_key(child) {
            used.insert(*child);
            attached.entry(*parent).or_default().push(*child);
        } else {
            parent_of.insert(*child, *parent);
        }
    }
    let mut used: Vec<i64> = used.into_iter().collect();
    used.sort_unstable();
    let mut names: Vec<String> = Vec::new();
    for id in &used {
        let base = materials.get(id).cloned().unwrap_or_default();
        let mut name = base.clone();
        let mut number = 1;
        while names.contains(&name) {
            number += 1;
            name = format!("{base} ({number})");
        }
        names.push(name);
    }
    let mut model = Model {
        materials: names,
        ..Model::default()
    };
    let geometries = || objects.children.iter().filter(|c| c.name == b"Geometry");
    let set_count = geometries()
        .map(|g| uv_nodes(g).count())
        .max()
        .unwrap_or(1)
        .clamp(1, MAX_UV_SETS);
    let set_names: Vec<String> = geometries()
        .max_by_key(|g| uv_nodes(g).count())
        .into_iter()
        .flat_map(uv_nodes)
        .take(set_count)
        .map(|n| String::from_utf8_lossy(n.text("Name").unwrap_or_default()).into_owned())
        .collect();
    let mut extra = vec![Vec::new(); set_count - 1];
    for child in &objects.children {
        if child.name != b"Geometry" {
            continue;
        }
        let owner = id_of(child).and_then(|id| parent_of.get(&id).copied());
        let mut matrix = transform::IDENTITY;
        let mut name = name_of(child);
        if let Some(owner) = owner.filter(|o| models.contains_key(o)) {
            let node = models[&owner];
            let geometric = transform::geometric(&properties(node));
            matrix = transform::multiply(&world(owner, &models, &parent_of)?, &geometric);
            name = name_of(node);
        }
        let (vertices, triangles) = (model.positions.len(), model.indices.len() / 3);
        let slots: Vec<u8> = owner
            .and_then(|o| attached.get(&o))
            .into_iter()
            .flatten()
            .map(|id| {
                let found = used.binary_search(id).ok();
                found
                    .and_then(|i| u8::try_from(i).ok())
                    .unwrap_or(NO_MATERIAL)
            })
            .collect();
        if geometry(child, &matrix, &slots, set_count, &mut model, &mut extra)? {
            model.parts.push(Part {
                name,
                vertices: model.positions.len() - vertices,
                triangles: model.indices.len() / 3 - triangles,
            });
        }
    }

    let settings = section("GlobalSettings")
        .map(properties)
        .unwrap_or_default();
    let setting = |name: &str, default: f64| {
        settings
            .get(name.as_bytes())
            .and_then(|v| v.first().copied())
            .unwrap_or(default)
    };
    // Sumbu Z ke atas diputar menjadi Y ke atas.
    if setting("UpAxis", 1.0) as i64 == 2 {
        let sign = if setting("UpAxisSign", 1.0) < 0.0 {
            -1.0
        } else {
            1.0
        };
        for v in model.positions.iter_mut().chain(model.normals.iter_mut()) {
            *v = [v[0], v[2] * sign, -v[1] * sign];
        }
    }
    let unit_cm = setting("UnitScaleFactor", 1.0) as f32;
    if model.indices.is_empty() {
        return Err("Tidak ada mesh di dalam file FBX".into());
    }
    model::finish(&mut model, unit_cm)?;
    if !extra.is_empty() {
        let first = UvSet {
            name: set_names.first().cloned().unwrap_or_default(),
            uvs: model.uvs.clone(),
            outline: model.outline.clone(),
        };
        let others = extra.into_iter().zip(set_names.into_iter().skip(1));
        model.uv_sets = std::iter::once(first)
            .chain(others.map(|(uvs, name)| UvSet {
                name,
                outline: model::outline_of(&model.indices, &uvs),
                uvs,
            }))
            .collect();
    }
    Ok(model)
}
