//! Viewer baca-saja: rel alat, dok komponen dan properti, serta kanvas.
use crate::design;
use crate::{
    canvas::{layout, shifted, Canvas},
    icons::Icon,
    status_bar, theme,
    toolbar::{self, item, unavailable, Item, Tool},
    view3d::{self, Mode, View3d},
    widgets::{self, Size},
};
use eframe::egui;
use garment_mesh::camera::View;
use garment_pattern::{
    assembly::assemble, geometry, ArtworkAsset, ArtworkInstance, PanelStyle, Piece, PieceCategory,
    Point, Template,
};
use rfd::FileDialog;
use std::{collections::HashMap, io::Cursor};

pub struct Viewer {
    canvas: Canvas,
    selected: Option<usize>,
    /// Komponen yang disembunyikan (indeks).
    hidden: std::collections::HashSet<usize>,
    mode: Mode,
    view3d: View3d,
    undo: Vec<Template>,
    redo: Vec<Template>,
    textures: HashMap<String, egui::TextureHandle>,
    design_message: Option<String>,
    import_error: Option<String>,
    selected_artwork: Option<String>,
}

impl Default for Viewer {
    fn default() -> Self {
        Self {
            canvas: Canvas::default(),
            selected: None,
            hidden: Default::default(),
            mode: Mode::Pattern,
            view3d: View3d::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            textures: HashMap::new(),
            design_message: None,
            import_error: None,
            selected_artwork: None,
        }
    }
}

#[derive(Clone, Copy)]
enum RailAction {
    Use(Tool),
    Show3d,
    Look(View),
    Reset,
    Fit,
}

/// Alat artwork yang belum ada (nonaktif dengan alasannya) dan alat tampilan 3D.
fn planned(mode: Mode) -> [Vec<Item<RailAction>>; 2] {
    macro_rules! later {
        ($icon:ident, $name:literal) => {
            unavailable(
                Icon::$icon,
                concat!($name, " — belum tersedia di versi ini"),
            )
        };
    }
    [
        vec![
            later!(SelectArtwork, "Pilih artwork"),
            later!(ImportImage, "Impor gambar"),
            later!(MoveArtwork, "Pindahkan artwork"),
            later!(Scale, "Skala"),
            later!(Rotate, "Putar artwork"),
            later!(Text, "Teks"),
            later!(Rectangle, "Persegi"),
            later!(Ellipse, "Elips"),
            later!(Fill, "Warna isian"),
        ],
        vec![
            item(
                Icon::Orbit,
                "Tampilan 3D: seret kiri memutar, kanan menggeser, roda zoom",
                RailAction::Show3d,
            )
            .active(mode != Mode::Pattern),
            item(
                Icon::ViewFront,
                "Tampak depan 3D",
                RailAction::Look(View::Front),
            ),
            item(
                Icon::ViewBack,
                "Tampak belakang 3D",
                RailAction::Look(View::Back),
            ),
            item(Icon::CameraZoom, "Paskan garmen di 3D", RailAction::Fit),
            item(Icon::CameraReset, "Atur ulang kamera 3D", RailAction::Reset),
        ],
    ]
}

fn clip_polygon(subject: &[Point], clip: &[Point]) -> Vec<Point> {
    if clip.len() < 3 {
        return Vec::new();
    }
    let area = (0..clip.len()).fold(0.0, |sum, i| {
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        sum + a.x * b.y - b.x * a.y
    });
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut output = subject.to_vec();
    for i in 0..clip.len() {
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        if output.is_empty() {
            break;
        }
        let input = output;
        output = Vec::new();
        let mut previous = input.last().copied();
        for current in input {
            let side = |p: Point| sign * ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x));
            if let Some(previous_point) = previous {
                let previous_side = side(previous_point);
                let current_side = side(current);
                if (current_side >= 0.0) != (previous_side >= 0.0) {
                    let delta = current_side - previous_side;
                    if delta.abs() > 1e-9 {
                        let t = previous_side / (previous_side - current_side);
                        output.push(geometry::pt(
                            previous_point.x + (current.x - previous_point.x) * t,
                            previous_point.y + (current.y - previous_point.y) * t,
                        ));
                    }
                }
            }
            if side(current) >= 0.0 {
                output.push(current);
            }
            previous = Some(current);
        }
    }
    output
}

fn artwork_quad(art: &ArtworkInstance) -> [Point; 4] {
    let cx = art.x_mm + art.width_mm * 0.5;
    let cy = art.y_mm + art.height_mm * 0.5;
    let angle = art.rotation_deg.to_radians();
    let cos = angle.cos();
    let sin = angle.sin();
    let corner = |sx: f64, sy: f64| {
        let x = sx * art.width_mm * 0.5;
        let y = sy * art.height_mm * 0.5;
        geometry::pt(cx + x * cos - y * sin, cy + x * sin + y * cos)
    };
    [
        corner(-1.0, -1.0),
        corner(1.0, -1.0),
        corner(1.0, 1.0),
        corner(-1.0, 1.0),
    ]
}

