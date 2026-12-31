//! Pembaca GLB (glTF 2.0 biner, satu file). Menghasilkan `Model` yang sama dengan FBX.
//! Satuan glTF adalah meter, sumbu Y ke atas, dan v tekstur sudah ke bawah.
//! Masukan dianggap tidak tepercaya: rentang tiap data diperiksa sebelum dibaca.

use crate::{
    fbx::Facts,
    model::{
        self, MaterialInfo, Model, Part, Texture, TextureUse, UvSet, MAX_UV_SETS, NO_MATERIAL,
    },
    transform::{self, Matrix},
};
use gltf::{
    accessor::{DataType, Dimensions},
    mesh::Mode,
    Accessor, Gltf, Node, Primitive, Semantic,
};
use std::collections::{BTreeSet, HashMap};

pub const MAGIC: &[u8] = b"glTF";
const BROKEN: &str = "File GLB rusak atau terpotong";
const MAX_DEPTH: usize = 64;
const MAX_VERTICES: usize = 8_000_000;
const MAX_TEXTURE_SIDE: u32 = 16_384;
/// Ekstensi yang hanya mengubah tampilan material, yang memang tidak dipakai renderer.
const MATERIAL_EXTENSION: &str = "KHR_materials_";

fn unsupported(extension: &str) -> String {
    let what = match extension {
        "KHR_draco_mesh_compression" => "kompresi Draco",
        "EXT_meshopt_compression" => "kompresi meshopt",
        "KHR_mesh_quantization" => "kuantisasi mesh",
        "KHR_texture_basisu" => "tekstur KTX2/Basis",
        "EXT_texture_webp" => "tekstur WebP",
        "KHR_texture_transform" => "transformasi UV tekstur",
        other => return format!("GLB memakai ekstensi {other} yang belum didukung"),
    };
    format!("GLB memakai {what} ({extension}) yang belum didukung. Ekspor ulang tanpa opsi itu.")
}

/// Struktur file yang sudah diperiksa, beserta isi biner tunggalnya.
fn open(data: &[u8]) -> Result<Gltf, String> {
    if !data.starts_with(MAGIC) || data.len() < 12 {
        return Err("Bukan file GLB".into());
    }
    if data[4..8] != 2u32.to_le_bytes() {
        return Err("Hanya glTF versi 2 yang didukung".into());
    }
    let length = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if length != data.len() {
        return Err(BROKEN.into());
    }
    // Ekstensi dibaca dulu, agar pesannya jelas dan bukan sekadar "tidak valid".
    let loose = Gltf::from_slice_without_validation(data).map_err(|_| BROKEN)?;
    if let Some(name) = loose.document.extensions_required().next() {
        if !name.starts_with(MATERIAL_EXTENSION) {
            return Err(unsupported(name));
        }
    }
    let file = Gltf::from_slice(data).map_err(|e| format!("{BROKEN}: {e}"))?;
    let blob = file.blob.as_deref().map_or(0, <[u8]>::len);
    for buffer in file.document.buffers() {
        if !matches!(buffer.source(), gltf::buffer::Source::Bin) {
            return Err("GLB merujuk file data di luar. Ekspor sebagai satu file .glb.".into());
        }
        if buffer.index() > 0 || buffer.length() > blob {
            return Err(BROKEN.into());
        }
    }
    for view in file.document.views() {
        let end = view.offset().checked_add(view.length()).ok_or(BROKEN)?;
        if end > blob {
            return Err(BROKEN.into());
        }
    }
    for accessor in file.document.accessors() {
        if accessor.sparse().is_some() {
            return Err("GLB memakai accessor sparse yang belum didukung".into());
        }
        let view = accessor.view().ok_or(BROKEN)?;
        let stride = view.stride().unwrap_or(accessor.size());
        let end = accessor
            .count()
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(accessor.size()))
            .and_then(|n| n.checked_add(accessor.offset()));
        if stride < accessor.size() || end.is_none_or(|end| end > view.length()) {
            return Err(BROKEN.into());
        }
    }
    Ok(file)
}

fn expect(accessor: &Accessor, types: &[DataType], shape: Dimensions) -> Result<(), String> {
    if types.contains(&accessor.data_type()) && accessor.dimensions() == shape {
        Ok(())
    } else {
        Err(format!(
            "{BROKEN}: jenis data accessor {} tidak sesuai",
            accessor.index()
        ))
    }
}

