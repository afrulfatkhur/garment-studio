//! Perakitan garmen dari data jahitan.
use garment_mesh::{
    camera::Vec3,
    garment::{self, Garment, Panel},
    solid,
};
use garment_pattern::{
    basic_tee_m, basic_tee_m_sewn, geometry::pt, sewing, sewing::Segment, validate, Template,
};
use std::collections::HashMap;

const SPACING: f64 = 28.0;

fn panel(g: &Garment, i: usize) -> &Panel {
    g.panels[i].as_ref().expect("panel punya mesh")
}

fn center(points: &[Vec3]) -> Vec3 {
    let mut c = [0.0; 3];
    for p in points {
        for k in 0..3 {
            c[k] += p[k] / points.len() as f32;
        }
    }
    c
}

/// Jarak terjauh antara titik yang seharusnya bertemu pada jahitan.
fn gap(g: &Garment, seam: u32) -> f32 {
    let line = g.seams.iter().find(|s| s.seam == seam).expect("jahitan");
    assert!(line.a.len() > 1);
    line.a
        .iter()
        .zip(&line.b)
        .map(|(&(i, u), &(j, v))| {
            let (p, q) = (
                panel(g, i).positions[u as usize],
                panel(g, j).positions[v as usize],
            );
            (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt()
        })
        .fold(0.0, f32::max)
}

/// Posisi 3D titik mesh yang paling dekat dengan titik pola.
fn at(t: &Template, g: &Garment, piece: usize, x: f64, y: f64) -> Vec3 {
    let p = panel(g, piece);
    let target = pt(x, y);
    let nearest = (0..p.mesh.points.len())
        .min_by(|&a, &b| {
            p.mesh.points[a]
                .distance(target)
                .total_cmp(&p.mesh.points[b].distance(target))
        })
        .unwrap();
    assert!(
        p.mesh.points[nearest].distance(target) < 40.0,
        "{}",
        t.pieces[piece].name
    );
    p.positions[nearest]
}

#[test]
fn standard_seams_are_valid_and_every_pair_meets_exactly() {
    let t = basic_tee_m_sewn();
    assert!(validate(&t).is_empty());
    for seam in &t.seams {
        assert_eq!(sewing::issues(&t, seam), [], "jahitan #{}", seam.id);
    }
    let g = garment::build(&t, SPACING);
    assert_eq!(g.seams.len(), t.seams.len());
    assert!(g.rejected.is_empty() && g.warnings.is_empty());
    for seam in &t.seams {
        assert_eq!(gap(&g, seam.id), 0.0, "jahitan #{}", seam.id);
    }
}

#[test]
fn shoulders_sides_sleeves_and_collar_end_up_in_place() {
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, SPACING);
    let c = |i: usize| center(&panel(&g, i).positions);
    assert!(c(0)[2] > 30.0 && c(1)[2] < -30.0, "depan dan belakang");
    assert!(c(2)[0] > 150.0 && c(3)[0] < -150.0, "lengan kiri dan kanan");
    assert!(c(4)[1] > c(0)[1] + 200.0, "kerah di atas");
    // Bahu depan dan belakang bertemu, bukan sekadar berdekatan.
    assert_eq!(
        at(&t, &g, 0, 485.0, 45.0),
        at(&t, &g, 1, 35.0, 45.0),
        "ujung bahu"
    );
    assert_eq!(at(&t, &g, 0, 520.0, 720.0), at(&t, &g, 1, 0.0, 720.0));
}

#[test]
fn neither_sleeve_is_mirrored() {
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, SPACING);
    // Sisi pola dengan x kecil: depan pada lengan kiri, belakang pada lengan kanan.
    assert!(at(&t, &g, 2, 70.0, 100.0)[2] > at(&t, &g, 2, 330.0, 100.0)[2] + 40.0);
    assert!(at(&t, &g, 3, 70.0, 100.0)[2] < at(&t, &g, 3, 330.0, 100.0)[2] - 40.0);
    // Sisi tergambar menghadap luar pada semua panel.
    for (i, piece) in t.pieces.iter().enumerate() {
        let p = panel(&g, i);
        let middle = center(&p.positions);
        let outward = p
            .positions
            .iter()
            .zip(&p.normals)
            .filter(|(q, n)| {
                let from = if i < 2 {
                    [q[0], 0.0, q[2]]
                } else {
                    [q[0] - middle[0], q[1] - middle[1], q[2] - middle[2]]
                };
                (0..3).map(|k| from[k] * n[k]).sum::<f32>() > 0.0
            })
            .count();
        assert!(
            outward * 10 > p.positions.len() * 8,
            "{}: {outward}/{}",
            piece.name,
            p.positions.len()
        );
    }
}

