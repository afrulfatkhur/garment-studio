use garment_pattern::{basic_tee_m, geometry, validate, Library, Piece, Point, Status, Template};

fn p(x: f64, y: f64) -> Point {
    geometry::pt(x, y)
}

fn piece<'a>(t: &'a Template, id: &str) -> &'a Piece {
    t.pieces.iter().find(|x| x.id == id).unwrap()
}

#[test]
fn basic_tee_is_valid_and_consistent() {
    let t = basic_tee_m();
    assert_eq!(validate(&t), Vec::<String>::new());
    let ids: Vec<&str> = t.pieces.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(
        ids,
        ["front", "back", "sleeve-left", "sleeve-right", "collar"]
    );
    let len = |id: &str, edge: &str| piece(&t, id).edge_length(edge).unwrap();
    // Sisi yang kelak dijahit harus sepanjang.
    for edge in ["bahu_kiri", "bahu_kanan", "sisi_kiri", "sisi_kanan"] {
        assert!((len("front", edge) - len("back", edge)).abs() < 0.01);
    }
    let armhole = len("front", "kerung_kanan") + len("back", "kerung_kanan");
    let cap = len("sleeve-left", "kepala_depan") + len("sleeve-left", "kepala_belakang");
    assert!(
        (0.0..25.0).contains(&(cap - armhole)),
        "kepala {cap} kerung {armhole}"
    );
    let neck = len("front", "leher") + len("back", "leher");
    let ratio = len("collar", "leher") / neck;
    assert!((0.75..0.95).contains(&ratio), "rasio rib {ratio}");
}

#[test]
fn geometry_basics() {
    let l = [
        p(0., 0.),
        p(20., 0.),
        p(20., 10.),
        p(10., 10.),
        p(10., 20.),
        p(0., 20.),
    ];
    assert_eq!(geometry::signed_area(&l), 300.0);
    assert!(geometry::contains(&l, p(5., 15.)) && !geometry::contains(&l, p(15., 15.)));
    assert!(!geometry::self_intersects(&l));
    assert!(geometry::self_intersects(&[
        p(0., 0.),
        p(10., 10.),
        p(10., 0.),
        p(0., 10.)
    ]));
    let square = [p(0., 0.), p(10., 0.), p(10., 10.), p(0., 10.)];
    let grown = geometry::offset(&square, 1.0);
    assert!((geometry::signed_area(&grown) - 144.0).abs() < 1e-9);
}

#[test]
fn triangulation_covers_every_piece() {
    for piece in basic_tee_m().pieces {
        let poly = piece.polygon();
        let area: f64 = geometry::triangulate(&poly)
            .iter()
            .map(|t| geometry::signed_area(&t.map(|i| poly[i])).abs())
            .sum();
        assert!(
            (area - geometry::signed_area(&poly).abs()).abs() < 1.0,
            "{}",
            piece.name
        );
    }
}

#[test]
fn split_keeps_shape_and_remove_keeps_minimum() {
    let mut t = basic_tee_m();
    let before = geometry::signed_area(&t.pieces[0].polygon());
    t.pieces[0].split_edge(2);
    t.pieces[0].split_edge(0);
    assert!(validate(&t).is_empty(), "{:?}", validate(&t));
    assert!((geometry::signed_area(&t.pieces[0].polygon()) - before).abs() < 100.0);
    let mut square = Piece::rectangle("a".into(), "A", 10.0, 10.0);
    square.remove_vertex(0);
    square.remove_vertex(0);
    assert_eq!(square.outline.len(), 3);
}

#[test]
fn splitting_curves_preserves_shape_and_notch_position() {
    let mut piece = Piece::rectangle("piece".into(), "Kurva", 100.0, 80.0);
    piece.outline[0].curve = Some([p(20.0, -30.0), p(80.0, -20.0)]);
    piece.notches.push(garment_pattern::Notch {
        edge: piece.outline[0].edge.clone(),
        t: 0.75,
    });
    let original = piece.control_points(0);
    let notch_before = piece.notch_point(&piece.notches[0]).unwrap();
    assert_eq!(piece.split_edge_at(0, 0.3), Some(1));
    assert!(piece.split_edge_at(0, 0.0).is_none());
    assert!(piece.split_edge_at(0, 1.0).is_none());
    for step in 0..=100 {
        let t = step as f64 / 100.0;
        let expected = geometry::cubic(original, t);
        let actual = if t <= 0.3 {
            geometry::cubic(piece.control_points(0), t / 0.3)
        } else {
            geometry::cubic(piece.control_points(1), (t - 0.3) / 0.7)
        };
        assert!(expected.distance(actual) < 1e-9);
    }
    assert!(
        piece
            .notch_point(&piece.notches[0])
            .unwrap()
            .distance(notch_before)
            < 1e-9
    );
}