/// glTF menyimpan matriks per kolom; `Matrix` per baris.
fn local(node: &Node) -> Matrix {
    let m = node.transform().matrix();
    std::array::from_fn(|r| std::array::from_fn(|c| f64::from(m[c][r])))
}

/// Semua node bermesh beserta matriks dunianya, urut sesuai pohon scene.
fn mesh_nodes<'a>(file: &'a Gltf) -> Result<Vec<(Node<'a>, Matrix)>, String> {
    let document = &file.document;
    let roots: Vec<Node> = match document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        Some(scene) => scene.nodes().collect(),
        None => {
            let children: BTreeSet<usize> = document
                .nodes()
                .flat_map(|n| n.children().map(|c| c.index()).collect::<Vec<_>>())
                .collect();
            document
                .nodes()
                .filter(|n| !children.contains(&n.index()))
                .collect()
        }
    };
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack: Vec<(Node, Matrix, usize)> = roots
        .into_iter()
        .rev()
        .map(|n| (n, transform::IDENTITY, 0))
        .collect();
    while let Some((node, parent, depth)) = stack.pop() {
        if depth > MAX_DEPTH || !seen.insert(node.index()) {
            return Err("Hierarki node GLB berputar atau terlalu dalam".into());
        }
        let world = transform::multiply(&parent, &local(&node));
        let children: Vec<Node> = node.children().collect();
        for child in children.into_iter().rev() {
            stack.push((child, world, depth + 1));
        }
        if node.mesh().is_some() {
            found.push((node, world));
        }
    }
    Ok(found)
}

fn triangles(mode: Mode, order: &[u32]) -> Vec<[u32; 3]> {
    match mode {
        Mode::Triangles => order.as_chunks::<3>().0.to_vec(),
        Mode::TriangleStrip => order
            .windows(3)
            .enumerate()
            .map(|(i, w)| {
                if i % 2 == 0 {
                    [w[0], w[1], w[2]]
                } else {
                    [w[1], w[0], w[2]]
                }
            })
            .collect(),
        Mode::TriangleFan => order
            .get(1..)
            .unwrap_or_default()
            .windows(2)
            .map(|w| [order[0], w[0], w[1]])
            .collect(),
        _ => Vec::new(),
    }
}

struct Builder {
    model: Model,
    /// Set UV kedua dan seterusnya.
    extra: Vec<Vec<[f32; 2]>>,
    set_count: usize,
    welded: HashMap<[u32; 9 + 2 * (MAX_UV_SETS - 1)], u32>,
    /// Indeks material glTF → indeks `Model::materials`.
    slots: HashMap<usize, u8>,
    padded: bool,
}