#[test]
fn surfaces_close_up_across_seams_with_consistent_winding() {
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, SPACING);
    let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
    for (i, piece) in t.pieces.iter().enumerate() {
        let s = solid::build(panel(&g, i), piece.bounds(), 2.0);
        let weld = |v: u32| s.positions[v as usize].map(|x| (x * 100.0).round() as i64);
        for tri in s.indices.chunks(3) {
            for k in 0..3 {
                let (a, b) = (weld(tri[k]), weld(tri[(k + 1) % 3]));
                if a != b {
                    *edges.entry((a, b)).or_default() += 1;
                }
            }
        }
    }
    let broken = edges
        .iter()
        .filter(|((a, b), &n)| n != edges.get(&(*b, *a)).copied().unwrap_or(0))
        .count();
    assert_eq!(broken, 0, "ada celah atau panel terbalik");
}

#[test]
fn pattern_size_is_kept_and_the_result_is_repeatable() {
    let t = basic_tee_m_sewn();
    for spacing in [55.0, SPACING, 14.0] {
        let g = garment::build(&t, spacing);
        assert!(g.strain < 0.03, "{spacing}: {}", g.strain);
        for p in g.panels.iter().flatten() {
            assert!(p.positions.iter().flatten().all(|v| v.is_finite()));
        }
    }
    assert_eq!(garment::build(&t, SPACING), garment::build(&t, SPACING));
    assert_eq!(t, basic_tee_m_sewn(), "pola sumber tidak diubah");
}

#[test]
fn length_difference_is_reported_but_still_sewn() {
    let mut t = basic_tee_m_sewn();
    // Jahitan #3 adalah sisi badan; kurangi satu sisinya.
    t.seams[2].b = vec![Segment::part("back", "sisi_kiri", 0.0, 0.8)];
    let g = garment::build(&t, SPACING);
    assert!(g
        .warnings
        .iter()
        .any(|(id, why)| *id == 3 && why.contains("Selisih")));
    assert_eq!(gap(&g, 3), 0.0);
}

#[test]
fn twisted_and_missing_seams_are_rejected_with_a_reason() {
    let mut t = basic_tee_m_sewn();
    t.seams[0].reversed = !t.seams[0].reversed;
    t.seams[1].a[0].edge = "tidak_ada".into();
    let g = garment::build(&t, SPACING);
    let reason = |id| &g.rejected.iter().find(|r| r.0 == id).unwrap().1;
    assert!(reason(1).contains("terbalik"));
    assert!(reason(2).contains("tidak ada"));
    assert_eq!(g.seams.len(), t.seams.len() - 2);
}

#[test]
fn unsewn_edges_stay_open() {
    let bare = garment::build(&basic_tee_m(), SPACING);
    assert!(bare.seams.is_empty());
    assert!(bare.panels.iter().flatten().all(|p| p.sewn.is_empty()));
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, SPACING);
    let front = panel(&g, 0);
    // Kelim depan tidak dijahit, jadi tetap bertepi.
    assert!(front.sewn.iter().all(|&(a, b)| {
        front.mesh.points[a as usize].y < 719.0 || front.mesh.points[b as usize].y < 719.0
    }));
}

#[test]
fn a_cuff_is_sewn_to_the_sleeve_hem() {
    let mut t = basic_tee_m_sewn();
    let mut cuff = t.pieces[4].clone();
    cuff.id = "cuff-left".into();
    cuff.name = "Manset Kiri".into();
    for v in &mut cuff.outline {
        v.point.x *= 350.0 / 400.0;
        v.curve = None;
    }
    t.pieces.push(cuff);
    let add = |t: &mut Template, a: (&str, &str), b: (&str, &str)| {
        let (a, b) = (
            vec![Segment::whole(a.0, a.1)],
            vec![Segment::whole(b.0, b.1)],
        );
        let reversed = sewing::auto_reversed(t, &a, &b);
        sewing::add_sides(t, a, b, reversed).unwrap()
    };
    let hem = add(&mut t, ("cuff-left", "leher"), ("sleeve-left", "kelim"));
    let tube = add(
        &mut t,
        ("cuff-left", "ujung_kanan"),
        ("cuff-left", "ujung_kiri"),
    );
    let g = garment::build(&t, SPACING);
    assert_eq!(gap(&g, hem), 0.0);
    assert_eq!(gap(&g, tube), 0.0);
    let (sleeve, cuff) = (
        center(&panel(&g, 2).positions),
        center(&panel(&g, 5).positions),
    );
    assert!(cuff[0] > sleeve[0], "manset di ujung lengan kiri");
}

#[test]
fn a_panel_with_a_broken_outline_is_reported() {
    let mut t = basic_tee_m_sewn();
    let corner = t.pieces[4].outline[0].point;
    t.pieces[4].outline[0].point = t.pieces[4].outline[1].point;
    t.pieces[4].outline[1].point = corner;
    let g = garment::build(&t, SPACING);
    assert!(g.panels[4].is_err());
    assert!(g.panels[0].is_ok());
    assert!(!g.rejected.is_empty());
}
