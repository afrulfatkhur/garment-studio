//! Library template 3D, wizard impor model (admin), dan ruang kerja Studio 3D.
use crate::{
    icons::Icon,
    model::{self, Catalog, Maps, ModelView},
    poses::{self, PoseManager},
    stickers, theme, uvexport,
    view3d::{self, View3d},
    viewer, widgets,
};
use eframe::egui::{self, Color32, RichText};
use garment_core::{
    fabrics::Fabrics,
    studio::{
        Artwork, FabricLayer, Material, PoseKind, PoseRef, Sticker, StudioData, MAP_SCALE,
        MAX_ARTWORK, MAX_ARTWORK_SIDE, MAX_NORMAL_STRENGTH, MAX_STICKERS,
    },
    templates::{
        Asset, Category, Draft, GarmentTemplate, NewVersion, Permission, PoseSource, Role, Source,
        Status, TemplateStore, Version,
    },
};
use garment_mesh::inspect::Level;
use garment_mesh::{camera::View, import, inspect, stitch, variant::Fit};
use rfd::FileDialog;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

const THUMBNAIL_SIDE: usize = 384;
const DEFAULT_COLOR: [u8; 3] = [235, 235, 235];

const STEPS: [&str; 7] = [
    "1 · Model 3D",
    "2 · Aset pendukung",
    "3 · Periksa mesh & UV",
    "4 · Data pola",
    "5 · Material",
    "6 · Pratinjau 3D",
    "7 · Simpan / terbitkan",
];

/// Permintaan perpindahan tab ke aplikasi.
#[derive(Clone, Copy, PartialEq)]
pub enum Go {
    Library,
    Wizard,
    Studio,
}

struct Wizard {
    step: usize,
    /// `Some(id)` berarti menambah versi pada template yang sudah ada.
    update: Option<String>,
    name: String,
    category: Category,
    description: String,
    model_file: Option<PathBuf>,
    normal: Option<PathBuf>,
    base_color: Option<PathBuf>,
    pattern: Option<PathBuf>,
    thumbnail: Option<PathBuf>,
    color: [u8; 3],
    material: Material,
    /// Set UV yang dipakai desain.
    uv_set: u32,
    /// Admin sudah membaca peringatan validasi.
    accepted: bool,
    view: View3d,
    model: ModelView,
    error: Option<String>,
}

impl Wizard {
    fn new(update: Option<&GarmentTemplate>) -> Self {
        Self {
            step: 0,
            update: update.map(|t| t.id.clone()),
            name: update.map_or_else(String::new, |t| t.name.clone()),
            category: update.map_or(Category::Jersey, |t| t.category),
            description: update.map_or_else(String::new, |t| t.description.clone()),
            model_file: None,
            normal: None,
            base_color: None,
            pattern: None,
            thumbnail: None,
            color: update
                .and_then(GarmentTemplate::latest)
                .map_or(DEFAULT_COLOR, |v| v.default_color),
            material: update
                .and_then(GarmentTemplate::latest)
                .and_then(|v| v.material.clone())
                .unwrap_or_default(),
            uv_set: update
                .and_then(GarmentTemplate::latest)
                .map_or(0, |v| v.uv_set),
            accepted: false,
            view: View3d::default(),
            model: ModelView::default(),
            error: None,
        }
    }

    fn load(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.model_file.clone() {
            self.accepted = false;
            self.model
                .load(ctx, path, self.maps(), None, Fit::default());
            self.model.set_color(self.color);
        }
    }

    fn maps(&self) -> Maps {
        Maps {
            normal: self.normal.clone(),
            uv_set: self.uv_set,
        }
    }

    /// Peta diganti: model dan kamera tetap di tempat.
    fn reload_maps(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.model_file.clone() {
            let maps = self.maps();
            self.model.swap(ctx, path, maps, None, Fit::default());
        }
    }

    /// Alasan belum bisa lanjut dari langkah ini.
    fn blocked(&self, step: usize) -> Option<&'static str> {
        match step {
            0 if self.name.trim().is_empty() => Some("Isi nama template"),
            0 if self.model_file.is_none() => Some("Pilih file model"),
            0 | 1 if self.model.loading() => Some("Model masih dimuat"),
            0 | 1 if self.model.model().is_none() => Some("Model belum berhasil dibaca"),
            2 if !self.accepted && self.model.report().is_some_and(|r| !r.warnings.is_empty()) => {
                Some("Centang bahwa peringatan sudah diperiksa")
            }
            _ => None,
        }
    }

    fn content(&self) -> Option<NewVersion> {
        let model = self.model.model()?;
        let report = self.model.report()?;
        let mut assets = vec![(Asset::Model, Source::File(self.model_file.clone()?))];
        for (asset, path) in [
            (Asset::Normal, &self.normal),
            (Asset::BaseColor, &self.base_color),
            (Asset::Pattern, &self.pattern),
        ] {
            if let Some(path) = path {
                assets.push((asset, Source::File(path.clone())));
            }
        }
        // Peta normal tertanam yang lolos pemeriksaan disimpan sebagai aset template, agar
        // berlaku untuk semua pose seperti peta yang dipilih terpisah.
        if self.normal.is_none() && self.model.has_normal() {
            if let Some(texture) = model.embedded_normal(self.uv_set as usize) {
                let extension = if texture.mime == "image/jpeg" {
                    "jpg"
                } else {
                    "png"
                };
                assets.push((
                    Asset::Normal,
                    Source::Bytes(extension, texture.bytes.clone()),
                ));
            }
        }
        assets.push((
            Asset::Thumbnail,
            match &self.thumbnail {
                Some(path) => Source::File(path.clone()),
                None => Source::Bytes("png", render_thumbnail(model, self.color)?),
            },
        ));
        Some(NewVersion {
            material: self.material.clone(),
            uv_set: self.uv_set,
            default_color: self.color,
            triangles: report.triangles as u64,
            vertices: report.vertices as u64,
            warnings: report.warnings.clone(),
            assets,
        })
    }
}

