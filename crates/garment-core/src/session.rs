//! Project yang sedang terbuka: buka, ubah, simpan, tutup, recovery.
use crate::{
    file::{file_fingerprint, load_with_fingerprint, now},
    save,
    studio::StudioData,
    Origin, Pending, Project, Recovery,
};
use anyhow::{bail, Result};
use garment_pattern::Template;
use std::path::{Path, PathBuf};

const MAX_NAME: usize = 120;

pub struct Session {
    project: Project,
    path: Option<PathBuf>,
    /// Fingerprint file di `path` saat terakhir dibuka atau disimpan.
    base: Option<String>,
    /// Isi terakhir yang ada di disk.
    saved: Option<Project>,
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        bail!("Nama project tidak boleh kosong");
    }
    if name.chars().count() > MAX_NAME {
        bail!("Nama project maksimal {MAX_NAME} karakter");
    }
    Ok(())
}

/// Saran nama file yang aman di Windows.
pub fn file_name_for(name: &str) -> String {
    let safe: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{safe}.gstudio")
}

/// Pastikan ekstensi `.gstudio` tanpa menimpa file yang tidak dikonfirmasi pengguna.
fn with_extension(path: &Path) -> Result<PathBuf> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gstudio"))
    {
        return Ok(path.into());
    }
    let mut full = path.as_os_str().to_owned();
    full.push(".gstudio");
    let full = PathBuf::from(full);
    if full.exists() {
        bail!("{} sudah ada. Pilih nama lain.", full.display());
    }
    Ok(full)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

impl Session {
    pub fn create() -> Self {
        Self {
            project: Project::new(""),
            path: None,
            saved: None,
            base: None,
        }
    }

    /// Terapkan master pattern yang dipilih dari pustaka ke project aktif.
    pub fn apply_template(&mut self, template: Template) {
        self.project.size = template.size.clone();
        self.project.pattern = Some(template);
        self.project.updated_at = now();
    }

    pub fn set_size(&mut self, size: &str) {
        if self.project.size == size {
            return;
        }
        self.project.size = size.into();
        self.project.updated_at = now();
    }

    /// Project baru dari master pattern. Pola disalin ke dalam project.
    pub fn from_template(template: Template) -> Self {
        let mut s = Self::create();
        s.project.name = format!("{} {}", template.name, template.size);
        s.project.pattern = Some(template);
        s
    }

    /// Project Studio 3D baru. Belum punya file sampai disimpan.
    pub fn studio(name: &str, data: StudioData) -> Self {
        let mut s = Self::create();
        s.project.name = name.to_owned();
        s.project.studio = Some(data);
        s
    }

    /// Isi cadangan `.bak` saat file utama rusak. Simpan akan meminta lokasi baru,
    /// jadi file yang rusak tidak tertimpa.
    pub fn open_backup(path: &Path) -> Result<Self> {
        let (project, _) = load_with_fingerprint(&path.with_extension("gstudio.bak"))?;
        Ok(Self {
            project,
            path: None,
            saved: None,
            base: None,
        })
    }

    pub fn open(path: &Path) -> Result<Self> {
        let (project, hash) = load_with_fingerprint(path)?;
        Ok(Self {
            saved: Some(project.clone()),
            project,
            path: Some(path.into()),
            base: Some(hash),
        })
    }

    pub fn restore(recovery: &Recovery, pending: &Pending) -> Result<Self> {
        let project = recovery.adopt(pending)?;
        // Simpan hanya diarahkan ke file asal bila isinya belum berubah,
        // atau bila file itu memang sudah tidak ada.
        let origin = pending
            .origin
            .as_ref()
            .filter(|o| match o.path.try_exists() {
                Ok(false) => true,
                Ok(true) => o.sha256.is_some() && file_fingerprint(&o.path).ok() == o.sha256,
                Err(_) => false,
            });
        Ok(Self {
            project,
            path: origin.map(|o| o.path.clone()),
            base: origin.and_then(|o| o.sha256.clone()),
            saved: None,
        })
    }

    /// Isi yang perlu diautosave; `None` bila tidak ada perubahan.
    pub(crate) fn unsaved(&self) -> Option<(Project, Option<Origin>)> {
        self.is_dirty()
            .then(|| (self.project.clone(), self.origin()))
    }

    fn origin(&self) -> Option<Origin> {
        self.path.clone().map(|path| Origin {
            path,
            sha256: self.base.clone(),
        })
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn project_mut(&mut self) -> &mut Project {
        &mut self.project
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.project)
    }

    pub fn rename(&mut self, name: &str) {
        if name == self.project.name {
            return;
        }
        self.project.name = name.into();
        // Kembali ke nama tersimpan berarti tidak ada perubahan.
        self.project.updated_at = match &self.saved {
            Some(s) if s.name == name => s.updated_at,
            _ => now(),
        };
    }

    /// Periksa sebelum menampilkan dialog file.
    pub fn validate(&self) -> Result<()> {
        check_name(&self.project.name)
    }

    /// Simpan ke `target` (Simpan sebagai) atau ke path sekarang (Simpan).
    /// ID project tetap sama. Recovery baru dihapus setelah file berhasil ditulis.
    pub fn save(&mut self, target: Option<&Path>, recovery: &Recovery) -> Result<PathBuf> {
        check_name(&self.project.name)?;
        let path = match (target, &self.path) {
            (Some(t), _) => with_extension(t)?,
            (None, Some(p)) => p.clone(),
            (None, None) => bail!("Pilih lokasi file"),
        };
        if self.project.studio.is_some() && self.is_dirty() {
            self.project.updated_at = now();
        }
        let hash = save(&path, &self.project)?;
        self.base = Some(hash);
        self.path = Some(path.clone());
        self.saved = Some(self.project.clone());
        // Gagal membersihkan recovery tidak membatalkan penyimpanan.
        if let Err(e) = recovery.clear(&self.project.id) {
            log::warn!("{e:#}");
        }
        Ok(path)
    }

    /// Salinan dengan ID dan waktu baru. Project yang terbuka tidak berubah.
    pub fn duplicate(&self, target: &Path) -> Result<(PathBuf, Project)> {
        check_name(&self.project.name)?;
        let path = with_extension(target)?;
        if self.path.as_deref().is_some_and(|p| same_file(p, &path)) {
            bail!("Pilih nama file yang berbeda dari aslinya");
        }
        let copy = self.project.duplicate();
        save(&path, &copy)?;
        Ok((path, copy))
    }

    pub fn autosave(&self, recovery: &Recovery) -> Result<()> {
        if self.is_dirty() {
            recovery.write(&self.project, self.origin().as_ref())?;
        }
        Ok(())
    }

    /// Tutup. Panggil hanya bila sudah tersimpan atau pengguna memilih "Jangan Simpan".
    pub fn discard(self, recovery: &Recovery) -> Result<()> {
        recovery.clear(&self.project.id)
    }

    /// `delete` memindahkan file ke Recycle Bin. Bila gagal, tidak ada yang berubah.
    pub fn delete(
        &self,
        recovery: &Recovery,
        delete: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<PathBuf> {
        let Some(path) = self.path.clone() else {
            bail!("Project belum punya file");
        };
        delete(&path)?;
        if let Err(e) = recovery.clear(&self.project.id) {
            log::warn!("{e:#}");
        }
        Ok(path)
    }
}
