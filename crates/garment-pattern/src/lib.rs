//! Versioned 2D garment pattern templates. Coordinates are millimetres.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point2 { pub x: f32, pub y: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceKind { Front, Back, LeftSleeve, RightSleeve, Collar }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternPiece {
    pub id: String,
    pub name: String,
    pub kind: PieceKind,
    /// Ordered outline vertices in millimetres; last point joins to first.
    pub outline: Vec<Point2>,
}

impl PatternPiece {
    pub fn bounds(&self) -> Option<(Point2, Point2)> {
        let first = *self.outline.first()?;
        let mut min = first;
        let mut max = first;
        for p in &self.outline[1..] {
            min.x = min.x.min(p.x); min.y = min.y.min(p.y);
            max.x = max.x.max(p.x); max.y = max.y.max(p.y);
        }
        Some((min, max))
    }

    pub fn area_mm2(&self) -> f32 {
        if self.outline.len() < 3 { return 0.0; }
        let mut sum = 0.0;
        for i in 0..self.outline.len() {
            let a = self.outline[i];
            let b = self.outline[(i + 1) % self.outline.len()];
            sum += a.x * b.y - b.x * a.y;
        }
        sum.abs() * 0.5
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("ID dan nama komponen wajib diisi".into());
        }
        if self.outline.len() < 3 {
            return Err(format!("{}: outline minimal 3 titik", self.name));
        }
        if self.outline.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(format!("{}: koordinat harus finite", self.name));
        }
        for i in 0..self.outline.len() {
            let a = self.outline[i];
            let b = self.outline[(i + 1) % self.outline.len()];
            if (a.x - b.x).abs() < f32::EPSILON && (a.y - b.y).abs() < f32::EPSILON {
                return Err(format!("{}: terdapat titik berurutan yang sama", self.name));
            }
        }
        if self.area_mm2() <= 0.01 {
            return Err(format!("{}: luas pola harus lebih besar dari nol", self.name));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternTemplate {
    pub id: String,
    pub name: String,
    pub garment: String,
    pub size: String,
    pub version: u32,
    pub units: String,
    pub pieces: Vec<PatternPiece>,
}

impl PatternTemplate {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("ID dan nama template wajib diisi".into());
        }
        if self.version == 0 { return Err("Versi template harus dimulai dari 1".into()); }
        if self.units != "mm" { return Err("Satuan template harus mm".into()); }
        if self.pieces.is_empty() { return Err("Template belum memiliki komponen pola".into()); }
        let mut ids = HashSet::new();
        for piece in &self.pieces {
            piece.validate()?;
            if !ids.insert(piece.id.as_str()) {
                return Err(format!("ID komponen duplikat: {}", piece.id));
            }
        }
        for required in [PieceKind::Front, PieceKind::Back, PieceKind::LeftSleeve, PieceKind::RightSleeve, PieceKind::Collar] {
            if !self.pieces.iter().any(|p| p.kind == required) {
                return Err(format!("Komponen wajib belum tersedia: {required:?}"));
            }
        }
        Ok(())
    }
}

/// Starter block T-shirt size M. Draft geometry for integration, not production grading.
pub fn basic_tshirt_m() -> PatternTemplate {
    let piece = |id: &str, name: &str, kind, points: &[(f32, f32)]| PatternPiece {
        id: id.into(), name: name.into(), kind,
        outline: points.iter().map(|&(x, y)| Point2 { x, y }).collect(),
    };
    PatternTemplate {
        id: "basic-tshirt-m".into(), name: "Basic T-Shirt".into(),
        garment: "T-Shirt".into(), size: "M".into(), version: 1, units: "mm".into(),
        pieces: vec![
            piece("front", "Front", PieceKind::Front, &[(0.,0.),(260.,0.),(270.,90.),(245.,145.),(245.,390.),(15.,390.),(15.,145.),(-10.,90.)]),
            piece("back", "Back", PieceKind::Back, &[(0.,0.),(260.,0.),(270.,90.),(245.,145.),(245.,390.),(15.,390.),(15.,145.),(-10.,90.)]),
            piece("left-sleeve", "Left Sleeve", PieceKind::LeftSleeve, &[(0.,0.),(150.,0.),(190.,65.),(175.,145.),(20.,145.),(-15.,65.)]),
            piece("right-sleeve", "Right Sleeve", PieceKind::RightSleeve, &[(0.,0.),(150.,0.),(190.,65.),(175.,145.),(20.,145.),(-15.,65.)]),
            piece("collar", "Collar", PieceKind::Collar, &[(0.,0.),(420.,0.),(410.,45.),(10.,45.)]),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_template_has_five_valid_unique_pieces_and_roundtrips() {
        let t = basic_tshirt_m();
        t.validate().unwrap();
        assert_eq!(t.pieces.len(), 5);
        let json = serde_json::to_string(&t).unwrap();
        let decoded: PatternTemplate = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, t);
    }

    #[test]
    fn rejects_duplicate_piece_ids() {
        let mut t = basic_tshirt_m();
        t.pieces[1].id = t.pieces[0].id.clone();
        assert!(t.validate().unwrap_err().contains("duplikat"));
    }

    #[test]
    fn rejects_non_finite_coordinates() {
        let mut t = basic_tshirt_m();
        t.pieces[0].outline[0].x = f32::NAN;
        assert!(t.validate().unwrap_err().contains("finite"));
    }

    #[test]
    fn computes_bounds_and_area() {
        let t = basic_tshirt_m();
        let p = &t.pieces[0];
        let (min, max) = p.bounds().unwrap();
        assert_eq!(min.x, -10.0);
        assert_eq!(max.y, 390.0);
        assert!(p.area_mm2() > 0.0);
    }
}
