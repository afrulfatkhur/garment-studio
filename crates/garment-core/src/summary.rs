//! Ringkasan project untuk daftar, dan operasi file tanpa membuka project di editor.

use crate::{load, save, studio::MAX_PREVIEW, Project, Session};
use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub name: String,
    pub updated_at: u64,
    /// Nama dan versi template; `None` untuk project pola.
    pub template: Option<(String, u32)>,
    pub preview: Vec<u8>,
}

/// Hanya membaca entri kecil, jadi gambar desain yang besar tidak ikut dimuat.
pub fn summary(path: &Path) -> Result<Summary> {
    let file = fs::File::open(path).context("File tidak bisa dibuka")?;
    let mut zip = ZipArchive::new(file).context("Bukan file .gstudio yang valid")?;
    let mut read = |name: &str, max: usize| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        zip.by_name(name)
            .ok()?
            .take(max as u64 + 1)
            .read_to_end(&mut out)
            .ok()?;
        (out.len() <= max).then_some(out)
    };
    let json = |bytes: Option<Vec<u8>>| -> Option<serde_json::Value> {
        serde_json::from_slice(&bytes?).ok()
    };
    let project = json(read("project.json", 1 << 20)).context("project.json rusak")?;
    let studio = json(read("studio.json", 1 << 20));
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().map(str::to_owned);
    Ok(Summary {
        name: text(&project, "name").unwrap_or_default(),
        updated_at: project["updated_at"].as_u64().unwrap_or(0),
        template: studio.and_then(|s| {
            let version = u32::try_from(s["template_version"].as_u64()?).ok()?;
            Some((text(&s, "template_name")?, version))
        }),
        preview: read("preview.png", MAX_PREVIEW).unwrap_or_default(),
    })
}

/// Ganti nama project di dalam file; nama file dan ID tidak berubah.
pub fn rename_file(path: &Path, name: &str) -> Result<()> {
    let mut session = Session::open(path)?;
    session.rename(name.trim());
    session.validate()?;
    save(path, session.project())?;
    Ok(())
}

/// Salin project ke file baru di folder yang sama, dengan ID baru.
pub fn duplicate_file(path: &Path) -> Result<(PathBuf, Project)> {
    let copy = load(path)?.duplicate();
    let folder = path.parent().context("Folder project tidak diketahui")?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("project");
    for n in 1..1000 {
        let suffix = if n == 1 {
            " (salinan)".to_owned()
        } else {
            format!(" (salinan {n})")
        };
        let target = folder.join(format!("{stem}{suffix}.gstudio"));
        if !target.exists() {
            save(&target, &copy)?;
            return Ok((target, copy));
        }
    }
    bail!("Terlalu banyak salinan dengan nama yang sama");
}