fn render_thumbnail(model: &garment_mesh::fbx::Model, color: [u8; 3]) -> Option<Vec<u8>> {
    let pixels = inspect::thumbnail(model, THUMBNAIL_SIDE, color);
    let side = THUMBNAIL_SIDE as u32;
    let image = image::RgbaImage::from_raw(side, side, pixels)?;
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Project yang modelnya sedang ada di memori.
struct Attached {
    project: String,
    template: (String, u32),
    /// Alasan template tidak bisa dimuat.
    missing: Option<String>,
    /// Keterangan tentang rujukan template, mis. ada versi lebih baru.
    note: Option<String>,
    /// Pose yang sedang dimuat (`None` = bawaan).
    pose: Option<String>,
    /// Pose project tidak bisa dimuat; yang tampil pose bawaan.
    pose_warning: Option<String>,
    /// Pose yang bisa dipilih pada versi ini, termasuk bawaan.
    options: Vec<PoseOption>,
    /// Versi terbaru yang menambah pose, bila project memakai versi lebih lama.
    upgrade: Option<u32>,
}

struct PoseOption {
    pose: Option<PoseRef>,
    label: String,
    thumbnail: Option<PathBuf>,
}

/// File yang dibutuhkan untuk menampilkan sebuah project.
pub struct ModelSource {
    pub model: PathBuf,
    pub maps: Maps,
    pub cache: PathBuf,
    pub fit: Fit,
}

fn pose_options(store: &TemplateStore, id: &str, version: &Version) -> Vec<PoseOption> {
    let mut options = vec![PoseOption {
        pose: None,
        label: version.default_pose_label().to_owned(),
        thumbnail: store
            .asset(id, version.number, Asset::Thumbnail)
            .ok()
            .flatten(),
    }];
    for pose in version.poses.iter().filter(|p| p.enabled) {
        let PoseSource::Variant { thumbnail, .. } = &pose.source;
        let thumbnail = thumbnail.as_ref().and_then(|name| {
            let model = store.pose_model(id, version.number, &pose.id).ok()?;
            Some(model.with_file_name(name))
        });
        options.push(PoseOption {
            pose: Some(PoseRef {
                id: pose.id.clone(),
                name: pose.name.clone(),
                kind: PoseKind::Variant,
            }),
            label: pose.name.clone(),
            thumbnail,
        });
    }
    options
}

/// Isian admin pada dok detail Library.
struct Edit {
    id: String,
    name: String,
    category: Category,
    description: String,
}

pub struct Studio {
    store: Result<TemplateStore, String>,
    entries: Vec<GarmentTemplate>,
    broken: Vec<String>,
    stale: bool,
    query: String,
    category: Option<Category>,
    selected: Option<String>,
    edit: Option<Edit>,
    confirm_delete: Option<String>,
    thumbnails: HashMap<PathBuf, Option<egui::TextureHandle>>,
    wizard: Option<Wizard>,
    poses: Option<PoseManager>,
    attached: Option<Attached>,
    /// Project baru yang diminta dari Library; diambil oleh aplikasi.
    request: Option<StudioData>,
    cache: PathBuf,
    view: View3d,
    model: ModelView,
    fabrics: Fabrics,
    catalog: Catalog,
    /// Stiker yang disalin (Ctrl+C).
    copied: Option<Sticker>,
    sticker_editor: stickers::Editor,
    /// Tampilan Studio: 2D (UV), keduanya, atau 3D.
    mode: view3d::Mode,
    message: Option<String>,
    /// Disimpan dari `sync` untuk render gambar kecil saat menyimpan.
    ctx: Option<egui::Context>,
    swatches: Swatches,
}

/// Gambar kecil tiap kain untuk pratinjau; `None` bila gambarnya tidak terbaca.
type Swatches = HashMap<String, Option<egui::TextureHandle>>;

/// Muat satu gambar kain per bingkai agar panel tidak tersendat.
fn load_swatch(ctx: &egui::Context, catalog: &Catalog, swatches: &mut Swatches) {
    let next = catalog
        .iter()
        .find(|(id, f)| !f.fabric.archived && !swatches.contains_key(*id));
    let Some((id, files)) = next else { return };
    let texture = files.normal.as_ref().and_then(|path| {
        let image = image::open(path).ok()?.thumbnail(96, 96).to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        Some(ctx.load_texture(format!("kain-{id}"), pixels, Default::default()))
    });
    swatches.insert(id.clone(), texture);
    ctx.request_repaint();
}

impl Studio {
    pub fn new(data: &Path, role: Role) -> Self {
        let store = TemplateStore::open(&data.join("Library"), role).map_err(|e| format!("{e:#}"));
        let fabrics = Fabrics::new(&data.join("Fabrics"), role);
        if let Err(e) = fabrics.install_builtin() {
            log::warn!("{e:#}");
        }
        let catalog = model::catalog(&fabrics).unwrap_or_else(|e| {
            log::warn!("{e:#}");
            Catalog::default()
        });
        Self {
            fabrics,
            catalog,
            copied: None,
            sticker_editor: Default::default(),
            store,
            entries: Vec::new(),
            broken: Vec::new(),
            stale: true,
            query: String::new(),
            category: None,
            selected: None,
            edit: None,
            confirm_delete: None,
            thumbnails: HashMap::new(),
            wizard: None,
            poses: None,
            attached: None,
            request: None,
            cache: data.join("Cache").join("mesh"),
            view: View3d::default(),
            model: ModelView::default(),
            mode: view3d::Mode::Model,
            message: None,
            ctx: None,
            swatches: Swatches::new(),
        }
    }

    /// Ganti mode tanpa membuang model dan project yang sedang terbuka.
    pub fn set_role(&mut self, role: Role) {
        if let Ok(store) = &mut self.store {
            store.set_role(role);
        }
        self.fabrics.set_role(role);
        self.edit = None;
        self.confirm_delete = None;
        self.selected = None;
        self.stale = true;
        if !role.can(Permission::ManageTemplates) {
            self.wizard = None;
            self.poses = None;
        }
    }

    /// Jumlah template di Library dan kain yang masih aktif.
    pub fn totals(&mut self) -> (usize, usize) {
        self.refresh();
        let fabrics = self.fabrics().all().map_or(0, |all| {
            all.iter().filter(|fabric| !fabric.archived).count()
        });
        (self.entries.len(), fabrics)
    }

    pub fn fabrics(&self) -> &Fabrics {
        &self.fabrics
    }

    pub fn catalog(&self) -> Catalog {
        self.catalog.clone()
    }

    /// Dipanggil setelah library kain berubah.
    pub fn reload_fabrics(&mut self) {
        match model::catalog(&self.fabrics) {
            Ok(catalog) => {
                self.catalog = catalog;
                self.swatches.clear();
            }
            Err(e) => self.message = Some(format!("{e:#}")),
        }
    }

    pub fn admin(&self) -> bool {
        self.store
            .as_ref()
            .is_ok_and(|s| s.role().can(Permission::ManageTemplates))
    }

    pub fn take_message(&mut self) -> Option<String> {
        self.message.take()
    }

    /// Layar admin (impor model atau kelola pose) sedang terbuka.
    pub fn wizard_open(&self) -> bool {
        self.wizard.is_some() || self.poses.is_some()
    }

    pub fn wizard_title(&self) -> &'static str {
        if self.poses.is_some() {
            "Kelola Pose"
        } else {
            "Impor model"
        }
    }

    pub fn start_import(&mut self) {
        if self.admin() && !self.wizard_open() {
            self.wizard = Some(Wizard::new(None));
        }
    }

    /// Isi warna dasar dari palet, pada ruang kerja yang sedang tampil.
    pub fn fill(&mut self, data: Option<&mut StudioData>, at: Go, color: [u8; 3]) {
        match (at, &mut self.wizard) {
            (Go::Wizard, Some(wizard)) => {
                wizard.color = color;
                wizard.model.set_color(color);
            }
            (Go::Studio, _) => {
                if let Some(data) = data {
                    data.color = color;
                }
            }
            _ => {}
        }
    }

    pub fn can_fill(&self, at: Go) -> bool {
        match at {
            Go::Wizard => self
                .wizard
                .as_ref()
                .is_some_and(|w| w.model.model().is_some()),
            Go::Studio => self.attached.is_some() && self.model.model().is_some(),
            Go::Library => false,
        }
    }

    pub fn status(&self, at: Go) -> String {
        match at {
            Go::Library => format!("{} template", self.entries.len()),
            Go::Wizard => match (&self.poses, &self.wizard) {
                (Some(p), _) => format!("Pose · {}", p.name()),
                (None, Some(w)) => STEPS[w.step].to_owned(),
                _ => String::new(),
            },
            Go::Studio => match (self.model.report(), self.model.load_time()) {
                (Some(r), Some((millis, cached))) => format!(
                    "{} segitiga · {} titik · dimuat {:.1} dtk{}",
                    r.triangles,
                    r.vertices,
                    millis as f64 / 1000.0,
                    if cached { " (cache)" } else { "" }
                ),
                _ => "Siap".into(),
            },
        }
    }

    fn refresh(&mut self) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        self.thumbnails.clear();
        let Ok(store) = &self.store else { return };
        match store.list() {
            Ok((entries, broken)) => {
                self.entries = entries;
                self.broken = broken;
            }
            Err(e) => self.message = Some(format!("Library tidak bisa dibaca: {e:#}")),
        }
    }

    fn thumbnail(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        let entry = self.entries.iter().find(|t| t.id == id)?;
        let version = entry.latest()?.number;
        let store = self.store.as_ref().ok()?;
        let path = store.asset(id, version, Asset::Thumbnail).ok()??;
        self.thumbnails
            .entry(path.clone())
            .or_insert_with(|| {
                let image = image::open(&path).ok()?.thumbnail(512, 512).to_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                Some(ctx.load_texture(path.to_string_lossy(), pixels, Default::default()))
            })
            .clone()
    }

    /// Siapkan project baru dari versi terbaru template.
    fn new_project(&mut self, id: &str) -> anyhow::Result<()> {
        let Ok(store) = &self.store else {
            anyhow::bail!("Library tidak tersedia");
        };
        let template = store.get(id)?;
        let version = template
            .latest()
            .ok_or_else(|| anyhow::anyhow!("Template tidak punya versi"))?;
        let mut data = StudioData::new(
            &template.id,
            version.number,
            &template.name,
            template.category,
            version.default_color,
        );
        data.material = version.material.clone().unwrap_or_default();
        data.material.fabric = self.fabrics.default_layer();
        self.request = Some(data);
        Ok(())
    }

    pub fn take_request(&mut self) -> Option<StudioData> {
        self.request.take()
    }

    /// Lepaskan model dan teksturnya dari memori.
    pub fn detach(&mut self) {
        self.attached = None;
        self.model.clear();
    }

    /// Samakan tampilan dengan data project; muat model bila project atau templatenya lain.
    pub fn sync(&mut self, ctx: &egui::Context, project: &str, data: &StudioData) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        let template = (data.template_id.clone(), data.template_version);
        let current = self
            .attached
            .as_ref()
            .is_some_and(|a| a.project == project && a.template == template);
        let pose = data.pose.as_ref().map(|p| p.id.as_str());
        if !current {
            self.attach(ctx, project, data);
        } else if self
            .attached
            .as_ref()
            .is_some_and(|a| a.missing.is_none() && a.pose.as_deref() != pose)
        {
            self.switch_pose(ctx, data);
        }
        self.model.set_color(data.color);
        self.model.set_catalog(self.catalog.clone());
        self.model.set_material(data.material.clone());
        self.model.set_artwork(data.artwork.as_ref());
        self.model.set_stickers(&data.stickers);
    }

    fn cache_file(&self, id: &str, version: u32, pose: Option<&str>) -> PathBuf {
        let pose = pose.map_or_else(String::new, |p| format!("-{p}"));
        self.cache.join(format!("{id}-v{version}{pose}.mesh"))
    }

    fn pose_source(&self, data: &StudioData, pose: Option<&str>) -> anyhow::Result<ModelSource> {
        let Ok(store) = &self.store else {
            anyhow::bail!("Library tidak tersedia");
        };
        let (id, version) = (data.template_id.as_str(), data.template_version);
        let maps = Maps {
            normal: store.asset(id, version, Asset::Normal)?,
            uv_set: store.get(id)?.version(version).map_or(0, |v| v.uv_set),
        };
        let cache = self.cache_file(id, version, pose);
        let (model, fit) = match pose {
            None => {
                let model = store
                    .asset(id, version, Asset::Model)?
                    .ok_or_else(|| anyhow::anyhow!("Versi tidak punya model"))?;
                (model, Fit::default())
            }
            Some(pose) => {
                let model = store.pose_model(id, version, pose)?;
                let template = store.get(id)?;
                let found = template.version(version).and_then(|v| v.pose(pose));
                let PoseSource::Variant { scale, offset, .. } = found
                    .ok_or_else(|| anyhow::anyhow!("Pose tidak ada"))?
                    .source;
                (model, Fit { scale, offset })
            }
        };
        Ok(ModelSource {
            model,
            maps,
            cache,
            fit,
        })
    }

    /// Sumber model project, atau peringatan dan pose bawaan bila posenya tidak tersedia.
    fn attach_source(&self, data: &StudioData) -> anyhow::Result<(ModelSource, Option<String>)> {
        let Some(pose) = &data.pose else {
            return Ok((self.pose_source(data, None)?, None));
        };
        match self.pose_source(data, Some(&pose.id)) {
            Ok(source) => Ok((source, None)),
            Err(e) => {
                let warning = format!(
                    "Pose “{}” tidak tersedia: {e:#}. Yang tampil pose bawaan; pilihan pose \
                     di project tidak diubah.",
                    pose.name
                );
                Ok((self.pose_source(data, None)?, Some(warning)))
            }
        }
    }

    fn switch_pose(&mut self, ctx: &egui::Context, data: &StudioData) {
        let found = self.attach_source(data);
        let Some(attached) = &mut self.attached else {
            return;
        };
        attached.pose = data.pose.as_ref().map(|p| p.id.clone());
        match found {
            Ok((source, warning)) => {
                attached.pose_warning = warning;
                self.model.swap(
                    ctx,
                    source.model,
                    source.maps,
                    Some(source.cache),
                    source.fit,
                );
            }
            Err(e) => attached.pose_warning = Some(format!("Pose tidak bisa dimuat: {e:#}")),
        }
    }

    fn attach(&mut self, ctx: &egui::Context, project: &str, data: &StudioData) {
        let (id, version) = (data.template_id.as_str(), data.template_version);
        let pose = data.pose.as_ref().map(|p| p.id.clone());
        let found = self.attach_source(data);
        // Hanya keterangan; template project tidak pernah diganti otomatis.
        let note = self
            .store
            .as_ref()
            .ok()
            .and_then(|s| s.get(id).ok())
            .and_then(|t| {
                let latest = t.latest()?.number;
                if t.status == Status::Archived {
                    Some("Template sudah diarsipkan; project tetap bisa dibuka.".to_owned())
                } else if latest > version {
                    Some(format!(
                        "Library punya versi {latest}. Project tetap memakai versi {version}."
                    ))
                } else {
                    None
                }
            });
        // Tab lain dengan template dan pose yang sama memakai model yang sudah ada di memori.
        let loaded = self.attached.as_ref().is_some_and(|a| {
            a.missing.is_none() && a.template.0 == id && a.template.1 == version && a.pose == pose
        }) && !(self.model.empty() && !self.model.loading());
        let mut pose_warning = None;
        let missing = match found {
            Ok((source, warning)) => {
                if loaded {
                    self.model.reuse();
                } else {
                    self.model.load(
                        ctx,
                        source.model,
                        source.maps,
                        Some(source.cache),
                        source.fit,
                    );
                }
                pose_warning = warning;
                self.view.open_camera(data.camera);
                None
            }
            Err(e) => {
                self.model.clear();
                self.view.open_camera(None);
                let known = self.store.as_ref().is_ok_and(|s| s.get(id).is_ok());
                let reason = if known {
                    format!("{e:#}")
                } else {
                    "tidak ada di Library komputer ini".into()
                };
                Some(format!(
                    "Template “{}” versi {version} tidak tersedia: {reason}. \
                     ID: {id}. Isi project tidak diubah.",
                    data.template_name
                ))
            }
        };
        let (mut options, mut upgrade) = (Vec::new(), None);
        if let Ok(store) = &self.store {
            if let Ok(template) = store.get(id) {
                if let Some(current) = template.version(version) {
                    options = pose_options(store, id, current);
                }
                upgrade = template
                    .latest()
                    .filter(|v| v.number > version && !v.poses.is_empty())
                    .map(|v| v.number);
            }
        }
        self.attached = Some(Attached {
            project: project.to_owned(),
            template: (id.to_owned(), version),
            missing,
            note,
            pose,
            pose_warning,
            options,
            upgrade,
        });
    }

    /// Pindahkan project ke versi yang punya pose, hanya bila model bawaannya sama persis.
    fn upgrade(&mut self, data: &mut StudioData, to: u32) {
        let Ok(store) = &self.store else { return };
        let read = |version| -> anyhow::Result<Vec<u8>> {
            let path = store
                .asset(&data.template_id, version, Asset::Model)?
                .ok_or_else(|| anyhow::anyhow!("Versi tidak punya model"))?;
            Ok(std::fs::read(path)?)
        };
        let uv_set = |version| {
            let found = store.get(&data.template_id).ok()?;
            Some(found.version(version)?.uv_set)
        };
        let same_uv = uv_set(data.template_version) == uv_set(to);
        match (read(data.template_version), read(to)) {
            (Ok(a), Ok(b)) if a == b && same_uv => {
                data.template_version = to;
                data.set_pose(None);
                self.message = Some(format!(
                    "Project memakai versi {to}. Simpan untuk menyimpan."
                ));
            }
            (Ok(_), Ok(_)) => {
                self.message = Some(format!(
                    "Versi {to} memakai model bawaan yang berbeda; project tidak diubah."
                ));
            }
            (Err(e), _) | (_, Err(e)) => {
                self.message = Some(format!("Versi tidak bisa diperiksa: {e:#}"));
            }
        }
    }

    /// Gambar kecil project dari tampilan 3D saat ini, bila sudah sesuai pilihan terakhir.
    /// Gambar kecil project: tampak depan yang dipaskan, bukan sudut layar saat ini, agar
    /// pakaian tidak terpotong walau tampilan sedang diperbesar.
    pub fn preview(&mut self, project: &str) -> Option<Vec<u8>> {
        let ready = self
            .attached
            .as_ref()
            .is_some_and(|a| a.project == project && a.missing.is_none());
        if !ready || self.model.empty() || !self.model.settled() {
            return None;
        }
        let ctx = self.ctx.clone()?;
        let image = self
            .view
            .render_image(&ctx, &mut self.model, View::Front, 640)?
            .ok()?;
        let small = image::DynamicImage::ImageRgba8(image).thumbnail(320, 320);
        let mut png = std::io::Cursor::new(Vec::new());
        small.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(png.into_inner())
    }

    // ---- Library ----------------------------------------------------------

    pub fn library_dock(&mut self, ctx: &egui::Context) -> Option<Go> {
        self.refresh();
        let mut go = None;
        egui::SidePanel::right("library_dock")
            .default_width(300.0)
            .width_range(260.0..=420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| go = self.details(ui));
            });
        go
    }

    fn details(&mut self, ui: &mut egui::Ui) -> Option<Go> {
        widgets::title(ui, "Detail template");
        let Some(entry) = self
            .selected
            .as_ref()
            .and_then(|id| self.entries.iter().find(|t| &t.id == id))
            .cloned()
        else {
            widgets::muted(ui, "Klik sebuah template di Library.");
            return None;
        };
        let mut go = None;
        let width = ui.available_width().min(280.0);
        if let Some(texture) = self.thumbnail(ui.ctx(), &entry.id) {
            ui.add(egui::Image::new(&texture).fit_to_exact_size(egui::vec2(width, width)));
        }
        widgets::title(ui, &entry.name);
        widgets::muted(
            ui,
            format!("{} · {}", entry.category.label(), entry.status.label()),
        );
        if let Some(v) = entry.latest() {
            widgets::muted(ui, format!("Versi {} · {} segitiga", v.number, v.triangles));
        }
        if !entry.description.is_empty() {
            ui.label(&entry.description);
        }
        ui.add_space(6.0);
        if widgets::primary(ui, Icon::New, "Project baru dari template ini", true).clicked() {
            match self.new_project(&entry.id) {
                Ok(()) => go = Some(Go::Studio),
                Err(e) => self.message = Some(format!("{e:#}")),
            }
        }
        if let Some(v) = entry.latest() {
            if !v.warnings.is_empty() {
                widgets::section(ui, "Peringatan validasi", false, |ui| {
                    for warning in &v.warnings {
                        let color = theme::palette(ui).warning;
                        widgets::note(ui, Icon::Warning, warning, color);
                    }
                });
            }
        }
        if self.admin() {
            ui.separator();
            go = self.manage(ui, &entry).or(go);
        }
        go
    }

    fn start_version(&mut self, entry: &GarmentTemplate) -> Option<Go> {
        self.wizard = Some(Wizard::new(Some(entry)));
        Some(Go::Wizard)
    }

    fn manage_poses(&mut self, entry: &GarmentTemplate) -> Option<Go> {
        let store = self.store.as_ref().ok()?;
        match PoseManager::open(store, entry) {
            Ok(manager) => {
                self.poses = Some(manager);
                Some(Go::Wizard)
            }
            Err(e) => {
                self.message = Some(format!("Pose tidak bisa dibuka: {e:#}"));
                None
            }
        }
    }

    /// Simpan detail yang diedit (`details`) dan/atau ubah status template.
    fn update_template(&mut self, id: &str, details: bool, status: Option<Status>) {
        let (Ok(store), edit) = (&self.store, &self.edit) else {
            return;
        };
        let result = store.update(id, |t| {
            if let Some(edit) = edit.as_ref().filter(|e| details && e.id == id) {
                t.name = edit.name.trim().to_owned();
                t.category = edit.category;
                t.description = edit.description.trim().to_owned();
            }
            if let Some(status) = status {
                t.status = status;
            }
        });
        self.message = Some(match result {
            Ok(()) => "Template diperbarui".into(),
            Err(e) => format!("{e:#}"),
        });
        self.stale = true;
    }

    /// Menu klik kanan pada kartu template.
    fn card_menu(&mut self, response: &egui::Response, entry: &GarmentTemplate) -> Option<Go> {
        let mut go = None;
        response.context_menu(|ui| {
            self.selected = Some(entry.id.clone());
            if widgets::menu_item(ui, true, "Project baru dari template ini", "") {
                match self.new_project(&entry.id) {
                    Ok(()) => go = Some(Go::Studio),
                    Err(e) => self.message = Some(format!("{e:#}")),
                }
            }
            if !self.admin() {
                return;
            }
            ui.separator();
            let idle = self.wizard.is_none() && self.poses.is_none();
            if widgets::menu_item(ui, idle, "Versi model baru…", "") {
                go = self.start_version(entry);
            }
            if widgets::menu_item(ui, idle, "Kelola pose lengan…", "") {
                go = self.manage_poses(entry);
            }
            let publish = entry.status != Status::Published;
            if publish && widgets::menu_item(ui, true, "Terbitkan", "") {
                self.update_template(&entry.id, false, Some(Status::Published));
            }
            let archive = entry.status != Status::Archived;
            if archive && widgets::menu_item(ui, true, "Arsipkan", "") {
                self.update_template(&entry.id, false, Some(Status::Archived));
            }
            ui.separator();
            if widgets::menu_item(ui, true, "Hapus template…", "") {
                self.confirm_delete = Some(entry.id.clone());
            }
        });
        go
    }

    fn manage(&mut self, ui: &mut egui::Ui, entry: &GarmentTemplate) -> Option<Go> {
        let mut go = None;
        if self.edit.as_ref().is_none_or(|e| e.id != entry.id) {
            self.edit = Some(Edit {
                id: entry.id.clone(),
                name: entry.name.clone(),
                category: entry.category,
                description: entry.description.clone(),
            });
        }
        let mut status = None;
        let mut save = false;
        widgets::section(ui, "Kelola (admin)", true, |ui| {
            let Some(edit) = &mut self.edit else { return };
            let label = ui.label("Nama");
            ui.add(egui::TextEdit::singleline(&mut edit.name).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            category_box(ui, "edit_category", &mut edit.category);
            ui.add(
                egui::TextEdit::multiline(&mut edit.description)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("Deskripsi"),
            );
            save = widgets::button(ui, Icon::Save, "Simpan perubahan").clicked();
            ui.horizontal_wrapped(|ui| {
                for (value, label) in [
                    (Status::Published, "Terbitkan"),
                    (Status::Draft, "Jadikan draft"),
                    (Status::Archived, "Arsipkan"),
                ] {
                    if ui
                        .add_enabled(entry.status != value, egui::Button::new(label))
                        .clicked()
                    {
                        status = Some(value);
                    }
                }
            });
            if ui
                .add_enabled(
                    self.wizard.is_none() && self.poses.is_none(),
                    egui::Button::new("Versi model baru…"),
                )
                .on_disabled_hover_text("Selesaikan atau batalkan impor yang sedang berjalan")
                .clicked()
            {
                go = self.start_version(entry);
            }
            if entry.latest().is_some_and(|v| !v.poses.is_empty()) {
                widgets::muted(
                    ui,
                    "Versi model baru tidak membawa pose; impor ulang posenya sesudahnya.",
                );
            }
            if ui
                .add_enabled(
                    self.wizard.is_none() && self.poses.is_none(),
                    egui::Button::new("Kelola pose lengan…"),
                )
                .on_disabled_hover_text("Selesaikan atau batalkan impor yang sedang berjalan")
                .clicked()
            {
                go = self.manage_poses(entry);
            }
            if widgets::danger(ui, Icon::Trash, "Hapus template…").clicked() {
                self.confirm_delete = Some(entry.id.clone());
            }
        });
        if save || status.is_some() {
            self.update_template(&entry.id, save, status);
        }
        go
    }

    pub fn library_screen(&mut self, ui: &mut egui::Ui) -> Option<Go> {
        self.refresh();
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Library Template");
            ui.add_space(12.0);
            widgets::search(ui, &mut self.query, "Cari template", 200.0);
            egui::ComboBox::from_id_salt("library_category")
                .selected_text(self.category.map_or("Semua kategori", Category::label))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.category, None, "Semua kategori");
                    for c in Category::ALL {
                        ui.selectable_value(&mut self.category, Some(c), c.label());
                    }
                });
            if self.admin()
                && widgets::primary(ui, Icon::ImportImage, "Impor model", true).clicked()
            {
                self.start_import();
                go = Some(Go::Wizard);
            }
        });
        if let Err(e) = &self.store {
            let color = theme::palette(ui).error;
            widgets::note(ui, Icon::Alert, e, color);
            return go;
        }
        for broken in &self.broken {
            let color = theme::palette(ui).warning;
            widgets::note(
                ui,
                Icon::Warning,
                &format!("Template rusak: {broken}"),
                color,
            );
        }
        let shown: Vec<GarmentTemplate> = self
            .entries
            .iter()
            .filter(|t| self.category.is_none_or(|c| t.category == c))
            .filter(|t| widgets::matches(&self.query, &[&t.name, &t.description]))
            .cloned()
            .collect();
        if shown.is_empty() {
            let hint = if !self.entries.is_empty() {
                "Ubah pencarian atau kategori."
            } else if self.admin() {
                "Impor model FBX atau GLB untuk membuat template pertama."
            } else {
                "Belum ada template yang diterbitkan admin."
            };
            widgets::empty_state(ui, Icon::Library, "Tidak ada template", hint);
            return go;
        }
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for entry in &shown {
                        if let Some(next) = self.card(ui, entry) {
                            go = Some(next);
                        }
                    }
                });
            });
        go
    }

    fn card(&mut self, ui: &mut egui::Ui, entry: &GarmentTemplate) -> Option<Go> {
        const SIDE: f32 = 190.0;
        let p = theme::palette(ui);
        let size = egui::vec2(SIDE, SIDE + 46.0);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let selected = self.selected.as_deref() == Some(entry.id.as_str());
        let border = if selected || response.hovered() || response.has_focus() {
            p.accent
        } else {
            p.border
        };
        let painter = ui.painter_at(rect);
        painter.rect(
            rect,
            3,
            p.surface,
            egui::Stroke::new(if selected { 2.0_f32 } else { 1.0 }, border),
            egui::StrokeKind::Inside,
        );
        let image = egui::Rect::from_min_size(rect.min, egui::vec2(SIDE, SIDE)).shrink(6.0);
        painter.rect_filled(image, 0, Color32::from_rgb(224, 225, 228));
        if let Some(texture) = self.thumbnail(ui.ctx(), &entry.id) {
            painter.image(
                texture.id(),
                image,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.top() + SIDE + 2.0),
            egui::Align2::LEFT_TOP,
            &entry.name,
            egui::FontId::new(13.0, theme::semibold()),
            p.text,
        );
        painter.text(
            egui::pos2(rect.left() + 8.0, rect.top() + SIDE + 22.0),
            egui::Align2::LEFT_TOP,
            format!("{} · {}", entry.category.label(), entry.status.label()),
            egui::FontId::proportional(11.5),
            p.muted,
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &entry.name));
        if response.clicked() {
            self.selected = Some(entry.id.clone());
        }
        if let Some(next) = self.card_menu(&response, entry) {
            return Some(next);
        }
        if response.double_clicked() {
            match self.new_project(&entry.id) {
                Ok(()) => return Some(Go::Studio),
                Err(e) => self.message = Some(format!("{e:#}")),
            }
        }
        None
    }

    /// Dialog konfirmasi hapus.
    pub fn modals(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm_delete.clone() else {
            return;
        };
        let name = self
            .entries
            .iter()
            .find(|t| t.id == id)
            .map_or_else(String::new, |t| t.name.clone());
        let mut choice = None;
        widgets::modal(ctx, "delete_template").show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::title(ui, "Hapus template?");
            ui.label(format!(
                "“{name}” beserta semua versinya akan dipindahkan ke Recycle Bin."
            ));
            ui.horizontal(|ui| {
                if widgets::danger(ui, Icon::Trash, "Hapus").clicked() {
                    choice = Some(true);
                }
                if ui.button("Batal").clicked() {
                    choice = Some(false);
                }
            });
        });
        let Some(yes) = choice else { return };
        self.confirm_delete = None;
        if !yes {
            return;
        }
        if let Ok(store) = &self.store {
            let result = store.delete(&id, |folder| Ok(trash::delete(folder)?));
            if result.is_ok() {
                for file in std::fs::read_dir(&self.cache)
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if file.file_name().to_string_lossy().starts_with(&id) {
                        let _ = std::fs::remove_file(file.path());
                    }
                }
            }
            self.message = Some(match result {
                Ok(()) => "Template dipindahkan ke Recycle Bin".into(),
                Err(e) => format!("{e:#}"),
            });
            // Project yang memakainya akan memeriksa ulang dan memberi peringatan.
            if self.attached.as_ref().is_some_and(|a| a.template.0 == id) {
                self.detach();
            }
            self.selected = None;
            self.stale = true;
        }
    }

    // ---- Studio 3D --------------------------------------------------------

    /// Toolbar properti: sudut pandang dan zoom.
    pub fn property_bar(&mut self, ui: &mut egui::Ui, at: Go) {
        if at == Go::Studio {
            view3d::mode_switch(ui, &mut self.mode);
            ui.separator();
            if self.mode == view3d::Mode::Pattern {
                ui.label("Layout UV model");
                return;
            }
        }
        let view = self.camera_view(at);
        if widgets::icon_button(ui, Icon::ZoomOut, "Perkecil", true, false).clicked() {
            view.zoom(0.8);
        }
        if widgets::icon_button(ui, Icon::ZoomIn, "Perbesar", true, false).clicked() {
            view.zoom(1.25);
        }
        if widgets::icon_button(ui, Icon::Fit, "Paskan ke layar", true, false).clicked() {
            view.fit();
        }
        if widgets::icon_button(ui, Icon::CameraReset, "Atur ulang kamera", true, false).clicked() {
            view.reset();
        }
    }

    /// Kamera yang sedang tampil: pose, wizard, atau project.
    fn camera_view(&mut self, at: Go) -> &mut View3d {
        match (at, &mut self.wizard, &mut self.poses) {
            (Go::Wizard, _, Some(poses)) => &mut poses.view,
            (Go::Wizard, Some(wizard), None) => &mut wizard.view,
            _ => &mut self.view,
        }
    }

    pub fn look(&mut self, at: Go, view: View) {
        // Memilih sudut kamera berarti ingin melihat model, bukan hanya layout UV.
        if at == Go::Studio && self.mode == view3d::Mode::Pattern {
            self.mode = view3d::Mode::Model;
        }
        self.camera_view(at).view(view);
    }

    pub fn set_pan(&mut self, pan: bool) {
        self.view.pan_tool = pan;
        if let Some(poses) = &mut self.poses {
            poses.view.pan_tool = pan;
        }
        if let Some(wizard) = &mut self.wizard {
            wizard.view.pan_tool = pan;
        }
    }

    /// Pilih file desain; byte aslinya yang disimpan di project.
    pub fn pick_design(&mut self, data: &mut StudioData) {
        let Some(path) = FileDialog::new()
            .add_filter("Gambar", &["png", "jpg", "jpeg", "pdf", "svg"])
            .pick_file()
        else {
            return;
        };
        match read_artwork(&path) {
            Ok(artwork) => {
                let (w, h) = (artwork.width, artwork.height);
                self.message = Some(if w.abs_diff(h) > w.max(h) / 100 {
                    format!(
                        "Gambar {w}×{h} tidak persegi, ditaruh di tengah. \
                         Ekspor seukuran panduan UV agar posisinya pas."
                    )
                } else if w < 2048 {
                    format!("Resolusi {w}×{h} kecil; disarankan minimal 2048×2048")
                } else {
                    format!("Desain {w}×{h} dipasang")
                });
                data.artwork = Some(artwork);
            }
            Err(e) => self.message = Some(format!("Desain tidak bisa dibuka: {e:#}")),
        }
    }

    /// Ekspor garis UV sebagai PDF vektor atau PNG.
    pub fn export_guide(&mut self, pdf: bool) {
        let Some(guide) = self.model.guide() else {
            return;
        };
        let (kind, extension) = if pdf { ("PDF", "pdf") } else { ("PNG", "png") };
        let Some(path) = FileDialog::new()
            .add_filter(kind, &[extension])
            .set_file_name(format!("panduan-uv.{extension}"))
            .save_file()
        else {
            return;
        };
        let result = if pdf {
            uvexport::save_pdf(guide, &path)
        } else {
            uvexport::save_png(guide, &path)
        };
        self.message = Some(match result {
            Ok(()) if pdf => {
                let side = uvexport::page_mm(guide) / 10.0;
                format!(
                    "PDF vektor {side:.0} × {side:.0} cm disimpan: {}",
                    path.display()
                )
            }
            Ok(()) => format!("Panduan UV disimpan: {}", path.display()),
            Err(e) => format!("Panduan tidak bisa disimpan: {e:#}"),
        });
    }

    /// File untuk merender sebuah project persis seperti pose yang dipilihnya.
    pub fn source(&self, data: &StudioData) -> anyhow::Result<ModelSource> {
        self.pose_source(data, data.pose.as_ref().map(|p| p.id.as_str()))
            .map_err(|e| anyhow::anyhow!("Template atau pose tidak tersedia: {e:#}"))
    }

    /// Dok kanan Studio 3D. `name` adalah nama project yang sedang disunting.
    pub fn studio_dock(
        &mut self,
        ctx: &egui::Context,
        data: Option<&mut StudioData>,
        name: &mut String,
    ) -> Option<Go> {
        let mut go = None;
        egui::SidePanel::right("studio_dock")
            .default_width(290.0)
            .width_range(260.0..=400.0)
            .show(ctx, |ui| {
                let Some(data) = data else {
                    widgets::title(ui, "Studio 3D");
                    widgets::muted(
                        ui,
                        "Buat project dari template di Library, atau buka project tersimpan.",
                    );
                    if widgets::primary(ui, Icon::Library, "Buka Library", true).clicked() {
                        go = Some(Go::Library);
                    }
                    return;
                };
                widgets::docker_title(ui, "Properti");
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.project_panel(ui, data, name));
            });
        go
    }

    fn pose_panel(&mut self, ui: &mut egui::Ui, data: &mut StudioData) {
        let Some(attached) = &self.attached else {
            return;
        };
        if attached.missing.is_some() {
            return;
        }
        let mut chosen = None;
        let mut upgrade = None;
        let active = data.pose.as_ref().map(|p| p.id.as_str());
        widgets::section(ui, "Pose lengan", false, |ui| {
            if let Some(warning) = &attached.pose_warning {
                let color = theme::palette(ui).warning;
                widgets::note(ui, Icon::Warning, warning, color);
            }
            ui.horizontal_wrapped(|ui| {
                for option in &attached.options {
                    let selected = option.pose.as_ref().map(|p| p.id.as_str()) == active;
                    let button = egui::Button::new(&option.label).selected(selected);
                    let mut response = ui.add(button);
                    if let Some(path) = &option.thumbnail {
                        let uri = format!("file://{}", path.display());
                        response = response.on_hover_ui(|ui| {
                            let texture =
                                self.thumbnails.entry(path.clone()).or_insert_with(|| {
                                    let image = image::open(path).ok()?.thumbnail(256, 256);
                                    let image = image.to_rgba8();
                                    let size = [image.width() as usize, image.height() as usize];
                                    let pixels = egui::ColorImage::from_rgba_unmultiplied(
                                        size,
                                        image.as_raw(),
                                    );
                                    Some(ui.ctx().load_texture(uri, pixels, Default::default()))
                                });
                            if let Some(texture) = texture {
                                ui.add(
                                    egui::Image::new(&*texture).max_size(egui::Vec2::splat(160.0)),
                                );
                            }
                        });
                    }
                    if response.clicked() && !selected {
                        chosen = Some(option.pose.clone());
                    }
                }
            });
            if attached.options.len() < 2 {
                widgets::muted(ui, "Versi template ini belum punya pose lain.");
            } else if self.model.loading() {
                widgets::muted(ui, "Memuat pose…");
            }
            if let Some(to) = attached.upgrade {
                if ui.button(format!("Pakai versi {to} (pose baru)")).clicked() {
                    upgrade = Some(to);
                }
            }
        });
        if let Some(pose) = chosen {
            data.set_pose(pose);
        }
        if let Some(to) = upgrade {
            self.upgrade(data, to);
        }
    }

    fn project_panel(&mut self, ui: &mut egui::Ui, data: &mut StudioData, name: &mut String) {
        widgets::section(ui, "Project", true, |ui| {
            let label = ui.label("Nama project");
            ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            widgets::muted(
                ui,
                format!(
                    "Template: {} · versi {} · {}",
                    data.template_name,
                    data.template_version,
                    data.category.label()
                ),
            );
            if let Some(attached) = &self.attached {
                if let Some(missing) = &attached.missing {
                    let color = theme::palette(ui).error;
                    widgets::note(ui, Icon::Alert, missing, color);
                }
                if let Some(note) = &attached.note {
                    let color = theme::palette(ui).warning;
                    widgets::note(ui, Icon::Info, note, color);
                }
            }
        });
        self.pose_panel(ui, data);
        let ready = self.model.model().is_some();
        widgets::section(ui, "Desain", true, |ui| {
            ui.add_enabled_ui(ready, |ui| {
                ui.horizontal(|ui| {
                    if widgets::button(ui, Icon::ExportImage, "1 · Panduan UV (PDF)").clicked() {
                        self.export_guide(true);
                    }
                    if ui.button("PNG").clicked() {
                        self.export_guide(false);
                    }
                });
            });
            widgets::muted(
                ui,
                "Buka PDF di CorelDRAW, taruh motif dan logo mengikuti garisnya, sembunyikan \
                 garisnya, lalu ekspor seukuran halaman penuh (PNG atau JPG).",
            );
            if widgets::primary(ui, Icon::ImportImage, "2 · Impor desain", true).clicked() {
                self.pick_design(data);
            }
            if let Some(art) = &data.artwork {
                widgets::muted(
                    ui,
                    format!(
                        "{} · {}×{} · {}",
                        art.file_name,
                        art.width,
                        art.height,
                        art.format.to_uppercase()
                    ),
                );
                if ui.button("Lepas desain").clicked() {
                    data.artwork = None;
                }
            }
            widgets::muted(
                ui,
                "Ukuran halaman PDF adalah perkiraan dari model 3D, bukan pola potong produksi.",
            );
        });
        widgets::section(ui, "Warna dasar kain", false, |ui| {
            ui.horizontal(|ui| {
                ui.color_edit_button_srgb(&mut data.color);
                let [r, g, b] = data.color;
                widgets::muted(ui, format!("R{r} G{g} B{b} · atau klik palet"));
            });
        });
        let has_normal = self.model.has_normal();
        let panels = self.model.panels().to_vec();
        widgets::section(ui, "Kain", false, |ui| {
            load_swatch(ui.ctx(), &self.catalog, &mut self.swatches);
            fabric_controls(
                ui,
                &mut data.material,
                (&self.catalog, &self.swatches),
                &panels,
                has_normal,
            );
        });
        let mode = self.mode;
        widgets::section(ui, "Stiker sablon", false, |ui| {
            if mode == view3d::Mode::Model {
                let count = data.stickers.len();
                widgets::muted(
                    ui,
                    format!("{count} stiker. Tambah dan atur dari tampilan 2D atau 2D + 3D."),
                );
                return;
            }
            ui.add_enabled_ui(ready, |ui| {
                let side_mm = self.model.guide().and_then(|g| g.side_mm);
                let mut error = None;
                self.sticker_editor.panel(
                    ui,
                    &mut data.stickers,
                    side_mm,
                    || {
                        let path = FileDialog::new()
                            .add_filter("Gambar", &["png", "jpg", "jpeg", "pdf", "svg"])
                            .pick_file()?;
                        Some(read_artwork(&path).map_err(|e| format!("{e:#}")))
                    },
                    &mut error,
                );
                if error.is_some() {
                    self.message = error;
                }
            });
        });
        data.update_schema();
        widgets::section(ui, "Sisi dalam", false, |ui| {
            ui.horizontal(|ui| {
                let mut color = data.material.inner.unwrap_or([255; 3]);
                if ui.color_edit_button_srgb(&mut color).changed() {
                    data.material.inner = (color != [255; 3]).then_some(color);
                }
                widgets::muted(ui, "Dalam badan dan lengan (kerah, bisban ikut desain)");
                if data.material.inner.is_some() && ui.button("Putih").clicked() {
                    data.material.inner = None;
                }
            });
        });
        let stitches = self.model.stitches().to_vec();
        if !self.model.empty() {
            widgets::section(ui, "Warna Jahitan", false, |ui| {
                stitch_controls(ui, &mut data.material, &stitches);
            });
        }
    }

    /// Gambar kanvas; mengembalikan area 2D dan 3D untuk menu klik kanan.
    pub fn canvas(&mut self, ui: &mut egui::Ui, mut data: Option<&mut StudioData>) -> Canvases {
        let editor = &mut self.sticker_editor;
        let stickers = data.as_deref_mut().map(|d| (&mut d.stickers, editor));
        let mut areas = Canvases::default();
        match self.mode {
            view3d::Mode::Pattern => areas.flat = self.view.flat(ui, &mut self.model, stickers),
            view3d::Mode::Model => areas.model = self.view.studio(ui, &mut self.model),
            view3d::Mode::Split => {
                areas.flat = egui::SidePanel::left("uv_split")
                    .resizable(true)
                    .default_width(ui.available_width() * 0.5)
                    .width_range(220.0..=(ui.available_width() - 220.0).max(221.0))
                    .frame(egui::Frame::new())
                    .show_inside(ui, |ui| self.view.flat(ui, &mut self.model, stickers))
                    .inner;
                areas.model = self.view.studio(ui, &mut self.model);
            }
        }
        let Some(data) = data else { return areas };
        // Tanpa model tidak ada kamera yang perlu dicatat.
        if self.model.empty() && !self.model.loading() {
            return areas;
        }
        // Catat setelah seretan selesai, agar tidak berubah tiap frame.
        if ui.input(|i| !i.pointer.any_down()) {
            if let Some(camera) = self.view.camera_state() {
                if data.camera != Some(camera) {
                    data.camera = Some(camera);
                }
            }
        }
        areas
    }

    /// Paskan model 3D ke layar.
    pub fn fit_model(&mut self) {
        self.view.fit();
    }

    /// Paskan layout 2D ke layar.
    pub fn fit_flat(&mut self) {
        self.view.fit_flat();
    }

    pub fn reset_camera(&mut self) {
        self.view.reset();
    }

    fn selected_sticker(&self, data: &StudioData) -> Option<usize> {
        self.sticker_editor
            .selected
            .filter(|&i| i < data.stickers.len())
    }

    fn copy_sticker(&mut self, ctx: &egui::Context, data: &StudioData) {
        if let Some(i) = self.selected_sticker(data) {
            self.copied = Some(data.stickers[i].clone());
            // egui hanya mengirim "tempel" bila clipboard berisi teks.
            ctx.copy_text("Stiker Garment Studio".into());
        }
    }

    fn paste_sticker(&mut self, data: &mut StudioData) {
        let Some(sticker) = self.copied.clone() else {
            return;
        };
        self.add_sticker(data, sticker);
    }

    /// Tambahkan salinan stiker, digeser sedikit agar terlihat.
    fn add_sticker(&mut self, data: &mut StudioData, mut sticker: Sticker) {
        if data.stickers.len() >= MAX_STICKERS {
            self.message = Some(format!("Maksimum {MAX_STICKERS} stiker"));
            return;
        }
        sticker.center = sticker.center.map(|v| (v + 0.03).min(1.0));
        data.stickers.push(sticker);
        self.sticker_editor.selected = Some(data.stickers.len() - 1);
        data.update_schema();
    }

    fn remove_sticker(&mut self, data: &mut StudioData) {
        if let Some(i) = self.selected_sticker(data) {
            data.stickers.remove(i);
            self.sticker_editor.selected = None;
            data.update_schema();
        }
    }

    /// Shortcut saat layout 2D terlihat.
    pub fn sticker_keys(&mut self, ctx: &egui::Context, data: &mut StudioData) {
        if self.mode == view3d::Mode::Model {
            return;
        }
        let (copy, paste, duplicate, delete, cancel) = ctx.input_mut(|i| {
            (
                i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::D),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Delete),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if copy {
            self.copy_sticker(ctx, data);
        }
        if paste {
            self.paste_sticker(data);
        }
        if duplicate {
            if let Some(i) = self.selected_sticker(data) {
                let sticker = data.stickers[i].clone();
                self.add_sticker(data, sticker);
            }
        }
        if delete {
            self.remove_sticker(data);
        }
        if cancel {
            self.sticker_editor.selected = None;
        }
    }

    /// Butir menu untuk stiker yang terpilih, bila ada.
    pub fn sticker_menu(&mut self, ui: &mut egui::Ui, data: &mut StudioData) {
        let selected = self.selected_sticker(data);
        if selected.is_none() && self.copied.is_none() {
            return;
        }
        ui.separator();
        if self.copied.is_some() && widgets::menu_item(ui, true, "Tempel stiker", "Ctrl+V") {
            self.paste_sticker(data);
        }
        let Some(i) = selected else { return };
        if widgets::menu_item(ui, true, "Salin stiker", "Ctrl+C") {
            self.copy_sticker(ui.ctx(), data);
        }
        if widgets::menu_item(ui, true, "Duplikat stiker", "Ctrl+D") {
            let sticker = data.stickers[i].clone();
            self.add_sticker(data, sticker);
        }
        if widgets::menu_item(ui, true, "Balik stiker", "") {
            data.stickers[i].flip = !data.stickers[i].flip;
        }
        let side = if data.stickers[i].inside {
            "Pindah ke sisi luar"
        } else {
            "Pindah ke sisi dalam"
        };
        if widgets::menu_item(ui, true, side, "") {
            data.stickers[i].inside = !data.stickers[i].inside;
        }
        if widgets::menu_item(ui, true, "Hapus stiker", "Delete") {
            self.remove_sticker(data);
        }
        data.update_schema();
    }

    // ---- Wizard impor -----------------------------------------------------

    pub fn wizard_dock(&mut self, ctx: &egui::Context) -> Option<Go> {
        if let (Some(poses), Ok(store)) = (&mut self.poses, &self.store) {
            return match poses.dock(ctx, store) {
                poses::Outcome::Open => None,
                outcome => {
                    if let poses::Outcome::Saved(message) = outcome {
                        self.message = Some(message);
                        self.stale = true;
                        self.edit = None;
                    }
                    self.poses = None;
                    Some(Go::Library)
                }
            };
        }
        let admin = self.admin();
        let Some(wizard) = &mut self.wizard else {
            return None;
        };
        wizard.model.poll();
        let mut go = None;
        let mut cancel = false;
        let mut save = None;
        egui::SidePanel::right("wizard_dock")
            .default_width(340.0)
            .width_range(300.0..=460.0)
            .show(ctx, |ui| {
                widgets::title(
                    ui,
                    if wizard.update.is_some() {
                        "Versi model baru"
                    } else {
                        "Impor model"
                    },
                );
                for (i, label) in STEPS.iter().enumerate() {
                    // Langkah hanya bisa dilompati bila semua langkah sebelumnya sah.
                    let open = i <= wizard.step || (0..i).all(|s| wizard.blocked(s).is_none());
                    if ui
                        .add_enabled(open, egui::SelectableLabel::new(wizard.step == i, *label))
                        .clicked()
                    {
                        wizard.step = i;
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        step(ui, wizard);
                        if let Some(error) = wizard.error.as_deref().or(wizard.model.message()) {
                            let color = theme::palette(ui).error;
                            widgets::note(ui, Icon::Alert, error, color);
                        }
                        if wizard.model.loading() {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Membaca model…");
                            });
                        }
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            if wizard.step > 0 && ui.button("Kembali").clicked() {
                                wizard.step -= 1;
                            }
                            if wizard.step + 1 < STEPS.len() {
                                let blocked = wizard.blocked(wizard.step);
                                let next =
                                    ui.add_enabled(blocked.is_none(), egui::Button::new("Lanjut"));
                                if next.clicked() {
                                    wizard.step += 1;
                                }
                                if let Some(why) = blocked {
                                    widgets::muted(ui, why);
                                }
                            } else {
                                let ready = admin && (0..6).all(|s| wizard.blocked(s).is_none());
                                if wizard.update.is_some() {
                                    if widgets::primary(ui, Icon::Save, "Simpan versi", ready)
                                        .clicked()
                                    {
                                        save = Some(Status::Draft);
                                    }
                                } else {
                                    if widgets::primary(ui, Icon::Publish, "Terbitkan", ready)
                                        .clicked()
                                    {
                                        save = Some(Status::Published);
                                    }
                                    if ui
                                        .add_enabled(ready, egui::Button::new("Simpan draft"))
                                        .clicked()
                                    {
                                        save = Some(Status::Draft);
                                    }
                                }
                            }
                            cancel = ui.button("Batalkan impor").clicked();
                        });
                    });
            });
        if cancel {
            self.wizard = None;
            return Some(Go::Library);
        }
        if let Some(status) = save {
            go = self.commit(status);
        }
        go
    }

    fn commit(&mut self, status: Status) -> Option<Go> {
        let wizard = self.wizard.as_mut()?;
        let Ok(store) = &self.store else { return None };
        let Some(content) = wizard.content() else {
            wizard.error = Some("Model belum siap".into());
            return None;
        };
        let result = match &wizard.update {
            Some(id) => store.add_version(id, content),
            None => store.create(
                Draft {
                    name: wizard.name.clone(),
                    category: wizard.category,
                    description: wizard.description.clone(),
                },
                content,
                status,
            ),
        };
        match result {
            Ok(template) => {
                self.message = Some(format!(
                    "“{}” disimpan ({})",
                    template.name,
                    template.status.label()
                ));
                self.selected = Some(template.id);
                self.edit = None;
                self.wizard = None;
                self.stale = true;
                Some(Go::Library)
            }
            Err(e) => {
                wizard.error = Some(format!("Gagal menyimpan: {e:#}"));
                None
            }
        }
    }

    pub fn wizard_canvas(&mut self, ui: &mut egui::Ui) {
        if let Some(poses) = &mut self.poses {
            poses.canvas(ui);
            return;
        }
        match &mut self.wizard {
            Some(wizard) => {
                wizard.view.studio(ui, &mut wizard.model);
            }
            None => widgets::empty_state(
                ui,
                Icon::ImportImage,
                "Tidak ada impor berjalan",
                "Gunakan tombol Impor model.",
            ),
        }
    }
}

