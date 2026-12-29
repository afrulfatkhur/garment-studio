use garment_pattern::{
    assembly::{assemble, Role},
    basic_tee_m,
    sewing::{self, Segment},
    Template,
};

fn seam(t: &mut Template, a: (&str, &str), b: (&str, &str)) {
    sewing::add_sides(
        t,
        vec![Segment::whole(a.0, a.1)],
        vec![Segment::whole(b.0, b.1)],
        true,
    )
    .unwrap();
}

#[test]
fn panels_connect_by_seams_not_by_position() {
    let mut t = basic_tee_m();
    seam(&mut t, ("front", "sisi_kanan"), ("back", "sisi_kiri"));
    seam(
        &mut t,
        ("front", "kerung_kanan"),
        ("sleeve-left", "kepala_depan"),
    );
    let a = assemble(&t);
    assert_eq!(a.panels[0].role, Role::Front);
    assert_eq!(a.panels[2].role, Role::LeftSleeve);
    assert_eq!(a.panels[3].role, Role::RightSleeve);
    assert_eq!(a.groups, vec![vec![0, 1, 2], vec![3], vec![4]]);
    assert_eq!(a.unconnected(), vec![3, 4]);
    assert_eq!(a.seams, vec![1, 2]);
    // Memindahkan komponen tidak mengubah hubungan.
    t.pieces[1].translate(garment_pattern::geometry::pt(900.0, 900.0));
    assert_eq!(assemble(&t).groups, a.groups);
}

#[test]
fn invalid_relationships_are_reported_and_excluded() {
    let mut t = basic_tee_m();
    seam(&mut t, ("front", "sisi_kanan"), ("back", "sisi_kiri"));
    t.pieces.remove(1);
    let a = assemble(&t);
    assert!(a.seams.is_empty());
    assert_eq!(a.problems[0].0, 1);
    assert_eq!(a.unconnected().len(), 4);
}

#[test]
fn assembly_follows_pattern_edits() {
    let mut t = basic_tee_m();
    seam(&mut t, ("front", "sisi_kanan"), ("back", "sisi_kiri"));
    assert!(assemble(&t).problems.is_empty());
    let (lo, hi) = t.pieces[0].bounds();
    t.pieces[0].scale_to_bounds(lo, garment_pattern::geometry::pt(hi.x, hi.y + 100.0));
    let a = assemble(&t);
    assert_eq!(
        a.seams,
        vec![1],
        "selisih panjang tidak membatalkan jahitan"
    );
    assert!(!a.problems.is_empty());
}

#[test]
fn cuff_takes_the_side_of_its_sleeve() {
    let mut t = basic_tee_m();
    let mut cuff = t.pieces[4].clone();
    cuff.id = "cuff".into();
    cuff.name = "Manset".into();
    t.pieces.push(cuff);
    seam(&mut t, ("sleeve-right", "kelim"), ("cuff", "leher"));
    assert_eq!(assemble(&t).panels[5].role, Role::RightCuff);
}
