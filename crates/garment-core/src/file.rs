//! Format paket `.gstudio`.
use crate::studio::{self, Preview, StudioData};
use anyhow::{bail, Context, Result};
use garment_pattern::{is_loadable, sewing, LegacyTemplate, Template};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read, Seek, Write},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// 1: tanpa pola. 2: pola di dalam `project.json` (hanya dibaca). 3: pola di `pattern.json`.
/// 4: seperti 3, tetapi jahitan memakai ruas parsial atau banyak ruas.
/// 5: pola dapat menyertakan artwork dan isian panel; aset gambar ada sebagai entri ZIP.
/// 6: project Studio 3D (`studio.json`, gambar desain asli, gambar kecil); tanpa pola.
pub const FORMAT_VERSION: u32 = 6;
/// Batas satu aset pada project pola.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Batas seluruh paket; gambar desain resolusi penuh bisa besar.
const MAX_PACKAGE: u64 = 256 * 1024 * 1024;
const ARTWORK_ENTRY: &str = "assets/artwork";
const PREVIEW_ENTRY: &str = "preview.png";

fn sticker_entry(index: usize) -> String {
    format!("assets/sticker-{index}")
}
const MAX_ENTRY: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub size: String,
    /// Detik Unix. 0 berarti tidak diketahui (file dibuat sebelum field ini ada).
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    /// Salinan master pattern milik project ini.
    #[serde(skip)]
    pub pattern: Option<Template>,
    /// Ada pada project Studio 3D.
    #[serde(skip)]
    pub studio: Option<StudioData>,
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Project {
    pub fn new(name: &str) -> Self {
        let at = now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            size: String::new(),
            created_at: at,
            updated_at: at,
            pattern: None,
            studio: None,
        }
    }
    /// Salinan dengan ID baru.
    pub fn duplicate(&self) -> Self {
        Self {
            pattern: self.pattern.clone(),
            studio: self.studio.clone(),
            ..Self::new(&format!("{} (salinan)", self.name))
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    format_version: u32,
}

fn entry<T: DeserializeOwned>(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> Result<T> {
    let mut buf = Vec::new();
    zip.by_name(name)
        .with_context(|| format!("{name} tidak ada"))?
        .take(MAX_ENTRY + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_ENTRY {
        bail!("{name} terlalu besar");
    }
    serde_json::from_slice(&buf).with_context(|| format!("{name} rusak"))
}

/// SHA-256 isi file, sebagai pembanding versi yang tidak bergantung pada jam.
pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path).context("File tidak bisa dibuka")?;
    let mut bytes = Vec::new();
    file.take(MAX_PACKAGE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PACKAGE {
        bail!("File melebihi batas 256 MB");
    }
    Ok(bytes)
}

pub(crate) fn file_fingerprint(path: &Path) -> Result<String> {
    Ok(fingerprint(&read_limited(path)?))
}

/// Membaca dan memvalidasi. Tidak pernah mengekstrak ke disk.
pub fn load(path: &Path) -> Result<Project> {
    load_with_fingerprint(path).map(|(project, _)| project)
}

/// Project dan fingerprint berasal dari byte yang sama.
pub(crate) fn load_with_fingerprint(path: &Path) -> Result<(Project, String)> {
    let bytes = read_limited(path)?;
    let hash = fingerprint(&bytes);
    let mut zip = ZipArchive::new(Cursor::new(bytes)).context("Bukan file .gstudio yang valid")?;
    // Nama di luar daftar (termasuk ../) ditolak.
    if zip
        .file_names()
        .any(|n| matches!(n, Ok(n) if n != "manifest.json" && n != "project.json" && n != "pattern.json" && n != "studio.json" && n != PREVIEW_ENTRY && !n.starts_with("assets/")))
    {
        bail!("Isi paket tidak dikenal");
    }
    let manifest: Manifest = entry(&mut zip, "manifest.json")?;
    if manifest.format != "gstudio" {
        bail!("Bukan project Garment Studio");
    }
    if manifest.format_version > FORMAT_VERSION {
        bail!("Project dibuat dengan versi aplikasi yang lebih baru");
    }
    if !(1..=FORMAT_VERSION).contains(&manifest.format_version) {
        bail!("Versi format tidak didukung");
    }
    if zip.len() < if manifest.format_version >= 3 { 3 } else { 2 } {
        bail!("Isi paket tidak sesuai versi format");
    }
    let mut value: serde_json::Value = entry(&mut zip, "project.json")?;
    let embedded = value.as_object_mut().and_then(|o| o.remove("pattern"));
    let mut project: Project = serde_json::from_value(value).context("project.json rusak")?;
    project.pattern = match manifest.format_version {
        3..=5 => Some(entry(&mut zip, "pattern.json")?),
        2 => serde_json::from_value::<Option<LegacyTemplate>>(embedded.unwrap_or_default())
            .context("Pola di dalam project rusak")?
            .map(Template::from),
        _ => None,
    };
    if manifest.format_version == 6 {
        project.studio = Some(read_studio(&mut zip)?);
    }
    if manifest.format_version == 5 {
        if let Some(pattern) = &mut project.pattern {
            for asset in &mut pattern.artwork_assets {
                let name = format!("assets/{}", asset.id);
                let mut bytes = Vec::new();
                zip.by_name(&name)
                    .with_context(|| format!("{name} tidak ada"))?
                    .take(MAX_FILE + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_FILE {
                    bail!("Aset gambar terlalu besar");
                }
                asset.bytes = bytes;
            }
        }
    }
    if project.pattern.as_ref().is_some_and(|p| !is_loadable(p)) {
        bail!("Pola di dalam project rusak");
    }
    Ok((project, hash))
}

fn bytes_of(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str, max: usize) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    zip.by_name(name)
        .with_context(|| format!("{name} tidak ada"))?
        .take(max as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > max {
        bail!("{name} terlalu besar");
    }
    Ok(buf)
}

fn read_studio(zip: &mut ZipArchive<Cursor<Vec<u8>>>) -> Result<StudioData> {
    let mut data: StudioData = entry(zip, "studio.json")?;
    if let Some(artwork) = &mut data.artwork {
        let bytes = bytes_of(zip, ARTWORK_ENTRY, studio::MAX_ARTWORK)?;
        if studio::hash(&bytes) != artwork.sha256 {
            bail!("Gambar desain di dalam project rusak");
        }
        artwork.bytes = Arc::new(bytes);
    }
    // Gambar kecil hanya pelengkap; kerusakannya tidak menggagalkan project.
    anyhow::ensure!(
        data.stickers.len() <= studio::MAX_STICKERS,
        "Stiker di project terlalu banyak"
    );
    for (i, sticker) in data.stickers.iter_mut().enumerate() {
        let name = sticker_entry(i);
        let bytes = bytes_of(zip, &name, studio::MAX_STICKER_BYTES)?;
        if studio::hash(&bytes) != sticker.image.sha256 {
            anyhow::bail!("Gambar stiker di project rusak");
        }
        sticker.image.bytes = Arc::new(bytes);
    }
    data.preview = Preview(Arc::new(
        bytes_of(zip, PREVIEW_ENTRY, studio::MAX_PREVIEW).unwrap_or_default(),
    ));
    data.validate()?;
    Ok(data)
}

/// Simpan atomik: tulis file sementara, sync, lalu ganti. Versi lama menjadi `.bak`.
pub fn save(path: &Path, project: &Project) -> Result<String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let manifest = Manifest {
        format: "gstudio".into(),
        // Versi 4 hanya bila perlu, agar proyek biasa tetap terbuka di versi sebelumnya.
        format_version: match &project.pattern {
            Some(p)
                if !p.artworks.is_empty()
                    || !p.panel_styles.is_empty()
                    || !p.artwork_assets.is_empty() =>
            {
                5
            }
            Some(p) if sewing::needs_segments(p) => 4,
            Some(_) => 3,
            None if project.studio.is_some() => 6,
            None => 1,
        },
    };
    let mut entries = vec![
        ("manifest.json".to_string(), serde_json::to_vec(&manifest)?),
        ("project.json".to_string(), serde_json::to_vec(project)?),
    ];
    if let Some(pattern) = &project.pattern {
        // Jangan menulis file yang nanti tidak bisa dibuka.
        let data = serde_json::to_vec(pattern)?;
        if !is_loadable(pattern) || data.len() as u64 > MAX_ENTRY {
            bail!("Pola project tidak bisa disimpan");
        }
        entries.push(("pattern.json".to_string(), data));
        for asset in &pattern.artwork_assets {
            if asset.bytes.is_empty() {
                bail!("Aset gambar kosong");
            }
            if asset.bytes.len() as u64 > MAX_FILE {
                bail!("Aset gambar terlalu besar");
            }
            entries.push((format!("assets/{}", asset.id), asset.bytes.clone()));
        }
    }
    // Entri gambar sudah terkompresi; disimpan apa adanya agar autosave cepat.
    let mut stored: Vec<(String, &[u8])> = Vec::new();
    if let Some(data) = &project.studio {
        if project.pattern.is_some() {
            bail!("Project tidak boleh berisi pola sekaligus Studio 3D");
        }
        data.validate()?;
        let json = serde_json::to_vec(data)?;
        if json.len() as u64 > MAX_ENTRY {
            bail!("Data Studio 3D terlalu besar");
        }
        entries.push(("studio.json".to_string(), json));
        if let Some(artwork) = &data.artwork {
            stored.push((ARTWORK_ENTRY.into(), &artwork.bytes));
        }
        let preview = &data.preview.0;
        if !preview.is_empty() && preview.len() <= studio::MAX_PREVIEW {
            stored.push((PREVIEW_ENTRY.into(), preview));
        }
    }
    if let Some(data) = &project.studio {
        for (i, sticker) in data.stickers.iter().enumerate() {
            stored.push((sticker_entry(i), &sticker.image.bytes));
        }
    }
    // Sisakan ruang untuk data lain, agar file yang ditulis selalu bisa dibuka lagi.
    let size: usize = stored.iter().map(|(_, data)| data.len()).sum();
    if size as u64 > MAX_PACKAGE - (8 << 20) {
        bail!("Desain dan stiker terlalu besar (maksimum sekitar 248 MB)");
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut zip = ZipWriter::new(tmp.as_file_mut());
    for (name, data) in entries {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(&data)?;
    }
    for (name, data) in stored {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(name, options)?;
        zip.write_all(data)?;
    }
    zip.finish()?;
    tmp.as_file().sync_all()?;
    let mut written = Vec::new();
    tmp.as_file_mut().rewind()?;
    tmp.as_file_mut().read_to_end(&mut written)?;
    // Jangan menimpa backup sehat dengan file utama yang rusak. Cadangan disalin ke file
    // sementara dulu, agar aplikasi yang mati di tengah penyalinan tidak merusak `.bak` lama.
    if load(path).is_ok() {
        let mut backup = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut fs::File::open(path)?, backup.as_file_mut())?;
        backup.as_file().sync_all()?;
        backup.persist(path.with_extension("gstudio.bak"))?;
    }
    tmp.persist(path)?;
    Ok(fingerprint(&written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::{
        basic_tee_m, geometry::pt, HandleMode, NativePath, PathCommand, PdfImportRecord,
    };

    #[test]
    fn roundtrip_and_backup() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.gstudio");
        let mut p = Project::new("Kaos");
        p.pattern = Some(basic_tee_m());
        save(&f, &p).unwrap();
        assert_eq!(load(&f).unwrap(), p);
        p.name = "Jersey".into();
        save(&f, &p).unwrap();
        assert_eq!(load(&f).unwrap().name, "Jersey");
        let bak = d.path().join("b.gstudio");
        fs::copy(f.with_extension("gstudio.bak"), &bak).unwrap();
        assert_eq!(load(&bak).unwrap().name, "Kaos");
        assert_ne!(p.duplicate().id, p.id);
    }

    #[test]
    fn native_bezier_controls_and_open_paths_persist_in_gstudio() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("bezier.gstudio");
        let mut project = Project::new("Pola Bézier");
        let mut template = basic_tee_m();
        template.pieces[0].outline[0].curve = Some([pt(180.0, -20.0), pt(340.0, -20.0)]);
        template.pieces[0].outline[0].handle_mode = HandleMode::Smooth;
        template.pieces[0].internal_paths.push(NativePath {
            commands: vec![
                PathCommand::MoveTo(pt(40.0, 100.0)),
                PathCommand::CubicTo {
                    control1: pt(70.0, 90.0),
                    control2: pt(110.0, 90.0),
                    end: pt(140.0, 100.0),
                },
            ],
        });
        project.pattern = Some(template);
        save(&f, &project).unwrap();
        let reopened = load(&f).unwrap();
        assert_eq!(reopened, project);
        assert_eq!(
            reopened.pattern.unwrap().pieces[0].outline[0].curve,
            Some([pt(180.0, -20.0), pt(340.0, -20.0)])
        );
    }

    #[test]
    fn pdf_import_metadata_roundtrips_and_legacy_defaults_empty() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("calibrated.gstudio");
        let mut project = Project::new("Kalibrasi");
        let mut template = basic_tee_m();
        template.pdf_imports.push(PdfImportRecord {
            source_file: "front.pdf".into(),
            page: 2,
            scale_factor: 5.0,
            unit: "cm".into(),
            measured_distance_mm: Some(100.0),
            actual_distance: Some(50.0),
            points_mm: Some([pt(10.0, 20.0), pt(110.0, 20.0)]),
        });
        project.pattern = Some(template.clone());
        save(&f, &project).unwrap();
        assert_eq!(
            load(&f).unwrap().pattern.unwrap().pdf_imports,
            template.pdf_imports
        );
    }

    fn package(path: &Path, entries: &[(&str, &str)]) {
        let mut z = ZipWriter::new(fs::File::create(path).unwrap());
        for (n, body) in entries {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn loads_legacy_v1_project_without_pattern() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("legacy.gstudio");
        package(
            &f,
            &[
                (
                    "manifest.json",
                    r#"{"format":"gstudio","format_version":1}"#,
                ),
                (
                    "project.json",
                    r#"{"id":"legacy-id","name":"Legacy","created_at":1,"updated_at":1}"#,
                ),
            ],
        );
        let project = load(&f).unwrap();
        assert_eq!(project.name, "Legacy");
        assert!(project.pattern.is_none());
    }

    #[test]
    fn rejects_bad_files() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x.gstudio");
        fs::write(&f, "sampah").unwrap();
        assert!(load(&f).is_err());
        package(
            &f,
            &[
                (
                    "manifest.json",
                    r#"{"format":"gstudio","format_version":99}"#,
                ),
                ("project.json", "{}"),
            ],
        );
        assert!(load(&f).unwrap_err().to_string().contains("lebih baru"));
        package(&f, &[("../evil", ""), ("project.json", "{}")]);
        assert!(load(&f).is_err());
        let big = " ".repeat(MAX_ENTRY as usize + 1);
        package(&f, &[("manifest.json", &big), ("project.json", "{}")]);
        assert!(load(&f).is_err());
    }
}
