//! Mengenali benang jahitan yang punya material atau mesh sendiri, agar warnanya bisa diganti
//! tanpa menyentuh kain. Jahitan yang menyatu dengan material kain tidak dikenali.

use crate::fbx::Model;

/// Jumlah kelompok jahitan yang bisa diwarnai sekaligus.
pub const MAX_GROUPS: usize = 4;
const WORDS: [&str; 5] = ["stitch", "jahit", "thread", "benang", "topstitch"];
/// Segitiga benang jauh lebih kecil daripada segitiga kain.
const FINE: f64 = 200.0;
const MIN_TRIANGLES: usize = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Nama material atau mesh; dipakai untuk menyimpan pilihan warna.
    pub name: String,
    pub triangles: usize,
    /// Dikenali dari namanya; jika tidak, dari geometri yang sangat halus.
    pub by_name: bool,
}

#[derive(Debug, Default)]
pub struct Stitches {
    pub groups: Vec<Group>,
    /// Per titik: 0 bukan jahitan, selain itu nomor kelompok mulai 1.
    pub vertex: Vec<u8>,
}

fn named(name: &str) -> bool {
    let name = name.to_lowercase();
    WORDS.iter().any(|w| name.contains(w))
}

fn area(model: &Model, t: &[u32]) -> f64 {
    let [a, b, c] = [t[0], t[1], t[2]].map(|i| model.positions[i as usize].map(f64::from));
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0
}

pub fn detect(model: &Model) -> Stitches {
    let mut out = Stitches {
        groups: Vec::new(),
        vertex: vec![0; model.positions.len()],
    };
    // (luas, jumlah segitiga) per material.
    let mut totals = vec![(0.0, 0usize); model.materials.len()];
    let material_of = |i: usize| model.vertex_material.get(i).map(|&m| usize::from(m));
    for t in model.indices.as_chunks::<3>().0 {
        if let Some(total) = material_of(t[0] as usize).and_then(|m| totals.get_mut(m)) {
            total.0 += area(model, t);
            total.1 += 1;
        }
    }
    let whole: f64 = totals.iter().map(|t| t.0).sum();
    let main = totals
        .iter()
        .copied()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|t| t.1 > 0);
    for (m, (name, &(surface, triangles))) in model.materials.iter().zip(&totals).enumerate() {
        let by_name = named(name);
        let fine = main.is_some_and(|(main_area, main_count)| {
            triangles >= MIN_TRIANGLES
                && surface < whole * 0.15
                && surface / (triangles as f64) * FINE < main_area / main_count as f64
        });
        if triangles == 0 || !(by_name || fine) || out.groups.len() == MAX_GROUPS {
            continue;
        }
        out.groups.push(Group {
            name: name.clone(),
            triangles,
            by_name,
        });
        let number = out.groups.len() as u8;
        for (i, slot) in out.vertex.iter_mut().enumerate() {
            if material_of(i) == Some(m) {
                *slot = number;
            }
        }
    }
    // Mesh terpisah bernama jahitan; titik tiap mesh berurutan.
    let mut start = 0;
    for part in &model.parts {
        let range = start..(start + part.vertices).min(out.vertex.len());
        start = range.end;
        if model.parts.len() < 2
            || !named(&part.name)
            || out.groups.len() == MAX_GROUPS
            || out.vertex[range.clone()].iter().all(|&v| v != 0)
        {
            continue;
        }
        out.groups.push(Group {
            name: part.name.clone(),
            triangles: part.triangles,
            by_name: true,
        });
        let number = out.groups.len() as u8;
        for slot in out.vertex[range].iter_mut().filter(|v| **v == 0) {
            *slot = number;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fbx::Part;

    /// `count` segitiga siku berukuran `size`, semuanya memakai `material`.
    fn add(model: &mut Model, material: u8, count: usize, size: f32) {
        for k in 0..count {
            let x = k as f32 * size;
            let first = model.positions.len() as u32;
            model
                .positions
                .extend([[x, 0.0, 0.0], [x + size, 0.0, 0.0], [x, size, 0.0]]);
            model.vertex_material.extend([material; 3]);
            model.indices.extend([first, first + 1, first + 2]);
        }
    }

    #[test]
    fn very_fine_material_is_found_and_fabric_is_left_alone() {
        let mut model = Model {
            materials: vec!["Kain".into(), "Material2".into(), "Kerah".into()],
            ..Model::default()
        };
        add(&mut model, 0, 200, 10.0);
        add(&mut model, 1, 1000, 0.05);
        add(&mut model, 2, 50, 3.0);
        let found = detect(&model);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.groups[0].name, "Material2");
        assert!(!found.groups[0].by_name);
        for (vertex, material) in found.vertex.iter().zip(&model.vertex_material) {
            assert_eq!(*vertex == 1, *material == 1);
        }
    }

    #[test]
    fn names_count_and_one_fabric_has_nothing_to_recolor() {
        let mut model = Model {
            materials: vec!["Kain".into()],
            ..Model::default()
        };
        add(&mut model, 0, 100, 5.0);
        assert!(detect(&model).groups.is_empty());
        model.materials.push("TopStitch_A".into());
        add(&mut model, 1, 10, 5.0);
        assert_eq!(detect(&model).groups[0].name, "TopStitch_A");

        // Mesh terpisah bernama jahitan yang memakai material kain.
        let mut model = Model {
            materials: vec!["Kain".into()],
            ..Model::default()
        };
        add(&mut model, 0, 100, 5.0);
        add(&mut model, 0, 10, 5.0);
        for (name, triangles) in [("Badan", 100), ("Jahitan bawah", 10)] {
            model.parts.push(Part {
                name: name.into(),
                vertices: triangles * 3,
                triangles,
            });
        }
        let found = detect(&model);
        assert_eq!(found.groups[0].name, "Jahitan bawah");
        assert_eq!(found.vertex.iter().filter(|&&v| v == 1).count(), 30);
    }
}
