use crate::{geometry, PathCommand, Piece, Point, Template};
use std::collections::HashSet;

const LIMIT: f64 = 10_000.0;
const MAX_PIECES: usize = 64;
const MAX_POINTS: usize = 256;

fn sane(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.x.abs() <= LIMIT && p.y.abs() <= LIMIT
}

fn piece_errors(piece: &Piece, out: &mut Vec<String>) {
    let mut add = |m: &str| out.push(format!("{}: {m}", piece.name));
    if piece.name.trim().is_empty() {
        add("nama komponen kosong");
    }
    if !(3..=MAX_POINTS).contains(&piece.outline.len()) {
        return add("jumlah titik harus 3 sampai 256");
    }
    let mut points = piece
        .outline
        .iter()
        .flat_map(|v| std::iter::once(v.point).chain(v.curve.into_iter().flatten()));
    if !points.all(sane) {
        return add("koordinat tidak valid atau di luar 10 m");
    }
    let mut edges = HashSet::new();
    if !piece
        .outline
        .iter()
        .all(|v| !v.edge.trim().is_empty() && edges.insert(v.edge.as_str()))
    {
        add("nama sisi harus terisi dan unik");
    }
    if (0..piece.outline.len()).any(|i| piece.edge_length_at(i) < 1.0) {
        add("ada sisi lebih pendek dari 1 mm");
    }
    if piece.outline.iter().enumerate().any(|(i, vertex)| {
        vertex.curve.is_some_and(|[control1, control2]| {
            let end = piece.outline[(i + 1) % piece.outline.len()].point;
            [vertex.point, control1, control2, end]
                .iter()
                .all(|point| point.distance(vertex.point) < 1e-9)
        })
    }) {
        add("ada kurva Bezier degenerat");
    }
    if piece.outline.iter().enumerate().any(|(i, vertex)| {
        piece.outline[..i]
            .iter()
            .any(|other| vertex.point.distance(other.point) < 0.01)
    }) {
        add("ada titik outline duplikat");
    }
    let poly = piece.polygon();
    if geometry::self_intersects(&poly) {
        return add("outline saling memotong");
    }
    if geometry::signed_area(&poly).abs() < 100.0 {
        add("luas terlalu kecil");
    }
    if !(0.0..=50.0).contains(&piece.seam_allowance) {
        add("kampuh harus 0 sampai 50 mm");
    }
    if !piece.allowances.values().all(|w| (0.0..=50.0).contains(w)) {
        add("kampuh per sisi harus 0 sampai 50 mm");
    }
    if !(1..=999).contains(&piece.quantity) {
        add("jumlah potong harus 1 sampai 999");
    }
    if !piece
        .notches
        .iter()
        .all(|n| edges.contains(n.edge.as_str()) && (0.0..=1.0).contains(&n.t))
    {
        add("notch menunjuk sisi yang tidak ada");
    }
    let inside = |p: &Point| sane(*p) && geometry::contains(&poly, *p);
    if let Some([a, b]) = piece.grainline {
        if !inside(&a) || !inside(&b) || a.distance(b) < 1.0 {
            add("arah serat harus berada di dalam pola");
        }
    }
    if !piece.internal_lines.iter().flatten().all(inside) {
        add("garis dalam keluar dari pola");
    }
    for path in &piece.internal_paths {
        let mut current = None;
        let mut start = None;
        let mut path_invalid = false;
        for command in &path.commands {
            match command {
                PathCommand::MoveTo(point) => {
                    if !sane(*point) {
                        path_invalid = true;
                    }
                    current = Some(*point);
                    start = Some(*point);
                }
                PathCommand::LineTo(end) => {
                    if !sane(*end) {
                        path_invalid = true;
                    }
                    if let Some(from) = current {
                        if from.distance(*end) < 1.0 {
                            add("ada sisi garis dalam native lebih pendek dari 1 mm");
                        }
                    } else {
                        path_invalid = true;
                    }
                    current = Some(*end);
                }
                PathCommand::CubicTo {
                    control1,
                    control2,
                    end,
                } => {
                    if ![control1, control2, end]
                        .into_iter()
                        .all(|point| sane(*point))
                    {
                        path_invalid = true;
                    }
                    if let Some(from) = current {
                        let curve = [from, *control1, *control2, *end];
                        if geometry::cubic_length(curve, 0.01) < 1.0 {
                            add("ada segmen Bezier dalam native lebih pendek dari 1 mm");
                        }
                        if curve.iter().all(|point| point.distance(curve[0]) < 1e-9) {
                            add("ada kurva Bezier dalam degenerat");
                        }
                    } else {
                        path_invalid = true;
                    }
                    current = Some(*end);
                }
                PathCommand::ClosePath => {
                    if current.is_none() || start.is_none() {
                        path_invalid = true;
                    }
                    current = start;
                }
            }
        }
        if path.commands.is_empty()
            || !matches!(path.commands.first(), Some(PathCommand::MoveTo(_)))
        {
            path_invalid = true;
        }
        if path_invalid {
            add("jalur native memiliki struktur atau koordinat tidak valid");
        }
    }
}

/// Syarat minimum agar pola bisa dibuka: ukuran wajar dan angka berhingga.
/// Masalah geometri (misalnya outline memotong) tidak boleh mengunci project pengguna.
pub fn is_loadable(t: &Template) -> bool {
    (1..=MAX_PIECES).contains(&t.pieces.len())
        && t.pieces.iter().all(|p| {
            (3..=MAX_POINTS).contains(&p.outline.len())
                && p.outline
                    .iter()
                    .flat_map(|v| std::iter::once(v.point).chain(v.curve.into_iter().flatten()))
                    .all(sane)
                && p.internal_paths.iter().all(|path| {
                    path.commands.iter().all(|command| match command {
                        PathCommand::MoveTo(point) | PathCommand::LineTo(point) => sane(*point),
                        PathCommand::CubicTo {
                            control1,
                            control2,
                            end,
                        } => [control1, control2, end]
                            .into_iter()
                            .all(|point| sane(*point)),
                        PathCommand::ClosePath => true,
                    })
                })
        })
}

/// Daftar semua masalah. Kosong berarti template boleh disimpan.
pub fn validate(t: &Template) -> Vec<String> {
    let mut out = Vec::new();
    for (value, what) in [(&t.id, "ID"), (&t.name, "nama"), (&t.size, "ukuran")] {
        if value.trim().is_empty() || value.chars().count() > 120 {
            out.push(format!("Template: {what} kosong atau terlalu panjang"));
        }
    }
    if t.version == 0 {
        out.push("Template: versi mulai dari 1".into());
    }
    if !(1..=MAX_PIECES).contains(&t.pieces.len()) {
        out.push("Template: harus punya 1 sampai 64 komponen".into());
        return out;
    }
    let mut ids = HashSet::new();
    for piece in &t.pieces {
        if piece.id.trim().is_empty() || !ids.insert(piece.id.as_str()) {
            out.push(format!("{}: ID komponen kosong atau ganda", piece.name));
        }
        piece_errors(piece, &mut out);
    }
    out
}
