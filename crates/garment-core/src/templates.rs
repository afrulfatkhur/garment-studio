//! Library template pakaian di disk: satu folder per template, versi aset yang tidak pernah
//! diubah, dan penulisan yang tidak meninggalkan hasil setengah jadi.
//! Pemeriksaan peran di sini memisahkan alur admin dan pengguna; ini bukan pengamanan file lokal.
use crate::file::now;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const MANIFEST: &str = "template.json";
const STAGING: &str = ".staging-";
const MAX_MANIFEST: u64 = 1024 * 1024;
const SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Admin,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    ViewPublished,
    ViewAll,
    ManageTemplates,
}

impl Role {
    pub fn can(self, permission: Permission) -> bool {
        self == Role::Admin || permission == Permission::ViewPublished
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    TShirt,
    Jersey,
    Polo,
    Hoodie,
    Jacket,
    Pants,
    Shorts,
    Custom,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Self::TShirt,
        Self::Jersey,
        Self::Polo,
        Self::Hoodie,
        Self::Jacket,
        Self::Pants,
        Self::Shorts,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TShirt => "T-Shirt",
            Self::Jersey => "Jersey",
            Self::Polo => "Polo",
            Self::Hoodie => "Hoodie",
            Self::Jacket => "Jaket",
            Self::Pants => "Celana panjang",
            Self::Shorts => "Celana pendek",
            Self::Custom => "Lainnya",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Draft,
    Published,
    Archived,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Published => "Terbit",
            Self::Archived => "Arsip",
        }
    }
}

/// Jenis aset. Nama file di disk ditentukan aplikasi, bukan diambil dari sumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Asset {
    Model,
    Normal,
    Roughness,
    BaseColor,
    /// Data pola pendamping (Mode B); disimpan apa adanya.
    Pattern,
    Thumbnail,
}

impl Asset {
    fn stem(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Normal => "normal",
            Self::Roughness => "roughness",
            Self::BaseColor => "base-color",
            Self::Pattern => "pattern",
            Self::Thumbnail => "thumbnail",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Model => &["fbx"],
            Self::Normal | Self::Roughness | Self::BaseColor | Self::Thumbnail => {
                &["png", "jpg", "jpeg"]
            }
            Self::Pattern => &["pdf", "dxf", "json", "svg"],
        }
    }
}