impl Builder {
    fn primitive(
        &mut self,
        primitive: &Primitive,
        matrix: &Matrix,
        blob: &[u8],
        name: &str,
    ) -> Result<(), String> {
        let normal_matrix = transform::normal_matrix(matrix).ok_or("Skala node bernilai nol")?;
        let mirrored = transform::determinant(matrix) < 0.0;
        let positions = primitive
            .get(&Semantic::Positions)
            .ok_or_else(|| format!("Mesh “{name}” tidak punya posisi"))?;
        expect(&positions, &[DataType::F32], Dimensions::Vec3)?;
        let normals = primitive
            .get(&Semantic::Normals)
            .ok_or_else(|| format!("Mesh “{name}” tidak punya normal yang bisa dibaca"))?;
        expect(&normals, &[DataType::F32], Dimensions::Vec3)?;
        let count = positions.count();
        if count > MAX_VERTICES || self.model.positions.len() + count > MAX_VERTICES {
            return Err("Model terlalu besar".into());
        }
        if normals.count() != count {
            return Err(BROKEN.into());
        }
        let reader = primitive.reader(|_| Some(blob));
        let mut sets = Vec::new();
        for set in 0..MAX_UV_SETS as u32 {
            let Some(accessor) = primitive.get(&Semantic::TexCoords(set)) else {
                break;
            };
            expect(
                &accessor,
                &[DataType::F32, DataType::U8, DataType::U16],
                Dimensions::Vec2,
            )?;
            if accessor.count() != count {
                return Err(BROKEN.into());
            }
            let values: Vec<[f32; 2]> = reader
                .read_tex_coords(set)
                .ok_or(BROKEN)?
                .into_f32()
                .collect();
            sets.push(values);
        }
        if sets.is_empty() {
            return Err(format!(
                "Mesh “{name}” tidak punya UV; desain tidak bisa ditempel"
            ));
        }
        let points: Vec<[f32; 3]> = reader.read_positions().ok_or(BROKEN)?.collect();
        let directions: Vec<[f32; 3]> = reader.read_normals().ok_or(BROKEN)?.collect();
        let order: Vec<u32> = match primitive.indices() {
            Some(accessor) => {
                expect(
                    &accessor,
                    &[DataType::U8, DataType::U16, DataType::U32],
                    Dimensions::Scalar,
                )?;
                reader.read_indices().ok_or(BROKEN)?.into_u32().collect()
            }
            None => (0..count as u32).collect(),
        };
        if points.len() != count || order.iter().any(|&i| i as usize >= count) {
            return Err(BROKEN.into());
        }
        let material = primitive
            .material()
            .index()
            .and_then(|i| self.slots.get(&i).copied())
            .unwrap_or(NO_MATERIAL);
        if sets.len() < self.set_count {
            self.padded = true;
        }
        let mut ids = vec![u32::MAX; count];
        for triangle in triangles(primitive.mode(), &order) {
            let mut corner = [0u32; 3];
            for (slot, &source) in corner.iter_mut().zip(&triangle) {
                let at = source as usize;
                if ids[at] == u32::MAX {
                    let p = points[at].map(f64::from);
                    let position = transform::point(matrix, p);
                    let normal = transform::direction(&normal_matrix, directions[at]);
                    let uv = sets[0][at];
                    // Set yang tidak dimiliki mesh ini memakai set pertama.
                    let others: [[f32; 2]; MAX_UV_SETS - 1] =
                        std::array::from_fn(|k| match sets.get(k + 1) {
                            Some(set) if k + 1 < self.set_count => set[at],
                            _ if k + 1 < self.set_count => uv,
                            _ => [0.0; 2],
                        });
                    if !position
                        .iter()
                        .chain(&normal)
                        .chain(&uv)
                        .chain(others.as_flattened())
                        .all(|x| x.is_finite())
                    {
                        return Err(BROKEN.into());
                    }
                    let mut key = [0u32; 9 + 2 * (MAX_UV_SETS - 1)];
                    let values = position
                        .iter()
                        .chain(&normal)
                        .chain(&uv)
                        .copied()
                        .chain([f32::from(material)])
                        .chain(others.as_flattened().iter().copied());
                    for (k, v) in key.iter_mut().zip(values) {
                        *k = v.to_bits();
                    }
                    let next = u32::try_from(self.model.positions.len()).map_err(|_| BROKEN)?;
                    let id = *self.welded.entry(key).or_insert(next);
                    if id == next {
                        self.model.positions.push(position);
                        self.model.normals.push(normal);
                        self.model.uvs.push(uv);
                        self.model.vertex_material.push(material);
                        for (set, &value) in self.extra.iter_mut().zip(&others) {
                            set.push(value);
                        }
                    }
                    ids[at] = id;
                }
                *slot = ids[at];
            }
            if mirrored {
                corner.swap(1, 2);
            }
            self.model.indices.extend(corner);
        }
        self.model.mirrored |= mirrored;
        Ok(())
    }
}

fn image_bytes(image: &gltf::Image, blob: &[u8]) -> Option<(String, Vec<u8>)> {
    match image.source() {
        gltf::image::Source::View { view, mime_type } => {
            let bytes = blob.get(view.offset()..view.offset().checked_add(view.length())?)?;
            Some((mime_type.to_owned(), bytes.to_vec()))
        }
        gltf::image::Source::Uri { .. } => None,
    }
}

/// Ukuran piksel bila gambarnya PNG/JPEG yang utuh.
fn decode(bytes: &[u8]) -> Result<[u32; 2], String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_TEXTURE_SIDE);
    limits.max_image_height = Some(MAX_TEXTURE_SIDE);
    reader.limits(limits);
    let image = reader.decode().map_err(|e| e.to_string())?;
    Ok([image.width(), image.height()])
}

fn textures(file: &Gltf, blob: &[u8], notes: &mut Vec<String>) -> Vec<Texture> {
    file.document
        .images()
        .map(|image| {
            let name = image
                .name()
                .map_or_else(|| format!("Tekstur {}", image.index() + 1), str::to_owned);
            let Some((mime, bytes)) = image_bytes(&image, blob) else {
                notes.push(format!("{name}: tidak tertanam di file, tidak dibaca"));
                return Texture {
                    name,
                    ..Texture::default()
                };
            };
            let size = decode(&bytes).unwrap_or_else(|e| {
                notes.push(format!("{name} ({mime}) gagal dibaca: {e}"));
                [0, 0]
            });
            Texture {
                name,
                mime,
                bytes,
                size,
            }
        })
        .collect()
}

