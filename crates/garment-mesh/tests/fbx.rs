use garment_mesh::{
    fbx::{parse, HEIGHT_MM},
    inspect::{inspect, thumbnail},
    rig,
};

fn array(kind: u8, raw: &[u8], size: usize) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend(((raw.len() / size) as u32).to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((raw.len() as u32).to_le_bytes());
    out.extend(raw);
    out
}

fn doubles(v: &[f64]) -> Vec<u8> {
    array(
        b'd',
        &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
        8,
    )
}

fn ints(v: &[i32]) -> Vec<u8> {
    array(
        b'i',
        &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
        4,
    )
}

fn text(s: &str) -> Vec<u8> {
    let mut out = vec![b'S'];
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
    out
}

enum N {
    Node(&'static str, Vec<Vec<u8>>, Vec<N>),
}

/// Tulis node versi 7400 (lebar 32-bit) mulai dari posisi `out.len()`.
fn write(out: &mut Vec<u8>, node: &N) {
    let N::Node(name, props, children) = node;
    let start = out.len();
    out.extend([0; 4]);
    out.extend((props.len() as u32).to_le_bytes());
    out.extend((props.iter().map(Vec::len).sum::<usize>() as u32).to_le_bytes());
    out.push(name.len() as u8);
    out.extend(name.as_bytes());
    for p in props {
        out.extend(p);
    }
    if !children.is_empty() {
        for c in children {
            write(out, c);
        }
        out.extend([0; 13]);
    }
    let end = out.len() as u32;
    out[start..start + 4].copy_from_slice(&end.to_le_bytes());
}

fn layer(name: &'static str, values: &'static str, data: &[f64]) -> N {
    N::Node(
        name,
        vec![],
        vec![
            N::Node(
                "MappingInformationType",
                vec![text("ByPolygonVertex")],
                vec![],
            ),
            N::Node("ReferenceInformationType", vec![text("Direct")], vec![]),
            N::Node(values, vec![doubles(data)], vec![]),
        ],
    )
}

/// Satu persegi 10×20 dengan UV penuh.
fn quad(indices: &[i32]) -> Vec<u8> {
    file(indices, vec![], vec![])
}

fn long(v: i64) -> Vec<u8> {
    let mut out = vec![b'L'];
    out.extend(v.to_le_bytes());
    out
}

fn double(v: f64) -> Vec<u8> {
    let mut out = vec![b'D'];
    out.extend(v.to_le_bytes());
    out
}

fn property(name: &str, v: [f64; 3]) -> N {
    let mut props = vec![text(name), text(name), text(""), text("A")];
    props.extend(v.map(double));
    N::Node("P", props, vec![])
}

fn model_node(id: i64, properties: Vec<N>) -> N {
    N::Node(
        "Model",
        vec![long(id), text("Badan"), text("Mesh")],
        vec![N::Node("Properties70", vec![], properties)],
    )
}

fn connect(child: i64, parent: i64) -> N {
    N::Node("C", vec![text("OO"), long(child), long(parent)], vec![])
}

/// Geometri ber-ID 1, plus node dan koneksi tambahan.
fn file(indices: &[i32], nodes: Vec<N>, connections: Vec<N>) -> Vec<u8> {
    let mut out = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
    out.extend(7400u32.to_le_bytes());
    let geometry = N::Node(
        "Geometry",
        vec![long(1), text("geo"), text("Mesh")],
        vec![
            N::Node(
                "Vertices",
                vec![doubles(&[
                    0., 0., 0., 10., 0., 0., 10., 20., 0., 0., 20., 0.,
                ])],
                vec![],
            ),
            N::Node("PolygonVertexIndex", vec![ints(indices)], vec![]),
            layer("LayerElementNormal", "Normals", &[0., 0., 1.].repeat(4)),
            layer("LayerElementUV", "UV", &[0., 0., 1., 0., 1., 1., 0., 1.]),
        ],
    );
    let mut objects = vec![geometry];
    objects.extend(nodes);
    write(&mut out, &N::Node("Objects", vec![], objects));
    write(&mut out, &N::Node("Connections", vec![], connections));
    out.extend([0; 13]);
    out
}

#[test]
fn reads_quad_centred_scaled_with_image_uv() {
    let model = parse(&quad(&[0, 1, 2, -4])).unwrap();
    assert_eq!(model.indices, vec![0, 1, 2, 0, 2, 3]);
    let ys: Vec<f32> = model.positions.iter().map(|p| p[1]).collect();
    assert_eq!(
        ys,
        [
            -HEIGHT_MM / 2.0,
            -HEIGHT_MM / 2.0,
            HEIGHT_MM / 2.0,
            HEIGHT_MM / 2.0
        ]
    );
    // Titik bawah model berada di bawah gambar (v = 1).
    assert_eq!(model.uvs[0], [0.0, 1.0]);
    assert_eq!(model.uvs[2], [1.0, 0.0]);
    assert_eq!(model.outline.len(), 4);
}

#[test]
fn rejects_broken_files_without_panicking() {
    assert!(parse(b"; FBX 7.4.0 project file").is_err());
    assert!(parse(&quad(&[0, 1, 2, -40])).is_err());
    let good = quad(&[0, 1, 2, -4]);
    for cut in 0..good.len() - 13 {
        assert!(parse(&good[..cut]).is_err(), "terpotong di {cut}");
    }
    for i in 27..good.len() {
        let mut bad = good.clone();
        bad[i] ^= 0xff;
        let _ = parse(&bad);
    }
}

#[test]
fn applies_parent_and_node_transforms() {
    // Induk memutar 90° pada Z; anak mengecilkan sumbu X menjadi setengah.
    let data = file(
        &[0, 1, 2, -4],
        vec![
            model_node(2, vec![property("Lcl Scaling", [0.5, 1.0, 1.0])]),
            model_node(3, vec![property("Lcl Rotation", [0.0, 0.0, 90.0])]),
        ],
        vec![connect(1, 2), connect(2, 3), connect(3, 0)],
    );
    let model = parse(&data).unwrap();
    // 10×20 → X setengah 5×20 → diputar menjadi 20 lebar, 5 tinggi.
    assert!(
        (model.size_cm[0] - 20.0).abs() < 1e-4,
        "{:?}",
        model.size_cm
    );
    assert!((model.size_cm[1] - 5.0).abs() < 1e-4);
    assert_eq!(model.parts.len(), 1);
    assert_eq!(model.parts[0].name, "Badan");
    assert!(!model.mirrored);
}

#[test]
fn mirrored_node_keeps_triangles_facing_their_normals() {
    let data = file(
        &[0, 1, 2, -4],
        vec![model_node(
            2,
            vec![property("Lcl Scaling", [-1.0, 1.0, 1.0])],
        )],
        vec![connect(1, 2)],
    );
    let model = parse(&data).unwrap();
    assert!(model.mirrored);
    let [a, b, c] = [0, 1, 2].map(|k| model.positions[model.indices[k] as usize]);
    let z = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    assert!(z * model.normals[0][2] > 0.0);
}

#[test]
fn inspection_reports_islands_and_thumbnail_draws_model() {
    let model = parse(&quad(&[0, 1, 2, -4])).unwrap();
    let report = inspect(&model);
    assert_eq!((report.triangles, report.islands.len()), (2, 1));
    assert_eq!(report.outside, 0);
    assert!(report.overlap < 0.02);
    // 20 satuan pada faktor 1 = 20 cm, masih dalam batas wajar.
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let image = thumbnail(&model, 64, [200, 100, 50]);
    assert_eq!(image.len(), 64 * 64 * 4);
    assert_eq!(image[3], 0);
    assert_eq!(image[(32 * 64 + 32) * 4 + 3], 255);
}

#[test]
fn shared_uv_is_reported_only_when_surfaces_are_far_apart() {
    let mut model = parse(&quad(&[0, 1, 2, -4])).unwrap();
    let mut second = |depth: f32| {
        let mut m = parse(&quad(&[0, 1, 2, -4])).unwrap();
        m.positions.iter_mut().for_each(|p| p[2] += depth);
        model = parse(&quad(&[0, 1, 2, -4])).unwrap();
        let base = model.positions.len() as u32;
        model.positions.extend(m.positions);
        model.normals.extend(m.normals);
        model.uvs.extend(m.uvs);
        model.indices.extend(m.indices.iter().map(|i| i + base));
        inspect(&model).overlap
    };
    assert!(second(3.0) < 0.02, "dua sisi kain tebal");
    assert!(second(200.0) > 0.9, "dua tempat berbeda");
}

#[test]
fn cache_returns_the_same_mesh_and_rejects_stale_or_damaged_files() {
    use garment_mesh::{cache, inspect};
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("model.fbx");
    let bytes = quad(&[0, 1, 2, -4]);
    std::fs::write(&source, &bytes).unwrap();
    let model = parse(&bytes).unwrap();
    let report = inspect::inspect(&model);
    let facts = garment_mesh::fbx::Facts {
        tangents: true,
        textures: vec!["kain.png".into()],
    };
    let stamp = cache::Stamp::of(&source).unwrap();
    let path = folder.path().join("cache/model.mesh");

    assert!(cache::load(&path, stamp).is_none());
    cache::store(&path, stamp, &model, &report, &facts).unwrap();
    for _ in 0..2 {
        let (again, checked, known) = cache::load(&path, stamp).unwrap();
        assert_eq!(known, facts);
        assert_eq!(again.positions, model.positions);
        assert_eq!(again.normals, model.normals);
        assert_eq!(again.uvs, model.uvs);
        assert_eq!(again.indices, model.indices);
        assert_eq!(again.outline, model.outline);
        assert_eq!(again.size_cm, model.size_cm);
        assert_eq!(again.parts.len(), model.parts.len());
        assert_eq!(checked.islands.len(), report.islands.len());
        assert_eq!(checked.warnings, report.warnings);
    }

    // Sumber berubah: cache tidak boleh dipakai.
    std::fs::write(&source, [bytes.as_slice(), &[0; 16]].concat()).unwrap();
    assert!(cache::load(&path, cache::Stamp::of(&source).unwrap()).is_none());

    // Isi diganti dengan ukuran dan waktu ubah yang sama: tetap ditolak.
    let modified = |p: &std::path::Path| std::fs::metadata(p).unwrap().modified().unwrap();
    std::fs::write(&source, &bytes).unwrap();
    let before = modified(&source);
    let first = cache::Stamp::of(&source).unwrap();
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(&source, &changed).unwrap();
    let file = std::fs::File::options().write(true).open(&source).unwrap();
    file.set_modified(before).unwrap();
    assert_ne!(cache::Stamp::of(&source).unwrap(), first);

    // Satu byte rusak atau file terpotong: ditolak, bukan dibaca salah.
    let good = std::fs::read(&path).unwrap();
    let mut bad = good.clone();
    bad[good.len() / 2] ^= 1;
    std::fs::write(&path, &bad).unwrap();
    assert!(cache::load(&path, stamp).is_none());
    std::fs::write(&path, &good[..good.len() / 2]).unwrap();
    assert!(cache::load(&path, stamp).is_none());
}

#[test]
fn shadow_cache_follows_the_geometry() {
    use garment_mesh::cache;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("model.shadow");
    let mut model = parse(&quad(&[0, 1, 2, -4])).unwrap();

    let first = cache::occlusion(Some(&path), &model);
    assert!(!first.from_cache && first.write_error.is_none());
    let again = cache::occlusion(Some(&path), &model);
    assert!(again.from_cache);
    assert_eq!(again.values, first.values);

    // Geometri lain (pose lain atau file diganti) tidak boleh memakai hasil lama.
    model.positions[0][2] += 5.0;
    assert!(!cache::occlusion(Some(&path), &model).from_cache);

    // Cache rusak dihitung ulang.
    let mut bad = std::fs::read(&path).unwrap();
    let last = bad.len() - 9;
    bad[last] ^= 1;
    std::fs::write(&path, &bad).unwrap();
    let repaired = cache::occlusion(Some(&path), &model);
    assert!(!repaired.from_cache);
    assert!(cache::occlusion(Some(&path), &model).from_cache);
}

fn object(kind: &'static str, id: i64, name: &str, class: &str, children: Vec<N>) -> N {
    N::Node(kind, vec![long(id), text(name), text(class)], children)
}

fn cluster(id: i64, indexes: &[i32], weights: &[f64], link: [f64; 3]) -> N {
    let mut matrix = [0.0; 16];
    for k in 0..4 {
        matrix[k * 5] = 1.0;
    }
    matrix[12..15].copy_from_slice(&link);
    object(
        "Deformer",
        id,
        "c",
        "Cluster",
        vec![
            N::Node("Indexes", vec![ints(indexes)], vec![]),
            N::Node("Weights", vec![doubles(weights)], vec![]),
            N::Node("TransformLink", vec![doubles(&matrix)], vec![]),
        ],
    )
}

/// Persegi 10×20: tepi bawah ikut tulang "bahu" di (0,0,0), tepi atas tulang "lengan" di (0,10,0),
/// dan titik kanan atas dibagi dua sama rata.
fn skinned(weighted: &[i32]) -> Vec<u8> {
    file(
        &[0, 1, 2, -4],
        vec![
            object("Model", 10, "bahu", "LimbNode", vec![]),
            object("Model", 11, "lengan", "LimbNode", vec![]),
            object("Deformer", 20, "s", "Skin", vec![]),
            cluster(21, &[0, 1, 2], &[1.0, 1.0, 2.0], [0.0, 0.0, 0.0]),
            cluster(22, weighted, &vec![2.0; weighted.len()], [0.0, 10.0, 0.0]),
        ],
        vec![
            connect(11, 10),
            connect(20, 1),
            connect(21, 20),
            connect(22, 20),
            connect(10, 21),
            connect(11, 22),
        ],
    )
}

/// Rotasi 90° pada sumbu Z.
const QUARTER: [[f64; 4]; 4] = [
    [0.0, -1.0, 0.0, 0.0],
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1.0e-4)
}