/// Isi satu versi: sumber file yang akan disalin, atau bytes yang dibuat aplikasi.
pub enum Source {
    File(PathBuf),
    Bytes(&'static str, Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub number: u32,
    pub created_at: u64,
    pub default_color: [u8; 3],
    pub triangles: u64,
    pub vertices: u64,
    /// Peringatan validasi saat versi ini disimpan.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Nama file relatif terhadap folder versi.
    pub assets: BTreeMap<Asset, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GarmentTemplate {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub category: Category,
    #[serde(default)]
    pub description: String,
    pub status: Status,
    pub created_at: u64,
    pub updated_at: u64,
    pub versions: Vec<Version>,
}

impl GarmentTemplate {
    pub fn latest(&self) -> Option<&Version> {
        self.versions.iter().max_by_key(|v| v.number)
    }

    pub fn version(&self, number: u32) -> Option<&Version> {
        self.versions.iter().find(|v| v.number == number)
    }

    fn validate(&self) -> Result<()> {
        if self.schema > SCHEMA {
            bail!("Template dibuat dengan versi aplikasi yang lebih baru");
        }
        check_id(&self.id)?;
        if self.name.trim().is_empty() || self.name.chars().count() > 120 {
            bail!("Nama template wajib diisi (maksimum 120 karakter)");
        }
        if self.versions.is_empty() {
            bail!("Template tidak punya versi");
        }
        for version in &self.versions {
            if !version.assets.contains_key(&Asset::Model) {
                bail!("Versi {} tidak punya model", version.number);
            }
            for name in version.assets.values() {
                check_file_name(name)?;
            }
        }
        Ok(())
    }
}

/// Data yang diisi admin untuk template baru.
pub struct Draft {
    pub name: String,
    pub category: Category,
    pub description: String,
}

pub struct NewVersion {
    pub default_color: [u8; 3],
    pub triangles: u64,
    pub vertices: u64,
    pub warnings: Vec<String>,
    pub assets: Vec<(Asset, Source)>,
}

fn check_id(id: &str) -> Result<()> {
    if uuid::Uuid::parse_str(id).is_err() {
        bail!("ID template tidak valid");
    }
    Ok(())
}

fn check_file_name(name: &str) -> Result<()> {
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !plain {
        bail!("Path aset tidak aman: {name}");
    }
    Ok(())
}

fn write_manifest(folder: &Path, template: &GarmentTemplate) -> Result<()> {
    template.validate()?;
    let data = serde_json::to_vec_pretty(template)?;
    if data.len() as u64 > MAX_MANIFEST {
        bail!("Metadata template terlalu besar");
    }
    let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
    tmp.write_all(&data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(folder.join(MANIFEST))?;
    Ok(())
}

fn write_assets(folder: &Path, assets: Vec<(Asset, Source)>) -> Result<BTreeMap<Asset, String>> {
    fs::create_dir_all(folder)?;
    let mut names = BTreeMap::new();
    for (asset, source) in assets {
        let extension = match &source {
            Source::File(path) => path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase(),
            Source::Bytes(extension, _) => (*extension).to_owned(),
        };
        if !asset.extensions().contains(&extension.as_str()) {
            bail!(
                "Format {} harus {}",
                asset.stem(),
                asset.extensions().join(" / ")
            );
        }
        let name = format!("{}.{extension}", asset.stem());
        let target = folder.join(&name);
        match source {
            Source::File(path) => {
                fs::copy(&path, &target)
                    .with_context(|| format!("{} tidak bisa disalin", path.display()))?;
            }
            Source::Bytes(_, bytes) => fs::write(&target, bytes)?,
        }
        fs::OpenOptions::new()
            .write(true)
            .open(&target)?
            .sync_all()?;
        names.insert(asset, name);
    }
    Ok(names)
}

pub struct TemplateStore {
    root: PathBuf,
    role: Role,
}

impl TemplateStore {
    /// Buka Library dan buang sisa impor yang terputus.
    /// Panggil hanya dari satu instance aplikasi (dijamin oleh kunci instance).
    pub fn open(root: &Path, role: Role) -> Result<Self> {
        fs::create_dir_all(root).context("Folder Library tidak bisa dibuat")?;
        for entry in fs::read_dir(root)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(STAGING) {
                if let Err(e) = fs::remove_dir_all(entry.path()) {
                    log::warn!("Sisa impor tidak bisa dibersihkan: {e}");
                }
            }
        }
        Ok(Self {
            root: root.to_path_buf(),
            role,
        })
    }

    pub fn role(&self) -> Role {
        self.role
    }

    fn require(&self, permission: Permission) -> Result<()> {
        if !self.role.can(permission) {
            bail!("Tindakan ini hanya untuk admin");
        }
        Ok(())
    }

    fn folder(&self, id: &str) -> Result<PathBuf> {
        check_id(id)?;
        Ok(self.root.join(id))
    }

    fn read(&self, folder: &Path) -> Result<GarmentTemplate> {
        let path = folder.join(MANIFEST);
        if fs::metadata(&path)?.len() > MAX_MANIFEST {
            bail!("Metadata template terlalu besar");
        }
        let template: GarmentTemplate = serde_json::from_slice(&fs::read(path)?)?;
        template.validate()?;
        if folder.file_name().and_then(|n| n.to_str()) != Some(template.id.as_str()) {
            bail!("ID template tidak cocok dengan foldernya");
        }
        Ok(template)
    }

    /// Template yang boleh dilihat peran ini, terbaru dulu, dan daftar folder yang rusak.
    pub fn list(&self) -> Result<(Vec<GarmentTemplate>, Vec<String>)> {
        let mut found = Vec::new();
        let mut broken = Vec::new();
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || name.starts_with('.') {
                continue;
            }
            match self.read(&path) {
                Ok(t) => {
                    if t.status == Status::Published || self.role.can(Permission::ViewAll) {
                        found.push(t);
                    }
                }
                Err(e) => broken.push(format!("{name}: {e:#}")),
            }
        }
        found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.name.cmp(&b.name)));
        Ok((found, broken))
    }

    pub fn get(&self, id: &str) -> Result<GarmentTemplate> {
        let template = self.read(&self.folder(id)?)?;
        if template.status != Status::Published {
            self.require(Permission::ViewAll)?;
        }
        Ok(template)
    }

    /// Lokasi aset suatu versi. Versi lama tetap bisa dibuka setelah template diperbarui.
    pub fn asset(&self, id: &str, version: u32, asset: Asset) -> Result<Option<PathBuf>> {
        let template = self.read(&self.folder(id)?)?;
        let version = template
            .version(version)
            .with_context(|| format!("Versi {version} tidak ada"))?;
        let Some(name) = version.assets.get(&asset) else {
            return Ok(None);
        };
        let path = self
            .folder(id)?
            .join("versions")
            .join(version.number.to_string())
            .join(name);
        if !path.is_file() {
            bail!("Aset template hilang: {name}");
        }
        Ok(Some(path))
    }

    pub fn create(
        &self,
        draft: Draft,
        content: NewVersion,
        status: Status,
    ) -> Result<GarmentTemplate> {
        self.require(Permission::ManageTemplates)?;
        let id = uuid::Uuid::new_v4().to_string();
        let staging = tempfile::Builder::new()
            .prefix(STAGING)
            .tempdir_in(&self.root)?;
        let at = now();
        let assets = write_assets(&staging.path().join("versions/1"), content.assets)?;
        let template = GarmentTemplate {
            schema: SCHEMA,
            id: id.clone(),
            name: draft.name.trim().to_owned(),
            category: draft.category,
            description: draft.description.trim().to_owned(),
            status,
            created_at: at,
            updated_at: at,
            versions: vec![Version {
                number: 1,
                created_at: at,
                default_color: content.default_color,
                triangles: content.triangles,
                vertices: content.vertices,
                warnings: content.warnings,
                assets,
            }],
        };
        write_manifest(staging.path(), &template)?;
        fs::rename(staging.path(), self.root.join(&id)).context("Template tidak bisa disimpan")?;
        Ok(template)
    }

    /// Versi baru; versi sebelumnya tidak disentuh.
    pub fn add_version(&self, id: &str, content: NewVersion) -> Result<GarmentTemplate> {
        self.require(Permission::ManageTemplates)?;
        let folder = self.folder(id)?;
        let mut template = self.read(&folder)?;
        let number = template.latest().map_or(1, |v| v.number + 1);
        let staging = tempfile::Builder::new()
            .prefix(STAGING)
            .tempdir_in(&self.root)?;
        let assets = write_assets(staging.path(), content.assets)?;
        let versions = folder.join("versions");
        fs::create_dir_all(&versions)?;
        let target = versions.join(number.to_string());
        // Folder tanpa catatan di manifest berasal dari penyimpanan yang terputus.
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
        fs::rename(staging.path(), &target)?;
        let at = now();
        template.updated_at = at;
        template.versions.push(Version {
            number,
            created_at: at,
            default_color: content.default_color,
            triangles: content.triangles,
            vertices: content.vertices,
            warnings: content.warnings,
            assets,
        });
        write_manifest(&folder, &template)?;
        Ok(template)
    }

    /// Ubah nama, kategori, deskripsi, atau status. Aset tidak berubah.
    pub fn update(&self, id: &str, edit: impl FnOnce(&mut GarmentTemplate)) -> Result<()> {
        self.require(Permission::ManageTemplates)?;
        let folder = self.folder(id)?;
        let mut template = self.read(&folder)?;
        let (keep_id, keep_versions) = (template.id.clone(), template.versions.clone());
        edit(&mut template);
        template.id = keep_id;
        template.versions = keep_versions;
        template.updated_at = now();
        write_manifest(&folder, &template)
    }

    /// Hapus lewat `remove` (aplikasi memakai Recycle Bin).
    pub fn delete(&self, id: &str, remove: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        self.require(Permission::ManageTemplates)?;
        let folder = self.folder(id)?;
        if !folder.is_dir() {
            bail!("Template tidak ditemukan");
        }
        remove(&folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> Draft {
        Draft {
            name: name.into(),
            category: Category::Jersey,
            description: String::new(),
        }
    }

    fn content(model: &[u8]) -> NewVersion {
        NewVersion {
            default_color: [1, 2, 3],
            triangles: 1,
            vertices: 3,
            warnings: Vec::new(),
            assets: vec![(Asset::Model, Source::Bytes("fbx", model.to_vec()))],
        }
    }

    #[test]
    fn versions_are_kept_and_readable_after_update() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(dir.path(), Role::Admin).unwrap();
        let t = store
            .create(draft("Kaos"), content(b"satu"), Status::Draft)
            .unwrap();
        let t = store.add_version(&t.id, content(b"dua")).unwrap();
        assert_eq!(t.latest().unwrap().number, 2);
        let read = |v| fs::read(store.asset(&t.id, v, Asset::Model).unwrap().unwrap()).unwrap();
        assert_eq!(read(1), b"satu");
        assert_eq!(read(2), b"dua");
        assert_eq!(store.asset(&t.id, 1, Asset::Normal).unwrap(), None);
        assert!(store.asset(&t.id, 3, Asset::Model).is_err());
        store
            .update(&t.id, |t| {
                t.name = "Kaos baru".into();
                t.versions.clear();
            })
            .unwrap();
        let again = store.get(&t.id).unwrap();
        assert_eq!(
            (again.name.as_str(), again.versions.len()),
            ("Kaos baru", 2)
        );
    }

    #[test]
    fn users_see_only_published_and_cannot_change() {
        let dir = tempfile::tempdir().unwrap();
        let admin = TemplateStore::open(dir.path(), Role::Admin).unwrap();
        let draft_one = admin
            .create(draft("Draft"), content(b"a"), Status::Draft)
            .unwrap();
        admin
            .create(draft("Terbit"), content(b"b"), Status::Published)
            .unwrap();
        let user = TemplateStore::open(dir.path(), Role::User).unwrap();
        let (list, broken) = user.list().unwrap();
        assert!(broken.is_empty());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Terbit");
        assert!(user.get(&draft_one.id).is_err());
        assert!(user
            .create(draft("x"), content(b"c"), Status::Draft)
            .is_err());
        assert!(user.update(&draft_one.id, |_| {}).is_err());
        assert!(user.add_version(&draft_one.id, content(b"c")).is_err());
        assert!(user.delete(&draft_one.id, |_| Ok(())).is_err());
    }

    #[test]
    fn failed_or_interrupted_import_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(dir.path(), Role::Admin).unwrap();
        let mut bad = content(b"a");
        bad.assets.push((
            Asset::Normal,
            Source::File(dir.path().join("tidak-ada.png")),
        ));
        assert!(store.create(draft("Gagal"), bad, Status::Draft).is_err());
        assert_eq!(store.list().unwrap().0.len(), 0);
        fs::create_dir_all(dir.path().join(".staging-putus/versions/1")).unwrap();
        TemplateStore::open(dir.path(), Role::Admin).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn rejects_unsafe_paths_and_reports_broken_templates() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(dir.path(), Role::Admin).unwrap();
        let t = store
            .create(draft("Kaos"), content(b"a"), Status::Draft)
            .unwrap();
        let manifest = dir.path().join(&t.id).join(MANIFEST);
        let text = fs::read_to_string(&manifest)
            .unwrap()
            .replace("model.fbx", "../../rahasia");
        fs::write(&manifest, text).unwrap();
        let (list, broken) = store.list().unwrap();
        assert!(list.is_empty());
        assert_eq!(broken.len(), 1);
        assert!(store.get("../x").is_err());
    }
}