fn read_artwork(path: &Path) -> anyhow::Result<Artwork> {
    let size = std::fs::metadata(path)?.len();
    anyhow::ensure!(
        size <= MAX_ARTWORK as u64,
        "File desain terlalu besar (maksimum 200 MB)"
    );
    let bytes = std::fs::read(path)?;
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (width, height) = viewer::decode_rgba(&bytes, &format)?.dimensions();
    anyhow::ensure!(
        width <= MAX_ARTWORK_SIDE && height <= MAX_ARTWORK_SIDE,
        "Dimensi gambar terlalu besar"
    );
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("desain");
    Ok(Artwork::new(name, &format, width, height, bytes))
}

fn category_box(ui: &mut egui::Ui, id: &str, value: &mut Category) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.label())
        .show_ui(ui, |ui| {
            for c in Category::ALL {
                ui.selectable_value(value, c, c.label());
            }
        });
}

/// Baris pemilih file opsional. Mengembalikan `true` bila pilihannya berubah.
fn file_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<PathBuf>,
    extensions: &[&str],
) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).family(theme::semibold()));
    ui.horizontal(|ui| {
        if ui.button("Pilih…").clicked() {
            if let Some(path) = FileDialog::new().add_filter(label, extensions).pick_file() {
                *value = Some(path);
                changed = true;
            }
        }
        if value.is_some() && ui.button("Lepas").clicked() {
            *value = None;
            changed = true;
        }
        let name = value
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| "tidak ada".into(), |n| n.to_string_lossy().into_owned());
        ui.add(egui::Label::new(name).truncate());
    });
    changed
}

