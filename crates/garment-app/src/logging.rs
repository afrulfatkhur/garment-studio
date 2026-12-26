//! Log ke `garment-studio.log`. File di atas 1 MB digeser ke cadangan bernama unik.
use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const LOG: &str = "garment-studio.log";
const MAX_SIZE: u64 = 1024 * 1024;
const KEEP: usize = 5;
const PREFIX: &str = "garment-studio.";
const SUFFIX: &str = ".log.lama";

/// Geser log yang terlalu besar tanpa menimpa cadangan yang sudah ada.
fn rotate(dir: &Path, max_size: u64, stamp: u64) -> std::io::Result<Option<PathBuf>> {
    let path = dir.join(LOG);
    if !fs::metadata(&path).is_ok_and(|m| m.len() > max_size) {
        return Ok(None);
    }
    // Aplikasi hanya satu instance, jadi nama yang belum ada aman dipakai.
    let mut n = 0u32;
    let target = loop {
        let candidate = dir.join(format!("{PREFIX}{stamp:020}-{n:04}{SUFFIX}"));
        if !candidate.try_exists()? {
            break candidate;
        }
        n += 1;
    };
    fs::rename(&path, &target)?;
    prune(dir);
    Ok(Some(target))
}

/// Sisakan `KEEP` cadangan terbaru. Hanya menyentuh nama yang dibuat oleh `rotate`.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut old: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(PREFIX) && name.ends_with(SUFFIX)
        })
        .map(|e| e.path())
        .collect();
    old.sort();
    for path in old.iter().take(old.len().saturating_sub(KEEP)) {
        let _ = fs::remove_file(path);
    }
}

pub fn init(dir: &Path) -> Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Gagal merotasi bukan alasan untuk gagal membuka aplikasi.
    let rotation = rotate(dir, MAX_SIZE, stamp);
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LOG))
        .context("File log tidak bisa dibuka")?;
    env_logger::Builder::new()
        .parse_filters("warn,garment_app=info,garment_core=info")
        .target(env_logger::Target::Pipe(Box::new(file)))
        .init();
    if let Err(e) = rotation {
        log::warn!("Rotasi log gagal, melanjutkan file lama: {e}");
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default(info);
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn existing_backups_are_not_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let legacy = d.path().join("garment-studio.log.lama");
        fs::write(&legacy, "versi lama").unwrap();
        fs::write(d.path().join(LOG), "pertama").unwrap();
        let first = rotate(d.path(), 0, 100).unwrap().unwrap();
        fs::write(d.path().join(LOG), "kedua").unwrap();
        // Detik yang sama: nama tetap harus berbeda.
        let second = rotate(d.path(), 0, 100).unwrap().unwrap();
        assert_ne!(first, second);
        assert_eq!(read(&legacy), "versi lama");
        assert_eq!(read(&first), "pertama");
        assert_eq!(read(&second), "kedua");
        assert!(!d.path().join(LOG).exists());
    }

    #[test]
    fn keeps_newest_backups_and_ignores_small_log() {
        let d = tempfile::tempdir().unwrap();
        for stamp in 1..=8u64 {
            fs::write(d.path().join(LOG), stamp.to_string()).unwrap();
            rotate(d.path(), 0, stamp).unwrap();
        }
        let mut kept: Vec<String> = fs::read_dir(d.path())
            .unwrap()
            .flatten()
            .map(|e| read(&e.path()))
            .collect();
        kept.sort();
        assert_eq!(kept, ["4", "5", "6", "7", "8"]);
        fs::write(d.path().join(LOG), "x").unwrap();
        assert!(rotate(d.path(), MAX_SIZE, 9).unwrap().is_none());
    }
}
