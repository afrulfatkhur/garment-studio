use garment_mesh::{
    fbx::{Facts, Model, Part},
    inspect::{checklist, inspect, Level},
};

#[test]
fn problems_are_marked_and_unknowns_are_left_to_the_admin() {
    let model = Model {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![[0.1, 0.1], [0.9, 0.1], [0.1, 0.9]],
        indices: vec![0, 1, 2],
        parts: vec![Part {
            name: String::new(),
            vertices: 3,
            triangles: 1,
        }],
        size_cm: [50.0, 5.0, 20.0],
        ..Model::default()
    };
    let facts = Facts {
        tangents: false,
        textures: vec!["kain.png".into()],
    };
    let list = checklist(&model, &inspect(&model), Some(&facts));
    let level = |label| list.iter().find(|c| c.label == label).unwrap().level;
    assert_eq!(level("Skala"), Level::Warn);
    assert_eq!(level("Nama mesh"), Level::Warn);
    assert_eq!(level("Material"), Level::Warn);
    assert_eq!(level("Arah depan"), Level::Unverified);
    // Nama tekstur di FBX bukan bukti file teksturnya ada.
    assert_eq!(level("Referensi tekstur"), Level::Unverified);
    assert_eq!(level("UV"), Level::Ok);
    assert!(list.iter().any(|c| c.detail.contains("kain.png")));
    // Tanpa fakta file, barisnya tetap ada dan ditandai belum diverifikasi.
    let without = checklist(&model, &inspect(&model), None);
    assert_eq!(without.len(), list.len());
    assert!(without
        .iter()
        .filter(|c| ["Tangen", "Referensi tekstur"].contains(&c.label))
        .all(|c| c.level == Level::Unverified));
}

#[test]
fn unusable_data_is_reported_as_an_error() {
    let model = Model {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0; 3]; 3],
        uvs: vec![[0.5, 0.5]; 3],
        indices: vec![0, 1, 2],
        size_cm: [50.0, 70.0, 20.0],
        ..Model::default()
    };
    let list = checklist(&model, &inspect(&model), None);
    for label in ["Mesh", "UV", "Normal"] {
        let check = list.iter().find(|c| c.label == label).unwrap();
        assert_eq!(check.level, Level::Error, "{label}");
    }
}
