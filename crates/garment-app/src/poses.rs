//! Manajer pose (admin): pilih model per preset, periksa UV, pratinjau, lalu terbitkan sebagai
//! versi template baru.
use crate::{
    icons::Icon,
    model::{Maps, ModelView},
    theme,
    view3d::View3d,
    widgets,
};
use eframe::egui::{self, RichText};
use garment_core::studio::Material;
use garment_core::templates::{
    Asset, GarmentTemplate, PoseInput, PoseModel, PoseSource, Source, TemplateStore, POSE_PRESETS,
};
use garment_mesh::{
    fbx, import, inspect,
    variant::{self, Compatibility, Fit},
};
use rfd::FileDialog;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, OnceLock},
};

const THUMBNAIL_SIDE: usize = 256;

type Base = Arc<OnceLock<Result<fbx::Model, String>>>;
/// Jumlah tulang model bawaan; `None` bila tidak ada skinning.
type RigReport = Arc<OnceLock<Result<Option<usize>, String>>>;

struct Checked {
    compatibility: Compatibility,
    fit: Fit,
    thumbnail: Vec<u8>,
}

enum Check {
    /// Sudah diterbitkan sebelumnya.
    Published(Vec<String>),
    Running(mpsc::Receiver<Result<Checked, String>>),
    Done(Checked),
    Failed(String),
}

struct File {
    path: PathBuf,
    /// Dipilih pada sesi ini; `false` berarti file dari versi sebelumnya.
    new: bool,
    fit: Fit,
    check: Check,
}

struct Slot {
    id: &'static str,
    label: &'static str,
    name: String,
    enabled: bool,
    file: Option<File>,
    thumbnail: Option<PathBuf>,
}

/// Apa yang terjadi setelah panel digambar.
pub enum Outcome {
    Open,
    Cancel,
    /// Pesan untuk status bar.
    Saved(String),
}

pub struct PoseManager {
    template: String,
    name: String,
    version: u32,
    color: [u8; 3],
    default_name: String,
    material: Material,
    base_path: PathBuf,
    maps: Maps,
    base: Base,
    rig: RigReport,
    slots: Vec<Slot>,
    /// `None` berarti pose bawaan.
    shown: Option<usize>,
    pub view: View3d,
    model: ModelView,
    loaded: bool,
    accepted: bool,
    error: Option<String>,
}

/// Baca, bandingkan, dan buat thumbnail; dijalankan di thread latar.
fn check(
    base: Base,
    base_path: PathBuf,
    path: PathBuf,
    color: [u8; 3],
    uv_set: u32,
) -> Result<Checked, String> {
    let read = |p: &Path| -> Result<fbx::Model, String> {
        let size = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
        if size > crate::model::MAX_FILE_BYTES {
            return Err("File model terlalu besar (maksimum 400 MB)".into());
        }
        let mut model = import::parse(&std::fs::read(p).map_err(|e| e.to_string())?)?;
        model.use_uv_set(uv_set as usize)?;
        Ok(model)
    };
    let base = base
        .get_or_init(|| read(&base_path))
        .as_ref()
        .map_err(|e| format!("Model bawaan tidak bisa dibaca: {e}"))?;
    let mut model = read(&path)?;
    let compatibility = variant::compare(base, &model);
    let fit = variant::fit(base, &model);
    let pixels = inspect::thumbnail(&model, THUMBNAIL_SIDE, color);
    fit.apply(&mut model);
    let side = THUMBNAIL_SIDE as u32;
    let mut thumbnail = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(side, side, pixels)
        .ok_or("Thumbnail gagal dibuat")?
        .write_to(&mut thumbnail, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Checked {
        compatibility,
        fit,
        thumbnail: thumbnail.into_inner(),
    })
}

