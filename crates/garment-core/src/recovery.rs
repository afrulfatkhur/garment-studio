//! Autosave per sesi aplikasi: `recovery/<id sesi>/<id project>.gstudio`.
//! File datar `recovery/<id project>.gstudio` dari versi sebelumnya tetap dibaca.
use crate::{load, save, try_lock, Project};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const LOCK: &str = ".lock";

/// File asal sebuah recovery dan isi file itu saat terakhir dibuka atau disimpan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub path: PathBuf,
    /// `None` pada recovery buatan versi sebelumnya.
    pub sha256: Option<String>,
}

fn parse_origin(bytes: &[u8]) -> Option<Origin> {
    serde_json::from_slice::<Origin>(bytes).ok().or_else(|| {
        // Format lama: hanya path.
        let path = serde_json::from_slice::<Option<PathBuf>>(bytes).ok()??;
        Some(Origin { path, sha256: None })
    })
}

pub struct Recovery {
    root: PathBuf,
    own: PathBuf,
    _lock: fs::File,
}

/// Recovery milik sesi yang sudah mati. Tidak dihapus sampai pengguna memutuskan.
#[derive(Debug, Clone)]
pub struct Pending {
    /// `None` bila file utama dan `.bak` sama-sama tidak terbaca.
    pub project: Option<Project>,
    pub origin: Option<Origin>,
    pub from_backup: bool,
    pub base: PathBuf,
}

fn files(base: &Path) -> [PathBuf; 3] {
    ["gstudio", "gstudio.bak", "origin"].map(|ext| base.with_extension(ext))
}

fn remove_files(base: &Path) -> Result<()> {
    for f in files(base) {
        match fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("Gagal menghapus {}", f.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

fn scan(dir: &Path, out: &mut Vec<Pending>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let bases: BTreeSet<PathBuf> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name
                .strip_suffix(".gstudio")
                .or_else(|| name.strip_suffix(".gstudio.bak"))?;
            Some(dir.join(id))
        })
        .collect();
    for base in bases {
        let [main, backup, origin] = files(&base);
        let (project, from_backup) = match load(&main) {
            Ok(p) => (Some(p), false),
            Err(e) => {
                log::warn!("Recovery {} tidak terbaca: {e:#}", main.display());
                let p = load(&backup).ok();
                let ok = p.is_some();
                (p, ok)
            }
        };
        let origin = fs::read(origin).ok().and_then(|b| parse_origin(&b));
        out.push(Pending {
            project,
            origin,
            from_backup,
            base,
        });
    }
}

/// Bersihkan folder sesi mati yang hanya berisi file kunci (tidak ada data).
fn remove_empty_sessions(root: &Path, own: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p != own) {
        let only_lock = fs::read_dir(&dir).is_ok_and(|d| {
            let names: Vec<_> = d.flatten().map(|e| e.file_name()).collect();
            names.len() == 1 && names[0] == LOCK
        });
        if only_lock && matches!(try_lock(&dir.join(LOCK)), Ok(Some(_))) {
            let _ = fs::remove_file(dir.join(LOCK));
            let _ = fs::remove_dir(&dir);
        }
    }
}

impl Recovery {
    pub fn start(root: &Path) -> Result<Self> {
        let own = root.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&own)?;
        remove_empty_sessions(root, &own);
        let lock = try_lock(&own.join(LOCK))?.context("Folder sesi sudah dipakai")?;
        Ok(Self {
            root: root.into(),
            own,
            _lock: lock,
        })
    }

    fn base(&self, id: &str) -> PathBuf {
        // ID berasal dari file pengguna; jangan biarkan menjadi path.
        let safe: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(64)
            .collect();
        self.own.join(safe)
    }

    pub fn write(&self, project: &Project, origin: Option<&Origin>) -> Result<PathBuf> {
        let base = self.base(&project.id);
        let [main, _, sidecar] = files(&base);
        save(&main, project)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.own)?;
        tmp.write_all(&serde_json::to_vec(&origin)?)?;
        tmp.persist(sidecar)?;
        Ok(main)
    }

    /// Hapus recovery sesi ini, hanya setelah disimpan atau dibuang oleh pengguna.
    pub fn clear(&self, id: &str) -> Result<()> {
        remove_files(&self.base(id))
    }

    /// Recovery dari sesi lain yang sudah tidak berjalan.
    pub fn pending(&self) -> Vec<Pending> {
        let mut out = Vec::new();
        scan(&self.root, &mut out);
        let Ok(entries) = fs::read_dir(&self.root) else {
            return out;
        };
        for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            if dir == self.own {
                continue;
            }
            // Sesi yang masih hidup memegang kuncinya, jadi dilewati.
            if let Ok(Some(_guard)) = try_lock(&dir.join(LOCK)) {
                scan(&dir, &mut out);
            }
        }
        out
    }

    /// Pindahkan ke sesi ini: tulis salinan baru dulu, baru hapus yang lama.
    pub fn adopt(&self, pending: &Pending) -> Result<Project> {
        let project = pending.project.clone().context("Recovery rusak")?;
        self.write(&project, pending.origin.as_ref())?;
        if pending.base != self.base(&project.id) {
            remove_files(&pending.base)?;
        }
        Ok(project)
    }

    pub fn discard(&self, pending: &Pending) -> Result<()> {
        remove_files(&pending.base)
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        // Hanya berhasil bila tidak ada data recovery tersisa.
        let has_data = fs::read_dir(&self.own)
            .map(|d| d.flatten().any(|e| e.file_name() != LOCK))
            .unwrap_or(true);
        if !has_data {
            let _ = fs::remove_file(self.own.join(LOCK));
            let _ = fs::remove_dir(&self.own);
        }
    }
}
