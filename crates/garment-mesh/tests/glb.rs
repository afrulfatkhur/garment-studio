use garment_mesh::{
    cache, fbx, glb, import,
    inspect::{checklist, inspect, Level},
    model::{Model, HEIGHT_MM},
    variant,
};

/// Perakit GLB kecil: satu buffer, satu view per data.
#[derive(Default)]
struct Builder {
    bin: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8]) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views.push(format!(
            r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            self.bin.len(),
            bytes.len()
        ));
        self.bin.extend(bytes);
        self.views.len() - 1
    }

    fn floats(&mut self, values: &[f32], kind: &str, width: usize) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes);
        let mut lo = vec![f32::MAX; width];
        let mut hi = vec![f32::MIN; width];
        for (i, &v) in values.iter().enumerate() {
            lo[i % width] = lo[i % width].min(v);
            hi[i % width] = hi[i % width].max(v);
        }
        self.accessors.push(format!(
            r#"{{"bufferView":{view},"componentType":5126,"count":{},"type":"{kind}","min":{lo:?},"max":{hi:?}}}"#,
            values.len() / width
        ));
        self.accessors.len() - 1
    }

    fn indices(&mut self, values: &[u16]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessors.push(format!(
            r#"{{"bufferView":{view},"componentType":5123,"count":{},"type":"SCALAR"}}"#,
            values.len()
        ));
        self.accessors.len() - 1
    }

    fn finish(self, extra: &str) -> Vec<u8> {
        let mut json = format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{}],"accessors":[{}],{extra}}}"#,
            self.bin.len(),
            self.views.join(","),
            self.accessors.join(",")
        )
        .into_bytes();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut bin = self.bin;
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let mut out = b"glTF".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(json);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        out
    }
}

/// Persegi 0,5 × 0,7 m menghadap +Z; v glTF 0 ada di atas.
const POSITIONS: [f32; 12] = [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, 0.7, 0.0, 0.0, 0.7, 0.0];
const NORMALS: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
const UV: [f32; 8] = [0.1, 0.9, 0.9, 0.9, 0.9, 0.1, 0.1, 0.1];
const UV2: [f32; 8] = [0.0, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0, 0.0];
const ORDER: [u16; 6] = [0, 1, 2, 0, 2, 3];
const SCENE: &str = r#""scene":0,"scenes":[{"nodes":[0]}]"#;

fn png(color: [u8; 4]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 2, image::Rgba(color))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

struct Options<'a> {
    uv: bool,
    second_uv: bool,
    node: &'a str,
    image: Option<Vec<u8>>,
    extra: &'a str,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            uv: true,
            second_uv: false,
            node: "",
            image: None,
            extra: "",
        }
    }
}

