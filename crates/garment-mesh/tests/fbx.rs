use garment_mesh::fbx::{parse, HEIGHT_MM};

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
    let mut out = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
    out.extend(7400u32.to_le_bytes());
    let geometry = N::Node(
        "Geometry",
        vec![],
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
    write(&mut out, &N::Node("Objects", vec![], vec![geometry]));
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
