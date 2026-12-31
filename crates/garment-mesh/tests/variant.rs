use garment_mesh::{
    fbx::{Model, HEIGHT_MM},
    variant::{compare, fit},
};

/// Dua panel (depan dan belakang) dengan lengan di kiri-kanan; `lift` mengangkat ujung lengan.
fn shirt(lift: f32) -> Model {
    let mut model = Model {
        size_cm: [60.0, 70.0, 20.0],
        materials: vec!["kain".into()],
        ..Model::default()
    };
    for (z, facing, u) in [(40.0, 1.0, 0.0), (-40.0, -1.0, 0.5)] {
        // (x kiri, x kanan, y bawah, y atas, u kiri, u kanan, angkat)
        for (x0, x1, y0, y1, u0, u1, raise) in [
            (-150.0, 150.0, -350.0, 350.0, 0.10, 0.30, 0.0),
            (150.0, 260.0, 150.0, 300.0, 0.32, 0.45, lift),
            (-260.0, -150.0, 150.0, 300.0, 0.02, 0.09, lift),
        ] {
            let (left, right) = if facing > 0.0 { (u0, u1) } else { (u1, u0) };
            let outer = |x: f32| if x.abs() > 150.0 { raise } else { 0.0 };
            let first = model.positions.len() as u32;
            for (x, y, tu, tv) in [
                (x0, y0, left, 0.9),
                (x1, y0, right, 0.9),
                (x1, y1, right, 0.1),
                (x0, y1, left, 0.1),
            ] {
                model.positions.push([x, y + outer(x), z]);
                model.normals.push([0.0, 0.0, facing]);
                model.uvs.push([u + tu, tv]);
            }
            let order = if facing > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            model.indices.extend(order.map(|i| first + i));
        }
    }
    model
}

#[test]
fn same_uv_in_another_pose_is_accepted() {
    let result = compare(&shirt(0.0), &shirt(-30.0));
    assert!(result.same_mesh);
    assert!(result.usable(), "{:?}", result.errors);
}

#[test]
fn different_layout_is_rejected() {
    let mut other = shirt(0.0);
    for uv in &mut other.uvs {
        uv[1] *= 0.6;
    }
    let result = compare(&shirt(0.0), &other);
    assert!(!result.usable());
    assert!(result.errors[0].starts_with("Layout UV berbeda"));
}

#[test]
fn swapped_front_and_back_is_rejected_although_the_layout_looks_identical() {
    let mut turned = shirt(0.0);
    for n in &mut turned.normals {
        n[2] = -n[2];
    }
    for p in &mut turned.positions {
        p[0] = -p[0];
    }
    let result = compare(&shirt(0.0), &turned);
    assert!(result.errors.iter().any(|e| e.contains("depan/belakang")));
    assert!(result.errors.iter().any(|e| e.contains("kiri/kanan")));
}

#[test]
fn wrong_scale_is_rejected() {
    let mut bigger = shirt(0.0);
    bigger.size_cm = [90.0, 105.0, 30.0];
    let result = compare(&shirt(0.0), &bigger);
    assert!(result.errors.iter().any(|e| e.starts_with("Skala berbeda")));
}

#[test]
fn fit_keeps_physical_scale_and_collar_height() {
    let base = shirt(0.0);
    let mut low = shirt(0.0);
    // Model yang sama, tetapi parser menormalkan tinggi 77 cm menjadi HEIGHT_MM juga.
    low.size_cm[1] = 77.0;
    let placed = fit(&base, &low);
    assert!((placed.scale - 1.1).abs() < 1.0e-6);
    placed.apply(&mut low);
    let top = low.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!((top - HEIGHT_MM / 2.0).abs() < 1.0e-3);
}

/// Kain tebal: sisi dalam berbagi UV dengan sisi luar. Konverter boleh mengacak urutan segitiga.
#[test]
fn thick_cloth_does_not_depend_on_triangle_order() {
    let mut thick = shirt(0.0);
    let count = thick.positions.len() as u32;
    for i in 0..count as usize {
        let (p, n, uv) = (thick.positions[i], thick.normals[i], thick.uvs[i]);
        thick.positions.push([p[0], p[1], p[2] - n[2] * 3.0]);
        thick.normals.push([0.0, 0.0, -n[2]]);
        thick.uvs.push(uv);
    }
    let outer = thick.indices.clone();
    thick.indices.extend(
        outer
            .chunks(3)
            .flat_map(|t| [t[0], t[2], t[1]].map(|i| i + count)),
    );
    let mut shuffled = shirt(0.0);
    shuffled.positions = thick.positions.clone();
    shuffled.normals = thick.normals.clone();
    shuffled.uvs = thick.uvs.clone();
    shuffled.indices = thick.indices.chunks(3).rev().flatten().copied().collect();
    let result = compare(&thick, &shuffled);
    assert!(result.usable(), "{:?}", result.errors);
}
