//! Bandingkan dua ekspor model yang sama, mis. FBX dan GLB dari CLO3D:
//! `cargo run --release -p garment-mesh --example compare_models -- baju.fbx baju.glb`
use garment_mesh::{import, inspect::inspect, variant};
use std::time::Instant;

fn main() -> Result<(), String> {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let mut models = Vec::new();
    for path in &files {
        let start = Instant::now();
        let data = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let (model, _) = import::parse_with_facts(&data).map_err(|e| format!("{path}: {e}"))?;
        let millis = start.elapsed().as_millis();
        let report = inspect(&model);
        println!("== {path}");
        println!(
            "  file {:.1} MB, impor {millis} ms",
            data.len() as f64 / 1e6
        );
        println!(
            "  {} bagian, {} titik, {} segitiga",
            model.parts.len(),
            report.vertices,
            report.triangles
        );
        println!(
            "  ukuran {:.2} x {:.2} x {:.2} cm, tercermin: {}",
            model.size_cm[0], model.size_cm[1], model.size_cm[2], model.mirrored
        );
        println!(
            "  UV: {} set, {} pulau, {:.1}% bertumpuk, {} titik di luar 0-1",
            model.uv_set_count(),
            report.islands.len(),
            report.overlap * 100.0,
            report.outside
        );
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for uv in &model.uvs {
            for k in 0..2 {
                lo[k] = lo[k].min(uv[k]);
                hi[k] = hi[k].max(uv[k]);
            }
        }
        println!("  kotak UV {lo:.4?} .. {hi:.4?}");
        println!("  bagian: {:?}", names(&model));
        println!("  material: {:?}", model.materials);
        for texture in &model.textures {
            println!("  tekstur: {} {:?}", texture.name, texture.size);
        }
        for warning in &report.warnings {
            println!("  peringatan: {warning}");
        }
        models.push(model);
    }
    if let [a, b] = models.as_slice() {
        println!("== perbandingan: {:?}", variant::compare(a, b));
    }
    Ok(())
}

fn names(model: &garment_mesh::model::Model) -> Vec<&str> {
    let mut names: Vec<&str> = model.parts.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names
}
