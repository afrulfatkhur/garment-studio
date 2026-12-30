//! Daftar panel pakaian dari material FBX: kain utama dibagi depan, belakang, dan lengan;
//! material lain (kerah, manset, lis) menjadi panel sendiri. Benang jahit bukan panel.

use crate::{fbx::Model, region, stitch::Stitches};

pub const MAX_PANELS: usize = 8;
/// Titik yang tidak termasuk panel mana pun (benang jahit).
pub const NONE: u8 = u8::MAX;

#[derive(Debug, Default)]
pub struct Panels {
    pub names: Vec<String>,
    /// Per titik: indeks `names`, atau `NONE`.
    pub vertex: Vec<u8>,
}

/// Nama material CLO berbentuk `NAMA_FRONT_2476`; akhiran itu dibuang.
fn readable(name: &str) -> String {
    let mut words: Vec<&str> = name.split(['_', ' ']).filter(|w| !w.is_empty()).collect();
    while words.len() > 1 {
        let last = words[words.len() - 1];
        let number = last
            .chars()
            .all(|c| c.is_ascii_digit() || c == '(' || c == ')');
        if number || ["FRONT", "BACK"].contains(&last) {
            words.pop();
        } else {
            break;
        }
    }
    words.join(" ")
}

/// Nama panel sebuah material selain kain utama.
fn trim_name(material: &str, on_sleeve: bool) -> String {
    let lower = material.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["inner neck", "inner_neck", "lis leher", "binding"]) {
        "Lis leher dalam".into()
    } else if has(&["collar", "kerah"]) {
        // CLO sering memakai satu material untuk kerah dan manset.
        if on_sleeve { "Manset lengan" } else { "Kerah" }.into()
    } else if has(&["cuff", "manset"]) {
        "Manset lengan".into()
    } else if on_sleeve {
        format!("{} (lengan)", readable(material))
    } else {
        readable(material)
    }
}

/// Kerah dan bisban tetap bermotif di sisi dalamnya; panel lain memakai warna sisi dalam.
pub fn printed_inside(name: &str) -> bool {
    name == "Kerah" || name == "Lis leher dalam"
}

/// Urutan tampil: badan dan lengan dulu, lalu bagian kecil.
fn rank(name: &str) -> usize {
    [
        "Depan",
        "Belakang",
        "Lengan kiri",
        "Lengan kanan",
        "Kerah",
        "Manset lengan",
        "Lis leher dalam",
    ]
    .iter()
    .position(|&n| n == name)
    .unwrap_or(7)
}

pub fn panels(model: &Model, stitches: &Stitches) -> Panels {
    let regions = region::regions(model);
    let material = |i: usize| model.vertex_material.get(i).map_or(0, |&m| usize::from(m));
    let thread = |i: usize| stitches.vertex.get(i).is_some_and(|&s| s != 0);
    // Kain utama: material dengan titik kain terbanyak.
    let mut counts = vec![0usize; 256];
    for i in (0..model.positions.len()).filter(|&i| !thread(i)) {
        counts[material(i)] += 1;
    }
    let main = (0..counts.len()).max_by_key(|&m| counts[m]).unwrap_or(0);
    let names: Vec<Option<String>> = (0..model.positions.len())
        .map(|i| {
            if thread(i) {
                return None;
            }
            let sleeve = regions[i] == region::SLEEVE;
            let other = model
                .materials
                .get(material(i))
                .filter(|_| material(i) != main);
            Some(match other {
                Some(name) => trim_name(name, sleeve),
                // Model menghadap +Z, jadi +X adalah sisi kiri pemakai.
                None if sleeve && model.positions[i][0] >= 0.0 => "Lengan kiri".into(),
                None if sleeve => "Lengan kanan".into(),
                None if regions[i] == region::BACK => "Belakang".into(),
                None => "Depan".into(),
            })
        })
        .collect();
    let mut found: Vec<String> = Vec::new();
    for name in names.iter().flatten() {
        if !found.contains(name) {
            found.push(name.clone());
        }
    }
    found.sort_by_key(|n| (rank(n), n.clone()));
    found.truncate(MAX_PANELS);
    let vertex = names
        .iter()
        .map(|name| {
            let at = name
                .as_ref()
                .and_then(|n| found.iter().position(|f| f == n));
            at.map_or(NONE, |i| i as u8)
        })
        .collect();
    Panels {
        names: found,
        vertex,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fbx_part_gets_its_own_panel() {
        let mut model = Model {
            materials: vec![
                "COLLAR_FRONT_2476".into(),
                "MAIN-FABRIC_FRONT_2458".into(),
                "INNER NECK LINE_FRONT_2470".into(),
            ],
            ..Model::default()
        };
        let mut add = |material: u8, [x, y, z]: [f32; 3], copies: usize| {
            for _ in 0..copies {
                let first = model.positions.len() as u32;
                model
                    .positions
                    .extend([[x - 5.0, y, z], [x + 5.0, y, z], [x, y + 10.0, z]]);
                model.vertex_material.extend([material; 3]);
                model.indices.extend([first, first + 1, first + 2]);
            }
        };
        add(1, [0.0, 0.0, 80.0], 5);
        add(1, [0.0, 0.0, -80.0], 5);
        add(1, [250.0, 100.0, 0.0], 5);
        add(1, [-250.0, 100.0, 0.0], 5);
        add(0, [0.0, 340.0, 20.0], 1);
        add(0, [-250.0, 60.0, 0.0], 1);
        add(2, [0.0, 330.0, -20.0], 1);
        add(1, [0.0, -340.0, 0.0], 1);
        let mut stitches = Stitches {
            vertex: vec![0; model.positions.len()],
            ..Stitches::default()
        };
        let last = stitches.vertex.len() - 1;
        stitches.vertex[last - 2..].fill(1);
        let found = panels(&model, &stitches);
        assert_eq!(
            found.names,
            [
                "Depan",
                "Belakang",
                "Lengan kiri",
                "Lengan kanan",
                "Kerah",
                "Manset lengan",
                "Lis leher dalam"
            ]
        );
        assert_eq!(found.vertex[last], NONE);
        assert_eq!(found.vertex[30], 2);
        assert_eq!(found.vertex[45], 3);
    }

    #[test]
    fn clo_suffixes_are_dropped_from_unknown_names() {
        assert_eq!(readable("POCKET_FRONT_2458"), "POCKET");
        assert_eq!(readable("Side Panel_12"), "Side Panel");
    }
}