fn material_info(material: &gltf::Material) -> MaterialInfo {
    let used = |texture: gltf::Texture, set: u32| TextureUse {
        texture: texture.source().index() as u32,
        uv_set: set,
    };
    let pbr = material.pbr_metallic_roughness();
    MaterialInfo {
        base_color: pbr.base_color_factor(),
        metallic: pbr.metallic_factor(),
        roughness: pbr.roughness_factor(),
        base_color_texture: pbr
            .base_color_texture()
            .map(|t| used(t.texture(), t.tex_coord())),
        normal_texture: material
            .normal_texture()
            .map(|t| used(t.texture(), t.tex_coord())),
        metallic_roughness_texture: pbr
            .metallic_roughness_texture()
            .map(|t| used(t.texture(), t.tex_coord())),
    }
}

/// Peringatan untuk isi material yang dibaca tetapi tidak ditampilkan renderer.
fn material_notes(file: &Gltf, model: &Model, notes: &mut Vec<String>) {
    let used: Vec<gltf::Material> = file.document.materials().collect();
    let info = &model.material_info;
    if info
        .iter()
        .any(|m| m.base_color_texture.is_some() || m.base_color[..3] != [1.0; 3])
    {
        notes.push(
            "Warna dan tekstur base color material tidak ditampilkan; 3D memakai warna pilihan \
             dan gambar desain"
                .into(),
        );
    }
    if info
        .iter()
        .any(|m| m.metallic_roughness_texture.is_some() || m.metallic > 0.0)
    {
        notes.push(
            "Metallic/roughness dari file tidak ditampilkan; kilap diatur lewat Library Kain"
                .into(),
        );
    }
    let mut missing = BTreeSet::new();
    for m in &used {
        if m.emissive_factor() != [0.0; 3] || m.emissive_texture().is_some() {
            missing.insert("emissive");
        }
        if m.occlusion_texture().is_some() {
            missing.insert("occlusion");
        }
        if m.alpha_mode() != gltf::material::AlphaMode::Opaque {
            missing.insert("transparansi");
        }
        if m.normal_texture().is_some_and(|n| n.scale() != 1.0) {
            missing.insert("skala peta normal");
        }
    }
    if !missing.is_empty() {
        let list: Vec<&str> = missing.into_iter().collect();
        notes.push(format!("Belum didukung renderer: {}", list.join(", ")));
    }
    if info
        .iter()
        .any(|m| m.normal_texture.is_some_and(|n| n.uv_set != 0))
    {
        notes.push("Sebagian peta normal memakai set UV lain dari set pertama".into());
    }
    let normals: BTreeSet<u32> = info
        .iter()
        .filter_map(|m| Some(m.normal_texture?.texture))
        .collect();
    if normals.len() > 1 {
        notes.push(format!(
            "{} peta normal berbeda; hanya milik bagian terbesar yang dipakai",
            normals.len()
        ));
    }
}