impl PoseManager {
    pub fn open(store: &TemplateStore, template: &GarmentTemplate) -> anyhow::Result<Self> {
        let version = template
            .latest()
            .ok_or_else(|| anyhow::anyhow!("Template tidak punya versi"))?;
        let id = &template.id;
        let base_path = store
            .asset(id, version.number, Asset::Model)?
            .ok_or_else(|| anyhow::anyhow!("Versi tidak punya model"))?;
        let report = RigReport::default();
        let (result, path) = (report.clone(), base_path.clone());
        std::thread::spawn(move || {
            let read = || -> Result<Option<usize>, String> {
                let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
                if size > crate::model::MAX_FILE_BYTES {
                    return Err("File model terlalu besar".into());
                }
                let data = std::fs::read(&path).map_err(|e| e.to_string())?;
                import::bone_count(&data)
            };
            let _ = result.set(read());
        });
        let mut slots = Vec::new();
        for (slot, label) in POSE_PRESETS {
            let pose = version.pose(slot);
            let file = match pose {
                Some(pose) => {
                    let PoseSource::Variant { scale, offset, .. } = pose.source;
                    Some(File {
                        path: store.pose_model(id, version.number, slot)?,
                        new: false,
                        fit: Fit { scale, offset },
                        check: Check::Published(pose.warnings.clone()),
                    })
                }
                None => None,
            };
            slots.push(Slot {
                id: slot,
                label,
                name: pose.map_or_else(|| label.to_owned(), |p| p.name.clone()),
                enabled: pose.is_none_or(|p| p.enabled),
                file,
                thumbnail: None,
            });
        }
        Ok(Self {
            template: id.clone(),
            name: template.name.clone(),
            version: version.number,
            color: version.default_color,
            default_name: version.default_pose_label().to_owned(),
            material: version.material.clone().unwrap_or_default(),
            maps: Maps {
                normal: store.asset(id, version.number, Asset::Normal)?,
                uv_set: version.uv_set,
            },
            base_path,
            base: Arc::default(),
            rig: report,
            slots,
            shown: None,
            view: View3d::default(),
            model: ModelView::default(),
            loaded: false,
            accepted: false,
            error: None,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn show(&mut self, ctx: &egui::Context, slot: Option<usize>) {
        let (path, fit) = match slot.and_then(|i| self.slots[i].file.as_ref()) {
            Some(file) => (file.path.clone(), file.fit),
            None => (self.base_path.clone(), Fit::default()),
        };
        self.shown = slot;
        if self.loaded {
            self.model.swap(ctx, path, self.maps.clone(), None, fit);
        } else {
            self.model.load(ctx, path, self.maps.clone(), None, fit);
            self.loaded = true;
        }
        self.model.set_color(self.color);
        self.model.set_material(self.material.clone());
    }

    fn choose(&mut self, ctx: &egui::Context, index: usize, path: PathBuf) {
        let (send, receive) = mpsc::channel();
        let (base, base_path) = (self.base.clone(), self.base_path.clone());
        let (file, color, repaint) = (path.clone(), self.color, ctx.clone());
        let uv_set = self.maps.uv_set;
        std::thread::spawn(move || {
            let _ = send.send(check(base, base_path, file, color, uv_set));
            repaint.request_repaint();
        });
        self.slots[index].file = Some(File {
            path,
            new: true,
            fit: Fit::default(),
            check: Check::Running(receive),
        });
        self.accepted = false;
        self.error = None;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut ready = None;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(file) = &mut slot.file else { continue };
            let Check::Running(receive) = &file.check else {
                continue;
            };
            match receive.try_recv() {
                Ok(Ok(checked)) => {
                    file.fit = checked.fit;
                    file.check = Check::Done(checked);
                    ready = Some(i);
                }
                Ok(Err(e)) => file.check = Check::Failed(e),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    file.check = Check::Failed("Pemeriksaan gagal".into());
                }
            }
        }
        if let Some(i) = ready {
            self.show(ctx, Some(i));
        }
    }

    /// Alasan belum bisa diterbitkan.
    fn blocked(&self) -> Option<String> {
        let mut warnings = false;
        for slot in &self.slots {
            let Some(file) = &slot.file else { continue };
            if slot.name.trim().is_empty() {
                return Some(format!("Isi nama pose {}", slot.label));
            }
            match &file.check {
                Check::Running(_) => return Some(format!("{} masih diperiksa", slot.label)),
                Check::Failed(_) => {
                    return Some(format!("{}: file tidak bisa dipakai", slot.label))
                }
                Check::Done(c) if !c.compatibility.usable() => {
                    return Some(format!("{}: UV atau skala tidak cocok", slot.label))
                }
                Check::Done(c) => warnings |= !c.compatibility.warnings.is_empty(),
                Check::Published(w) => warnings |= !w.is_empty(),
            }
        }
        (warnings && !self.accepted).then(|| "Centang bahwa peringatan sudah diperiksa".into())
    }

    fn publish(&self, store: &TemplateStore) -> anyhow::Result<String> {
        let mut poses = Vec::new();
        for slot in &self.slots {
            let Some(file) = &slot.file else { continue };
            let chosen = slot.thumbnail.clone().map(Source::File);
            let (warnings, generated) = match &file.check {
                Check::Done(c) => (
                    c.compatibility.warnings.clone(),
                    Some(Source::Bytes("png", c.thumbnail.clone())),
                ),
                Check::Published(w) => (w.clone(), None),
                _ => anyhow::bail!("{} belum diperiksa", slot.label),
            };
            poses.push(PoseInput {
                id: slot.id.to_owned(),
                name: slot.name.clone(),
                enabled: slot.enabled,
                model: if file.new {
                    PoseModel::New(file.path.clone())
                } else {
                    PoseModel::Keep
                },
                thumbnail: chosen.or(generated),
                scale: file.fit.scale,
                offset: file.fit.offset,
                warnings,
            });
        }
        let count = poses.len();
        let template =
            store.publish_poses(&self.template, self.version, &self.default_name, poses)?;
        Ok(format!(
            "“{}” versi {} disimpan dengan {count} pose tambahan",
            template.name,
            template.latest().map_or(self.version, |v| v.number)
        ))
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        if !self.loaded {
            let ctx = ui.ctx().clone();
            self.show(&ctx, None);
        }
        self.view.studio(ui, &mut self.model);
    }

    pub fn dock(&mut self, ctx: &egui::Context, store: &TemplateStore) -> Outcome {
        self.model.poll();
        self.poll(ctx);
        let mut outcome = Outcome::Open;
        let mut show = None;
        let mut pick = None;
        egui::SidePanel::right("pose_dock")
            .default_width(340.0)
            .width_range(300.0..=460.0)
            .show(ctx, |ui| {
                widgets::title(ui, "Kelola pose lengan");
                widgets::muted(ui, format!("{} · dari versi {}", self.name, self.version));
                widgets::muted(
                    ui,
                    "Ekspor tiap pose dari CLO3D sebagai FBX atau GLB dengan pola dan UV yang sama.",
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        widgets::section(ui, "Bawaan (model utama)", true, |ui| {
                            rig_note(ui, self.rig.get());
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.default_name)
                                        .desired_width(160.0)
                                        .char_limit(40),
                                );
                                if ui.selectable_label(self.shown.is_none(), "Lihat").clicked() {
                                    show = Some(None);
                                }
                            });
                        });
                        let shown = self.shown;
                        for (i, slot) in self.slots.iter_mut().enumerate() {
                            slot_ui(ui, i, slot, shown, &mut show, &mut pick);
                        }
                        ui.separator();
                        let has_warnings = self.slots.iter().any(|s| {
                            s.file.as_ref().is_some_and(|f| match &f.check {
                                Check::Done(c) => !c.compatibility.warnings.is_empty(),
                                Check::Published(w) => !w.is_empty(),
                                _ => false,
                            })
                        });
                        if has_warnings {
                            ui.checkbox(&mut self.accepted, "Peringatan sudah saya periksa");
                        }
                        if let Some(error) = self.error.as_deref().or(self.model.message()) {
                            let color = theme::palette(ui).error;
                            widgets::note(ui, Icon::Alert, error, color);
                        }
                        let blocked = self.blocked();
                        ui.horizontal(|ui| {
                            let save = widgets::primary(
                                ui,
                                Icon::Save,
                                "Simpan versi baru",
                                blocked.is_none(),
                            );
                            if save.clicked() {
                                match self.publish(store) {
                                    Ok(message) => outcome = Outcome::Saved(message),
                                    Err(e) => self.error = Some(format!("Gagal menyimpan: {e:#}")),
                                }
                            }
                            if ui.button("Batal").clicked() {
                                outcome = Outcome::Cancel;
                            }
                        });
                        if let Some(reason) = blocked {
                            widgets::muted(ui, reason);
                        }
                        widgets::muted(
                            ui,
                            "Project lama tetap memakai versinya sampai pengguna memilih \
                             versi baru.",
                        );
                    });
            });
        if let Some(slot) = show {
            self.show(ctx, slot);
        }
        if let Some((index, path)) = pick {
            self.choose(ctx, index, path);
        }
        outcome
    }
}

