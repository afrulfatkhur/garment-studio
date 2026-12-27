use garment_pattern::{basic_tee_m, geometry::pt, shapes, Piece};

fn piece(outline: Vec<garment_pattern::Vertex>) -> Piece {
    let mut p = Piece::rectangle("t".into(), "uji", 10.0, 10.0);
    p.outline = outline;
    p
}

fn size(p: &Piece) -> (f64, f64) {
    let (lo, hi) = p.bounds();
    (hi.x - lo.x, hi.y - lo.y)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.2, "{a} != {b}");
}

#[test]
fn every_closed_shape_is_a_valid_piece() {
    let (lo, hi) = (pt(0.0, 0.0), pt(200.0, 100.0));
    let anchor = |x, y, hx, hy| shapes::Anchor {
        point: pt(x, y),
        handle: pt(hx, hy),
    };
    let all = [
        shapes::rectangle(lo, hi),
        shapes::rounded_rectangle(lo, hi, 20.0),
        shapes::rounded_rectangle(lo, hi, 500.0),
        shapes::ellipse(lo, hi),
        shapes::polygon(&[lo, pt(200.0, 0.0), pt(100.0, 150.0)]),
        shapes::pen(&[
            anchor(0.0, 0.0, 30.0, -20.0),
            anchor(100.0, 0.0, 100.0, 0.0),
            anchor(50.0, 80.0, 50.0, 80.0),
        ]),
    ];
    for outline in all {
        let errors = shapes::check(&basic_tee_m(), &piece(outline));
        assert!(errors.is_empty(), "{errors:?}");
    }
}

#[test]
fn invalid_shape_is_reported() {
    let bow = shapes::polygon(&[
        pt(0.0, 0.0),
        pt(100.0, 100.0),
        pt(100.0, 0.0),
        pt(0.0, 100.0),
    ]);
    assert!(!shapes::check(&basic_tee_m(), &piece(bow)).is_empty());
}

#[test]
fn drag_modifiers_and_angle_snap() {
    let (lo, hi) = shapes::drag_box(pt(10.0, 10.0), pt(40.0, 20.0), true, false);
    assert_eq!((lo, hi), (pt(10.0, 10.0), pt(40.0, 40.0)));
    let (lo, hi) = shapes::drag_box(pt(10.0, 10.0), pt(40.0, 20.0), false, true);
    assert_eq!((lo, hi), (pt(-20.0, 0.0), pt(40.0, 20.0)));
    let end = shapes::snap_angle(pt(0.0, 0.0), pt(100.0, 5.0), 45.0);
    close(end.y, 0.0);
}

#[test]
fn locked_ratio_and_independent_scale() {
    let mut p = Piece::rectangle("a".into(), "a", 100.0, 50.0);
    shapes::scale(&mut p, pt(50.0, 25.0), 2.0, 2.0);
    assert_eq!(p.bounds(), (pt(-50.0, -25.0), pt(150.0, 75.0)));
    shapes::scale(&mut p, pt(-50.0, -25.0), 0.5, 3.0);
    close(size(&p).0, 100.0);
    close(size(&p).1, 300.0);
}

#[test]
fn rotate_and_flip_keep_shape_and_curves() {
    let original = piece(shapes::ellipse(pt(0.0, 0.0), pt(200.0, 100.0)));
    let mut p = original.clone();
    shapes::rotate(&mut p, pt(100.0, 50.0), 90.0);
    close(size(&p).0, 100.0);
    close(size(&p).1, 200.0);
    shapes::rotate(&mut p, pt(100.0, 50.0), 270.0);
    for (a, b) in p.outline.iter().zip(&original.outline) {
        assert!(a.point.distance(b.point) < 1e-6);
    }
    shapes::flip(&mut p, pt(100.0, 50.0), true);
    shapes::flip(&mut p, pt(100.0, 50.0), true);
    for (a, b) in p.polygon().into_iter().zip(original.polygon()) {
        assert!(a.distance(b) < 1e-6);
    }
}

#[test]
fn simplify_keeps_corners() {
    let line: Vec<_> = (0..=10)
        .map(|i| pt(f64::from(i) * 10.0, 0.0))
        .chain((1..=10).map(|i| pt(100.0, f64::from(i) * 10.0)))
        .collect();
    assert_eq!(shapes::simplify(&line, 1.0).len(), 3);
}