pub fn parse_with_facts(data: &[u8]) -> Result<(Model, Facts), String> {
    let file = open(data)?;
    let blob = file.blob.as_deref().unwrap_or_default();
    let nodes = mesh_nodes(&file)?;
    let primitives = || {
        nodes
            .iter()
            .filter_map(|(n, _)| n.mesh())
            .flat_map(|m| m.primitives().collect::<Vec<_>>())
    };
    let mut notes = Vec::new();

    // Material yang benar-benar dipakai, urut sesuai file; nama kembar diberi nomor.
    let used: BTreeSet<usize> = primitives().filter_map(|p| p.material().index()).collect();
    if used.len() >= usize::from(NO_MATERIAL) {
        return Err("Model punya terlalu banyak material".into());
    }
    let mut names: Vec<String> = Vec::new();
    let mut info = Vec::new();
    let mut slots = HashMap::new();
    for material in file.document.materials() {
        let Some(index) = material.index().filter(|i| used.contains(i)) else {
            continue;
        };
        let base = material
            .name()
            .map_or_else(|| format!("Material {}", index + 1), str::to_owned);
        let mut name = base.clone();
        let mut number = 1;
        while names.contains(&name) {
            number += 1;
            name = format!("{base} ({number})");
        }
        slots.insert(index, names.len() as u8);
        names.push(name);
        info.push(material_info(&material));
    }
    // Ubin dan geseran UV per tekstur tidak dibaca, jadi petanya akan salah tempat.
    if file
        .document
        .extensions_used()
        .any(|e| e == "KHR_texture_transform")
    {
        for material in &mut info {
            if material.normal_texture.take().is_some() && notes.is_empty() {
                notes.push(
                    "Transformasi UV tekstur (KHR_texture_transform) belum didukung; peta normal \
                     tertanam tidak dipakai"
                        .to_owned(),
                );
            }
        }
    }

    let set_count = primitives()
        .map(|p| {
            (0..MAX_UV_SETS as u32)
                .take_while(|&s| p.get(&Semantic::TexCoords(s)).is_some())
                .count()
        })
        .max()
        .unwrap_or(0);
    if primitives().any(|p| p.get(&Semantic::TexCoords(MAX_UV_SETS as u32)).is_some()) {
        notes.push(format!("Hanya {MAX_UV_SETS} set UV pertama yang disimpan"));
    }
    let mut builder = Builder {
        model: Model {
            materials: names,
            material_info: info,
            ..Model::default()
        },
        extra: vec![Vec::new(); set_count.saturating_sub(1)],
        set_count,
        welded: HashMap::new(),
        slots,
        padded: false,
    };
    let (mut skinned, mut morphed, mut skipped, mut tangents) = (false, false, 0usize, false);
    for (node, world) in &nodes {
        let Some(mesh) = node.mesh() else { continue };
        let name = node
            .name()
            .or_else(|| mesh.name())
            .unwrap_or_default()
            .to_owned();
        // Titik mesh berskin sudah dalam ruang bind; transformasi node-nya tidak dipakai.
        let matrix = if node.skin().is_some() {
            skinned = true;
            transform::IDENTITY
        } else {
            *world
        };
        let (vertices, faces) = (
            builder.model.positions.len(),
            builder.model.indices.len() / 3,
        );
        for primitive in mesh.primitives() {
            if !matches!(
                primitive.mode(),
                Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
            ) {
                skipped += 1;
                continue;
            }
            morphed |= primitive.morph_targets().len() > 0;
            tangents |= primitive.get(&Semantic::Tangents).is_some();
            builder.primitive(&primitive, &matrix, blob, &name)?;
        }
        let faces = builder.model.indices.len() / 3 - faces;
        if faces > 0 {
            builder.model.parts.push(Part {
                name,
                vertices: builder.model.positions.len() - vertices,
                triangles: faces,
            });
        }
    }
    let Builder {
        mut model,
        extra,
        padded,
        ..
    } = builder;
    if model.indices.is_empty() {
        return Err("Tidak ada mesh di dalam file GLB".into());
    }
    model.outline = model::outline_of(&model.indices, &model.uvs);
    if !extra.is_empty() {
        model.uv_sets = std::iter::once(model.uvs.clone())
            .chain(extra)
            .map(|uvs| UvSet {
                name: String::new(),
                outline: model::outline_of(&model.indices, &uvs),
                uvs,
            })
            .collect();
    }
    if skinned {
        notes.push("Rig/skin tidak dipakai; yang tampil pose saat diekspor (bind)".into());
    }
    if morphed {
        notes.push("Morph target diabaikan".into());
    }
    if skipped > 0 {
        notes.push(format!("{skipped} bagian berupa garis/titik diabaikan"));
    }
    if padded {
        notes.push("Sebagian mesh punya lebih sedikit set UV; set pertama dipakai ulang".into());
    }
    model.textures = textures(&file, blob, &mut notes);
    material_notes(&file, &model, &mut notes);
    model.notes = notes;
    // Meter → cm.
    model::finish(&mut model, 100.0)?;
    let facts = Facts {
        tangents,
        textures: model.textures.iter().map(|t| t.name.clone()).collect(),
    };
    Ok((model, facts))
}

/// Jumlah sendi skin; `None` bila tidak ada skinning.
pub fn bone_count(data: &[u8]) -> Result<Option<usize>, String> {
    let file = open(data)?;
    let joints: BTreeSet<usize> = file
        .document
        .skins()
        .flat_map(|s| s.joints().map(|j| j.index()).collect::<Vec<_>>())
        .collect();
    Ok((!joints.is_empty()).then_some(joints.len()))
}
