//! Pola dasar bawaan. Contoh proporsional, BELUM diverifikasi untuk produksi.
use crate::geometry::{pt, Point};
use crate::{sewing, sewing::Segment, Notch, Piece, Template, Vertex};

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

/// Basic T-Shirt lengkap dengan jahitan standarnya.
///
/// Pola lengan kanan bentuknya sama dengan lengan kiri (kepala lengan simetris), tetapi nama
/// sisinya ditukar: dengan sisi tergambar menghadap luar, x kecil lengan kanan ada di
/// belakang badan.
pub fn basic_tee_m_sewn() -> Template {
    let mut t = basic_tee_m();
    let sleeve = &mut t.pieces[3];
    for (vertex, name) in sleeve
        .outline
        .iter_mut()
        .zip(["kepala_belakang", "kepala_depan"])
    {
        vertex.edge = name.into();
    }
    sleeve.notches[0].edge = "kepala_belakang".into();

    let one = |piece: &str, edge: &str| vec![Segment::whole(piece, edge)];
    let mut seams = vec![
        (one("front", "bahu_kanan"), one("back", "bahu_kiri")),
        (one("front", "bahu_kiri"), one("back", "bahu_kanan")),
        (one("front", "sisi_kanan"), one("back", "sisi_kiri")),
        (one("front", "sisi_kiri"), one("back", "sisi_kanan")),
        (
            one("sleeve-left", "kepala_depan"),
            one("front", "kerung_kanan"),
        ),
        (
            one("sleeve-left", "kepala_belakang"),
            one("back", "kerung_kiri"),
        ),
        (
            one("sleeve-right", "kepala_depan"),
            one("front", "kerung_kiri"),
        ),
        (
            one("sleeve-right", "kepala_belakang"),
            one("back", "kerung_kanan"),
        ),
        (
            one("sleeve-left", "bawah_lengan_kanan"),
            one("sleeve-left", "bawah_lengan_kiri"),
        ),
        (
            one("sleeve-right", "bawah_lengan_kanan"),
            one("sleeve-right", "bawah_lengan_kiri"),
        ),
        (one("collar", "ujung_kanan"), one("collar", "ujung_kiri")),
    ];
    // Kerah mulai dan berakhir di tengah belakang.
    seams.push((
        one("collar", "leher"),
        vec![
            Segment::part("back", "leher", 0.5, 1.0),
            Segment::whole("front", "leher"),
            Segment::part("back", "leher", 0.0, 0.5),
        ],
    ));
    for (a, b) in seams {
        let reversed = sewing::auto_reversed(&t, &a, &b);
        // Semua rujukan berasal dari pola di atas, jadi pemasangan tidak bisa gagal.
        if sewing::add_sides(&mut t, a, b, reversed).is_ok() {
            if let Some(seam) = t.seams.last_mut() {
                // Selisih panjang pola dasar disengaja (kerah rib, kelonggaran lengan).
                // Dibulatkan agar tetap sama persis setelah disimpan sebagai JSON.
                let round = |v: f64| (v * 1000.0).round() / 1000.0;
                seam.lengths_mm = seam.lengths_mm.map(round);
                seam.ease_mm = round(seam.lengths_mm[0] - seam.lengths_mm[1]);
            }
        }
    }
    t
}