#[test]
fn model_without_skin_has_no_rig() {
    assert!(rig::read(&quad(&[0, 1, 2, -4])).unwrap().is_none());
}

#[test]
fn reads_bones_hierarchy_bind_pose_and_normalized_weights() {
    let rig = rig::read(&skinned(&[2, 3])).unwrap().unwrap();
    let names: Vec<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["bahu", "lengan"]);
    assert_eq!(rig.bones[0].parent, None);
    assert_eq!(rig.bones[1].parent, Some(0));
    assert_eq!(rig.bones[1].bind[1][3], 10.0);
    let mesh = &rig.meshes[0];
    assert_eq!(mesh.influences[0][0], (0, 1.0));
    assert_eq!(mesh.influences[3][0], (1, 1.0));
    assert_eq!(mesh.influences[2][0].1, 0.5);
    assert_eq!(mesh.influences[2][1].1, 0.5);
}

#[test]
fn skinning_moves_only_the_weighted_points() {
    let rig = rig::read(&skinned(&[2, 3])).unwrap().unwrap();
    let mesh = &rig.meshes[0];
    let rest = rig.skin(mesh, &rig.pose(&[]));
    assert!(rest.iter().zip(&mesh.points).all(|(a, b)| near(*a, *b)));
    // Tulang anak berputar di sendinya (0,10,0): (0,20) pindah ke (-10,10).
    let bent = rig.skin(mesh, &rig.pose(&[(1, QUARTER)]));
    assert!(near(bent[0], [0.0, 0.0, 0.0]) && near(bent[1], [10.0, 0.0, 0.0]));
    assert!(near(bent[3], [-10.0, 10.0, 0.0]), "{:?}", bent[3]);
    // Titik berbobot separuh berada di tengah posisi diam (10,20) dan posisi putar (-10,20).
    assert!(near(bent[2], [0.0, 20.0, 0.0]), "{:?}", bent[2]);
    // Induk berputar: anak ikut terbawa.
    let turned = rig.skin(mesh, &rig.pose(&[(0, QUARTER)]));
    assert!(near(turned[3], [-20.0, 0.0, 0.0]), "{:?}", turned[3]);
}

#[test]
fn weight_for_a_missing_point_is_rejected() {
    assert!(rig::read(&skinned(&[2, 9])).is_err());
}