pub fn decode_image(path: &std::path::Path) -> anyhow::Result<(String, u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(path)?;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let rgba = decode_rgba(&bytes, &extension)?;
    let mime = match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        _ => "image/png",
    };
    let (width, height) = rgba.dimensions();
    let mut png = Vec::new();
    rgba.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok((mime.into(), width, height, png))
}

/// Isi file gambar, PDF halaman pertama, atau SVG menjadi piksel.
pub fn decode_rgba(bytes: &[u8], extension: &str) -> anyhow::Result<image::RgbaImage> {
    if extension == "svg" {
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data(bytes, &options)
            .map_err(|e| anyhow::anyhow!("SVG tidak valid: {e}"))?;
        let size = tree.size().to_int_size();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
            .ok_or_else(|| anyhow::anyhow!("Ukuran SVG tidak valid"))?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        return image::RgbaImage::from_raw(size.width(), size.height(), pixmap.data().to_vec())
            .ok_or_else(|| anyhow::anyhow!("Raster SVG gagal"));
    }
    if bytes.starts_with(b"%PDF") {
        decode_pdf(bytes.to_vec())
    } else {
        Ok(image::load_from_memory(bytes)?.to_rgba8())
    }
}

impl Viewer {
    fn corel(&mut self, ui: &mut egui::Ui, template: &mut Template) {
        if widgets::button(ui, Icon::Publish, "1. Ekspor pola ke PDF").clicked() {
            let file = format!("{} {}.pdf", template.name, template.size);
            if let Some(path) = FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .set_file_name(file)
                .save_file()
            {
                self.design_message = Some(
                    match design::export(template)
                        .and_then(|bytes| Ok(std::fs::write(&path, bytes)?))
                    {
                        Ok(()) => {
                            "PDF diekspor. Desain di atas pola tanpa mengubah ukuran halaman."
                                .into()
                        }
                        Err(e) => format!("Ekspor gagal: {e:#}"),
                    },
                );
            }
        }
        if widgets::primary(ui, Icon::ImportImage, "2. Impor desain dari Corel", true).clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("PDF atau gambar", &["pdf", "png", "jpg", "jpeg"])
                .pick_file()
            {
                let before = template.clone();
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let result = std::fs::read(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|bytes| design::import(template, bytes, stamp));
                self.design_message = Some(match result {
                    Ok(count) => {
                        self.record(before);
                        format!("Desain menempel di {count} komponen.")
                    }
                    Err(e) => format!("Impor gagal: {e:#}"),
                });
            }
        }
        if let Some(message) = &self.design_message {
            ui.label(message);
        }
    }

    /// Isi komponen terpilih dengan satu warna (palet). `false` jika tidak ada yang terpilih.
    pub fn fill_selected(&mut self, template: &mut Template, [r, g, b]: [u8; 3]) -> bool {
        let Some(piece_id) = self
            .selected
            .and_then(|i| template.pieces.get(i))
            .map(|p| p.id.clone())
        else {
            return false;
        };
        let before = template.clone();
        match template
            .panel_styles
            .iter_mut()
            .find(|s| s.piece_id == piece_id)
        {
            Some(style) => {
                style.base_rgba = [r, g, b, 255];
                style.gradient = None;
            }
            None => template.panel_styles.push(PanelStyle {
                piece_id,
                base_rgba: [r, g, b, 255],
                gradient: None,
                background_asset_id: None,
            }),
        }
        if *template != before {
            self.record(before);
        }
        true
    }

    pub fn can_undo(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }

    /// Urungkan atau ulangi perubahan warna dan artwork.
    pub fn step(&mut self, template: &mut Template, back: bool) {
        if back {
            self.undo(template);
        } else {
            self.redo(template);
        }
    }

    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    fn record(&mut self, before: Template) {
        // Dipanggil hanya saat aksi artwork berubah, bukan saat pola geometri diedit.
        self.undo.push(before);
        self.redo.clear();
        self.undo.drain(..self.undo.len().saturating_sub(100));
    }

    fn undo(&mut self, template: &mut Template) -> bool {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(template.clone());
            *template = previous;
            true
        } else {
            false
        }
    }

    fn redo(&mut self, template: &mut Template) -> bool {
        if let Some(next) = self.redo.pop() {
            self.undo.push(template.clone());
            *template = next;
            true
        } else {
            false
        }
    }

    /// `project` menambahkan kelompok artwork dan 3D pada rel.
    pub fn rail(&mut self, ctx: &egui::Context, project: bool) {
        let tool = self.canvas.tool;
        let mut groups = vec![vec![
            item(
                Icon::Select,
                "Pilih komponen",
                RailAction::Use(Tool::Select),
            )
            .active(tool == Tool::Select),
            unavailable(Icon::Node, "Edit titik — hanya di Pattern Designer"),
            unavailable(Icon::Move, "Pindahkan komponen — hanya di Pattern Designer"),
            item(
                Icon::Pan,
                "Geser kanvas (juga Spasi+seret / tombol tengah)",
                RailAction::Use(Tool::Pan),
            )
            .active(tool == Tool::Pan),
            item(
                Icon::Zoom,
                "Zoom: klik / Shift+klik (juga roda mouse)",
                RailAction::Use(Tool::Zoom),
            )
            .active(tool == Tool::Zoom),
            unavailable(Icon::Measure, "Ukur — belum tersedia; lihat dok Pengukuran"),
        ]];
        if project {
            groups.extend(planned(self.mode));
        }
        let Some(chosen) = toolbar::rail(ctx, &groups) else {
            return;
        };
        match chosen {
            RailAction::Use(tool) => self.canvas.tool = tool,
            RailAction::Show3d => {
                self.mode = if self.mode == Mode::Pattern {
                    Mode::Model
                } else {
                    Mode::Pattern
                };
                return;
            }
            RailAction::Look(view) => self.view3d.view(view),
            RailAction::Reset => self.view3d.reset(),
            RailAction::Fit => self.view3d.fit(),
        }
        if !matches!(chosen, RailAction::Use(_)) && self.mode == Mode::Pattern {
            self.mode = Mode::Model;
        }
    }

    /// Kontrol toolbar atas untuk kanvas dan komponen terpilih.
    pub fn controls(&mut self, ui: &mut egui::Ui, template: &Template) {
        let mode = self.mode;
        view3d::mode_switch(ui, &mut self.mode);
        if mode != self.mode {
            self.canvas.fit();
        }
        ui.separator();
        if let Some((i, piece)) = self
            .selected
            .and_then(|i| template.pieces.get(i).map(|p| (i, p)))
        {
            let (lo, hi) = piece.bounds();
            widgets::muted(
                ui,
                format!(
                    "L {:.1} cm   T {:.1} cm",
                    (hi.x - lo.x) / 10.0,
                    (hi.y - lo.y) / 10.0
                ),
            );
            self.visibility(ui, i, Size::Bar);
            ui.separator();
        }
        if widgets::icon_button(ui, Icon::ZoomOut, "Perkecil", true, false).clicked() {
            self.canvas.zoom_step = Some(0.8);
        }
        if widgets::icon_button(ui, Icon::ZoomIn, "Perbesar", true, false).clicked() {
            self.canvas.zoom_step = Some(1.25);
        }
        if widgets::icon_button(ui, Icon::Fit, "Paskan semua", true, false).clicked() {
            self.canvas.fit();
        }
        ui.separator();
        ui.menu_button("Tampilan", |ui| {
            ui.checkbox(&mut self.canvas.grid, "Grid");
            ui.checkbox(&mut self.canvas.grid_cm, "Satuan cm");
            ui.checkbox(&mut self.canvas.rulers, "Penggaris");
            ui.checkbox(&mut self.canvas.names, "Nama bagian");
            ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
        });
    }

    fn visibility(&mut self, ui: &mut egui::Ui, i: usize, size: Size) {
        let visible = !self.hidden.contains(&i);
        let (icon, tip) = if visible {
            (Icon::Eye, "Sembunyikan komponen")
        } else {
            (Icon::EyeOff, "Tampilkan komponen")
        };
        if widgets::tool_button(ui, size, icon, tip, true, false).clicked()
            && !self.hidden.remove(&i)
        {
            self.hidden.insert(i);
        }
    }

    /// Dok kanan. `header` menggambar bagian project di paling atas.
    pub fn dock(
        &mut self,
        ctx: &egui::Context,
        template: Option<&mut Template>,
        header: impl FnOnce(&mut egui::Ui),
    ) {
        egui::SidePanel::right("properties")
            .default_width(260.0)
            .width_range(220.0..=380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        header(ui);
                        let Some(template) = template else { return };
                        ui.horizontal(|ui| {
                            if widgets::icon_button(
                                ui,
                                Icon::Undo,
                                "Urungkan artwork",
                                !self.undo.is_empty(),
                                false,
                            )
                            .clicked()
                            {
                                self.undo(template);
                            }
                            if widgets::icon_button(
                                ui,
                                Icon::Redo,
                                "Ulangi artwork",
                                !self.redo.is_empty(),
                                false,
                            )
                            .clicked()
                            {
                                self.redo(template);
                            }
                        });
                        widgets::section(ui, "Desain dari Corel", true, |ui| {
                            self.corel(ui, template);
                        });
                        widgets::section(ui, "Artwork", true, |ui| {
                            if widgets::primary(ui, Icon::ImportImage, "Impor gambar", true)
                                .clicked()
                            {
                                if let Some(path) = FileDialog::new()
                                    .add_filter("Gambar", &["png", "jpg", "jpeg", "pdf", "svg"])
                                    .pick_file()
                                {
                                    match decode_image(&path) {
                                        Ok((mime, width, height, bytes)) => {
                                            let id = format!(
                                                "asset-{}",
                                                std::time::SystemTime::now()
                                                    .duration_since(std::time::UNIX_EPOCH)
                                                    .map_or(0, |d| d.as_nanos())
                                            );
                                            let name = path
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("Gambar")
                                                .to_string();
                                            let before = template.clone();
                                            template.artwork_assets.push(ArtworkAsset {
                                                id: id.clone(),
                                                name,
                                                mime,
                                                width_px: width,
                                                height_px: height,
                                                bytes,
                                            });
                                            let piece_id = self
                                                .selected
                                                .and_then(|i| {
                                                    template.pieces.get(i).map(|p| p.id.clone())
                                                })
                                                .or_else(|| {
                                                    template.pieces.first().map(|p| p.id.clone())
                                                });
                                            if let Some(piece_id) = piece_id {
                                                let piece = template
                                                    .pieces
                                                    .iter()
                                                    .find(|p| p.id == piece_id);
                                                let (lo, hi) = piece.map_or(
                                                    (
                                                        geometry::pt(0.0, 0.0),
                                                        geometry::pt(100.0, 100.0),
                                                    ),
                                                    |p| p.bounds(),
                                                );
                                                let max_w = (hi.x - lo.x).max(100.0);
                                                let ratio = height as f64 / width.max(1) as f64;
                                                template.artworks.push(ArtworkInstance {
                                                    id: format!("art-{}", id),
                                                    asset_id: id,
                                                    piece_id,
                                                    x_mm: lo.x + max_w * 0.25,
                                                    y_mm: lo.y + (hi.y - lo.y) * 0.25,
                                                    width_mm: max_w * 0.5,
                                                    height_mm: (max_w * 0.5 * ratio).max(10.0),
                                                    rotation_deg: 0.0,
                                                    flip_x: false,
                                                    flip_y: false,
                                                    locked: false,
                                                    hidden: false,
                                                    opacity: 1.0,
                                                    layer: 0,
                                                });
                                            }
                                            self.record(before);
                                            self.import_error = None;
                                        }
                                        Err(error) => {
                                            self.import_error = Some(format!("{error:#}"))
                                        }
                                    }
                                }
                            }
                            if let Some(error) = &self.import_error {
                                widgets::note(ui, Icon::Alert, error, theme::palette(ui).error);
                            }
                            let mut remove = None;
                            for art in &template.artworks {
                                let asset_name = template
                                    .artwork_assets
                                    .iter()
                                    .find(|a| a.id == art.asset_id)
                                    .map_or("Gambar", |a| a.name.as_str());
                                let selected =
                                    self.selected_artwork.as_deref() == Some(art.id.as_str());
                                if ui.selectable_label(selected, asset_name).clicked() {
                                    self.selected_artwork = Some(art.id.clone());
                                }
                            }
                            if let Some(id) = self.selected_artwork.clone() {
                                let before = template.clone();
                                if let Some(art) = template.artworks.iter_mut().find(|a| a.id == id)
                                {
                                    ui.label("Posisi dan ukuran (cm)");
                                    let mut x = art.x_mm / 10.0;
                                    ui.add(egui::DragValue::new(&mut x).suffix(" cm").speed(0.1));
                                    art.x_mm = x * 10.0;
                                    let mut y = art.y_mm / 10.0;
                                    ui.add(egui::DragValue::new(&mut y).suffix(" cm").speed(0.1));
                                    art.y_mm = y * 10.0;
                                    let mut w = art.width_mm / 10.0;
                                    ui.add(egui::DragValue::new(&mut w).suffix(" cm").speed(0.1));
                                    art.width_mm = w.max(0.1) * 10.0;
                                    let mut h = art.height_mm / 10.0;
                                    ui.add(egui::DragValue::new(&mut h).suffix(" cm").speed(0.1));
                                    art.height_mm = h.max(0.1) * 10.0;
                                    ui.add(
                                        egui::Slider::new(&mut art.rotation_deg, -360.0..=360.0)
                                            .text("Putar"),
                                    );
                                    ui.add(
                                        egui::Slider::new(&mut art.opacity, 0.0..=1.0)
                                            .text("Opacity"),
                                    );
                                    if let Some(asset) = template
                                        .artwork_assets
                                        .iter()
                                        .find(|a| a.id == art.asset_id)
                                    {
                                        let dpi =
                                            asset.width_px as f64 / (art.width_mm / 25.4).max(0.01);
                                        if dpi < 150.0 {
                                            let warning = format!(
                                                "Resolusi efektif {dpi:.0} DPI — di bawah 150 DPI"
                                            );
                                            widgets::note(
                                                ui,
                                                Icon::Alert,
                                                &warning,
                                                theme::palette(ui).error,
                                            );
                                        } else {
                                            widgets::muted(
                                                ui,
                                                format!("Resolusi efektif {dpi:.0} DPI"),
                                            );
                                        }
                                    }
                                    ui.checkbox(&mut art.flip_x, "Balik horizontal");
                                    ui.checkbox(&mut art.flip_y, "Balik vertikal");
                                    ui.checkbox(&mut art.locked, "Kunci");
                                    ui.checkbox(&mut art.hidden, "Sembunyikan");
                                    ui.add(
                                        egui::Slider::new(&mut art.layer, -100..=100)
                                            .text("Urutan layer"),
                                    );
                                    if ui.button("Hapus artwork").clicked() {
                                        remove = Some(id.to_string());
                                    }
                                    if template != &before {
                                        self.record(before);
                                    }
                                }
                            }
                            if let Some(id) = remove {
                                let before = template.clone();
                                template.artworks.retain(|a| a.id != id);
                                self.record(before);
                            }
                        });
                        if let Some(piece) = self.selected.and_then(|i| template.pieces.get(i)) {
                            let piece_id = piece.id.clone();
                            let before = template.clone();
                            widgets::section(ui, "Posisi di 3D", true, |ui| {
                                panel_role(ui, template, &piece_id);
                            });
                            widgets::section(ui, "Warna panel", true, |ui| {
                                if !template.panel_styles.iter().any(|s| s.piece_id == piece_id) {
                                    template.panel_styles.push(PanelStyle {
                                        piece_id: piece_id.clone(),
                                        base_rgba: [235, 235, 235, 255],
                                        gradient: None,
                                        background_asset_id: None,
                                    });
                                }
                                let style = template
                                    .panel_styles
                                    .iter_mut()
                                    .find(|s| s.piece_id == piece_id)
                                    .unwrap();
                                let mut color = egui::Color32::from_rgba_unmultiplied(
                                    style.base_rgba[0],
                                    style.base_rgba[1],
                                    style.base_rgba[2],
                                    style.base_rgba[3],
                                );
                                if egui::color_picker::color_edit_button_srgba(
                                    ui,
                                    &mut color,
                                    egui::color_picker::Alpha::Opaque,
                                )
                                .changed()
                                {
                                    style.base_rgba = [color.r(), color.g(), color.b(), 255];
                                }
                                let mut gradient = style.gradient.is_some();
                                if ui.checkbox(&mut gradient, "Gradasi").changed() {
                                    style.gradient =
                                        gradient.then_some(garment_pattern::PanelGradient {
                                            start_rgba: style.base_rgba,
                                            end_rgba: [255, 255, 255, 255],
                                            angle_deg: 90.0,
                                        });
                                }
                                ui.label("Gambar latar penuh panel");
                                if ui.button("Hapus gambar latar").clicked() {
                                    style.background_asset_id = None;
                                }
                                for asset in &template.artwork_assets {
                                    if ui.button(&asset.name).clicked() {
                                        style.background_asset_id = Some(asset.id.clone());
                                    }
                                }
                                if let Some(gradient) = &mut style.gradient {
                                    let mut start = egui::Color32::from_rgba_unmultiplied(
                                        gradient.start_rgba[0],
                                        gradient.start_rgba[1],
                                        gradient.start_rgba[2],
                                        255,
                                    );
                                    let mut end = egui::Color32::from_rgba_unmultiplied(
                                        gradient.end_rgba[0],
                                        gradient.end_rgba[1],
                                        gradient.end_rgba[2],
                                        255,
                                    );
                                    egui::color_picker::color_edit_button_srgba(
                                        ui,
                                        &mut start,
                                        egui::color_picker::Alpha::Opaque,
                                    );
                                    egui::color_picker::color_edit_button_srgba(
                                        ui,
                                        &mut end,
                                        egui::color_picker::Alpha::Opaque,
                                    );
                                    gradient.start_rgba = [start.r(), start.g(), start.b(), 255];
                                    gradient.end_rgba = [end.r(), end.g(), end.b(), 255];
                                    ui.add(
                                        egui::Slider::new(&mut gradient.angle_deg, 0.0..=360.0)
                                            .text("Sudut"),
                                    );
                                }
                            });
                            if template != &before {
                                self.record(before);
                            }
                        }
                        widgets::section(ui, "Informasi pola", false, |ui| {
                            ui.label(format!("{} {}", template.name, template.size));
                            widgets::muted(
                                ui,
                                format!("{} · versi {}", template.category, template.version),
                            );
                        });
                        widgets::section(ui, "Komponen pola", true, |ui| {
                            for (i, piece) in template.pieces.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    self.visibility(ui, i, Size::Small);
                                    if ui
                                        .selectable_label(self.selected == Some(i), &piece.name)
                                        .clicked()
                                    {
                                        self.selected = Some(i);
                                    }
                                });
                            }
                        });
                        match self.selected.and_then(|i| template.pieces.get(i)) {
                            Some(piece) => properties(ui, piece),
                            None => widgets::muted(ui, "Klik komponen untuk melihat ukurannya."),
                        }
                    });
            });
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        if let Some(p) = self.canvas.cursor {
            widgets::muted(ui, format!("X {:.1}  Y {:.1} mm", p.x, p.y));
            ui.separator();
        }
        if let Some(zoom) = self.canvas.zoom_percent() {
            widgets::muted(ui, format!("Zoom {zoom:.0}%"));
            ui.separator();
        }
        let unit = if self.canvas.grid_cm { "cm" } else { "mm" };
        let grid = if self.canvas.grid { "aktif" } else { "mati" };
        widgets::muted(ui, format!("Satuan {unit} · Grid {grid}"));
    }

    pub fn status_left(&self, ui: &mut egui::Ui, template: &Template) {
        status_bar::field(ui, self.canvas.tool.name());
        let piece = self.selected.and_then(|i| template.pieces.get(i));
        status_bar::field(
            ui,
            piece.map_or("Tidak ada komponen dipilih", |p| p.name.as_str()),
        );
        widgets::muted(ui, self.canvas.tool.hint());
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, template: &Template) {
        match self.mode {
            Mode::Pattern => self.pattern(ui, template),
            Mode::Split => {
                egui::SidePanel::right("viewer_split3d")
                    .default_width(ui.available_width() * 0.5)
                    .width_range(260.0..=ui.available_width() * 0.75)
                    .show_inside(ui, |ui| self.model(ui, template));
                self.pattern(ui, template);
            }
            Mode::Model => self.model(ui, template),
        }
    }

    fn model(&mut self, ui: &mut egui::Ui, template: &Template) {
        self.view3d
            .show(ui, template, &self.hidden, self.selected, None);
    }

    fn pattern(&mut self, ui: &mut egui::Ui, template: &Template) {
        let shifts = layout(&template.pieces);
        let shown: Vec<usize> = (0..template.pieces.len())
            .filter(|i| !self.hidden.contains(i))
            .collect();
        let items: Vec<_> = shown
            .iter()
            .map(|&i| (&template.pieces[i], shifts[i]))
            .collect();
        let selected = shown.iter().position(|&i| self.selected == Some(i));
        let frame = self.canvas.show(ui, &items, selected, &[]);
        let ctx = ui.ctx();
        for (piece, shift) in &items {
            if let Some(style) = template
                .panel_styles
                .iter()
                .find(|s| s.piece_id == piece.id)
            {
                // Gradasi dan tekstur dihitung pada koordinat komponen; geseran
                // hanya dipakai saat memetakan ke layar.
                let poly = piece.polygon();
                let mut mesh = egui::Mesh::default();
                for triangle in geometry::triangulate(&poly) {
                    for index in triangle {
                        let p = poly[index];
                        let screen = frame.screen(shifted(p, *shift));
                        let color = if let Some(gradient) = &style.gradient {
                            let mixed = if gradient.angle_deg.cos().abs()
                                >= gradient.angle_deg.sin().abs()
                            {
                                let (lo, hi) = piece.bounds();
                                let t =
                                    ((p.x - lo.x) / (hi.x - lo.x).max(1.0)).clamp(0.0, 1.0) as f32;
                                let start = gradient.start_rgba;
                                let end = gradient.end_rgba;
                                [
                                    start[0] as f32 + (end[0] as f32 - start[0] as f32) * t,
                                    start[1] as f32 + (end[1] as f32 - start[1] as f32) * t,
                                    start[2] as f32 + (end[2] as f32 - start[2] as f32) * t,
                                    1.0,
                                ]
                            } else {
                                let (lo, hi) = piece.bounds();
                                let t =
                                    ((p.y - lo.y) / (hi.y - lo.y).max(1.0)).clamp(0.0, 1.0) as f32;
                                let start = gradient.start_rgba;
                                let end = gradient.end_rgba;
                                [
                                    start[0] as f32 + (end[0] as f32 - start[0] as f32) * t,
                                    start[1] as f32 + (end[1] as f32 - start[1] as f32) * t,
                                    start[2] as f32 + (end[2] as f32 - start[2] as f32) * t,
                                    1.0,
                                ]
                            };
                            egui::Color32::from_rgb(mixed[0] as u8, mixed[1] as u8, mixed[2] as u8)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(
                                style.base_rgba[0],
                                style.base_rgba[1],
                                style.base_rgba[2],
                                style.base_rgba[3],
                            )
                        };
                        mesh.colored_vertex(screen, color);
                    }
                    let base = mesh.vertices.len() as u32;
                    mesh.add_triangle(base - 3, base - 2, base - 1);
                }
                frame.painter.add(egui::Shape::mesh(mesh));
                if let Some(asset_id) = &style.background_asset_id {
                    if let Some(asset) = template.artwork_assets.iter().find(|a| a.id == *asset_id)
                    {
                        if !asset.bytes.is_empty() {
                            let texture =
                                self.textures.entry(asset.id.clone()).or_insert_with(|| {
                                    let rgba = image::load_from_memory(&asset.bytes)
                                        .ok()
                                        .map(|d| d.to_rgba8())
                                        .unwrap_or_default();
                                    let size = [
                                        rgba.width().max(1) as usize,
                                        rgba.height().max(1) as usize,
                                    ];
                                    ctx.load_texture(
                                        format!("artwork-{}", asset.id),
                                        egui::ColorImage::from_rgba_unmultiplied(
                                            size,
                                            rgba.as_raw(),
                                        ),
                                        egui::TextureOptions::LINEAR,
                                    )
                                });
                            let (lo, hi) = piece.bounds();
                            let mut mesh = egui::Mesh::with_texture(texture.id());
                            for triangle in geometry::triangulate(&poly) {
                                let base = mesh.vertices.len() as u32;
                                for index in triangle {
                                    let p = poly[index];
                                    let u = ((p.x - lo.x) / (hi.x - lo.x).max(1.0)).clamp(0.0, 1.0)
                                        as f32;
                                    let v = ((p.y - lo.y) / (hi.y - lo.y).max(1.0)).clamp(0.0, 1.0)
                                        as f32;
                                    mesh.vertices.push(egui::epaint::Vertex {
                                        pos: frame.screen(shifted(p, *shift)),
                                        uv: egui::pos2(u, v),
                                        color: egui::Color32::WHITE,
                                    });
                                }
                                mesh.add_triangle(base, base + 1, base + 2);
                            }
                            frame.painter.add(egui::Shape::mesh(mesh));
                        }
                    }
                }
            }
        }
        let mut artworks = template.artworks.clone();
        artworks.sort_by_key(|a| a.layer);
        for art in artworks {
            if art.hidden {
                continue;
            }
            let Some(asset) = template
                .artwork_assets
                .iter()
                .find(|a| a.id == art.asset_id)
            else {
                continue;
            };
            if asset.bytes.is_empty() {
                continue;
            }
            let texture = self
                .textures
                .entry(art.asset_id.clone())
                .or_insert_with(|| {
                    let rgba = image::load_from_memory(&asset.bytes)
                        .ok()
                        .map(|d| d.to_rgba8())
                        .unwrap_or_default();
                    let size = [rgba.width().max(1) as usize, rgba.height().max(1) as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    ctx.load_texture(
                        format!("artwork-{}", art.asset_id),
                        image,
                        egui::TextureOptions::LINEAR,
                    )
                });
            let quad = artwork_quad(&art);
            let local_quad: [Point; 4] = quad.map(|p| p);
            for (piece, shift) in &items {
                if piece.id != art.piece_id {
                    continue;
                }
                // Artwork disimpan dalam koordinat komponen.
                let poly = piece.polygon();
                let mut mesh = egui::Mesh::with_texture(texture.id());
                for triangle in geometry::triangulate(&poly) {
                    let subject =
                        [poly[triangle[0]], poly[triangle[1]], poly[triangle[2]]].to_vec();
                    let clipped = clip_polygon(&subject, &local_quad);
                    if clipped.len() < 3 {
                        continue;
                    }
                    let base = mesh.vertices.len() as u32;
                    for p in &clipped {
                        let uvec = geometry::pt(
                            local_quad[1].x - local_quad[0].x,
                            local_quad[1].y - local_quad[0].y,
                        );
                        let vvec = geometry::pt(
                            local_quad[3].x - local_quad[0].x,
                            local_quad[3].y - local_quad[0].y,
                        );
                        let delta = geometry::pt(p.x - local_quad[0].x, p.y - local_quad[0].y);
                        let u = (delta.x * uvec.x + delta.y * uvec.y)
                            / (uvec.x * uvec.x + uvec.y * uvec.y).max(1.0);
                        let v = (delta.x * vvec.x + delta.y * vvec.y)
                            / (vvec.x * vvec.x + vvec.y * vvec.y).max(1.0);
                        let uv = egui::pos2(
                            if art.flip_x { 1.0 - u as f32 } else { u as f32 },
                            if art.flip_y { 1.0 - v as f32 } else { v as f32 },
                        );
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: frame.screen(shifted(*p, *shift)),
                            uv,
                            color: egui::Color32::from_white_alpha(
                                (art.opacity.clamp(0.0, 1.0) * 255.0) as u8,
                            ),
                        });
                    }
                    for i in 1..clipped.len().saturating_sub(1) {
                        mesh.add_triangle(base, base + i as u32, base + (i + 1) as u32);
                    }
                }
                if !mesh.is_empty() {
                    frame.painter.add(egui::Shape::mesh(mesh));
                }
            }
        }
        if frame.response.clicked() && self.canvas.tool == Tool::Select {
            if let Some(at) = frame.response.interact_pointer_pos() {
                let world = frame.world(at);
                let hit = items.iter().position(|(p, shift)| {
                    let poly: Vec<_> = p
                        .polygon()
                        .into_iter()
                        .map(|q| shifted(q, *shift))
                        .collect();
                    geometry::contains(&poly, world)
                });
                self.selected = hit.map(|i| shown[i]);
            }
        }
    }
}