#[test]
fn piece_transforms_include_curves_and_technical_lines() {
    let mut piece = Piece::rectangle("piece".into(), "Transform", 200.0, 100.0);
    piece.outline[0].curve = Some([p(30.0, -10.0), p(70.0, -10.0)]);
    piece.grainline = Some([p(100.0, 10.0), p(100.0, 90.0)]);
    piece
        .internal_lines
        .push(vec![p(20.0, 50.0), p(180.0, 50.0)]);
    piece.mirror_horizontal();
    assert_eq!(piece.outline[0].point, p(200.0, 0.0));
    assert_eq!(piece.grainline, Some([p(100.0, 10.0), p(100.0, 90.0)]));
    assert_eq!(piece.internal_lines[0], [p(180.0, 50.0), p(20.0, 50.0)]);
    let (before_lo, before_hi) = piece.bounds();
    piece.rotate_clockwise();
    let (lo, hi) = piece.bounds();
    assert!((hi.x - lo.x - (before_hi.y - before_lo.y)).abs() < 1e-9);
    assert!((hi.y - lo.y - (before_hi.x - before_lo.x)).abs() < 1e-9);
    piece.translate(p(25.0, 35.0));
    assert!(piece.outline.iter().all(|v| v.point.x >= 25.0));
}

#[test]
fn scale_to_bounds_resizes_all_geometry_without_zero_dimensions() {
    let mut piece = Piece::rectangle("piece".into(), "Resize", 100.0, 50.0);
    piece.outline[0].curve = Some([p(20.0, 10.0), p(80.0, 10.0)]);
    piece
        .internal_lines
        .push(vec![p(10.0, 20.0), p(90.0, 20.0)]);
    piece.grainline = Some([p(50.0, 5.0), p(50.0, 45.0)]);

    piece.scale_to_bounds(p(20.0, 30.0), p(220.0, 130.0));
    let (lo, hi) = piece.bounds();
    assert_eq!(lo, p(20.0, 30.0));
    assert_eq!(hi, p(220.0, 130.0));
    assert_eq!(piece.internal_lines[0][0], p(40.0, 70.0));
    assert_eq!(piece.grainline, Some([p(120.0, 40.0), p(120.0, 120.0)]));

    piece.scale_to_bounds(p(10.0, 10.0), p(10.0, 10.0));
    let (lo, hi) = piece.bounds();
    assert!(hi.x - lo.x >= 1.0 && hi.y - lo.y >= 1.0);
}

#[test]
fn validation_reports_duplicate_outline_anchors() {
    let mut t = basic_tee_m();
    t.pieces[0].outline[2].point = t.pieces[0].outline[0].point;
    assert!(validate(&t)
        .iter()
        .any(|issue| issue.contains("titik outline duplikat")));
}

#[test]
fn validation_rejects_broken_patterns() {
    let broken = |f: fn(&mut Template)| {
        let mut t = basic_tee_m();
        f(&mut t);
        !validate(&t).is_empty()
    };
    assert!(broken(|t| t.name = " ".into()));
    assert!(broken(|t| t.pieces.clear()));
    assert!(broken(|t| t.pieces[1].id = "front".into()));
    assert!(broken(|t| t.pieces[0].outline[0].point.x = f64::NAN));
    assert!(broken(
        |t| t.pieces[4].outline[1].point = geometry::pt(100.0, 90.0)
    ));
    assert!(broken(|t| t.pieces[0].outline[1].edge = "leher".into()));
    assert!(broken(|t| t.pieces[0].seam_allowance = -1.0));
    assert!(broken(|t| t.pieces[0].notches[0].edge = "tidak_ada".into()));
}

#[test]
fn library_versioning_persists() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("patterns.db");
    let (lib, warning) = Library::open_or_repair(&db).unwrap();
    assert!(warning.is_none());
    let v1 = lib.published().unwrap().remove(0);
    assert_eq!(v1, basic_tee_m());
    assert!(
        lib.save_draft(&v1.key(), &v1).is_err(),
        "versi terbit tidak boleh diubah"
    );

    let mut v2 = lib.new_version("basic-tee", "M").unwrap();
    assert_eq!(v2.version, 2);
    assert_eq!(lib.new_version("basic-tee", "M").unwrap().version, 2);
    v2.name = "Tee Baru".into();
    lib.save_draft(&v2.key(), &v2).unwrap();
    assert_eq!(
        lib.published().unwrap()[0].version,
        1,
        "draf tidak terlihat pengguna"
    );
    let mut bad = v2.clone();
    bad.pieces.clear();
    assert!(lib.save_draft(&v2.key(), &bad).is_err());
    lib.publish(&v2.key()).unwrap();
    drop(lib);

    let (lib, _) = Library::open_or_repair(&db).unwrap();
    assert_eq!(lib.published().unwrap(), vec![v2.clone()]);
    assert_eq!(lib.get(&v1.key()).unwrap().unwrap().template, v1);
    lib.new_size(&v2, "L").unwrap();
    let mut custom = lib.create("Kaos", "S").unwrap();
    let key = custom.key();
    custom.size = "XS".into();
    lib.save_draft(&key, &custom).unwrap();
    assert_eq!(lib.published().unwrap().len(), 1);
    lib.retire("basic-tee", "M").unwrap();
    assert!(lib.published().unwrap().is_empty());
    assert_eq!(lib.get(&v2.key()).unwrap().unwrap().status, Status::Retired);
}

#[test]
fn corrupt_library_is_backed_up() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("patterns.db");
    std::fs::write(&db, "bukan database").unwrap();
    let (lib, warning) = Library::open_or_repair(&db).unwrap();
    assert!(warning.is_some());
    assert_eq!(lib.published().unwrap().len(), 1);
    assert!(std::fs::read_dir(d.path())
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains("rusak")));
}