fn quad(options: Options) -> Vec<u8> {
    let mut b = Builder::default();
    let position = b.floats(&POSITIONS, "VEC3", 3);
    let normal = b.floats(&NORMALS, "VEC3", 3);
    let mut attributes = format!(r#""POSITION":{position},"NORMAL":{normal}"#);
    if options.uv {
        let uv = b.floats(&UV, "VEC2", 2);
        attributes += &format!(r#","TEXCOORD_0":{uv}"#);
    }
    if options.second_uv {
        let uv = b.floats(&UV2, "VEC2", 2);
        attributes += &format!(r#","TEXCOORD_1":{uv}"#);
    }
    let indices = b.indices(&ORDER);
    let mut material =
        r#"{"name":"Kain","pbrMetallicRoughness":{"metallicFactor":0.0,"roughnessFactor":0.8}"#
            .to_owned();
    let mut images = String::new();
    if let Some(bytes) = options.image {
        let view = b.view(&bytes);
        images = format!(
            r#","images":[{{"name":"peta","mimeType":"image/png","bufferView":{view}}}],"textures":[{{"source":0}}]"#
        );
        material += r#","normalTexture":{"index":0}"#;
    }
    material += "}";
    let extra = options.extra;
    b.finish(&format!(
        r#"{SCENE},"nodes":[{{"name":"Badan","mesh":0{}}}],"meshes":[{{"primitives":[{{"attributes":{{{attributes}}},"indices":{indices},"material":0}}]}}],"materials":[{material}]{images}{extra}"#,
        options.node
    ))
}

fn plain() -> Vec<u8> {
    quad(Options::default())
}

#[test]
fn valid_glb_uses_the_same_model_standard_as_fbx() {
    let (model, facts) = import::parse_with_facts(&plain()).unwrap();
    assert_eq!(model.positions.len(), 4);
    assert_eq!(model.indices, [0, 1, 2, 0, 2, 3]);
    // Meter menjadi cm, dipusatkan, tinggi disamakan.
    for (got, want) in model.size_cm.iter().zip([50.0, 70.0, 0.0]) {
        assert!((got - want).abs() < 1e-3, "{:?}", model.size_cm);
    }
    let height = model.positions[2][1] - model.positions[0][1];
    assert!((height - HEIGHT_MM).abs() < 1e-2);
    assert!((model.positions[0][1] + HEIGHT_MM * 0.5).abs() < 1e-2);
    // v glTF sudah ke bawah: tidak dibalik.
    assert_eq!(model.uvs[0], [0.1, 0.9]);
    assert_eq!(model.outline.len(), 4);
    assert_eq!(model.parts[0].name, "Badan");
    assert_eq!(model.materials, ["Kain"]);
    assert_eq!(model.material_info[0].roughness, 0.8);
    assert!(model.uv_sets.is_empty() && facts.textures.is_empty() && !model.mirrored);
}

#[test]
fn node_transforms_and_mirroring_are_applied() {
    let data = quad(Options {
        node: r#","scale":[-2.0,1.0,1.0]"#,
        ..Options::default()
    });
    let model = glb::parse_with_facts(&data).unwrap().0;
    assert!(model.mirrored);
    assert!((model.size_cm[0] - 100.0).abs() < 1e-2);
    // Urutan dibalik agar muka segitiga tetap searah normalnya.
    assert_eq!(model.indices[..3], [0, 2, 1]);
}

#[test]
fn every_uv_set_is_kept_and_selectable() {
    let data = quad(Options {
        second_uv: true,
        ..Options::default()
    });
    let mut model = glb::parse_with_facts(&data).unwrap().0;
    assert_eq!(model.uv_set_count(), 2);
    assert_eq!(model.uvs[1], [0.9, 0.9]);
    model.use_uv_set(1).unwrap();
    assert_eq!(model.uvs[1], [0.5, 0.5]);
    assert_eq!(model.uv_sets[0].uvs[1], [0.9, 0.9]);
    model.use_uv_set(0).unwrap();
    assert_eq!(model.uvs[1], [0.9, 0.9]);
    assert!(model.use_uv_set(2).is_err());
    let report = inspect(&model);
    let list = checklist(&model, &report, None);
    assert!(list.iter().any(|c| c.label == "Set UV"));
}

#[test]
fn embedded_textures_are_read_validated_and_survive_the_cache() {
    let normal = png([128, 128, 255, 255]);
    let data = quad(Options {
        image: Some(normal.clone()),
        second_uv: true,
        ..Options::default()
    });
    let (model, facts) = glb::parse_with_facts(&data).unwrap();
    assert_eq!(model.textures[0].size, [4, 2]);
    assert_eq!(model.textures[0].bytes, normal);
    assert_eq!(model.embedded_normal(0).unwrap().name, "peta");
    assert!(model.embedded_normal(1).is_none());

    let report = inspect(&model);
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("m.glb");
    std::fs::write(&source, &data).unwrap();
    let stamp = cache::Stamp::of(&source).unwrap();
    let file = dir.path().join("m.mesh");
    cache::store(&file, stamp, &model, &report, &facts).unwrap();
    let (again, _, _) = cache::load(&file, stamp).unwrap();
    assert_eq!(again.textures, model.textures);
    assert_eq!(again.material_info, model.material_info);
    assert_eq!(again.uv_sets, model.uv_sets);
    assert_eq!(again.notes, model.notes);
    assert_eq!(again.uvs, model.uvs);
}

#[test]
fn unreadable_texture_is_reported_not_dropped() {
    let data = quad(Options {
        image: Some(b"bukan gambar".to_vec()),
        ..Options::default()
    });
    let model = glb::parse_with_facts(&data).unwrap().0;
    assert_eq!(model.textures[0].size, [0, 0]);
    assert!(model.notes.iter().any(|n| n.contains("gagal dibaca")));
    assert!(model.embedded_normal(0).is_none());
    let report = inspect(&model);
    assert!(report.warnings.iter().any(|n| n.contains("gagal dibaca")));
    let list = checklist(&model, &report, None);
    let row = list.iter().find(|c| c.label == "Tekstur tertanam").unwrap();
    assert_eq!(row.level, Level::Warn);
}

fn error(data: &[u8]) -> String {
    import::parse(data).unwrap_err()
}

#[test]
fn broken_files_give_clear_errors() {
    let good = plain();
    assert!(error(&good[..good.len() - 8]).contains("rusak"));
    assert!(error(b"glTF").contains("GLB"));
    assert!(error(b"{\"asset\":{}}").contains(".gltf"));
    // Potong di mana saja atau ubah satu byte: boleh gagal, tidak boleh panik.
    for n in 0..good.len() {
        let _ = import::parse(&good[..n]);
    }
    for n in 0..good.len() {
        let mut bad = good.clone();
        bad[n] ^= 0xA5;
        let _ = import::parse(&bad);
    }
}

#[test]
fn mesh_without_uv_is_refused() {
    let data = quad(Options {
        uv: false,
        ..Options::default()
    });
    assert!(error(&data).contains("tidak punya UV"));
}

#[test]
fn unsupported_compression_is_named() {
    for (name, shown) in [
        ("KHR_draco_mesh_compression", "Draco"),
        ("EXT_meshopt_compression", "meshopt"),
        ("KHR_texture_basisu", "KTX2"),
    ] {
        let extra = format!(r#","extensionsUsed":["{name}"],"extensionsRequired":["{name}"]"#);
        let data = quad(Options {
            extra: &extra,
            ..Options::default()
        });
        assert!(error(&data).contains(shown), "{}", error(&data));
    }
}

#[test]
fn glb_variant_of_a_glb_base_is_compatible() {
    let base = glb::parse_with_facts(&plain()).unwrap().0;
    let posed = glb::parse_with_facts(&plain()).unwrap().0;
    let result = variant::compare(&base, &posed);
    assert!(result.usable() && result.same_mesh, "{result:?}");
}

/// FBX dan GLB dari persegi yang sama harus menghasilkan model yang sama.
#[test]
fn fbx_and_glb_of_the_same_shape_match() {
    let from_fbx = fbx::parse(&fbx_quad()).unwrap();
    let from_glb = glb::parse_with_facts(&plain()).unwrap().0;
    let close = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
    let corners = |m: &Model| -> Vec<f32> {
        m.indices
            .iter()
            .flat_map(|&i| {
                let i = i as usize;
                [&m.positions[i][..], &m.normals[i][..], &m.uvs[i][..]].concat()
            })
            .collect()
    };
    assert!(
        close(&from_fbx.size_cm, &from_glb.size_cm),
        "{:?}",
        from_fbx.size_cm
    );
    assert_eq!(corners(&from_fbx).len(), corners(&from_glb).len());
    assert!(close(&corners(&from_fbx), &corners(&from_glb)));
    let result = variant::compare(&from_fbx, &from_glb);
    assert!(result.usable() && result.same_mesh, "{result:?}");
}

/// FBX biner minimal: satuan cm, v ke atas.
fn fbx_quad() -> Vec<u8> {
    fn array(kind: u8, raw: Vec<u8>, count: usize) -> Vec<u8> {
        let mut out = vec![kind];
        out.extend((count as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((raw.len() as u32).to_le_bytes());
        out.extend(raw);
        out
    }
    fn doubles(v: &[f64]) -> Vec<u8> {
        array(
            b'd',
            v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            v.len(),
        )
    }
    fn ints(v: &[i32]) -> Vec<u8> {
        array(
            b'i',
            v.iter().flat_map(|x| x.to_le_bytes()).collect(),
            v.len(),
        )
    }
    fn text(s: &str) -> Vec<u8> {
        let mut out = vec![b'S'];
        out.extend((s.len() as u32).to_le_bytes());
        out.extend(s.as_bytes());
        out
    }
    struct N(&'static str, Vec<Vec<u8>>, Vec<N>);
    fn write(out: &mut Vec<u8>, N(name, props, children): &N) {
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
        let end = (out.len() as u32).to_le_bytes();
        out[start..start + 4].copy_from_slice(&end);
    }
    let by_vertex = |name, data, values: Vec<f64>| {
        N(
            name,
            vec![],
            vec![
                N("MappingInformationType", vec![text("ByVertice")], vec![]),
                N("ReferenceInformationType", vec![text("Direct")], vec![]),
                N(data, vec![doubles(&values)], vec![]),
            ],
        )
    };
    let positions = POSITIONS
        .iter()
        .map(|&v| f64::from(v) * 100.0)
        .collect::<Vec<_>>();
    let uvs = UV
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|uv| [f64::from(uv[0]), 1.0 - f64::from(uv[1])])
        .collect();
    let geometry = N(
        "Geometry",
        vec![],
        vec![
            N("Vertices", vec![doubles(&positions)], vec![]),
            N(
                "PolygonVertexIndex",
                vec![ints(&[0, 1, -3, 0, 2, -4])],
                vec![],
            ),
            by_vertex(
                "LayerElementNormal",
                "Normals",
                NORMALS.iter().map(|&v| f64::from(v)).collect(),
            ),
            by_vertex("LayerElementUV", "UV", uvs),
        ],
    );
    let mut out = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
    out.extend(7400u32.to_le_bytes());
    write(&mut out, &N("Objects", vec![], vec![geometry]));
    out.extend([0; 13]);
    out
}

/// Kain tebal: sisi dalam berbagi UV dengan sisi luar, garis tepinya tidak boleh hilang.
#[test]
fn outline_survives_two_sides_sharing_uv() {
    let mut b = Builder::default();
    let mut primitives = Vec::new();
    for z in [0.0f32, -0.002] {
        let mut positions = POSITIONS;
        positions.iter_mut().skip(2).step_by(3).for_each(|v| *v = z);
        let position = b.floats(&positions, "VEC3", 3);
        let normal = b.floats(&NORMALS, "VEC3", 3);
        let uv = b.floats(&UV, "VEC2", 2);
        let indices = b.indices(&ORDER);
        primitives.push(format!(
            r#"{{"attributes":{{"POSITION":{position},"NORMAL":{normal},"TEXCOORD_0":{uv}}},"indices":{indices}}}"#
        ));
    }
    let data = b.finish(&format!(
        r#"{SCENE},"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{}]}}]"#,
        primitives.join(",")
    ));
    let model = glb::parse_with_facts(&data).unwrap().0;
    // Hanya keliling persegi; diagonalnya bukan tepi.
    assert_eq!(model.outline.len(), 4);
}
