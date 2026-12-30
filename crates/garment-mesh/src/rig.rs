//! Fondasi rig: tulang, hierarki, bind pose, dan bobot kulit dari FBX, plus linear blend
//! skinning di CPU. Belum dipakai penampil; pose pengguna sekarang datang dari file per pose.
//!
//! Semua titik ada di ruang dunia file FBX (sebelum dipusatkan dan diskalakan oleh `fbx::parse`).
//! Diasumsikan posisi mesh saat bind sama dengan posisi node mesh di file.

use crate::{
    fbx::{self, Node, Prop},
    transform::{self, Matrix},
};
use std::collections::HashMap;

/// Tulang yang paling banyak memengaruhi satu titik; sisanya dibuang.
pub const INFLUENCES: usize = 4;
const MAX_BONES: usize = 1024;

#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    /// Selalu lebih kecil dari indeks tulang ini sendiri.
    pub parent: Option<usize>,
    /// Matriks dunia saat bind pose.
    pub bind: Matrix,
    inverse_bind: Matrix,
}

#[derive(Debug, Clone)]
pub struct SkinnedMesh {
    /// Titik kontrol saat bind, di ruang dunia.
    pub points: Vec<[f32; 3]>,
    /// `(indeks tulang, bobot)` per titik; bobotnya berjumlah 1, atau 0 bila tidak terikat.
    pub influences: Vec<[(u16, f32); INFLUENCES]>,
}

#[derive(Debug, Clone)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub meshes: Vec<SkinnedMesh>,
}

/// Invers matriks afin. `None` bila singular.
fn inverse(m: &Matrix) -> Option<Matrix> {
    let transposed = transform::normal_matrix(m)?;
    let mut out = transform::IDENTITY;
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = transposed[c][r];
        }
        out[r][3] = -(0..3).map(|c| out[r][c] * m[c][3]).sum::<f64>();
    }
    Some(out)
}

/// FBX menyimpan matriks dengan translasi di elemen 12..15.
fn matrix_of(values: &[f64]) -> Option<Matrix> {
    if values.len() != 16 || !values.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(std::array::from_fn(|r| {
        std::array::from_fn(|c| values[c * 4 + r])
    }))
}

fn class_of(node: &Node) -> &[u8] {
    match node.props.get(2) {
        Some(Prop::Text(class)) => class,
        _ => &[],
    }
}

fn is_joint(node: &Node) -> bool {
    matches!(class_of(node), b"LimbNode" | b"Limb" | b"Root")
}

const BROKEN: &str = "Data rangka di file FBX tidak konsisten";

