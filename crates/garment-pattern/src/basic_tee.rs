//! Pola dasar bawaan. Contoh proporsional, BELUM diverifikasi untuk produksi.
use crate::geometry::{pt, Point};
use crate::{Notch, Piece, Template, Vertex};

type Side = (f64, f64, &'static str, Option<[Point; 2]>);

fn piece(id: &str, name: &str, sides: &[Side], grain: [Point; 2], material: &str) -> Piece {
    Piece {
        id: id.into(),
        name: name.into(),
        category: crate::PieceCategory::Other,
        visible: true,
        locked: false,
        outline: sides
            .iter()
            .map(|&(x, y, edge, curve)| Vertex {
                point: pt(x, y),
                curve,
                handle_mode: crate::HandleMode::Corner,
                edge: edge.into(),
            })
            .collect(),
        seam_allowance: 10.0,
        notches: Vec::new(),
        internal_lines: Vec::new(),
        internal_paths: Vec::new(),
        grainline: Some(grain),
        material: material.into(),
        allowances: Default::default(),
        quantity: 1,
        code: String::new(),
    }
}

fn body(id: &str, name: &str, neck: f64) -> Piece {
    let c = |a: f64, b: f64, c: f64, d: f64| Some([pt(a, b), pt(c, d)]);
    let mut p = piece(
        id,
        name,
        &[
            (170.0, 0.0, "leher", c(170.0, neck, 350.0, neck)),
            (350.0, 0.0, "bahu_kanan", None),
            (485.0, 45.0, "kerung_kanan", c(465.0, 140.0, 475.0, 250.0)),
            (520.0, 260.0, "sisi_kanan", None),
            (520.0, 720.0, "bawah", None),
            (0.0, 720.0, "sisi_kiri", None),
            (0.0, 260.0, "kerung_kiri", c(45.0, 250.0, 55.0, 140.0)),
            (35.0, 45.0, "bahu_kiri", None),
        ],
        [pt(260.0, 200.0), pt(260.0, 600.0)],
        "Cotton jersey",
    );
    for edge in ["kerung_kanan", "kerung_kiri"] {
        p.notches.push(Notch {
            edge: edge.into(),
            t: 0.5,
            kind: Default::default(),
        });
    }
    p
}

fn sleeve(id: &str, name: &str) -> Piece {
    let c = |a: f64, b: f64, c: f64, d: f64| Some([pt(a, b), pt(c, d)]);
    let mut p = piece(
        id,
        name,
        &[
            (0.0, 120.0, "kepala_depan", c(70.0, 120.0, 115.0, 0.0)),
            (200.0, 0.0, "kepala_belakang", c(285.0, 0.0, 330.0, 120.0)),
            (400.0, 120.0, "bawah_lengan_kanan", None),
            (375.0, 230.0, "kelim", None),
            (25.0, 230.0, "bawah_lengan_kiri", None),
        ],
        [pt(200.0, 50.0), pt(200.0, 200.0)],
        "Cotton jersey",
    );
    p.notches.push(Notch {
        edge: "kepala_depan".into(),
        t: 1.0,
        kind: Default::default(),
    });
    p
}

pub fn basic_tee_m() -> Template {
    let collar = piece(
        "collar",
        "Collar",
        &[
            (0.0, 0.0, "luar", None),
            (400.0, 0.0, "ujung_kanan", None),
            (400.0, 40.0, "leher", None),
            (0.0, 40.0, "ujung_kiri", None),
        ],
        [pt(100.0, 20.0), pt(300.0, 20.0)],
        "Rib 1x1",
    );
    Template {
        id: "basic-tee".into(),
        name: "Basic T-Shirt".into(),
        category: "T-Shirt".into(),
        size: "M".into(),
        version: 1,
        pieces: vec![
            body("front", "Front", 120.0),
            body("back", "Back", 33.0),
            sleeve("sleeve-left", "Left Sleeve"),
            sleeve("sleeve-right", "Right Sleeve"),
            collar,
        ],
        pdf_imports: Vec::new(),
        seams: Vec::new(),
        artwork_assets: Vec::new(),
        artworks: Vec::new(),
        panel_styles: Vec::new(),
    }
}
