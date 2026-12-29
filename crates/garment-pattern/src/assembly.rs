//! Perakitan garmen: graf panel yang dibangun dari hubungan jahit, bukan dari posisi di kanvas.
//! Tiap komponen tetap satu panel; tidak ada penggabungan menjadi satu bentuk 2D.
use crate::{
    sewing::{self, Issue},
    Piece, PieceCategory, Template,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Front,
    Back,
    LeftSleeve,
    RightSleeve,
    Collar,
    LeftCuff,
    RightCuff,
    Other,
}

impl Role {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Front => "Badan depan",
            Self::Back => "Badan belakang",
            Self::LeftSleeve => "Lengan kiri",
            Self::RightSleeve => "Lengan kanan",
            Self::Collar => "Kerah",
            Self::LeftCuff => "Manset kiri",
            Self::RightCuff => "Manset kanan",
            Self::Other => "Lainnya",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub role: Role,
    /// Indeks komponen lain yang terjahit langsung.
    pub neighbours: BTreeSet<usize>,
    /// Ikut setidaknya satu jahitan yang bisa dipakai.
    pub sewn: bool,
    /// Indeks ke `Assembly::groups`.
    pub group: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Assembly {
    /// Sejajar dengan `Template::pieces`.
    pub panels: Vec<Panel>,
    /// Kelompok panel yang saling tersambung.
    pub groups: Vec<Vec<usize>>,
    /// Jahitan aktif yang menjadi batasan perakitan.
    pub seams: Vec<u32>,
    /// Jahitan aktif yang bermasalah; yang fatal tidak ada di `seams`.
    pub problems: Vec<(u32, Vec<Issue>)>,
}

impl Assembly {
    pub fn unconnected(&self) -> Vec<usize> {
        (0..self.panels.len())
            .filter(|&i| !self.panels[i].sewn)
            .collect()
    }
}

/// Peran dari kategori; bila "Lainnya", dari nama komponen (Inggris atau Indonesia).
fn role_of(piece: &Piece) -> Role {
    match piece.category {
        PieceCategory::FrontPanel => return Role::Front,
        PieceCategory::BackPanel => return Role::Back,
        PieceCategory::LeftSleeve => return Role::LeftSleeve,
        PieceCategory::RightSleeve => return Role::RightSleeve,
        PieceCategory::Collar => return Role::Collar,
        PieceCategory::Cuff => return Role::LeftCuff,
        PieceCategory::Pocket | PieceCategory::SidePanel => return Role::Other,
        PieceCategory::Other => {}
    }
    let name = piece.name.to_lowercase();
    let any = |keys: &[&str]| keys.iter().any(|k| name.contains(k));
    let right = any(&["right", "kanan"]);
    if any(&["pocket", "saku"]) {
        Role::Other
    } else if any(&["cuff", "manset"]) {
        if right {
            Role::RightCuff
        } else {
            Role::LeftCuff
        }
    } else if any(&["collar", "kerah"]) {
        Role::Collar
    } else if any(&["sleeve", "lengan"]) {
        if right {
            Role::RightSleeve
        } else {
            Role::LeftSleeve
        }
    } else if any(&["front", "depan"]) {
        Role::Front
    } else if any(&["back", "belakang"]) {
        Role::Back
    } else {
        Role::Other
    }
}

pub fn assemble(t: &Template) -> Assembly {
    let mut out = Assembly {
        panels: t
            .pieces
            .iter()
            .map(|p| Panel {
                role: role_of(p),
                neighbours: BTreeSet::new(),
                sewn: false,
                group: 0,
            })
            .collect(),
        ..Default::default()
    };
    for seam in t.seams.iter().filter(|s| s.enabled) {
        let issues = sewing::issues(t, seam);
        let fatal = issues.iter().any(|i| i.is_fatal());
        if !issues.is_empty() {
            out.problems.push((seam.id, issues));
        }
        if fatal {
            continue;
        }
        out.seams.push(seam.id);
        let pieces = |side: &sewing::Side| -> BTreeSet<usize> {
            side.iter()
                .filter_map(|s| s.locate(t).map(|x| x.0))
                .collect()
        };
        let (a, b) = (pieces(&seam.a), pieces(&seam.b));
        for &i in a.iter().chain(&b) {
            out.panels[i].sewn = true;
        }
        for &i in &a {
            for &j in &b {
                if i != j {
                    out.panels[i].neighbours.insert(j);
                    out.panels[j].neighbours.insert(i);
                }
            }
        }
    }
    let mut seen = vec![false; out.panels.len()];
    for start in 0..out.panels.len() {
        if seen[start] {
            continue;
        }
        let mut group = Vec::new();
        let mut queue = vec![start];
        seen[start] = true;
        while let Some(i) = queue.pop() {
            out.panels[i].group = out.groups.len();
            group.push(i);
            for &j in &out.panels[i].neighbours {
                if !seen[j] {
                    seen[j] = true;
                    queue.push(j);
                }
            }
        }
        group.sort_unstable();
        out.groups.push(group);
    }
    // Manset mengikuti lengan tempat ia dijahit.
    for i in 0..out.panels.len() {
        if !matches!(out.panels[i].role, Role::LeftCuff | Role::RightCuff) {
            continue;
        }
        let sleeve = out.panels[i]
            .neighbours
            .iter()
            .find_map(|&j| match out.panels[j].role {
                Role::LeftSleeve => Some(Role::LeftCuff),
                Role::RightSleeve => Some(Role::RightCuff),
                _ => None,
            });
        if let Some(role) = sleeve {
            out.panels[i].role = role;
        }
    }
    // Dua panel berperan sama (misalnya dua "Sleeve"): yang kedua menjadi pasangannya.
    for (first, second) in [
        (Role::LeftSleeve, Role::RightSleeve),
        (Role::LeftCuff, Role::RightCuff),
    ] {
        let has = |role| out.panels.iter().filter(|p| p.role == role).count();
        if has(first) > 1 && has(second) == 0 {
            if let Some(p) = out.panels.iter_mut().filter(|p| p.role == first).nth(1) {
                p.role = second;
            }
        }
    }
    out
}
