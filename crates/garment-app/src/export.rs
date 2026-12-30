//! Layar "Ekspor Gambar": ambil tampak dari beberapa project, susun di atas latar, ekspor.
use crate::{
    compose::{self, Background, Kind, Layer, Note, Scene},
    icons::Icon,
    model::ModelView,
    studio::Studio,
    theme,
    video::Video,
    view3d::View3d,
    widgets,
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};
use garment_core::{studio::StudioData, templates::Category};
use garment_mesh::camera::View;
use image::RgbaImage;
use rfd::FileDialog;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

const RENDER_SIDE: u32 = 3072;
/// Ukuran hasil bila tanpa latar gambar. Perbandingannya sama, jadi susunan tidak bergeser.
const SIZES: [(&str, [u32; 2]); 3] = [
    ("Standar", compose::DEFAULT_CANVAS),
    ("Besar", [3000, 2850]),
    ("Sangat besar", [4000, 3800]),
];
/// Sisi latar terpanjang; lebih besar dari ini diperkecil.
const CANVAS_LIMIT: u32 = 6000;
const PREVIEW_LIMIT: u32 = 2048;
const VIEWS: [(View, &str); 8] = [
    (View::Front, "Depan"),
    (View::Back, "Belakang"),
    (View::Side, "Samping kiri"),
    (View::OtherSide, "Samping kanan"),
    (View::FrontLeft, "3/4 depan kiri"),
    (View::FrontRight, "3/4 depan kanan"),
    (View::BackLeft, "3/4 belakang kiri"),
    (View::BackRight, "3/4 belakang kanan"),
];

struct Job {
    name: String,
    data: StudioData,
    views: VecDeque<usize>,
    started: Option<Instant>,
}

struct Item {
    layer: Layer,
    texture: TextureHandle,
    shadow: TextureHandle,
}

struct Picture {
    image: Arc<RgbaImage>,
    texture: TextureHandle,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Layer(usize),
    Note,
}

pub struct Export {
    folder: PathBuf,
    model: ModelView,
    view: View3d,
    jobs: VecDeque<Job>,
    items: Vec<Item>,
    selected: Option<usize>,
    drag: Option<Drag>,
    views: [bool; 8],
    background: Option<Picture>,
    color: [u8; 3],
    transparent_png: bool,
    /// Indeks `SIZES`.
    size: usize,
    shadow: bool,
    note: Note,
    /// Gambar catatan terakhir, dibuat ulang hanya bila isinya berubah.
    note_texture: Option<(Note, [u32; 2], [u32; 2], TextureHandle)>,
    quality: u8,
    video: Video,
    saving: Option<mpsc::Receiver<Result<String, String>>>,
    message: String,
}

fn texture(ctx: &egui::Context, name: &str, image: &RgbaImage) -> TextureHandle {
    let (w, h) = image.dimensions();
    let small;
    let image = if w.max(h) > PREVIEW_LIMIT {
        let scale = PREVIEW_LIMIT as f32 / w.max(h) as f32;
        let size = |v: u32| ((v as f32 * scale) as u32).max(1);
        small = image::imageops::thumbnail(image, size(w), size(h));
        &small
    } else {
        image
    };
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR)
}

fn open_image(path: &Path) -> anyhow::Result<RgbaImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    Ok(reader.decode()?.into_rgba8())
}