/// Pilihan bagian pakaian; dipakai bila nama komponen tidak menjelaskannya (misalnya dari PDF).
fn panel_role(ui: &mut egui::Ui, template: &mut Template, piece_id: &str) {
    let label = |c: PieceCategory| match c {
        PieceCategory::Other => "Otomatis (dari nama)",
        PieceCategory::FrontPanel => "Badan depan",
        PieceCategory::BackPanel => "Badan belakang",
        PieceCategory::LeftSleeve => "Lengan kiri",
        PieceCategory::RightSleeve => "Lengan kanan",
        PieceCategory::Collar => "Kerah",
        PieceCategory::Cuff => "Manset",
        PieceCategory::Pocket => "Saku",
        PieceCategory::SidePanel => "Panel samping",
    };
    let Some(index) = template.pieces.iter().position(|p| p.id == piece_id) else {
        return;
    };
    let current = template.pieces[index].category;
    let mut chosen = current;
    egui::ComboBox::from_id_salt("panel-role")
        .selected_text(label(current))
        .show_ui(ui, |ui| {
            for c in PieceCategory::ALL {
                ui.selectable_value(&mut chosen, c, label(c));
            }
        });
    if chosen != current {
        template.pieces[index].category = chosen;
    }
    let role = assemble(template).panels[index].role;
    widgets::muted(ui, format!("Dipakai sebagai: {}", role.label()));
}