fn step(ui: &mut egui::Ui, wizard: &mut Wizard) {
    match wizard.step {
        0 => {
            if file_row(
                ui,
                "Model 3D (FBX biner atau GLB)",
                &mut wizard.model_file,
                &import::EXTENSIONS,
            ) {
                wizard.error = None;
                if let Some(path) = &wizard.model_file {
                    wizard.uv_set = 0;
                    // Peta yang diekspor CLO di sebelah FBX langsung diusulkan. GLB
                    // membawa petanya sendiri di dalam file.
                    let glb = path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("glb"));
                    wizard.normal = (!glb).then(|| model::map_beside(path, "_normal")).flatten();
                    if wizard.name.is_empty() {
                        wizard.name = path
                            .file_stem()
                            .map_or_else(String::new, |n| n.to_string_lossy().replace('_', " "));
                    }
                }
                wizard.load(ui.ctx());
            }
            ui.add_enabled_ui(wizard.update.is_none(), |ui| {
                let label = ui.label("Nama template");
                ui.add(egui::TextEdit::singleline(&mut wizard.name).desired_width(f32::INFINITY))
                    .labelled_by(label.id);
                ui.label("Kategori");
                category_box(ui, "wizard_category", &mut wizard.category);
                ui.label("Deskripsi");
                ui.add(
                    egui::TextEdit::multiline(&mut wizard.description)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
            });
        }
        1 => {
            widgets::muted(ui, "Semua opsional. Disalin ke folder template.");
            if file_row(
                ui,
                "Peta normal model (jahitan & lipatan)",
                &mut wizard.normal,
                Asset::Normal.extensions(),
            ) {
                wizard.reload_maps(ui.ctx());
            }
            widgets::muted(
                ui,
                "Hanya peta bawaan file 3D. Motif kain tidak ditempel di sini, tetapi diimpor \
                 di Library Kain.",
            );
            if wizard.normal.is_none() && wizard.model.has_normal() {
                widgets::muted(ui, "Memakai peta normal yang tertanam di dalam model.");
            }
            if wizard.model.has_normal() {
                percent(
                    ui,
                    &mut wizard.material.normal_strength,
                    MAX_NORMAL_STRENGTH,
                    "Ketebalan detail",
                );
                wizard.model.set_material(wizard.material.clone());
            }
            file_row(
                ui,
                "Base color",
                &mut wizard.base_color,
                Asset::BaseColor.extensions(),
            );
            widgets::muted(ui, "Disimpan sebagai arsip; 3D memakai warna pilihan.");
            file_row(
                ui,
                "Thumbnail",
                &mut wizard.thumbnail,
                Asset::Thumbnail.extensions(),
            );
            widgets::muted(ui, "Jika kosong, thumbnail dibuat dari model.");
        }
        2 => {
            let (Some(report), Some(model)) = (wizard.model.report(), wizard.model.model()) else {
                widgets::muted(ui, "Muat model pada langkah 1.");
                return;
            };
            widgets::title(ui, "Laporan validasi");
            for check in wizard.model.checklist() {
                let p = theme::palette(ui);
                let (icon, color) = match check.level {
                    Level::Ok => (Icon::Check, p.success),
                    Level::Unverified => (Icon::Info, p.muted),
                    Level::Warn => (Icon::Warning, p.warning),
                    Level::Error => (Icon::Warning, p.error),
                };
                let text = format!(
                    "{} [{}]: {}",
                    check.label,
                    check.level.label(),
                    check.detail
                );
                widgets::note(ui, icon, &text, color);
            }
            widgets::muted(ui, format!("Titik: {}", report.vertices));
            widgets::section(ui, "Mesh dan material", false, |ui| {
                for part in &model.parts {
                    ui.label(format!("{} · {} segitiga", part.name, part.triangles));
                }
                for material in &model.materials {
                    widgets::muted(ui, material.clone());
                }
            });
            widgets::title(ui, "Layout UV");
            uv_preview(ui, &model.outline);
            if report.warnings.is_empty() {
                let color = theme::palette(ui).success;
                widgets::note(ui, Icon::Check, "Tidak ada peringatan", color);
            } else {
                for warning in &report.warnings {
                    let color = theme::palette(ui).warning;
                    widgets::note(ui, Icon::Warning, warning, color);
                }
                ui.checkbox(&mut wizard.accepted, "Peringatan sudah saya periksa");
            }
        }
        3 => {
            widgets::title(ui, "Mode A · panduan UV");
            let sets: Vec<String> = wizard.model.model().map_or_else(Vec::new, |m| {
                (0..m.uv_set_count()).map(|i| m.uv_set_name(i)).collect()
            });
            if sets.len() > 1 {
                ui.label("Set UV untuk desain");
                let before = wizard.uv_set;
                egui::ComboBox::from_id_salt("wizard_uv_set")
                    .selected_text(sets.get(before as usize).cloned().unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for (i, name) in sets.iter().enumerate() {
                            ui.selectable_value(&mut wizard.uv_set, i as u32, name);
                        }
                    });
                if wizard.uv_set != before {
                    wizard.accepted = false;
                    wizard.reload_maps(ui.ctx());
                }
            }
            if let Some(model) = wizard.model.model() {
                uv_preview(ui, &model.outline);
            }
            ui.label(
                "Desain mengikuti layout UV dari model. Ini bukan pola potong dan tidak \
                 menyimpan ukuran produksi atau kampuh.",
            );
            ui.add_space(6.0);
            widgets::title(ui, "Mode B · data pola pendamping");
            file_row(
                ui,
                "Data pola (PDF, DXF, JSON, SVG)",
                &mut wizard.pattern,
                Asset::Pattern.extensions(),
            );
            widgets::muted(
                ui,
                "File hanya disimpan bersama template. Pembacaan, label panel, dan PDF 1:1 \
                 belum dibuat.",
            );
        }
        4 => {
            widgets::title(ui, "Warna dasar bawaan");
            if ui.color_edit_button_srgb(&mut wizard.color).changed() {
                wizard.model.set_color(wizard.color);
            }
            widgets::muted(
                ui,
                "Atau klik palet di tepi kanan. Preset jenis kain belum tersedia.",
            );
        }
        5 => {
            ui.label("Putar model: seret. Geser: Shift+seret. Zoom: roda mouse.");
            widgets::muted(
                ui,
                "Pastikan bentuk, arah hadap (Depan), dan permukaan sudah benar.",
            );
        }
        _ => {
            ui.label(RichText::new(wizard.name.trim()).family(theme::semibold()));
            widgets::muted(ui, wizard.category.label());
            if let Some(report) = wizard.model.report() {
                widgets::muted(
                    ui,
                    format!(
                        "{} segitiga · {} peringatan",
                        report.triangles,
                        report.warnings.len()
                    ),
                );
            }
            ui.label("Draft hanya terlihat oleh admin; Terbit terlihat oleh pengguna.");
        }
    }
}

