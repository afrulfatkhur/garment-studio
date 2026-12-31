//! Library template pakaian di disk: satu folder per template, versi aset yang tidak pernah
//! diubah, dan penulisan yang tidak meninggalkan hasil setengah jadi.
//! Pemeriksaan peran di sini memisahkan alur admin dan pengguna; ini bukan pengamanan file lokal.
use crate::file::now;
use crate::studio::Material;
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
/// Skema tertinggi yang dipahami. Template biasa tetap ditulis sebagai skema 1.
const SCHEMA: u32 = 2;
/// ID pose bawaan, yaitu model utama versi itu.
pub const DEFAULT_POSE: &str = "default";
/// Preset pose lengan selain bawaan: (ID, label).
pub const POSE_PRESETS: [(&str, &str); 4] = [
    ("down", "Down"),
    ("half-down", "Half Down"),
    ("slight-outward", "Slight Outward"),
    ("side", "Side"),
];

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
            Self::Model => &["fbx", "glb"],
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
    /// Pose selain bawaan. Kosong pada template lama.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub poses: Vec<Pose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_pose_name: Option<String>,
    /// Pengaturan peta kain untuk project baru. Kosong berarti bawaan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Material>,
    /// Set UV model yang dipakai desain; 0 adalah set pertama.
    #[serde(default, skip_serializing_if = "is_first")]
    pub uv_set: u32,
}

fn is_first(set: &u32) -> bool {
    *set == 0
}

impl Version {
    /// Versi ini tidak bisa dibaca aplikasi yang hanya mengenal FBX dan set UV pertama.
    fn needs_new_schema(&self) -> bool {
        let glb = |name: &String| name.ends_with(".glb");
        self.uv_set != 0
            || self.assets.get(&Asset::Model).is_some_and(glb)
            || self.poses.iter().any(|p| {
                let PoseSource::Variant { model, .. } = &p.source;
                glb(model)
            })
    }
    pub fn pose(&self, id: &str) -> Option<&Pose> {
        self.poses.iter().find(|p| p.id == id)
    }

    pub fn default_pose_label(&self) -> &str {
        self.default_pose_name.as_deref().unwrap_or("Default")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub source: PoseSource,
    /// Peringatan pemeriksaan UV saat pose diterbitkan.
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Cara pose dibuat. Pose dari rig belum didukung.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum PoseSource {
    /// Model FBX atau GLB tersendiri dengan layout UV yang sama. `scale` dan `offset` menempatkannya
    /// di ruang model bawaan.
    Variant {
        model: String,
        #[serde(default)]
        thumbnail: Option<String>,
        scale: f32,
        offset: [f32; 3],
    },
}

pub enum PoseModel {
    /// File model baru.
    New(PathBuf),
    /// Pakai file pose ber-ID sama dari versi sebelumnya.
    Keep,
}

/// Pose yang akan diterbitkan.
pub struct PoseInput {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub model: PoseModel,
    pub thumbnail: Option<Source>,
    pub scale: f32,
    pub offset: [f32; 3],
    pub warnings: Vec<String>,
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
            let mut seen = Vec::new();
            for pose in &version.poses {
                check_pose(&pose.id, &pose.name)?;
                if seen.contains(&&pose.id) {
                    bail!("ID pose ganda: {}", pose.id);
                }
                seen.push(&pose.id);
                let PoseSource::Variant {
                    model,
                    thumbnail,
                    scale,
                    offset,
                } = &pose.source;
                check_file_name(model)?;
                if let Some(name) = thumbnail {
                    check_file_name(name)?;
                }
                if !(scale.is_finite() && *scale > 0.0 && offset.iter().all(|v| v.is_finite())) {
                    bail!("Penempatan pose {} tidak valid", pose.name);
                }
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
    pub material: Material,
    pub uv_set: u32,
}

fn kept(material: Material) -> Result<Option<Material>> {
    if !material.is_valid() {
        bail!("Pengaturan peta kain tidak valid");
    }
    Ok((material != Material::default()).then_some(material))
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

fn check_pose(id: &str, name: &str) -> Result<()> {
    check_file_name(id)?;
    if id == DEFAULT_POSE || id.len() > 40 {
        bail!("ID pose tidak valid: {id}");
    }
    if name.trim().is_empty() || name.chars().count() > 40 {
        bail!("Nama pose wajib diisi (maksimum 40 karakter)");
    }
    Ok(())
}

/// Salin satu file ke folder versi dengan nama yang ditentukan aplikasi.
fn put(folder: &Path, stem: &str, source: Source, allowed: &[&str]) -> Result<String> {
    let extension = match &source {
        Source::File(path) => path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase(),
        Source::Bytes(extension, _) => (*extension).to_owned(),
    };
    if !allowed.contains(&extension.as_str()) {
        bail!("Format {stem} harus {}", allowed.join(" / "));
    }
    let name = format!("{stem}.{extension}");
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
    Ok(name)
}

fn write_manifest(folder: &Path, template: &mut GarmentTemplate) -> Result<()> {
    let newer = template.versions.iter().any(Version::needs_new_schema);
    template.schema = if newer { SCHEMA } else { 1 };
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
        let name = put(folder, asset.stem(), source, asset.extensions())?;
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

    pub fn set_role(&mut self, role: Role) {
        self.role = role;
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
        let mut template = GarmentTemplate {
            schema: 1,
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
                poses: Vec::new(),
                default_pose_name: None,
                material: kept(content.material)?,
                uv_set: content.uv_set,
            }],
        };
        write_manifest(staging.path(), &mut template)?;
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
            poses: Vec::new(),
            default_pose_name: None,
            material: kept(content.material)?,
            uv_set: content.uv_set,
        });
        write_manifest(&folder, &mut template)?;
        Ok(template)
    }