fn slot_ui(
    ui: &mut egui::Ui,
    index: usize,
    slot: &mut Slot,
    shown: Option<usize>,
    show: &mut Option<Option<usize>>,
    pick: &mut Option<(usize, PathBuf)>,
) {
    let mut remove = false;
    widgets::section(ui, slot.label, true, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Pilih model…").clicked() {
                let dialog = FileDialog::new().add_filter("Model 3D", &import::EXTENSIONS);
                if let Some(path) = dialog.pick_file() {
                    *pick = Some((index, path));
                }
            }
            if let Some(file) = &slot.file {
                let ready = matches!(file.check, Check::Done(_) | Check::Published(_));
                let see = egui::Button::new("Lihat").selected(shown == Some(index));
                if ui.add_enabled(ready, see).clicked() {
                    *show = Some(Some(index));
                }
                remove = ui.button("Hapus").clicked();
            }
        });
        let Some(file) = &slot.file else {
            widgets::muted(
                ui,
                "Belum ada file; tombol ini tidak tampil untuk pengguna.",
            );
            return;
        };
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        ui.add(egui::Label::new(RichText::new(name).small()).truncate());
        let success = theme::palette(ui).success;
        let warning = theme::palette(ui).warning;
        let error = theme::palette(ui).error;
        match &file.check {
            Check::Running(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Memeriksa UV…");
                });
            }
            Check::Failed(e) => widgets::note(ui, Icon::Alert, e, error),
            Check::Published(warnings) => {
                widgets::note(ui, Icon::Check, "Sudah diterbitkan", success);
                for text in warnings {
                    widgets::note(ui, Icon::Warning, text, warning);
                }
            }
            Check::Done(c) => {
                if c.compatibility.usable() {
                    let text = if c.compatibility.same_mesh {
                        "UV sama persis"
                    } else {
                        "UV cocok"
                    };
                    widgets::note(ui, Icon::Check, text, success);
                }
                for text in &c.compatibility.errors {
                    widgets::note(ui, Icon::Alert, text, error);
                }
                for text in &c.compatibility.warnings {
                    widgets::note(ui, Icon::Warning, text, warning);
                }
            }
        }
        let label = ui.label("Nama tombol");
        ui.add(
            egui::TextEdit::singleline(&mut slot.name)
                .desired_width(f32::INFINITY)
                .char_limit(40),
        )
        .labelled_by(label.id);
        ui.checkbox(&mut slot.enabled, "Tampilkan ke pengguna");
        ui.horizontal(|ui| {
            if ui.button("Thumbnail…").clicked() {
                if let Some(path) = FileDialog::new()
                    .add_filter("Gambar", &["png", "jpg", "jpeg"])
                    .pick_file()
                {
                    slot.thumbnail = Some(path);
                }
            }
            let text = slot.thumbnail.as_ref().map_or_else(
                || "otomatis".into(),
                |p| p.file_name().unwrap_or_default().to_string_lossy(),
            );
            ui.add(egui::Label::new(text).truncate());
        });
    });
    if remove {
        slot.file = None;
        slot.thumbnail = None;
        if shown == Some(index) {
            *show = Some(None);
        }
    }
}

/// Apa adanya: tulang hanya dilaporkan, belum bisa digerakkan.
fn rig_note(ui: &mut egui::Ui, report: Option<&Result<Option<usize>, String>>) {
    let text = match report {
        None => "Rangka: memeriksa…".to_owned(),
        Some(Ok(None)) => {
            "Rangka: tidak ada. Pose ditambah lewat satu file model per pose.".to_owned()
        }
        Some(Ok(Some(bones))) => format!(
            "Rangka: {bones} tulang terbaca. Menggerakkan tulang belum didukung; tetap pakai satu \
             file model per pose."
        ),
        Some(Err(e)) => format!("Rangka tidak terbaca: {e}"),
    };
    widgets::muted(ui, &text);
}
