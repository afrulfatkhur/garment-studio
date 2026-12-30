//! Pengukuran pada model nyata; tidak dijalankan secara bawaan.
//! `GARMENT_BENCH_FBX=model.fbx cargo test --release -p garment-mesh --test bench -- --ignored --nocapture`

use garment_mesh::{cache, fbx, inspect};
use std::{collections::HashSet, time::Instant};

fn peak_mb() -> Option<u64> {
    // Hanya Linux; di Windows pakai Task Manager.
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
}

#[test]
#[ignore = "memerlukan file model dari GARMENT_BENCH_FBX"]
fn load_times_on_a_real_model() {
    let Some(path) = std::env::var_os("GARMENT_BENCH_FBX") else {
        panic!("Isi GARMENT_BENCH_FBX");
    };
    let path = std::path::PathBuf::from(path);
    let folder = tempfile::tempdir().unwrap();
    let cached = folder.path().join("model.mesh");

    let t = Instant::now();
    let data = std::fs::read(&path).unwrap();
    println!("baca FBX      {:?} ({} MB)", t.elapsed(), data.len() >> 20);
    let t = Instant::now();
    let (model, facts) = fbx::parse_with_facts(&data).unwrap();
    println!("parse FBX     {:?}", t.elapsed());
    drop(data);
    let t = Instant::now();
    let report = inspect::inspect(&model);
    println!("inspeksi      {:?}", t.elapsed());
    println!("puncak RAM    {:?} MB", peak_mb());

    let t = Instant::now();
    let source = cache::Stamp::of(&path).unwrap();
    println!("sidik file    {:?}", t.elapsed());
    let t = Instant::now();
    cache::store(&cached, source, &model, &report, &facts).unwrap();
    println!(
        "tulis cache   {:?} ({} MB)",
        t.elapsed(),
        std::fs::metadata(&cached).unwrap().len() >> 20
    );
    let t = Instant::now();
    let (again, ..) = cache::load(&cached, source).unwrap();
    println!("baca cache    {:?}", t.elapsed());
    let shadow = folder.path().join("model.shadow");
    for label in ["bayangan baru", "bayangan cache"] {
        let t = Instant::now();
        let result = cache::occlusion(Some(&shadow), &model);
        println!(
            "{label} {:?} (dari cache: {})",
            t.elapsed(),
            result.from_cache
        );
    }
    assert_eq!(again.positions, model.positions);
    assert_eq!(again.uvs, model.uvs);
    assert_eq!(again.indices, model.indices);

    // Audit mesh: duplikat penuh (posisi, normal, UV sama) dan titik tak terpakai.
    let mut seen = HashSet::new();
    let duplicates = (0..model.positions.len())
        .filter(|&i| {
            let mut key = [0u32; 8];
            let values = model.positions[i]
                .iter()
                .chain(&model.normals[i])
                .chain(&model.uvs[i]);
            for (k, v) in key.iter_mut().zip(values) {
                *k = v.to_bits();
            }
            !seen.insert(key)
        })
        .count();
    let used: HashSet<u32> = model.indices.iter().copied().collect();
    let bad_normals = model
        .normals
        .iter()
        .filter(|n| {
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            !(0.5..=1.5).contains(&length)
        })
        .count();
    println!(
        "titik {} · segitiga {} · duplikat penuh {duplicates} · tak terpakai {} · normal tidak wajar {bad_normals} · segitiga tanpa luas {}",
        model.positions.len(),
        model.indices.len() / 3,
        model.positions.len() - used.len(),
        report.degenerate
    );
    // Cache GPU: rata-rata titik yang diproses ulang per segitiga (FIFO 32).
    let mut fifo = std::collections::VecDeque::new();
    let mut misses = 0usize;
    for &i in &model.indices {
        if !fifo.contains(&i) {
            misses += 1;
            fifo.push_back(i);
            if fifo.len() > 32 {
                fifo.pop_front();
            }
        }
    }
    println!(
        "ACMR {:.3}",
        misses as f64 / (model.indices.len() / 3) as f64
    );
}
