use crate::{geometry, Piece, PieceCategory, Point, Template};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub const fn label(self) -> &'static str {
        match self {
            Self::High => "Tinggi",
            Self::Medium => "Sedang",
            Self::Low => "Rendah",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectionCandidate {
    pub piece_index: usize,
    pub suggested_category: PieceCategory,
    pub confidence: Confidence,
    pub score: f32,
    pub area_mm2: f64,
    pub perimeter_mm: f64,
    pub bounds_mm: [Point; 2],
    pub reason: String,
}

fn category_from_name(name: &str) -> Option<PieceCategory> {
    let name = name.to_ascii_lowercase();
    [
        ("front", PieceCategory::FrontPanel),
        ("back", PieceCategory::BackPanel),
        ("left sleeve", PieceCategory::LeftSleeve),
        ("right sleeve", PieceCategory::RightSleeve),
        ("sleeve", PieceCategory::LeftSleeve),
        ("collar", PieceCategory::Collar),
        ("cuff", PieceCategory::Cuff),
        ("pocket", PieceCategory::Pocket),
        ("side", PieceCategory::SidePanel),
    ]
    .into_iter()
    .find_map(|(key, category)| name.contains(key).then_some(category))
}

pub fn detect_piece(index: usize, piece: &Piece) -> DetectionCandidate {
    let bounds = piece.bounds();
    let area = piece.area();
    let perimeter = piece.perimeter();
    if let Some(category) = category_from_name(&piece.name) {
        return DetectionCandidate {
            piece_index: index,
            suggested_category: category,
            confidence: Confidence::High,
            score: 0.95,
            area_mm2: area,
            perimeter_mm: perimeter,
            bounds_mm: [bounds.0, bounds.1],
            reason: "kategori dikenali dari label komponen".into(),
        };
    }
    let width = (bounds.1.x - bounds.0.x).abs();
    let height = (bounds.1.y - bounds.0.y).abs();
    let compact = width > 0.0 && height > 0.0 && (width / height).clamp(height / width, 10.0) < 4.0;
    let (confidence, score, reason) = if area >= 5_000.0 && compact {
        (
            Confidence::Medium,
            0.55,
            "closed path berukuran cukup dan proporsional",
        )
    } else {
        (
            Confidence::Low,
            0.25,
            "closed path tidak memiliki ciri kategori yang cukup",
        )
    };
    DetectionCandidate {
        piece_index: index,
        suggested_category: PieceCategory::Other,
        confidence,
        score,
        area_mm2: area,
        perimeter_mm: perimeter,
        bounds_mm: [bounds.0, bounds.1],
        reason: reason.into(),
    }
}

pub fn detect_template(template: &Template) -> Vec<DetectionCandidate> {
    template
        .pieces
        .iter()
        .enumerate()
        .map(|(index, piece)| detect_piece(index, piece))
        .collect()
}

pub fn is_internal_line(piece: &Piece, line: &[Point]) -> bool {
    line.len() >= 2
        && line
            .iter()
            .all(|point| geometry::contains(&piece.polygon(), *point))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_receive_high_confidence_categories() {
        let piece = Piece::rectangle("front".into(), "Front Panel", 200.0, 300.0);
        let result = detect_piece(0, &piece);
        assert_eq!(result.suggested_category, PieceCategory::FrontPanel);
        assert_eq!(result.confidence, Confidence::High);
    }

    #[test]
    fn unlabeled_small_shapes_are_low_confidence() {
        let piece = Piece::rectangle("small".into(), "PDF component", 10.0, 10.0);
        let result = detect_piece(0, &piece);
        assert_eq!(result.confidence, Confidence::Low);
        assert_eq!(result.suggested_category, PieceCategory::Other);
    }

    #[test]
    fn internal_line_requires_points_inside_piece() {
        let piece = Piece::rectangle("p".into(), "Piece", 100.0, 100.0);
        assert!(is_internal_line(
            &piece,
            &[geometry::pt(10.0, 10.0), geometry::pt(90.0, 90.0)]
        ));
        assert!(!is_internal_line(
            &piece,
            &[geometry::pt(10.0, 10.0), geometry::pt(110.0, 90.0)]
        ));
    }
}