/// Gambar pada empat sudut bebas, agar putaran dan balik terlihat seperti hasil ekspor.
fn picture(texture: &TextureHandle, points: [Pos2; 4], flip: [bool; 2]) -> egui::Shape {
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for (point, (u, v)) in points
        .into_iter()
        .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
    {
        let u = if flip[0] { 1.0 - u } else { u };
        let v = if flip[1] { 1.0 - v } else { v };
        mesh.vertices.push(egui::epaint::Vertex {
            pos: point,
            uv: egui::pos2(u, v),
            color: Color32::WHITE,
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    egui::Shape::mesh(mesh)
}

/// Kotak W, H, X, Y, sudut, dan balik untuk satu gambar di mockup; satuannya piksel hasil.
fn transform_controls(ui: &mut egui::Ui, layer: &mut Layer, canvas: [u32; 2]) {
    let [x, y, w, h] = layer.rect(canvas);
    let field = |ui: &mut egui::Ui, label: &str, value: &mut f32, suffix: &str| {
        let name = ui.label(label);
        let drag = egui::DragValue::new(value)
            .speed(1.0)
            .max_decimals(0)
            .suffix(suffix);
        ui.add(drag).labelled_by(name.id).changed()
    };
    egui::Grid::new("transform").num_columns(4).show(ui, |ui| {
        let (mut width, mut left) = (w, x);
        if field(ui, "W", &mut width, " px") {
            layer.set_width(canvas, width);
        }
        if field(ui, "X", &mut left, " px") {
            layer.set_position(canvas, [left, y]);
        }
        ui.end_row();
        let (mut height, mut top) = (h, y);
        if field(ui, "H", &mut height, " px") {
            layer.set_height(canvas, height);
        }
        if field(ui, "Y", &mut top, " px") {
            layer.set_position(canvas, [layer.rect(canvas)[0], top]);
        }
        ui.end_row();
    });
    ui.checkbox(&mut layer.locked, "Kunci rasio W/H");
    ui.horizontal(|ui| {
        let name = ui.label("Sudut");
        let angle = egui::DragValue::new(&mut layer.angle)
            .speed(0.5)
            .range(-180.0..=180.0)
            .max_decimals(1)
            .suffix("°");
        ui.add(angle).labelled_by(name.id);
    });
    ui.horizontal(|ui| {
        ui.toggle_value(&mut layer.flip[0], "Balik ↔");
        ui.toggle_value(&mut layer.flip[1], "Balik ↕");
    });
    if ui.button("Reset transformasi").clicked() {
        layer.reset_transform();
    }
}

fn image_dialog() -> FileDialog {
    FileDialog::new().add_filter("Gambar", &["png", "jpg", "jpeg"])
}

fn write(path: &Path, image: RgbaImage, jpeg: Option<u8>) -> anyhow::Result<()> {
    let partial = path.with_extension("part");
    let result = (|| -> anyhow::Result<()> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&partial)?);
        match jpeg {
            Some(quality) => {
                let rgb = image::DynamicImage::ImageRgba8(image).into_rgb8();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
                    .encode_image(&rgb)?;
            }
            None => image.write_to(&mut out, image::ImageFormat::Png)?,
        }
        out.into_inner()?.sync_all()?;
        std::fs::rename(&partial, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

impl Export {
    pub fn new(data: &Path) -> Self {
        Self {
            folder: data.join("Export"),
            model: ModelView::default(),
            view: View3d::default(),
            jobs: VecDeque::new(),
            items: Vec::new(),
            selected: None,
            drag: None,
            views: [true, true, false, false, false, false, false, false],
            background: None,
            color: [232, 234, 238],
            transparent_png: false,
            size: 0,
            shadow: true,
            note: Note::default(),
            note_texture: None,
            quality: 92,
            video: Video::new(data.join("Export")),
            saving: None,
            message: String::new(),
        }
    }

    fn background_file(&self) -> PathBuf {
        self.folder.join("latar")
    }

    /// Pasang latar yang terakhir dipakai.
    pub fn restore_background(&mut self, ctx: &egui::Context) {
        let file = self.background_file();
        if self.background.is_none() && file.is_file() {
            match open_image(&file) {
                Ok(image) => self.set_background(ctx, image),
                Err(e) => self.message = format!("Latar tersimpan tidak bisa dibuka: {e:#}"),
            }
        }
    }

    fn set_background(&mut self, ctx: &egui::Context, mut image: RgbaImage) {
        let longest = image.width().max(image.height());
        if longest > CANVAS_LIMIT {
            let scale = CANVAS_LIMIT as f32 / longest as f32;
            let size = |v: u32| ((v as f32 * scale) as u32).max(1);
            let (w, h) = (size(image.width()), size(image.height()));
            image = image::imageops::resize(&image, w, h, image::imageops::FilterType::Lanczos3);
        }
        self.background = Some(Picture {
            texture: texture(ctx, "latar", &image),
            image: Arc::new(image),
        });
    }

    fn pick_background(&mut self, ctx: &egui::Context) {
        let Some(path) = image_dialog().pick_file() else {
            return;
        };
        match open_image(&path) {
            Ok(image) => {
                self.set_background(ctx, image);
                let kept = std::fs::create_dir_all(&self.folder)
                    .and_then(|()| std::fs::copy(&path, self.background_file()));
                self.message = match kept {
                    Ok(_) => "Latar dipasang".into(),
                    Err(e) => format!("Latar dipakai, tetapi tidak bisa disimpan: {e}"),
                };
            }
            Err(e) => self.message = format!("Gambar tidak bisa dibuka: {e:#}"),
        }
    }

    fn canvas(&self) -> [u32; 2] {
        self.background
            .as_ref()
            .map_or(SIZES[self.size].1, |b| [b.image.width(), b.image.height()])
    }

    fn push(&mut self, ctx: &egui::Context, layer: Layer) {
        let texture_ = texture(ctx, "layer", &layer.image);
        let shadow = texture(ctx, "bayangan", &layer.shadow);
        self.items.push(Item {
            layer,
            texture: texture_,
            shadow,
        });
        self.arrange();
    }

    fn arrange(&mut self) {
        let canvas = self.canvas();
        let mut layers: Vec<Layer> = self.items.iter().map(|i| i.layer.clone()).collect();
        compose::arrange(&mut layers, canvas);
        // Samakan urutan item dengan urutan layer hasil susunan.
        let mut items = std::mem::take(&mut self.items);
        for layer in layers {
            if let Some(i) = items
                .iter()
                .position(|i| Arc::ptr_eq(&i.layer.image, &layer.image))
            {
                let mut item = items.remove(i);
                item.layer = layer;
                self.items.push(item);
            }
        }
        self.selected = None;
    }

    fn add_project(&mut self, name: &str, data: StudioData) {
        let views: VecDeque<usize> = (0..VIEWS.len()).filter(|&i| self.views[i]).collect();
        if views.is_empty() {
            self.message = "Centang minimal satu tampak".into();
            return;
        }
        self.message.clear();
        self.jobs.push_back(Job {
            name: name.to_owned(),
            data,
            views,
            started: None,
        });
    }

    fn add_file(&mut self) {
        let Some(path) = FileDialog::new()
            .add_filter("Garment Studio", &["gstudio"])
            .pick_file()
        else {
            return;
        };
        match garment_core::load(&path) {
            Ok(project) => match project.studio {
                Some(data) => self.add_project(&project.name, data),
                None => self.message = "Project pola 2D tidak punya model 3D".into(),
            },
            Err(e) => self.message = format!("Project tidak bisa dibuka: {e:#}"),
        }
    }

    fn add_picture(&mut self, ctx: &egui::Context) {
        let Some(path) = image_dialog().pick_file() else {
            return;
        };
        match open_image(&path) {
            Ok(image) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "gambar".into());
                self.push(ctx, Layer::new(name, Kind::Picture, image, 0.4));
            }
            Err(e) => self.message = format!("Gambar tidak bisa dibuka: {e:#}"),
        }
    }

    /// Kerjakan satu render antrean per frame.
    fn work(&mut self, ctx: &egui::Context, studio: &Studio) {
        let Some(job) = self.jobs.front_mut() else {
            if !self.model.empty() {
                // Selesai; lepaskan memori model.
                self.model.clear();
            }
            return;
        };
        if job.started.is_none() {
            match studio.source(&job.data) {
                Ok(source) => {
                    self.model.load(
                        ctx,
                        source.model,
                        source.maps,
                        Some(source.cache),
                        source.fit,
                    );
                    job.started = Some(Instant::now());
                }
                Err(e) => {
                    self.message = format!("{}: {e:#}", job.name);
                    self.jobs.pop_front();
                    return;
                }
            }
        }
        self.model.set_color(job.data.color);
        self.model.set_catalog(studio.catalog());
        self.model.set_material(job.data.material.clone());
        self.model.set_artwork(job.data.artwork.as_ref());
        self.model.set_stickers(&job.data.stickers);
        let Some(&index) = job.views.front() else {
            self.jobs.pop_front();
            ctx.request_repaint();
            return;
        };
        let (view, label) = VIEWS[index];
        let result = self
            .view
            .render_image(ctx, &mut self.model, view, RENDER_SIDE);
        let timed_out = job
            .started
            .is_some_and(|s| s.elapsed() > Duration::from_secs(180));
        match result {
            None if !timed_out => {}
            None => {
                self.message = format!("{}: render terlalu lama, dibatalkan", job.name);
                self.jobs.pop_front();
            }
            Some(Err(e)) => {
                self.message = format!("{}: {e}", job.name);
                self.jobs.pop_front();
            }
            Some(Ok(image)) => {
                let kind = match job.data.category {
                    Category::Pants | Category::Shorts => Kind::Bottom,
                    _ => Kind::Top,
                };
                let height_cm = self.model.model().map_or(70.0, |m| m.size_cm[1]);
                let height = (height_cm * compose::PER_CM).clamp(0.1, 0.9);
                let pose = job.data.pose.as_ref();
                let pose = pose.map_or_else(String::new, |p| format!(" — {}", p.name));
                let name = format!("{} · {label}{pose}", job.name);
                job.views.pop_front();
                if job.views.is_empty() {
                    self.jobs.pop_front();
                }
                self.push(ctx, Layer::new(name, kind, image, height));
                ctx.request_repaint();
            }
        }
    }

    fn scene(&self, png: bool) -> Scene {
        let background = match &self.background {
            _ if png && self.transparent_png => Background::Transparent,
            Some(p) => Background::Picture(p.image.clone()),
            None => Background::Color(self.color),
        };
        Scene {
            canvas: self.canvas(),
            background,
            layers: self.items.iter().map(|i| i.layer.clone()).collect(),
            shadow: self.shadow,
            note: self.note.clone(),
        }
    }

    fn save(&mut self, ctx: &egui::Context, png: bool) {
        let (extension, label) = if png { ("png", "PNG") } else { ("jpg", "JPEG") };
        let Some(mut path) = FileDialog::new()
            .add_filter(label, &[extension])
            .set_file_name(format!("mockup.{extension}"))
            .save_file()
        else {
            return;
        };
        let matches = path.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case(extension) || (!png && e.eq_ignore_ascii_case("jpeg"))
        });
        if !matches {
            path.as_mut_os_string().push(format!(".{extension}"));
        }
        let scene = self.scene(png);
        let quality = (!png).then_some(self.quality);
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let [w, h] = scene.canvas;
            let image = compose::compose(&scene);
            let result = write(&path, image, quality)
                .map(|()| format!("Tersimpan {w}×{h}: {}", path.display()))
                .map_err(|e| format!("Gagal menyimpan: {e:#}"));
            if let Err(e) = &result {
                log::error!("{e}");
            }
            let _ = send.send(result);
            ctx.request_repaint();
        });
        self.saving = Some(receive);
        self.message = "Menyimpan…".into();
    }

    /// Video tetap dikerjakan walau pengguna pindah layar.
    pub fn tick(&mut self, ctx: &egui::Context, studio: &Studio) {
        self.video.work(ctx, studio);
    }

    /// `open` adalah project 3D pada tab yang sedang terbuka.
    pub fn show(&mut self, ctx: &egui::Context, studio: &Studio, open: &[(String, &StudioData)]) {
        if let Some(receive) = &self.saving {
            if let Ok(result) = receive.try_recv() {
                self.message = result.unwrap_or_else(|e| e);
                self.saving = None;
            }
        }
        self.work(ctx, studio);
        egui::SidePanel::left("export_sources")
            .default_width(250.0)
            .width_range(220.0..=360.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.sources(ui, open));
            });
        egui::SidePanel::right("export_settings")
            .default_width(280.0)
            .width_range(250.0..=380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.settings(ui, open));
            });
        let fill = theme::of(ctx.style().visuals.dark_mode).canvas;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill).inner_margin(12))
            .show(ctx, |ui| {
                if self.video.previewing() {
                    self.video.stage(ui, studio);
                } else {
                    self.stage(ui);
                }
            });
    }

    fn sources(&mut self, ui: &mut egui::Ui, open: &[(String, &StudioData)]) {
        widgets::section(ui, "Tampak yang diambil", true, |ui| {
            for (i, (_, label)) in VIEWS.iter().enumerate() {
                ui.checkbox(&mut self.views[i], *label);
            }
        });
        widgets::section(ui, "Tambah ke mockup", true, |ui| {
            if open.is_empty() {
                widgets::muted(ui, "Belum ada project 3D yang terbuka di tab.");
            }
            for (name, data) in open {
                if widgets::button(ui, Icon::Plus, name).clicked() {
                    self.add_project(name, (*data).clone());
                }
            }
            ui.separator();
            if widgets::button(ui, Icon::Plus, "Dari file project…")
                .on_hover_text("Ambil project lain, misalnya celana")
                .clicked()
            {
                self.add_file();
            }
            if widgets::button(ui, Icon::ImportImage, "Gambar PNG/JPG…").clicked() {
                self.add_picture(ui.ctx());
            }
            if let Some(job) = self.jobs.front() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Merender {}…", job.name));
                });
                if ui.button("Batalkan render").clicked() {
                    self.jobs.clear();
                }
            }
        });
        widgets::section(ui, "Isi mockup", true, |ui| {
            if self.items.is_empty() {
                widgets::muted(ui, "Kosong. Tekan nama project di atas.");
            }
            for (i, item) in self.items.iter().enumerate().rev() {
                let chosen = self.selected == Some(i);
                if ui.selectable_label(chosen, &item.layer.label).clicked() {
                    self.selected = Some(i);
                }
            }
            if let Some(i) = self.selected.filter(|&i| i < self.items.len()) {
                ui.separator();
                let canvas = self.canvas();
                transform_controls(ui, &mut self.items[i].layer, canvas);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Ke depan").clicked() && i + 1 < self.items.len() {
                        self.items.swap(i, i + 1);
                        self.selected = Some(i + 1);
                    } else if ui.button("Ke belakang").clicked() && i > 0 {
                        self.items.swap(i, i - 1);
                        self.selected = Some(i - 1);
                    } else if ui.button("Hapus").clicked() {
                        self.items.remove(i);
                        self.selected = None;
                    }
                });
            }
            if !self.items.is_empty() && ui.button("Susun otomatis").clicked() {
                self.arrange();
            }
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui, open: &[(String, &StudioData)]) {
        widgets::section(ui, "Video animasi (MP4)", true, |ui| {
            self.video.ui(ui, open);
        });
        widgets::section(ui, "Latar", true, |ui| {
            if widgets::button(ui, Icon::ImportImage, "Unggah latar…").clicked() {
                self.pick_background(ui.ctx());
            }
            let [w, h] = self.canvas();
            if self.background.is_some() {
                widgets::muted(ui, format!("Ukuran hasil mengikuti latar: {w}×{h}"));
                if ui.button("Lepas latar").clicked() {
                    self.background = None;
                    let _ = std::fs::remove_file(self.background_file());
                }
            } else {
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut self.color);
                    ui.label("Warna polos");
                });
                egui::ComboBox::from_label("Resolusi")
                    .selected_text(format!("{} · {w}×{h}", SIZES[self.size].0))
                    .show_ui(ui, |ui| {
                        for (i, (name, [w, h])) in SIZES.iter().enumerate() {
                            let label = format!("{name} · {w}×{h}");
                            ui.selectable_value(&mut self.size, i, label);
                        }
                    });
            }
            ui.checkbox(&mut self.shadow, "Bayangan lembut");
        });
        widgets::section(ui, "Catatan (opsional)", true, |ui| {
            ui.checkbox(&mut self.note.enabled, "Tampilkan catatan");
            if self.note.enabled {
                let field = egui::TextEdit::multiline(&mut self.note.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY);
                ui.add(field);
                let mut size = self.note.size * 100.0;
                if ui
                    .add(egui::Slider::new(&mut size, 1.0..=8.0).text("Ukuran huruf"))
                    .changed()
                {
                    self.note.size = size / 100.0;
                }
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut self.note.color);
                    ui.label("Warna");
                });
                widgets::muted(ui, "Seret catatan di gambar untuk memindahkannya.");
            }
        });
        widgets::section(ui, "Ekspor", true, |ui| {
            let ready = self.jobs.is_empty()
                && self.saving.is_none()
                && (!self.items.is_empty() || self.background.is_some());
            ui.add(egui::Slider::new(&mut self.quality, 60..=100).text("Kualitas JPEG"));
            if widgets::primary(ui, Icon::Save, "Ekspor JPEG…", ready).clicked() {
                self.save(ui.ctx(), false);
            }
            ui.checkbox(&mut self.transparent_png, "PNG tanpa latar");
            if ui
                .add_enabled_ui(ready, |ui| widgets::button(ui, Icon::Save, "Ekspor PNG…"))
                .inner
                .clicked()
            {
                self.save(ui.ctx(), true);
            }
            if !self.message.is_empty() {
                widgets::muted(ui, self.message.clone());
            }
        });
    }

    fn stage(&mut self, ui: &mut egui::Ui) {
        let canvas = self.canvas();
        let available = ui.available_size().max(Vec2::splat(64.0));
        let (area, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        let scale = (area.width() / canvas[0] as f32).min(area.height() / canvas[1] as f32);
        let page = Rect::from_center_size(
            area.center(),
            Vec2::new(canvas[0] as f32, canvas[1] as f32) * scale,
        );
        let screen = |[x, y, w, h]: [f32; 4]| {
            Rect::from_min_size(page.min + Vec2::new(x, y) * scale, Vec2::new(w, h) * scale)
        };
        let painter = ui.painter_at(page);
        let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
        match &self.background {
            Some(b) => {
                painter.image(b.texture.id(), page, uv, Color32::WHITE);
            }
            None => {
                let [r, g, b] = self.color;
                painter.rect_filled(page, 0.0, Color32::from_rgb(r, g, b));
            }
        }
        let to_screen = |p: [f32; 2]| page.min + Vec2::new(p[0], p[1]) * scale;
        for item in &self.items {
            let layer = &item.layer;
            let paint = |texture: &TextureHandle, rect: [f32; 4]| {
                let points = compose::corners(rect, layer.angle).map(to_screen);
                painter.add(picture(texture, points, layer.flip));
            };
            if self.shadow && layer.kind != Kind::Picture {
                paint(&item.shadow, layer.shadow_rect(canvas));
            }
            paint(&item.texture, layer.rect(canvas));
        }

        let stale = self
            .note_texture
            .as_ref()
            .is_none_or(|(n, c, ..)| *n != self.note || *c != canvas);
        if stale {
            self.note_texture = self.note.render(canvas).map(|image| {
                let size = [image.width(), image.height()];
                let handle = texture(ui.ctx(), "catatan", &image);
                (self.note.clone(), canvas, size, handle)
            });
        }
        let mut note_rect = None;
        if let Some((note, _, [w, h], handle)) = &self.note_texture {
            let rect = screen([
                note.position[0] * canvas[0] as f32,
                note.position[1] * canvas[1] as f32,
                *w as f32,
                *h as f32,
            ]);
            painter.image(handle.id(), rect, uv, Color32::WHITE);
            note_rect = Some(rect);
        }

        let to_canvas = |p: Pos2| {
            let v = (p - page.min) / scale;
            [v.x, v.y]
        };
        let pressed = response.drag_started() || response.clicked();
        if let Some(pointer) = response.interact_pointer_pos().filter(|_| pressed) {
            // Saat seret baru dikenali, pointer sudah bergeser dari titik tekan.
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
            self.drag = if note_rect.is_some_and(|r| r.contains(origin)) {
                Some(Drag::Note)
            } else {
                let point = to_canvas(origin);
                self.items
                    .iter()
                    .rposition(|i| i.layer.hit(canvas, point))
                    .map(Drag::Layer)
            };
            self.selected = match self.drag {
                Some(Drag::Layer(i)) => Some(i),
                _ => None,
            };
        }
        if response.dragged() {
            let delta = response.drag_delta() / scale;
            let (dx, dy) = (delta.x / canvas[0] as f32, delta.y / canvas[1] as f32);
            match self.drag {
                Some(Drag::Note) => {
                    let p = &mut self.note.position;
                    *p = [(p[0] + dx).clamp(0.0, 0.98), (p[1] + dy).clamp(0.0, 0.98)];
                }
                Some(Drag::Layer(i)) => {
                    if let Some(item) = self.items.get_mut(i) {
                        let c = &mut item.layer.center;
                        *c = [(c[0] + dx).clamp(0.0, 1.0), (c[1] + dy).clamp(0.0, 1.0)];
                    }
                }
                None => {}
            }
        }
        if response.drag_stopped() {
            self.drag = None;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                if let Some(item) = self.selected.and_then(|i| self.items.get_mut(i)) {
                    let height = item.layer.height * (scroll * 0.001).exp();
                    item.layer.height = height.clamp(0.05, 1.5);
                }
            }
        }
        if let Some(item) = self.selected.and_then(|i| self.items.get(i)) {
            let color = theme::of(ui.visuals().dark_mode).primary;
            let points = compose::corners(item.layer.rect(canvas), item.layer.angle)
                .map(|p| page.min + Vec2::new(p[0], p[1]) * scale);
            ui.painter_at(area).add(egui::Shape::closed_line(
                points.to_vec(),
                Stroke::new(1.0_f32, color),
            ));
        }
        if self.items.is_empty() {
            painter.text(
                page.center(),
                egui::Align2::CENTER_CENTER,
                "Tambahkan project dari panel kiri",
                egui::FontId::proportional(15.0),
                Color32::from_rgb(110, 114, 122),
            );
        }
    }
}