fn percent(ui: &mut egui::Ui, value: &mut f32, max: f32, label: &str) {
    let mut shown = *value * 100.0;
    let slider = egui::Slider::new(&mut shown, 0.0..=max * 100.0)
        .fixed_decimals(0)
        .suffix("%")
        .text(label);
    if ui.add(slider).changed() {
        *value = (shown / 100.0).clamp(0.0, max);
    }
}

/// Ukuran motif (skala logaritmik), ketebalan, dan kilap satu kain.
fn layer_controls(ui: &mut egui::Ui, layer: &mut FabricLayer, glossy: bool) {
    let mut scale = layer.scale * 100.0;
    let range = MAP_SCALE.start() * 100.0..=MAP_SCALE.end() * 100.0;
    let slider = egui::Slider::new(&mut scale, range)
        .logarithmic(true)
        .max_decimals(1)
        .suffix("%")
        .text("Ukuran motif");
    if ui.add(slider).changed() {
        layer.scale = (scale / 100.0).clamp(*MAP_SCALE.start(), *MAP_SCALE.end());
    }
    percent(ui, &mut layer.strength, MAX_NORMAL_STRENGTH, "Ketebalan");
    if glossy {
        percent(ui, &mut layer.gloss, 1.0, "Kilap kain");
    }
}

