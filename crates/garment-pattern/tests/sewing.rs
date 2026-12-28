use garment_pattern::{
    basic_tee_m, geometry,
    sewing::{self, EdgeRef, Issue},
    Piece, Template,
};

/// Dua persegi: sisi "atas" A = 200 mm, B = 260 mm.
fn two() -> Template {
    let mut t = basic_tee_m();
    t.pieces = vec![
        Piece::rectangle("a".into(), "A", 200.0, 100.0),
        Piece::rectangle("b".into(), "B", 260.0, 100.0),
    ];
    t
}

fn edge(piece: &str, edge: &str) -> EdgeRef {
    EdgeRef {
        piece: piece.into(),
        edge: edge.into(),
    }
}

#[test]
fn mismatch_is_reported_and_ease_accepts_it() {
    let mut t = two();
    sewing::add(&mut t, edge("a", "atas"), edge("b", "atas")).unwrap();
    assert_eq!(
        sewing::issues(&t, &t.seams[0]),
        vec![Issue::Mismatch(-60.0)]
    );
    t.seams[0].ease_mm = -60.0;
    assert!(sewing::issues(&t, &t.seams[0]).is_empty());
}

#[test]
fn reversing_swaps_which_ends_meet() {
    let mut t = two();
    sewing::add(&mut t, edge("a", "atas"), edge("b", "atas")).unwrap();
    let reversed = sewing::matched(&t, &t.seams[0], 3);
    assert_eq!(reversed[0].1, geometry::pt(260.0, 0.0));
    t.seams[0].reversed = false;
    let same = sewing::matched(&t, &t.seams[0], 3);
    assert_eq!(same[0].1, geometry::pt(0.0, 0.0));
    assert_eq!(same[1].0, geometry::pt(100.0, 0.0));
}

#[test]
fn one_edge_cannot_be_sewn_twice_and_edits_are_detected() {
    let mut t = two();
    sewing::add(&mut t, edge("a", "atas"), edge("b", "atas")).unwrap();
    assert!(sewing::add(&mut t, edge("a", "atas"), edge("b", "kiri")).is_err());
    assert!(sewing::add(&mut t, edge("a", "kiri"), edge("a", "kiri")).is_err());
    t.pieces[0].split_edge(0);
    assert!(sewing::issues(&t, &t.seams[0]).contains(&Issue::Changed));
    t.pieces.remove(1);
    assert_eq!(sewing::issues(&t, &t.seams[0]), vec![Issue::Missing]);
    assert_eq!(sewing::unsewn(&t).len(), 1);
}

#[test]
fn seams_survive_serialization_and_old_data_still_loads() {
    let mut t = two();
    sewing::add(&mut t, edge("a", "atas"), edge("b", "atas")).unwrap();
    t.pieces[0].allowances.insert("atas".into(), 25.0);
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<Template>(&json).unwrap(), t);
    let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
    old.as_object_mut().unwrap().remove("seams");
    for piece in old["pieces"].as_array_mut().unwrap() {
        for key in ["allowances", "quantity", "code"] {
            piece.as_object_mut().unwrap().remove(key);
        }
    }
    let loaded: Template = serde_json::from_value(old).unwrap();
    assert!(loaded.seams.is_empty());
    assert_eq!(loaded.pieces[0].quantity, 1);
}

#[test]
fn per_edge_allowance_offsets_each_side_without_touching_the_outline() {
    let mut p = Piece::rectangle("a".into(), "A", 200.0, 100.0);
    p.allowances.insert("atas".into(), 30.0);
    p.allowances.insert("kiri".into(), 0.0);
    let outline = p.outline.clone();
    let (lo, hi) = geometry::bounds(&p.cut_line());
    assert!((lo.x - 0.0).abs() < 1e-6 && (lo.y + 30.0).abs() < 1e-6);
    assert!((hi.x - 210.0).abs() < 1e-6 && (hi.y - 110.0).abs() < 1e-6);
    assert_eq!(p.outline, outline);
    p.split_edge(0);
    assert_eq!(p.allowance(1), 30.0);
}
