//! Pose lengan di atas rakitan dari data jahitan.
use garment_mesh::{
    camera::Vec3,
    garment::{self, Garment, Panel},
    pose, solid,
};
use garment_pattern::{
    assembly::{assemble, Role},
    basic_tee_m_sewn, Template,
};

fn built(spacing: f64) -> (Template, Garment, Vec<Role>) {
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, spacing);
    let roles = assemble(&t).panels.iter().map(|p| p.role).collect();
    (t, g, roles)
}

fn panels(g: &Garment) -> impl Iterator<Item = &Panel> {
    g.panels.iter().map(|p| p.as_ref().expect("panel"))
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

#[test]
fn every_preset_reaches_its_angle_on_both_sides() {
    let (_, g, roles) = built(28.0);
    for (name, angle) in pose::PRESETS {
        let posed = pose::apply(&g, &roles, angle);
        for side in [Role::LeftSleeve, Role::RightSleeve] {
            let got = pose::arm_angle(&posed, &roles, side).unwrap();
            assert!((got - angle).abs() < 2.0, "{name} {side:?}: {got}");
        }
    }
    assert_eq!(pose::PRESETS.last().unwrap().1, pose::RELAXED);
}

#[test]
fn seams_stay_closed_and_the_body_does_not_move() {
    let (_, g, roles) = built(28.0);
    for (_, angle) in pose::PRESETS {
        let posed = pose::apply(&g, &roles, angle);
        for seam in &posed.seams {
            for (&(i, u), &(j, v)) in seam.a.iter().zip(&seam.b) {
                let p = posed.panels[i].as_ref().unwrap().positions[u as usize];
                let q = posed.panels[j].as_ref().unwrap().positions[v as usize];
                assert_eq!(p, q, "jahitan #{} terbuka pada {angle}°", seam.seam);
            }
        }
        // Badan depan dan belakang (indeks 0 dan 1) persis sama.
        for i in [0, 1] {
            assert_eq!(
                posed.panels[i].as_ref().unwrap().positions,
                g.panels[i].as_ref().unwrap().positions
            );
        }
    }
}

#[test]
fn left_and_right_arms_are_symmetric() {
    let (_, g, roles) = built(28.0);
    let posed = pose::apply(&g, &roles, pose::RELAXED);
    let extent = |i: usize| {
        let p = &posed.panels[i].as_ref().unwrap().positions;
        let low = p.iter().map(|q| q[1]).fold(f32::MAX, f32::min);
        let wide = p.iter().map(|q| q[0].abs()).fold(0.0, f32::max);
        (low, wide)
    };
    let (left, right) = (extent(2), extent(3));
    assert!(
        (left.0 - right.0).abs() < 12.0 && (left.1 - right.1).abs() < 12.0,
        "{left:?} {right:?}"
    );
}

#[test]
fn relaxed_arms_hang_below_the_horizontal_pose_without_entering_the_body() {
    let (_, g, roles) = built(28.0);
    let flat = pose::apply(&g, &roles, 0.0);
    let down = pose::apply(&g, &roles, pose::RELAXED);
    for i in [2, 3] {
        let low = |g: &Garment| {
            g.panels[i]
                .as_ref()
                .unwrap()
                .positions
                .iter()
                .map(|q| q[1])
                .fold(f32::MAX, f32::min)
        };
        assert!(
            low(&down) < low(&flat) - 60.0,
            "{} {}",
            low(&down),
            low(&flat)
        );
    }
    // Ujung lengan berada di luar penampang badan.
    let half = panels(&down)
        .take(2)
        .flat_map(|p| p.positions.iter().map(|q| q[0].abs()))
        .fold(0.0, f32::max);
    for i in [2, 3] {
        let p = down.panels[i].as_ref().unwrap();
        let tip = p
            .positions
            .iter()
            .copied()
            .min_by(|a, b| a[1].total_cmp(&b[1]))
            .unwrap();
        assert!(tip[0].abs() > half * 0.9, "{tip:?} vs {half}");
    }
}

#[test]
fn uvs_and_topology_are_untouched_and_the_mesh_stays_sane() {
    let (t, g, roles) = built(14.0);
    let first = pose::apply(&g, &roles, pose::RELAXED);
    assert_eq!(first, pose::apply(&g, &roles, pose::RELAXED));
    for (i, (before, after)) in panels(&g).zip(panels(&first)).enumerate() {
        assert_eq!(before.mesh, after.mesh);
        assert_eq!(before.sewn, after.sewn);
        let a = solid::build(before, t.pieces[i].bounds(), 1.0);
        let b = solid::build(after, t.pieces[i].bounds(), 1.0);
        assert_eq!(a.uvs, b.uvs);
        assert_eq!(a.indices, b.indices);
        assert!(after.positions.iter().flatten().all(|v| v.is_finite()));
        for n in &after.normals {
            assert!((distance(*n, [0.0; 3]) - 1.0).abs() < 0.01);
        }
        // Tidak ada segitiga yang tertarik jauh.
        for tri in &after.mesh.triangles {
            for k in 0..3 {
                let (u, v) = (tri[k] as usize, tri[(k + 1) % 3] as usize);
                let rest = after.mesh.points[u].distance(after.mesh.points[v]) as f32;
                let now = distance(after.positions[u], after.positions[v]);
                let was = distance(before.positions[u], before.positions[v]);
                assert!(
                    now < was.max(rest) * 2.2 + 4.0,
                    "panel {i}: {rest} {was} -> {now}"
                );
            }
        }
    }
}

#[test]
fn out_of_range_angles_are_clamped_and_unsewn_sleeves_are_left_alone() {
    let (_, g, roles) = built(28.0);
    assert_eq!(
        pose::apply(&g, &roles, 500.0),
        pose::apply(&g, &roles, pose::MAX_ANGLE)
    );
    assert_eq!(
        pose::apply(&g, &roles, f32::NAN),
        pose::apply(&g, &roles, pose::RELAXED)
    );
    let mut t = basic_tee_m_sewn();
    t.seams.clear();
    let loose = garment::build(&t, 28.0);
    let posed = pose::apply(&loose, &roles, pose::RELAXED);
    for i in [2, 3] {
        assert_eq!(
            posed.panels[i].as_ref().unwrap().positions,
            loose.panels[i].as_ref().unwrap().positions
        );
    }
}