/// Pilihan satu panel: ikut semua panel, tanpa kain, atau kain sendiri.
#[derive(Clone, PartialEq)]
enum Choice {
    Shared,
    None,
    Fabric(String),
}

/// Daftar kain; `shared` menambahkan pilihan "Ikut semua panel".
fn fabric_box(
    ui: &mut egui::Ui,
    catalog: &Catalog,
    current: &Choice,
    shared: bool,
    swatches: &Swatches,
) -> Option<Choice> {
    let name = |id: &str| {
        catalog.get(id).map_or_else(
            || "Kain tidak ditemukan".to_owned(),
            |f| f.fabric.name.clone(),
        )
    };
    let text = match current {
        Choice::Shared => "Ikut semua panel".to_owned(),
        Choice::None => "Tanpa kain".to_owned(),
        Choice::Fabric(id) => name(id),
    };
    let mut list: Vec<_> = catalog.values().filter(|f| !f.fabric.archived).collect();
    list.sort_by_key(|f| f.fabric.name.to_lowercase());
    let mut chosen = None;
    egui::ComboBox::from_id_salt("fabric")
        .selected_text(text)
        .width(150.0)
        .show_ui(ui, |ui| {
            let mut option = |ui: &mut egui::Ui, value: Choice, label: &str| {
                if ui.selectable_label(*current == value, label).clicked() {
                    chosen = Some(value);
                }
            };
            if shared {
                option(ui, Choice::Shared, "Ikut semua panel");
            }
            option(ui, Choice::None, "Tanpa kain");
            for files in &list {
                let value = Choice::Fabric(files.fabric.id.clone());
                ui.horizontal(|ui| {
                    swatch(ui, swatches, &files.fabric.id, 20.0);
                    option(ui, value, &files.fabric.name);
                });
            }
        });
    chosen.filter(|c| c != current)
}

