//! Hubungan jahit antar sisi. Hanya menyimpan rujukan; geometri tetap milik pola.
use crate::{geometry, Piece, Point, Template};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeRef {
    pub piece: String,
    pub edge: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeamPair {
    pub id: u32,
    pub a: EdgeRef,
    pub b: EdgeRef,
    /// `true`: awal sisi A bertemu akhir sisi B.
    pub reversed: bool,
    /// Kelonggaran yang disengaja: panjang A dikurangi panjang B (mm).
    #[serde(default)]
    pub ease_mm: f64,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Panjang saat dipasangkan atau diterima, untuk mendeteksi perubahan pola.
    pub lengths_mm: [f64; 2],
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Issue {
    /// Komponen atau sisi sudah tidak ada.
    Missing,
    /// Selisih setelah ease melebihi toleransi (mm).
    Mismatch(f64),
    /// Panjang salah satu sisi berubah sejak dipasangkan.
    Changed,
}

impl EdgeRef {
    fn find<'a>(&self, t: &'a Template) -> Option<(&'a Piece, usize)> {
        let piece = t.pieces.iter().find(|p| p.id == self.piece)?;
        let index = piece.outline.iter().position(|v| v.edge == self.edge)?;
        Some((piece, index))
    }

    /// Titik sisi (koordinat komponen), mengikuti kurva asli.
    pub fn line(&self, t: &Template) -> Option<Vec<Point>> {
        self.find(t).map(|(p, i)| p.edge_line(i))
    }

    pub fn length(&self, t: &Template) -> Option<f64> {
        self.line(t).map(|l| geometry::length(&l))
    }
}

/// Toleransi selisih: 3 mm atau 1% sisi terpanjang.
pub fn tolerance(a: f64, b: f64) -> f64 {
    (a.max(b) * 0.01).max(3.0)
}

pub fn issues(t: &Template, pair: &SeamPair) -> Vec<Issue> {
    let (Some(a), Some(b)) = (pair.a.length(t), pair.b.length(t)) else {
        return vec![Issue::Missing];
    };
    let mut out = Vec::new();
    let off = a - b - pair.ease_mm;
    if off.abs() > tolerance(a, b) {
        out.push(Issue::Mismatch(off));
    }
    if (a - pair.lengths_mm[0]).abs() > 0.5 || (b - pair.lengths_mm[1]).abs() > 0.5 {
        out.push(Issue::Changed);
    }
    out
}

/// Pasang dua sisi. Satu sisi hanya boleh dipakai satu jahitan.
pub fn add(t: &mut Template, a: EdgeRef, b: EdgeRef) -> Result<u32, String> {
    if a == b {
        return Err("Pilih dua sisi yang berbeda".into());
    }
    let (Some(la), Some(lb)) = (a.length(t), b.length(t)) else {
        return Err("Sisi tidak ditemukan".into());
    };
    if let Some(used) = t
        .seams
        .iter()
        .find(|s| [&s.a, &s.b].into_iter().any(|e| *e == a || *e == b))
    {
        return Err(format!("Sisi sudah dipakai jahitan #{}", used.id));
    }
    let id = t.seams.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    t.seams.push(SeamPair {
        id,
        a,
        b,
        // Dua outline searah jarum jam umumnya bertemu berlawanan arah.
        reversed: true,
        ease_mm: 0.0,
        enabled: true,
        lengths_mm: [la, lb],
    });
    Ok(id)
}

/// Titik pada jarak `fraction` (0..1) sepanjang garis patah.
pub fn point_along(line: &[Point], fraction: f64) -> Point {
    let mut left = geometry::length(line) * fraction.clamp(0.0, 1.0);
    for w in line.windows(2) {
        let d = w[0].distance(w[1]);
        if left <= d && d > 0.0 {
            return w[0].lerp(w[1], left / d);
        }
        left -= d;
    }
    line.last().copied().unwrap_or(geometry::pt(0.0, 0.0))
}

/// `count` pasangan titik yang bertemu; ease tersebar merata menurut panjang.
pub fn matched(t: &Template, pair: &SeamPair, count: usize) -> Vec<(Point, Point)> {
    let (Some(a), Some(b)) = (pair.a.line(t), pair.b.line(t)) else {
        return Vec::new();
    };
    (0..count.max(2))
        .map(|i| {
            let f = i as f64 / (count.max(2) - 1) as f64;
            let g = if pair.reversed { 1.0 - f } else { f };
            (point_along(&a, f), point_along(&b, g))
        })
        .collect()
}

/// Komponen tanpa jahitan aktif yang sisinya masih ada.
pub fn unsewn(t: &Template) -> Vec<&Piece> {
    t.pieces
        .iter()
        .filter(|p| {
            !t.seams
                .iter()
                .filter(|s| s.enabled && !issues(t, s).contains(&Issue::Missing))
                .any(|s| s.a.piece == p.id || s.b.piece == p.id)
        })
        .collect()
}
