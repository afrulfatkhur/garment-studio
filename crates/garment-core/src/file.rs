//! Format paket `.gstudio`.
use anyhow::{bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use garment_pattern::PatternTemplate;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read, Seek, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub const FORMAT_VERSION: u32 = 2;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_ENTRY: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// Detik Unix. 0 berarti tidak diketahui (file dibuat sebelum field ini ada).
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    /// Master pattern snapshot used by this project. Missing in legacy v1 files.
    #[serde(default)]
    pub pattern: Option<PatternTemplate>,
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
            created_at: at,
            updated_at: at,
            pattern: None,
        }
    }
    /// Salinan dengan ID baru.
    pub fn duplicate(&self) -> Self {
        Self::new(&format!("{} (salinan)", self.name))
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
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        bail!("File melebihi batas 64 MB");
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
    // Format v1 hanya punya dua entri; nama lain (termasuk ../) ditolak.
    if zip.len() != 2
        || !zip
            .file_names()
            .all(|n| matches!(n.as_deref(), Ok("manifest.json" | "project.json")))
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
    Ok((entry(&mut zip, "project.json")?, hash))
}

/// Simpan atomik: tulis file sementara, sync, lalu ganti. Versi lama menjadi `.bak`.
pub fn save(path: &Path, project: &Project) -> Result<String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut zip = ZipWriter::new(tmp.as_file_mut());
    let manifest = Manifest {
        format: "gstudio".into(),
        format_version: FORMAT_VERSION,
    };
    for (name, data) in [
        ("manifest.json", serde_json::to_vec(&manifest)?),
        ("project.json", serde_json::to_vec(project)?),
    ] {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(&data)?;
    }
    zip.finish()?;
    tmp.as_file().sync_all()?;
    let mut written = Vec::new();
    tmp.as_file_mut().rewind()?;
    tmp.as_file_mut().read_to_end(&mut written)?;
    // Jangan menimpa backup sehat dengan file utama yang rusak.
    if load(path).is_ok() {
        fs::copy(path, path.with_extension("gstudio.bak"))?;
    }
    tmp.persist(path)?;
    Ok(fingerprint(&written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::basic_tshirt_m;

    #[test]
    fn roundtrip_and_backup() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.gstudio");
        let mut p = Project::new("Kaos");
        p.pattern = Some(basic_tshirt_m());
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
                ("manifest.json", r#"{"format":"gstudio","format_version":1}"#),
                ("project.json", r#"{"id":"legacy-id","name":"Legacy","created_at":1,"updated_at":1}"#),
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