fn swatch(ui: &mut egui::Ui, swatches: &Swatches, id: &str, side: f32) {
    let size = egui::vec2(side, side);
    match swatches.get(id).and_then(Option::as_ref) {
        Some(texture) => {
            ui.add(egui::Image::new((texture.id(), size)));
        }
        None => ui.add_space(side),
    }
}

fn glossy(catalog: &Catalog, layer: &FabricLayer) -> bool {
    catalog
        .get(&layer.fabric)
        .is_some_and(|f| f.roughness.is_some())
}

fn fabric_controls(
    ui: &mut egui::Ui,
    material: &mut Material,
    (catalog, swatches): (&Catalog, &Swatches),
    panels: &[String],
    has_normal: bool,
) {
    if catalog.values().all(|f| f.fabric.archived) {
        widgets::muted(
            ui,
            "Library kain masih kosong. Admin mengimpornya lewat Template → Library Kain.",
        );
    }
    widgets::title(ui, "Semua panel");
    let current = match &material.fabric {
        Some(layer) => Choice::Fabric(layer.fabric.clone()),
        None => Choice::None,
    };
    ui.push_id("all", |ui| {
        if let Some(choice) = fabric_box(ui, catalog, &current, false, swatches) {
            material.fabric = match choice {
                Choice::Fabric(id) => catalog.get(&id).map(|f| f.fabric.layer()),
                _ => None,
            };
        }
        if let Some(layer) = &mut material.fabric {
            swatch(ui, swatches, &layer.fabric, 96.0);
            let glossy = glossy(catalog, layer);
            layer_controls(ui, layer, glossy);
            if !glossy {
                widgets::muted(
                    ui,
                    "Kilap (gloss) tersedia untuk kain yang punya peta roughness.",
                );
            }
        }
    });
    ui.add_space(6.0);
    widgets::title(ui, "Per panel");
    for panel in panels {
        ui.push_id(panel, |ui| {
            let own = material.panel(panel).map(|p| p.layer.clone());
            let current = match &own {
                None => Choice::Shared,
                Some(None) => Choice::None,
                Some(Some(layer)) => Choice::Fabric(layer.fabric.clone()),
            };
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(104.0, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(104.0);
                        ui.add(egui::Label::new(panel).truncate());
                    },
                );
                if let Some(choice) = fabric_box(ui, catalog, &current, true, swatches) {
                    let layer = match choice {
                        Choice::Shared => None,
                        Choice::None => Some(None),
                        Choice::Fabric(id) => Some(catalog.get(&id).map(|f| f.fabric.layer())),
                    };
                    material.set_panel(panel, layer);
                }
            });
            if let Some(Some(mut layer)) = material.panel(panel).map(|p| p.layer.clone()) {
                let glossy = glossy(catalog, &layer);
                ui.indent("own", |ui| layer_controls(ui, &mut layer, glossy));
                material.set_panel_layer(panel, layer);
            }
        });
    }
    ui.add_space(6.0);
    widgets::title(ui, "Model");
    if has_normal {
        percent(
            ui,
            &mut material.normal_strength,
            MAX_NORMAL_STRENGTH,
            "Detail jahitan",
        );
    }
    percent(ui, &mut material.roughness, 1.0, "Kekasaran dasar");
    // Warna jahitan punya panel dan reset sendiri.
    let plain = Material {
        stitches: material.stitches.clone(),
        inner: material.inner,
        ..Material::default()
    };
    if *material != plain && ui.button("Lepas semua pengaturan kain").clicked() {
        *material = plain;
    }
}