/// `Ok(None)` bila file tidak punya skinning: modelnya tidak bisa digerakkan dengan tulang.
pub fn read(data: &[u8]) -> Result<Option<Rig>, String> {
    let top = fbx::nodes(data)?;
    let section = |name: &str| {
        top.iter()
            .find(|n| n.name == name.as_bytes())
            .map_or(&[][..], |n| &n.children)
    };
    let mut models = HashMap::new();
    let mut objects = HashMap::new();
    for node in section("Objects") {
        if let Some(id) = fbx::id_of(node) {
            objects.insert(id, node);
            if node.name == b"Model" {
                models.insert(id, node);
            }
        }
    }
    // Koneksi "OO" sebagai (anak, induk), urut sesuai file.
    let links: Vec<(i64, i64)> = section("Connections")
        .iter()
        .filter_map(|c| match c.props.as_slice() {
            [Prop::Text(kind), Prop::Int(child), Prop::Int(parent), ..] if kind == b"OO" => {
                Some((*child, *parent))
            }
            _ => None,
        })
        .collect();
    let deformer = |id: i64, class: &[u8]| {
        objects
            .get(&id)
            .is_some_and(|n| n.name == b"Deformer" && class_of(n) == class)
    };
    let mut parent_of = HashMap::new();
    let (mut geometry_of_skin, mut skin_of_cluster, mut bone_of_cluster) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for &(child, parent) in &links {
        if deformer(child, b"Skin") {
            geometry_of_skin.insert(child, parent);
        } else if deformer(child, b"Cluster") {
            skin_of_cluster.insert(child, parent);
        } else if models.contains_key(&child) && deformer(parent, b"Cluster") {
            bone_of_cluster.insert(parent, child);
        } else {
            parent_of.insert(child, parent);
        }
    }
    if skin_of_cluster.is_empty() {
        return Ok(None);
    }
    let mut clusters: Vec<i64> = skin_of_cluster.keys().copied().collect();
    clusters.sort_unstable();

    // Tulang: yang dipakai cluster beserta semua sendi di atasnya.
    let mut ids = Vec::new();
    for cluster in &clusters {
        let Some(&bone) = bone_of_cluster.get(cluster) else {
            continue;
        };
        let mut current = Some(bone);
        for _ in 0..MAX_BONES {
            let Some(id) = current else { break };
            if id != bone && !models.get(&id).is_some_and(|n| is_joint(n)) {
                break;
            }
            if !ids.contains(&id) {
                ids.push(id);
            }
            current = parent_of.get(&id).copied();
        }
    }
    if ids.is_empty() || ids.len() > MAX_BONES {
        return Err(BROKEN.into());
    }
    // Induk harus diproses sebelum anaknya.
    let depth = |mut id: i64| {
        let mut steps = 0;
        while let Some(&up) = parent_of.get(&id) {
            if !ids.contains(&up) || steps > MAX_BONES {
                break;
            }
            (id, steps) = (up, steps + 1);
        }
        steps
    };
    let mut ordered: Vec<(usize, i64)> = ids.iter().map(|&id| (depth(id), id)).collect();
    ordered.sort_unstable();
    if ordered.iter().any(|(d, _)| *d > MAX_BONES) {
        return Err("Hierarki tulang berputar".into());
    }
    let index: HashMap<i64, usize> = ordered
        .iter()
        .enumerate()
        .map(|(i, (_, id))| (*id, i))
        .collect();

    let mut linked = HashMap::new();
    for cluster in &clusters {
        if let (Some(&bone), Some(values)) = (
            bone_of_cluster.get(cluster),
            objects.get(cluster).and_then(|n| n.floats("TransformLink")),
        ) {
            linked.insert(bone, matrix_of(values).ok_or(BROKEN)?);
        }
    }
    let mut bones = Vec::with_capacity(ordered.len());
    for &(_, id) in &ordered {
        let bind = match linked.get(&id) {
            Some(m) => *m,
            None => fbx::world(id, &models, &parent_of)?,
        };
        bones.push(Bone {
            name: models.get(&id).map(|n| fbx::name_of(n)).ok_or(BROKEN)?,
            parent: parent_of.get(&id).and_then(|p| index.get(p).copied()),
            bind,
            inverse_bind: inverse(&bind).ok_or("Bind pose punya skala nol")?,
        });
    }

    let mut meshes = Vec::new();
    for node in section("Objects").iter().filter(|n| n.name == b"Geometry") {
        let (Some(id), Some(vertices)) = (fbx::id_of(node), node.floats("Vertices")) else {
            continue;
        };
        let mine: Vec<i64> = clusters
            .iter()
            .copied()
            .filter(|c| geometry_of_skin.get(&skin_of_cluster[c]) == Some(&id))
            .collect();
        if mine.is_empty() {
            continue;
        }
        let mut matrix = transform::IDENTITY;
        if let Some(&owner) = parent_of.get(&id).filter(|o| models.contains_key(o)) {
            let geometric = transform::geometric(&fbx::properties(models[&owner]));
            matrix = transform::multiply(&fbx::world(owner, &models, &parent_of)?, &geometric);
        }
        let points: Vec<[f32; 3]> = vertices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| transform::point(&matrix, *p))
            .collect();
        let mut weights: Vec<Vec<(u16, f32)>> = vec![Vec::new(); points.len()];
        for cluster in mine {
            let Some(bone) = bone_of_cluster.get(&cluster).and_then(|b| index.get(b)) else {
                continue;
            };
            let node = objects[&cluster];
            // Cluster tanpa titik itu sah: tulangnya tidak memengaruhi mesh ini.
            let points = node.ints("Indexes").unwrap_or(&[]);
            let values = node.floats("Weights").unwrap_or(&[]);
            if points.len() != values.len() {
                return Err(BROKEN.into());
            }
            for (&point, &weight) in points.iter().zip(values) {
                let slot = usize::try_from(point)
                    .ok()
                    .and_then(|p| weights.get_mut(p))
                    .ok_or(BROKEN)?;
                if weight.is_finite() && weight > 0.0 {
                    slot.push((*bone as u16, weight as f32));
                }
            }
        }
        let influences = weights
            .into_iter()
            .map(|mut list| {
                list.sort_by(|a, b| b.1.total_cmp(&a.1));
                list.truncate(INFLUENCES);
                let total: f32 = list.iter().map(|w| w.1).sum();
                std::array::from_fn(|k| list.get(k).map_or((0, 0.0), |&(b, w)| (b, w / total)))
            })
            .collect();
        meshes.push(SkinnedMesh { points, influences });
    }
    if meshes.is_empty() {
        return Ok(None);
    }
    Ok(Some(Rig { bones, meshes }))
}

impl Rig {
    /// Matriks kulit tiap tulang untuk sebuah pose. `rotations` adalah rotasi tambahan di ruang
    /// lokal sendi: `(indeks tulang, matriks)`. Tanpa rotasi, hasilnya identitas.
    pub fn pose(&self, rotations: &[(usize, Matrix)]) -> Vec<Matrix> {
        let mut current: Vec<Matrix> = Vec::with_capacity(self.bones.len());
        for (i, bone) in self.bones.iter().enumerate() {
            let mut matrix = match bone.parent {
                Some(p) => transform::multiply(
                    &current[p],
                    &transform::multiply(&self.bones[p].inverse_bind, &bone.bind),
                ),
                None => bone.bind,
            };
            for (_, rotation) in rotations.iter().filter(|r| r.0 == i) {
                matrix = transform::multiply(&matrix, rotation);
            }
            current.push(matrix);
        }
        current
            .iter()
            .zip(&self.bones)
            .map(|(m, bone)| transform::multiply(m, &bone.inverse_bind))
            .collect()
    }

    /// Linear blend skinning. `skin` berasal dari [`Rig::pose`].
    pub fn skin(&self, mesh: &SkinnedMesh, skin: &[Matrix]) -> Vec<[f32; 3]> {
        mesh.points
            .iter()
            .zip(&mesh.influences)
            .map(|(point, influences)| {
                if influences[0].1 <= 0.0 {
                    return *point;
                }
                let p = point.map(f64::from);
                let mut out = [0.0_f32; 3];
                for &(bone, weight) in influences.iter().filter(|i| i.1 > 0.0) {
                    let moved = transform::point(&skin[bone as usize], p);
                    for k in 0..3 {
                        out[k] += moved[k] * weight;
                    }
                }
                out
            })
            .collect()
    }
}