/// Halaman pertama PDF menjadi gambar dengan latar transparan.
fn decode_pdf(bytes: Vec<u8>) -> anyhow::Result<image::RgbaImage> {
    use hayro::hayro_syntax::Pdf;
    let pdf = Pdf::new(std::sync::Arc::new(bytes))
        .map_err(|e| anyhow::anyhow!("PDF tidak bisa dibaca: {e:?}"))?;
    let page = pdf
        .pages()
        .iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("PDF tidak punya halaman"))?;
    let (w, h) = page.render_dimensions();
    let scale = 3000.0 / w.max(h).max(1.0);
    let pixmap = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &Default::default(),
        &Default::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            ..Default::default()
        },
    );
    let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let mut pixels = pixmap.data_as_u8_slice().to_vec();
    // hayro memakai alfa terkali; simpan sebagai alfa lurus.
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| anyhow::anyhow!("Raster PDF gagal"))
}

fn properties(ui: &mut egui::Ui, piece: &Piece) {
    let poly = piece.polygon();
    let (lo, hi) = piece.bounds();
    widgets::section(ui, "Properti", true, |ui| {
        ui.strong(&piece.name);
        ui.label(format!("Kampuh {:.0} mm", piece.seam_allowance));
        ui.label(format!("Bahan: {}", piece.material));
    });
    widgets::section(ui, "Pengukuran", true, |ui| {
        ui.label(format!(
            "{:.1} × {:.1} cm",
            (hi.x - lo.x) / 10.0,
            (hi.y - lo.y) / 10.0
        ));
        ui.label(format!(
            "Luas {:.0} cm²",
            geometry::signed_area(&poly).abs() / 100.0
        ));
        egui::CollapsingHeader::new("Panjang sisi")
            .default_open(false)
            .show(ui, |ui| {
                for v in &piece.outline {
                    let length = piece.edge_length(&v.edge).unwrap_or(0.0);
                    ui.label(format!("{}: {:.1} cm", v.edge, length / 10.0));
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_artwork_keeps_proportion_and_transparency() {
        let pdf = crate::design::export(&garment_pattern::basic_tee_m()).unwrap();
        let sheet = crate::design::sheet(&garment_pattern::basic_tee_m());
        let image = decode_pdf(pdf).unwrap();
        let ratio = f64::from(image.width()) / f64::from(image.height());
        assert!((ratio - sheet.width / sheet.height).abs() < 0.01);
        // Halaman tanpa isian tetap transparan.
        assert_eq!(image.get_pixel(2, 2).0[3], 0);
        assert!(decode_pdf(b"%PDF rusak".to_vec()).is_err());
    }
}