/// Area kanvas yang tampil pada frame ini.
#[derive(Default)]
pub struct Canvases {
    pub flat: Option<egui::Response>,
    pub model: Option<egui::Response>,
}

pub const LOOKS: [(View, &str); 9] = [
    (View::Front, "Depan"),
    (View::Back, "Belakang"),
    (View::Side, "Samping kiri"),
    (View::OtherSide, "Samping kanan"),
    (View::FrontLeft, "3/4 depan kiri"),
    (View::FrontRight, "3/4 depan kanan"),
    (View::BackLeft, "3/4 belakang kiri"),
    (View::BackRight, "3/4 belakang kanan"),
    (View::Top, "Atas"),
];

const THREADS: [(&str, [u8; 3]); 5] = [
    ("Putih", [245, 245, 245]),
    ("Hitam", [15, 15, 15]),
    ("Merah", [200, 20, 35]),
    ("Biru", [20, 70, 200]),
    ("Kuning", [250, 205, 0]),
];

fn stitch_controls(ui: &mut egui::Ui, material: &mut Material, groups: &[stitch::Group]) {
    if groups.is_empty() {
        widgets::muted(
            ui,
            "Model ini tidak punya material atau mesh jahitan terpisah, jadi warna benang tidak \
             bisa diubah tanpa ikut mengubah kain.",
        );
        return;
    }
    for (number, group) in groups.iter().enumerate() {
        ui.push_id(("stitch", number), |ui| {
            let title = if groups.len() == 1 {
                "Benang jahit".to_owned()
            } else {
                format!("Benang jahit {}", number + 1)
            };
            widgets::title(ui, &title);
            let how = if group.by_name {
                "nama"
            } else {
                "geometri halus"
            };
            widgets::muted(ui, format!("{} · dikenali dari {how}", group.name));
            let chosen = material.stitch(&group.name);
            let mut own = chosen.is_some();
            if ui.checkbox(&mut own, "Warna sendiri").changed() {
                material.set_stitch(&group.name, own.then_some(THREADS[0].1));
            }
            ui.horizontal_wrapped(|ui| {
                for (name, [r, g, b]) in THREADS {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    let p = theme::palette(ui);
                    let selected = chosen == Some([r, g, b]);
                    let ring = if selected { p.accent } else { p.border };
                    let width: f32 = if selected { 3.0 } else { 1.0 };
                    ui.painter().rect(
                        rect,
                        3,
                        Color32::from_rgb(r, g, b),
                        egui::Stroke::new(width, ring),
                        egui::StrokeKind::Inside,
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name)
                    });
                    if response.on_hover_text(name).clicked() {
                        material.set_stitch(&group.name, Some([r, g, b]));
                    }
                }
                let mut custom = material.stitch(&group.name).unwrap_or(THREADS[0].1);
                if ui
                    .color_edit_button_srgb(&mut custom)
                    .on_hover_text("Warna lain")
                    .changed()
                {
                    material.set_stitch(&group.name, Some(custom));
                }
            });
            if ui
                .add_enabled(
                    chosen.is_some(),
                    egui::Button::new("Reset ke bawaan template"),
                )
                .clicked()
            {
                material.set_stitch(&group.name, None);
            }
            ui.add_space(4.0);
        });
    }
}

/// Garis tepi pulau UV di atas kertas putih.
fn uv_preview(ui: &mut egui::Ui, outline: &[[[f32; 2]; 2]]) {
    let side = ui.available_width().min(300.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let at = |p: [f32; 2]| rect.min + egui::vec2(p[0] * side, p[1] * side);
    let ink = egui::Stroke::new(1.0_f32, Color32::from_gray(40));
    for &[a, b] in outline {
        painter.line_segment([at(a), at(b)], ink);
    }
}
