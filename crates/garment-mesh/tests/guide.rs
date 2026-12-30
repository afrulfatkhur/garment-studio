use garment_mesh::{fbx::Model, guide::guide};

/// Persegi 1000×1000 mm yang UV-nya menempati separuh tekstur.
fn sheet() -> Model {
    let corners = [[0.0, 0.0], [0.5, 0.0], [0.5, 0.5], [0.0, 0.5]];
    Model {
        positions: corners.map(|[u, v]| [u * 2000.0, v * 2000.0, 0.0]).to_vec(),
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uvs: corners.to_vec(),
        indices: vec![0, 1, 2, 0, 2, 3],
        outline: (0..4).map(|i| [corners[i], corners[(i + 1) % 4]]).collect(),
        size_cm: [100.0, 100.0, 0.0],
        ..Model::default()
    }
}

#[test]
fn outline_is_chained_into_one_closed_path_at_real_scale() {
    let out = guide(&sheet());
    assert_eq!(out.paths.len(), 1);
    assert_eq!(out.paths[0].len(), 5);
    assert_eq!(out.paths[0][0], out.paths[0][4]);
    // Separuh tekstur = 1 m, jadi satu sisi tekstur 2 m.
    assert!((out.side_mm.unwrap() - 2000.0).abs() < 1.0);
}

#[test]
fn piled_up_stitch_geometry_is_left_out() {
    let mut model = sheet();
    for i in 0..400 {
        let y = 0.8 + (i % 20) as f32 * 0.001;
        let x = 0.8 + (i / 20) as f32 * 0.001;
        model.outline.push([[0.8, y], [x, 0.82]]);
    }
    let out = guide(&model);
    assert_eq!(out.paths.len(), 1);
    assert!(out.paths[0].iter().all(|p| p[0] <= 0.5 && p[1] <= 0.5));
}

#[test]
fn repeated_segments_and_points_do_not_break_the_path() {
    let mut model = sheet();
    model.outline.push([[0.5, 0.0], [0.0, 0.0]]);
    model.outline.push([[0.5, 0.0], [0.5, 0.0]]);
    assert_eq!(guide(&model).paths.len(), 1);
}
