use garment_pattern::{
    basic_tee_m, geometry,
    sewing::{self, EdgeRef, Issue, Segment},
    Notch, Piece, Template,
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

fn has(t: &Template, i: usize, issue: Issue) -> bool {
    sewing::issues(t, &t.seams[i]).contains(&issue)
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
    let near = |p: geometry::Point, x: f64| (p.x - x).abs() < 0.01;
    assert!(t.seams[0].reversed);
    let links = sewing::matched(&t, &t.seams[0], 3);
    assert!(near(links[0].a, 0.0) && near(links[0].b, 260.0));
    t.seams[0].reversed = false;
    let links = sewing::matched(&t, &t.seams[0], 3);
    assert!(near(links[0].b, 0.0) && near(links[1].a, 100.0));
}

#[test]
fn partial_and_free_ranges_measure_only_the_chosen_part() {
    let mut t = two();
    let a = vec![Segment::part("a", "atas", 0.25, 0.75)];
    let b = vec![Segment::part("b", "atas", 100.0 / 260.0, 0.0)];
    sewing::add_sides(&mut t, a, b, false).unwrap();
    assert!(sewing::issues(&t, &t.seams[0]).is_empty());
    let links = sewing::matched(&t, &t.seams[0], 2);
    assert!((links[0].a.x - 50.0).abs() < 0.01);
    // Ruas B dipilih dari x=100 ke x=0.
    assert!((links[0].b.x - 100.0).abs() < 0.01 && links[1].b.x < 0.01);
}

#[test]
fn partial_ranges_follow_bezier_curves() {
    let t = basic_tee_m();
    let full = Segment::whole("front", "leher").length(&t).unwrap();
    let half = Segment::part("front", "leher", 0.0, 0.5)
        .length(&t)
        .unwrap();
    assert!((half - full / 2.0).abs() < 0.01);
    let chord = 180.0;
    assert!(
        full > chord + 20.0,
        "kurva harus lebih panjang dari tali busur"
    );
}

#[test]
fn many_to_many_sums_lengths_and_checks_continuity() {
    let mut t = two();
    let a = vec![Segment::whole("a", "atas"), Segment::whole("a", "kanan")];
    let b = vec![
        Segment::whole("b", "atas"),
        Segment::part("b", "kanan", 0.0, 0.4),
    ];
    sewing::add_sides(&mut t, a, b, true).unwrap();
    assert_eq!(sewing::side_length(&t, &t.seams[0].a), Some(300.0));
    assert!(!has(&t, 0, Issue::Discontinuous(false)));
    // Urutan terbalik pada komponen yang sama tidak tersambung sampai diurutkan.
    t.seams[0].a.reverse();
    assert!(has(&t, 0, Issue::Discontinuous(false)));
    let mut side = t.seams[0].a.clone();
    sewing::chain(&t, &mut side);
    assert_eq!(side[0].edge, "atas");
    // Kerung depan + belakang pada satu sisi adalah sah.
    let mut t = basic_tee_m();
    let cap = vec![
        Segment::whole("sleeve-left", "kepala_depan"),
        Segment::whole("sleeve-left", "kepala_belakang"),
    ];
    let holes = vec![
        Segment::whole("front", "kerung_kanan"),
        Segment::whole("back", "kerung_kiri"),
    ];
    sewing::add_sides(&mut t, cap, holes, true).unwrap();
    assert!(!sewing::issues(&t, &t.seams[0])
        .iter()
        .any(|i| matches!(i, Issue::Discontinuous(_))));
}

#[test]
fn one_edge_can_join_several_seams_but_overlap_and_duplicates_are_flagged() {
    let mut t = two();
    let part = |a, b| vec![Segment::part("a", "atas", a, b)];
    let other = |e| vec![Segment::whole("b", e)];
    sewing::add_sides(&mut t, part(0.0, 0.5), other("atas"), true).unwrap();
    sewing::add_sides(&mut t, part(0.5, 1.0), other("kanan"), true).unwrap();
    assert!(!has(&t, 1, Issue::Overlap(1)));
    sewing::add_sides(&mut t, part(0.25, 0.75), other("kiri"), true).unwrap();
    assert!(has(&t, 2, Issue::Overlap(1)) && has(&t, 2, Issue::Overlap(2)));
    assert!(sewing::add_sides(&mut t, part(0.0, 0.5), other("atas"), false).is_err());
    assert!(sewing::add_sides(&mut t, part(0.0, 1.0), part(0.5, 1.0), true).is_err());
    assert!(sewing::add_sides(&mut t, part(0.5, 0.5), other("bawah"), true).is_err());
}

#[test]
fn notches_expose_a_wrong_direction() {
    let mut t = two();
    for p in &mut t.pieces {
        p.notches.push(Notch {
            edge: "atas".into(),
            t: 0.2,
            kind: Default::default(),
        });
    }
    sewing::add_sides(
        &mut t,
        vec![Segment::whole("a", "atas")],
        vec![Segment::whole("b", "atas")],
        false,
    )
    .unwrap();
    assert!(!has(&t, 0, Issue::Direction));
    t.seams[0].reversed = true;
    assert!(has(&t, 0, Issue::Direction));
}

#[test]
fn splitting_a_sewn_edge_keeps_the_same_physical_seam() {
    let mut t = two();
    let a = vec![Segment::part("a", "atas", 0.2, 0.9)];
    sewing::add_sides(&mut t, a, vec![Segment::whole("b", "kanan")], true).unwrap();
    let before = sewing::matched(&t, &t.seams[0], 5);
    let outline = t.pieces[0].polygon();
    t.split_edge_at(0, 0, 0.5).unwrap();
    assert_eq!(t.seams[0].a.len(), 2);
    assert_eq!(sewing::side_length(&t, &t.seams[0].a), Some(140.0));
    assert!(!has(&t, 0, Issue::Changed));
    let after = sewing::matched(&t, &t.seams[0], 5);
    for (x, y) in before.iter().zip(&after) {
        assert!(x.a.distance(y.a) < 0.01);
    }
    assert_eq!(
        geometry::signed_area(&outline),
        geometry::signed_area(&t.pieces[0].polygon())
    );
}

#[test]
fn deleted_pieces_are_reported_and_their_ids_are_not_reused() {
    let mut t = two();
    t.pieces[1].id = "piece-1".into();
    sewing::add(&mut t, edge("a", "atas"), edge("piece-1", "atas")).unwrap();
    t.pieces.remove(1);
    assert_eq!(sewing::issues(&t, &t.seams[0]), vec![Issue::Missing]);
    assert_eq!(sewing::unsewn(&t).len(), 1);
    assert_eq!(t.free_piece_number(), 2);
}

#[test]
fn old_single_edge_format_loads_and_whole_edges_are_written_the_same_way() {
    let mut t = two();
    let old = r#"{"id":1,"a":{"piece":"a","edge":"atas"},"b":{"piece":"b","edge":"atas"},
        "reversed":true,"lengths_mm":[200.0,260.0]}"#;
    t.seams = vec![serde_json::from_str(old).unwrap()];
    assert!(!sewing::needs_segments(&t));
    let json = serde_json::to_value(&t.seams[0]).unwrap();
    assert!(json["a"].is_object() && json["a"].get("start").is_none());
    t.seams[0].a.push(Segment::part("a", "kanan", 0.0, 0.5));
    assert!(sewing::needs_segments(&t));
    let back: sewing::SeamPair =
        serde_json::from_str(&serde_json::to_string(&t.seams[0]).unwrap()).unwrap();
    assert_eq!(back, t.seams[0]);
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

#[test]
fn free_path_crosses_edges_and_can_take_the_long_way() {
    let t = two();
    // Persegi 200×100: dari tengah "atas" ke tengah "kanan" = 100 + 50 mm.
    let short = sewing::path_between(&t, 0, (0, 0.5), (1, 0.5), false);
    assert_eq!(sewing::side_length(&t, &short), Some(150.0));
    assert_eq!(short.len(), 2);
    let long = sewing::path_between(&t, 0, (0, 0.5), (1, 0.5), true);
    assert_eq!(sewing::side_length(&t, &long), Some(450.0));
    let back = sewing::path_between(&t, 0, (1, 0.5), (0, 0.5), false);
    assert_eq!(back[0].start, 0.5);
    assert_eq!(back[0].end, 0.0);
    let same = sewing::path_between(&t, 0, (0, 0.75), (0, 0.25), false);
    assert_eq!(same, vec![Segment::part("a", "atas", 0.75, 0.25)]);
}

#[test]
fn trimming_a_side_fixes_the_range_without_touching_geometry() {
    let mut t = two();
    sewing::add(&mut t, edge("a", "atas"), edge("b", "atas")).unwrap();
    let outline = t.pieces[1].outline.clone();
    let mut b = t.seams[0].b.clone();
    sewing::trim_to(&t, &mut b, 200.0);
    assert!((sewing::side_length(&t, &b).unwrap() - 200.0).abs() < 1e-6);
    assert_eq!(t.pieces[1].outline, outline);
}