    /// File model sebuah pose selain bawaan.
    pub fn pose_model(&self, id: &str, version: u32, pose: &str) -> Result<PathBuf> {
        let template = self.read(&self.folder(id)?)?;
        let found = template
            .version(version)
            .with_context(|| format!("Versi {version} tidak ada"))?
            .pose(pose)
            .with_context(|| format!("Pose {pose} tidak ada di versi {version}"))?;
        let PoseSource::Variant { model, .. } = &found.source;
        let path = self
            .folder(id)?
            .join("versions")
            .join(version.to_string())
            .join(model);
        if !path.is_file() {
            bail!("File pose hilang: {model}");
        }
        Ok(path)
    }

    /// Versi baru dengan model dan aset yang sama seperti `from`, berikut daftar pose ini.
    /// Versi lama tidak disentuh, sehingga project yang memakainya tidak berubah.
    pub fn publish_poses(
        &self,
        id: &str,
        from: u32,
        default_name: &str,
        poses: Vec<PoseInput>,
    ) -> Result<GarmentTemplate> {
        self.require(Permission::ManageTemplates)?;
        let folder = self.folder(id)?;
        let mut template = self.read(&folder)?;
        let base = template
            .version(from)
            .with_context(|| format!("Versi {from} tidak ada"))?
            .clone();
        let number = template.latest().map_or(1, |v| v.number + 1);
        let source = folder.join("versions").join(from.to_string());
        let staging = tempfile::Builder::new()
            .prefix(STAGING)
            .tempdir_in(&self.root)?;
        let copy = |name: &str| -> Result<()> {
            fs::copy(source.join(name), staging.path().join(name))
                .with_context(|| format!("{name} tidak bisa disalin"))?;
            Ok(())
        };
        for name in base.assets.values() {
            copy(name)?;
        }
        let mut done = Vec::new();
        for pose in poses {
            check_pose(&pose.id, &pose.name)?;
            let old = base.pose(&pose.id).map(|p| &p.source);
            let (model, old_thumbnail) = match (pose.model, old) {
                (PoseModel::New(path), _) => (
                    put(
                        staging.path(),
                        &format!("pose-{}", pose.id),
                        Source::File(path),
                        Asset::Model.extensions(),
                    )?,
                    None,
                ),
                (
                    PoseModel::Keep,
                    Some(PoseSource::Variant {
                        model, thumbnail, ..
                    }),
                ) => {
                    copy(model)?;
                    (model.clone(), thumbnail.clone())
                }
                (PoseModel::Keep, None) => bail!("Pose {} belum punya file model", pose.name),
            };
            let thumbnail = match pose.thumbnail {
                Some(image) => Some(put(
                    staging.path(),
                    &format!("thumb-{}", pose.id),
                    image,
                    Asset::Thumbnail.extensions(),
                )?),
                None => match old_thumbnail {
                    Some(name) => {
                        copy(&name)?;
                        Some(name)
                    }
                    None => None,
                },
            };
            done.push(Pose {
                id: pose.id,
                name: pose.name.trim().to_owned(),
                enabled: pose.enabled,
                source: PoseSource::Variant {
                    model,
                    thumbnail,
                    scale: pose.scale,
                    offset: pose.offset,
                },
                warnings: pose.warnings,
            });
        }
        let target = folder.join("versions").join(number.to_string());
        if target.exists() {
            fs::remove_dir_all(&target)?;
        }
        fs::rename(staging.path(), &target)?;
        let at = now();
        let name = default_name.trim();
        template.updated_at = at;
        template.versions.push(Version {
            number,
            created_at: at,
            poses: done,
            default_pose_name: (!name.is_empty() && name != "Default").then(|| name.to_owned()),
            ..base
        });
        write_manifest(&folder, &mut template)?;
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
        write_manifest(&folder, &mut template)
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
            material: Default::default(),
            uv_set: 0,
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

    fn pose(id: &str, model: PoseModel) -> PoseInput {
        PoseInput {
            id: id.into(),
            name: "Down".into(),
            enabled: true,
            model,
            thumbnail: None,
            scale: 1.0,
            offset: [0.0; 3],
            warnings: Vec::new(),
        }
    }

    #[test]
    fn publishing_poses_makes_a_new_version_and_keeps_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(&dir.path().join("lib"), Role::Admin).unwrap();
        let fbx = dir.path().join("down.fbx");
        fs::write(&fbx, b"pose turun").unwrap();
        let t = store
            .create(draft("Kaos"), content(b"dasar"), Status::Published)
            .unwrap();
        let t = store
            .publish_poses(&t.id, 1, "Default", vec![pose("down", PoseModel::New(fbx))])
            .unwrap();
        assert!(t.version(1).unwrap().poses.is_empty());
        let read = |p: PathBuf| fs::read(p).unwrap();
        assert_eq!(
            read(store.pose_model(&t.id, 2, "down").unwrap()),
            b"pose turun"
        );
        assert_eq!(
            read(store.asset(&t.id, 2, Asset::Model).unwrap().unwrap()),
            b"dasar"
        );
        assert!(store.pose_model(&t.id, 1, "down").is_err());
        // Menyimpan ulang tanpa file baru menyalin file versi sebelumnya.
        let t = store
            .publish_poses(&t.id, 2, "Pose CLO", vec![pose("down", PoseModel::Keep)])
            .unwrap();
        assert_eq!(
            read(store.pose_model(&t.id, 3, "down").unwrap()),
            b"pose turun"
        );
        assert_eq!(t.version(3).unwrap().default_pose_label(), "Pose CLO");
        for bad in ["default", "../x", ""] {
            assert!(store
                .publish_poses(&t.id, 3, "", vec![pose(bad, PoseModel::Keep)])
                .is_err());
        }
        assert!(store
            .publish_poses(&t.id, 3, "", vec![pose("side", PoseModel::Keep)])
            .is_err());
        assert_eq!(store.get(&t.id).unwrap().versions.len(), 3);
        let user = TemplateStore::open(&dir.path().join("lib"), Role::User).unwrap();
        assert!(user.publish_poses(&t.id, 3, "", Vec::new()).is_err());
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

    fn manifest(store: &TemplateStore, id: &str) -> String {
        fs::read_to_string(store.folder(id).unwrap().join(MANIFEST)).unwrap()
    }

    #[test]
    fn only_glb_or_other_uv_sets_need_the_new_schema() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(&dir.path().join("lib"), Role::Admin).unwrap();
        let t = store
            .create(draft("Kaos"), content(b"dasar"), Status::Published)
            .unwrap();
        assert_eq!(t.schema, 1);
        assert!(!manifest(&store, &t.id).contains("uv_set"));
        let glb = dir.path().join("down.glb");
        fs::write(&glb, b"pose turun").unwrap();
        let t = store
            .publish_poses(&t.id, 1, "Default", vec![pose("down", PoseModel::New(glb))])
            .unwrap();
        assert_eq!(t.schema, 2);
        assert!(store
            .pose_model(&t.id, 2, "down")
            .unwrap()
            .ends_with("pose-down.glb"));

        let mut second = content(b"glb");
        second.assets = vec![(Asset::Model, Source::Bytes("glb", b"glb".to_vec()))];
        let t = store
            .create(draft("GLB"), second, Status::Published)
            .unwrap();
        assert_eq!(store.get(&t.id).unwrap().schema, 2);

        let mut third = content(b"uv");
        third.uv_set = 1;
        let t = store.create(draft("UV"), third, Status::Published).unwrap();
        let again = store.get(&t.id).unwrap();
        assert_eq!((again.schema, again.latest().unwrap().uv_set), (2, 1));
    }

    #[test]
    fn manifests_from_the_future_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::open(dir.path(), Role::Admin).unwrap();
        let t = store
            .create(draft("Kaos"), content(b"x"), Status::Published)
            .unwrap();
        let path = store.folder(&t.id).unwrap().join(MANIFEST);
        let text = manifest(&store, &t.id).replace("\"schema\": 1", "\"schema\": 3");
        fs::write(path, text).unwrap();
        assert!(store.get(&t.id).is_err());
    }
}
