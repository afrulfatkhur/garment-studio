//! Skema pola yang pernah disimpan di `project.json` (format project v2).
//! Geometri disalin apa adanya: sisi lurus, tanpa kampuh.
use crate::{geometry::pt, Piece, Template, Vertex};
use serde::Deserialize;

#[derive(Deserialize)]
struct Point2 {
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct OldPiece {
    id: String,
    name: String,
    outline: Vec<Point2>,
}

#[derive(Deserialize)]
pub struct LegacyTemplate {
    id: String,
    name: String,
    garment: String,
    size: String,
    version: u32,
    pieces: Vec<OldPiece>,
}

impl From<LegacyTemplate> for Template {
    fn from(old: LegacyTemplate) -> Self {
        let piece = |p: OldPiece| Piece {
            id: p.id,
            name: p.name,
            category: crate::PieceCategory::Other,
            visible: true,
            locked: false,
            outline: p
                .outline
                .iter()
                .enumerate()
                .map(|(i, v)| Vertex {
                    point: pt(v.x, v.y),
                    curve: None,
                    handle_mode: crate::HandleMode::Corner,
                    edge: format!("sisi-{}", i + 1),
                })
                .collect(),
            seam_allowance: 0.0,
            notches: Vec::new(),
            internal_lines: Vec::new(),
            internal_paths: Vec::new(),
            grainline: None,
            material: String::new(),
            allowances: Default::default(),
            quantity: 1,
            code: String::new(),
        };
        Template {
            id: old.id,
            name: old.name,
            category: old.garment,
            size: old.size,
            version: old.version,
            pieces: old.pieces.into_iter().map(piece).collect(),
            pdf_imports: Vec::new(),
            seams: Vec::new(),
            artwork_assets: Vec::new(),
            artworks: Vec::new(),
            panel_styles: Vec::new(),
        }
    }
}
