//! Pattern Admin (hanya dengan `--admin`): draf, edit geometri, terbitkan.
use crate::{
    canvas::{Canvas, HIT},
    draw::{Draw, Drawn},
    icons::Icon,
    status_bar, theme,
    toolbar::{self, item, unavailable, Tool},
    transform::{self, Op, Transform},
    view3d,
    widgets::{self, Size},
};
use anyhow::Result;
use eframe::egui::{self, Stroke};
use garment_pattern::pdf::{self, CalibrationUnit, ImportedPage, PdfInfo};
use garment_pattern::{
    geometry, recognition, validate, Entry, HandleMode, Library, Notch, PdfImportRecord, Piece,
    PieceCategory, Point, Status, Template,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

struct Draft {
    saved: Template,
    work: Template,
    undo: Vec<Template>,
    redo: Vec<Template>,
}

impl Draft {
    fn record(&mut self, before: Template) {
        if self.work != before {
            self.undo.push(before);
            self.redo.clear();
            self.undo.drain(..self.undo.len().saturating_sub(100));
        }
    }

    fn undo(&mut self) -> bool {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.work, previous));
            true
        } else {
            false
        }
    }

    fn redo(&mut self) -> bool {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.work, next));
            true
        } else {
            false
        }
    }
}

struct PdfDialog {
    path: PathBuf,
    info: PdfInfo,
    page: usize,
    scale_percent: f64,
    preview_page: usize,
    preview: Option<ImportedPage>,
    preview_zoom: f32,
    calibration_points: [Option<Point>; 2],
    actual_distance: f64,
    calibration_unit: CalibrationUnit,
}

#[derive(Clone, Copy)]
enum DragAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy)]
enum Handle {
    Vertex(usize),
    Control(usize, usize),
    Grain(usize),
    Resize(ResizeHandle),
}

#[derive(Clone, Copy)]
enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Default)]
pub struct Admin {
    draft: Option<Draft>,
    /// Versi terbit/nonaktif yang dipilih di daftar.
    picked: Option<Entry>,
    piece: usize,
    vertex: usize,
    selected_vertices: HashSet<usize>,
    drag: Option<Handle>,
    drag_start: Option<Point>,
    drag_vertices: Vec<(usize, Point)>,
    drag_bounds: Option<(Point, Point)>,
    drag_axis: Option<DragAxis>,
    snap_grid: bool,
    gesture: bool,
    canvas: Canvas,
    new_size: String,
    piece_query: String,
    piece_filter: Option<PieceCategory>,
    confirm: Option<Confirm>,
    /// Perintah dari toolbar kanvas, dijalankan setelah semua panel digambar.
    queued: Option<Command>,
    /// Dok menampilkan daftar pola, bukan objek yang dibuka.
    show_library: bool,
    clipboard: Vec<(Piece, Point)>,
    /// Komponen terpilih tambahan selain `piece`.
    also: HashSet<usize>,
    /// Posisi tampil per ID komponen, tetap selama draf terbuka.
    shifts: HashMap<String, Point>,
    draw: Draw,
    transform: Transform,
    /// Komponen sedang digeser: titik dunia terakhir.
    moving: Option<Point>,
    /// Rotasi dengan seretan: template awal dan sudut awal (radian).
    turning: Option<(Template, f64)>,
    pivot_drag: bool,
    note: Option<String>,
    pdf_dialog: Option<PdfDialog>,
    sew: sew::SewState,
    view_mode: view3d::Mode,
    view3d: view3d::View3d,
    seam_selected: Option<u32>,
    hide_seams: bool,
    choosing: bool,
    new_name: String,
}

fn resize_bounds(
    original: (Point, Point),
    handle: ResizeHandle,
    pointer: Point,
    symmetric: bool,
) -> (Point, Point) {
    let (lo, hi) = original;
    let center = geometry::pt((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
    let mut next_lo = lo;
    let mut next_hi = hi;
    let min_size = 1.0;
    let horizontal = matches!(
        handle,
        ResizeHandle::TopLeft
            | ResizeHandle::TopRight
            | ResizeHandle::BottomRight
            | ResizeHandle::BottomLeft
            | ResizeHandle::Left
            | ResizeHandle::Right
    );
    let vertical = matches!(
        handle,
        ResizeHandle::TopLeft
            | ResizeHandle::Top
            | ResizeHandle::TopRight
            | ResizeHandle::BottomRight
            | ResizeHandle::Bottom
            | ResizeHandle::BottomLeft
    );
    let corner = matches!(
        handle,
        ResizeHandle::TopLeft
            | ResizeHandle::TopRight
            | ResizeHandle::BottomRight
            | ResizeHandle::BottomLeft
    );
    if symmetric && corner {
        let half_width = ((hi.x - lo.x) / 2.0).max(min_size / 2.0);
        let half_height = ((hi.y - lo.y) / 2.0).max(min_size / 2.0);
        let scale_x = (pointer.x - center.x).abs() / half_width;
        let scale_y = (pointer.y - center.y).abs() / half_height;
        let scale = scale_x.max(scale_y).max(min_size / (2.0 * half_width));
        let width = half_width * scale;
        let height = half_height * scale;
        return (
            geometry::pt(center.x - width, center.y - height),
            geometry::pt(center.x + width, center.y + height),
        );
    }
    if horizontal {
        let left = matches!(
            handle,
            ResizeHandle::TopLeft | ResizeHandle::BottomLeft | ResizeHandle::Left
        );
        if symmetric {
            let extent = (pointer.x - center.x).abs().max(min_size / 2.0);
            next_lo.x = center.x - extent;
            next_hi.x = center.x + extent;
        } else if left {
            next_lo.x = pointer.x.min(hi.x - min_size);
        } else {
            next_hi.x = pointer.x.max(lo.x + min_size);
        }
    }
    if vertical {
        let top = matches!(
            handle,
            ResizeHandle::TopLeft | ResizeHandle::Top | ResizeHandle::TopRight
        );
        if symmetric {
            let extent = (pointer.y - center.y).abs().max(min_size / 2.0);
            next_lo.y = center.y - extent;
            next_hi.y = center.y + extent;
        } else if top {
            next_lo.y = pointer.y.min(hi.y - min_size);
        } else {
            next_hi.y = pointer.y.max(lo.y + min_size);
        }
    }
    (next_lo, next_hi)
}

/// Perintah rel alat.
#[derive(Clone, Copy)]
enum Rail {
    Use(Tool),
    AddVertex,
    ToggleCurve,
    Construction,
    Grainline,
    Notch,
    Seam,
    DeleteSeam,
    ShowSeams,
    ShowDirection,
}

#[derive(Clone, Copy)]
enum Confirm {
    Retire,
    Discard,
}

enum Command {
    Open(Box<Entry>),
    Create,
    NewVersion,
    NewSize,
    Retire,
    Save,
    Publish,
    Undo,
    Redo,
    Close,
}

mod open;
mod props;
mod sew;

fn move_vertex(piece: &mut Piece, i: usize, to: Point) {
    piece.move_anchor(i, to);
}

/// Jarak penunjuk ke ruas a–b di layar.
fn segment_distance(at: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let delta = b - a;
    let length = delta.length_sq();
    let along = if length > 0.0 {
        ((at - a).dot(delta) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    at.distance(a + delta * along)
}

fn closest_edge(
    piece: &Piece,
    frame: &crate::canvas::Frame,
    shift: Point,
    at: egui::Pos2,
) -> Option<(usize, f64, f32)> {
    let mut closest = None;
    let world = frame.world(at);
    let local = geometry::pt(world.x - shift.x, world.y - shift.y);
    for i in 0..piece.outline.len() {
        let (t, distance) = if piece.outline[i].curve.is_some() {
            let t = geometry::cubic_closest_t(piece.control_points(i), local);
            let point = geometry::cubic(piece.control_points(i), t);
            (
                t,
                frame
                    .screen(crate::canvas::shifted(point, shift))
                    .distance(at),
            )
        } else {
            let a = frame.screen(crate::canvas::shifted(piece.outline[i].point, shift));
            let end = piece.outline[(i + 1) % piece.outline.len()].point;
            let b = frame.screen(crate::canvas::shifted(end, shift));
            let delta = b - a;
            let length = delta.length_sq();
            let along = if length > 0.0 {
                ((at - a).dot(delta) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = segment_distance(at, a, b);
            (f64::from(along), distance)
        };
        if closest.is_none_or(|candidate: (usize, f64, f32)| distance < candidate.2) {
            closest = Some((i, t, distance));
        }
    }
    closest
}

fn status_label(status: Status) -> (Icon, &'static str) {
    match status {
        Status::Draft => (Icon::Node, "Draf"),
        Status::Published => (Icon::Check, "Terbit"),
        Status::Retired => (Icon::Archive, "Nonaktif"),
    }
}

fn toggle_curve(piece: &mut Piece, i: usize) {
    let [_, c1, c2, _] = piece.control_points(i);
    let curve = &mut piece.outline[i].curve;
    *curve = if curve.is_some() {
        None
    } else {
        Some([c1, c2])
    };
}

fn add_grainline(piece: &mut Piece) {
    let (lo, hi) = piece.bounds();
    let x = (lo.x + hi.x) / 2.0;
    piece.grainline = Some([geometry::pt(x, lo.y + 10.0), geometry::pt(x, hi.y - 10.0)]);
}

fn add_notch(piece: &mut Piece, edge: &str) {
    piece.notches.push(Notch {
        edge: edge.into(),
        t: 0.5,
        kind: Default::default(),
    });
}

fn add_construction_line(piece: &mut Piece) {
    let (lo, hi) = piece.bounds();
    let y = (lo.y + hi.y) / 2.0;
    piece
        .internal_lines
        .push(vec![geometry::pt(lo.x, y), geometry::pt(hi.x, y)]);
}

fn next_piece(t: &Template) -> usize {
    t.free_piece_number()
}

fn preview_transform(
    rect: egui::Rect,
    page_width: f64,
    page_height: f64,
    zoom: f32,
    point: Point,
) -> egui::Pos2 {
    let scale = (rect.width() as f64 / page_width).min(rect.height() as f64 / page_height)
        * f64::from(zoom);
    let size = egui::vec2((page_width * scale) as f32, (page_height * scale) as f32);
    let origin = rect.center() - size / 2.0;
    origin + egui::vec2((point.x * scale) as f32, (point.y * scale) as f32)
}

fn preview_point(
    rect: egui::Rect,
    page_width: f64,
    page_height: f64,
    zoom: f32,
    pos: egui::Pos2,
) -> Point {
    let scale = (rect.width() as f64 / page_width).min(rect.height() as f64 / page_height)
        * f64::from(zoom);
    let size = egui::vec2((page_width * scale) as f32, (page_height * scale) as f32);
    let origin = rect.center() - size / 2.0;
    geometry::pt(
        (pos.x - origin.x) as f64 / scale,
        (pos.y - origin.y) as f64 / scale,
    )
}

impl Admin {
    pub fn is_dirty(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.work != d.saved)
    }

    /// Posisi tampil; komponen baru memakai tata letak otomatis sekali saja.
    fn shifts_for(&mut self, pieces: &[Piece]) -> Vec<Point> {
        let auto = crate::canvas::layout(pieces);
        pieces
            .iter()
            .zip(auto)
            .map(|(p, s)| *self.shifts.entry(p.id.clone()).or_insert(s))
            .collect()
    }

    fn selection(&self, count: usize) -> Vec<usize> {
        let mut all: Vec<usize> = self.also.iter().copied().chain([self.piece]).collect();
        all.retain(|&i| i < count);
        all.sort_unstable();
        all.dedup();
        all
    }

    fn choose(&mut self, index: usize, extend: bool) {
        if !extend {
            self.also.clear();
        } else if index != self.piece {
            if !self.also.remove(&index) {
                self.also.insert(self.piece);
            } else {
                return;
            }
        }
        self.also.remove(&index);
        self.piece = index;
        self.vertex = 0;
        self.selected_vertices.clear();
        self.transform.custom = None;
    }

    fn operate(&mut self, op: Op) {
        let Some(template) = self.draft.as_ref().map(|d| d.work.clone()) else {
            return;
        };
        let shifts = self.shifts_for(&template.pieces);
        let selection = self.selection(template.pieces.len());
        let (lo, hi) = transform::bounds(&template, &selection, &shifts);
        let pivot = self.transform.pivot(lo, hi);
        if let Some(d) = &mut self.draft {
            match transform::apply(&mut d.work, &selection, &shifts, pivot, op) {
                Ok(()) => {
                    if matches!(op, Op::Scale(..)) {
                        (self.transform.sx, self.transform.sy) = (100.0, 100.0);
                    }
                }
                Err(e) => self.note = Some(e),
            }
        }
    }

    fn copy_selection(&mut self) {
        let Some(pieces) = self.draft.as_ref().map(|d| d.work.pieces.clone()) else {
            return;
        };
        let shifts = self.shifts_for(&pieces);
        self.clipboard = self
            .selection(pieces.len())
            .into_iter()
            .map(|i| (pieces[i].clone(), shifts[i]))
            .collect();
    }

    /// Tempel komponen dengan offset layar yang eksplisit.
    /// Seluruh batch ditolak jika melewati batas agar pola tidak masuk setengah.
    fn paste(&mut self, items: Vec<(Piece, Point)>, offset: Point) {
        let Some(d) = &mut self.draft else { return };
        if d.work.pieces.len() + items.len() > 64 {
            self.note = Some("Pola tidak dimasukkan: maksimal 64 komponen.".into());
            return;
        }
        let mut added = Vec::with_capacity(items.len());
        for (mut copy, shift) in items {
            copy.id = format!("piece-{}", next_piece(&d.work));
            copy.name = format!("{} salinan", copy.name);
            self.shifts.insert(
                copy.id.clone(),
                geometry::pt(shift.x + offset.x, shift.y + offset.y),
            );
            d.work.pieces.push(copy);
            added.push(d.work.pieces.len() - 1);
        }
        if let Some(&first) = added.first() {
            self.piece = first;
            self.also = added.into_iter().skip(1).collect();
            self.selected_vertices.clear();
        }
    }

    fn duplicate(&mut self) {
        let keep = std::mem::take(&mut self.clipboard);
        self.copy_selection();
        let items = std::mem::replace(&mut self.clipboard, keep);
        self.paste(items, geometry::pt(20.0, 20.0));
    }

    fn delete_selection(&mut self) {
        let Some(count) = self.draft.as_ref().map(|d| d.work.pieces.len()) else {
            return;
        };
        let selection = self.selection(count);
        let Some(d) = &mut self.draft else { return };
        if self.canvas.tool == Tool::Node && !self.selected_vertices.is_empty() {
            let Some(piece) = d.work.pieces.get_mut(self.piece) else {
                return;
            };
            let mut remove: Vec<usize> = self.selected_vertices.drain().collect();
            remove.sort_unstable_by(|a, b| b.cmp(a));
            for i in remove {
                piece.remove_vertex(i);
            }
            self.vertex = 0;
            return;
        }
        if selection.len() >= d.work.pieces.len() {
            self.note = Some("Pola harus punya minimal satu komponen".into());
            return;
        }
        for i in selection.into_iter().rev() {
            d.work.pieces.remove(i);
        }
        self.also.clear();
        self.piece = self.piece.min(d.work.pieces.len() - 1);
        self.selected_vertices.clear();
    }

    /// Masukkan hasil alat gambar ke draf.
    fn insert(&mut self, drawn: Drawn) {
        let Some(template) = self.draft.as_ref().map(|d| d.work.clone()) else {
            return;
        };
        let shifts = self.shifts_for(&template.pieces);
        let Some(d) = &mut self.draft else { return };
        match drawn {
            Drawn::Closed(outline, name) => {
                let n = next_piece(&d.work);
                let mut piece =
                    Piece::rectangle(format!("piece-{n}"), &format!("{name} {n}"), 10.0, 10.0);
                piece.outline = outline;
                if let Some(e) = garment_pattern::shapes::check(&d.work, &piece).first() {
                    self.note = Some(format!("Bentuk tidak dibuat â€” {e}"));
                    return;
                }
                if d.work.pieces.len() >= 64 {
                    self.note = Some("Maksimal 64 komponen".into());
                    return;
                }
                // Koordinat dunia disimpan apa adanya, sehingga tidak melompat.
                self.shifts.insert(piece.id.clone(), geometry::pt(0.0, 0.0));
                d.work.pieces.push(piece);
                self.piece = d.work.pieces.len() - 1;
                self.also.clear();
                self.vertex = 0;
                self.selected_vertices.clear();
            }
            Drawn::Open(points) => {
                let shift = shifts[self.piece];
                let line: Vec<Point> = points
                    .iter()
                    .map(|p| geometry::pt(p.x - shift.x, p.y - shift.y))
                    .collect();
                let piece = &mut d.work.pieces[self.piece];
                let poly = piece.polygon();
                if line.iter().all(|&p| geometry::contains(&poly, p)) {
                    piece.internal_lines.push(line);
                } else {
                    self.note =
                        Some("Garis terbuka harus seluruhnya di dalam komponen terpilih".into());
                }
            }
        }
    }

    pub fn choose_pdf(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return;
        };
        match pdf::inspect(&path) {
            Ok(info) => {
                let preview = pdf::import_page(&path, info.pages[0].number, 1.0).ok();
                self.pdf_dialog = Some(PdfDialog {
                    path,
                    info,
                    page: 0,
                    scale_percent: 100.0,
                    preview_page: 0,
                    preview,
                    preview_zoom: 1.0,
                    calibration_points: [None, None],
                    actual_distance: 0.0,
                    calibration_unit: CalibrationUnit::Mm,
                });
            }
            Err(error) => self.note = Some(format!("PDF tidak dapat dibaca: {error:#}")),
        }
    }

    fn pdf_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.pdf_dialog.take() else {
            return;
        };
        if dialog.preview_page != dialog.page {
            let page = dialog.info.pages[dialog.page].number;
            dialog.preview = pdf::import_page(&dialog.path, page, 1.0).ok();
            dialog.preview_page = dialog.page;
            dialog.calibration_points = [None, None];
        }
        let mut keep = true;
        let mut import = false;
        let mut calibration_error = None;
        egui::Window::new("Import Pattern PDF")
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(format!("File: {}", dialog.info.file_name));
                ui.label(format!("{} halaman", dialog.info.pages.len()));
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Halaman");
                    egui::ComboBox::from_id_salt("pdf-page")
                        .selected_text((dialog.info.pages[dialog.page].number).to_string())
                        .show_ui(ui, |ui| {
                            for (index, page) in dialog.info.pages.iter().enumerate() {
                                ui.selectable_value(
                                    &mut dialog.page,
                                    index,
                                    format!(
                                        "{} — {:.1} × {:.1} mm",
                                        page.number, page.width_mm, page.height_mm
                                    ),
                                );
                            }
                        });
                });
                let page = &dialog.info.pages[dialog.page];
                ui.label(format!(
                    "Ukuran halaman: {:.1} × {:.1} mm ({})",
                    page.width_mm,
                    page.height_mm,
                    if page.width_mm >= page.height_mm { "landscape" } else { "portrait" }
                ));
                ui.separator();
                ui.label("Preview halaman (klik dua titik untuk kalibrasi)");
                ui.horizontal(|ui| {
                    ui.label("Zoom");
                    ui.add(egui::Slider::new(&mut dialog.preview_zoom, 0.25..=4.0).suffix("×"));
                    if ui.button("Fit halaman").clicked() {
                        dialog.preview_zoom = 1.0;
                    }
                    if ui.button("Hapus titik").clicked() {
                        dialog.calibration_points = [None, None];
                    }
                });
                let preview_size = egui::vec2(520.0, 330.0);
                let (preview_rect, preview_response) =
                    ui.allocate_exact_size(preview_size, egui::Sense::click());
                let painter = ui.painter_at(preview_rect);
                painter.rect_filled(preview_rect, 2.0, egui::Color32::from_gray(245));
                painter.rect_stroke(
                    preview_rect,
                    2.0,
                    Stroke::new(1.0_f32, egui::Color32::from_gray(150)),
                    egui::StrokeKind::Inside,
                );
                let page = &dialog.info.pages[dialog.page];
                if let Some(preview) = &dialog.preview {
                    for piece in &preview.pieces {
                        let points: Vec<_> = piece
                            .polygon()
                            .into_iter()
                            .map(|p| preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, p))
                            .collect();
                        if points.len() > 1 {
                            painter.add(egui::Shape::closed_line(
                                points,
                                Stroke::new(1.5_f32, egui::Color32::from_rgb(35, 95, 165)),
                            ));
                        }
                    }
                    for line in &preview.open_paths {
                        let points: Vec<_> = line
                            .tessellate(24)
                            .into_iter()
                            .map(|p| preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, p))
                            .collect();
                        if points.len() > 1 {
                            painter.add(egui::Shape::line(
                                points,
                                Stroke::new(1.0_f32, egui::Color32::from_rgb(190, 90, 40)),
                            ));
                        }
                    }
                }
                for (index, point) in dialog.calibration_points.iter().enumerate() {
                    if let Some(point) = point {
                        painter.circle_filled(
                            preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, *point),
                            5.0,
                            egui::Color32::from_rgb(210, 45, 45),
                        );
                        painter.text(
                            preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, *point) + egui::vec2(7.0, -7.0),
                            egui::Align2::LEFT_BOTTOM,
                            (index + 1).to_string(),
                            egui::FontId::default(),
                            egui::Color32::from_rgb(150, 20, 20),
                        );
                    }
                }
                if let [Some(a), Some(b)] = dialog.calibration_points {
                    let a_screen = preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, a);
                    let b_screen = preview_transform(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, b);
                    painter.line_segment([a_screen, b_screen], Stroke::new(2.0_f32, egui::Color32::from_rgb(210, 45, 45)));
                    ui.label(format!("Jarak PDF: {:.2} mm", a.distance(b)));
                } else {
                    ui.small("Pilih titik 1 lalu titik 2 pada preview.");
                }
                if preview_response.clicked() {
                    if let Some(pos) = preview_response.interact_pointer_pos() {
                        let point = preview_point(preview_rect, page.width_mm, page.height_mm, dialog.preview_zoom, pos);
                        if dialog.calibration_points[0].is_none() || dialog.calibration_points[1].is_some() {
                            dialog.calibration_points = [Some(point), None];
                        } else {
                            dialog.calibration_points[1] = Some(point);
                        }
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Skala manual");
                    ui.add(
                        egui::DragValue::new(&mut dialog.scale_percent)
                            .range(0.01..=100_000.0)
                            .suffix(" %"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Jarak sebenarnya");
                    ui.add(egui::DragValue::new(&mut dialog.actual_distance).range(0.0..=1_000_000.0));
                    egui::ComboBox::from_id_salt("pdf-calibration-unit")
                        .selected_text(dialog.calibration_unit.label())
                        .show_ui(ui, |ui| {
                            for unit in [CalibrationUnit::Mm, CalibrationUnit::Cm, CalibrationUnit::Inch] {
                                ui.selectable_value(&mut dialog.calibration_unit, unit, unit.label());
                            }
                        });
                    if ui.button("Terapkan kalibrasi").clicked() {
                        if let [Some(a), Some(b)] = dialog.calibration_points {
                            match pdf::calibration_scale(a.distance(b), dialog.actual_distance, dialog.calibration_unit) {
                                Ok(scale) => dialog.scale_percent = scale * 100.0,
                                Err(error) => calibration_error = Some(error.to_string()),
                            }
                        } else {
                            calibration_error = Some("Pilih dua titik kalibrasi terlebih dahulu".into());
                        }
                    }
                });
                if let [Some(a), Some(b)] = dialog.calibration_points {
                    let distance = a.distance(b);
                    if let Ok(scale) = pdf::calibration_scale(distance, dialog.actual_distance, dialog.calibration_unit) {
                        ui.small(format!("Faktor: {:.4}× ({}%)", scale, scale * 100.0));
                    }
                }
                if let Some(error) = calibration_error {
                    ui.colored_label(egui::Color32::from_rgb(180, 30, 30), error);
                }
                let (closed, open, unsupported) = dialog.preview.as_ref().map_or((0, 0, 0), |p| (p.pieces.len(), p.open_paths.len(), p.unsupported_operators.len()));
                ui.small(format!("Ringkasan: {closed} closed path, {open} open path, {unsupported} operator tidak didukung"));
                ui.separator();
                ui.label("Metode import");
                let _ = ui.radio(true, "Vector path (garis, rectangle, closed path)");
                ui.add_enabled(false, egui::RadioButton::new(false, "Raster reference (renderer belum tersedia)"));
                ui.add_enabled(false, egui::RadioButton::new(false, "Hybrid (renderer belum tersedia)"));
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Batal").clicked() {
                        keep = false;
                    }
                    if ui.button("Import vector").clicked() {
                        import = true;
                        keep = false;
                    }
                });
            });
        if import {
            let page = dialog.info.pages[dialog.page].number;
            match pdf::import_page(&dialog.path, page, dialog.scale_percent / 100.0) {
                Ok(mut imported) => {
                    for (index, piece) in imported.pieces.iter_mut().enumerate() {
                        let candidate = recognition::detect_piece(index, piece);
                        if candidate.confidence == recognition::Confidence::High {
                            piece.category = candidate.suggested_category;
                        }
                    }
                    let count = imported.pieces.len();
                    if count == 0 {
                        self.note = Some(
                            "PDF tidak memiliki closed path yang dapat dijadikan komponen; tidak ada objek yang diimport."
                                .into(),
                        );
                        return;
                    }
                    imported.assign_open_paths();
                    let calibration = match dialog.calibration_points {
                        [Some(a), Some(b)] => Some((
                            a,
                            b,
                            a.distance(b),
                            dialog.actual_distance,
                            dialog.calibration_unit,
                        )),
                        _ => None,
                    };
                    let record = PdfImportRecord {
                        source_file: dialog.info.file_name.clone(),
                        page,
                        scale_factor: dialog.scale_percent / 100.0,
                        unit: calibration
                            .map_or_else(|| "mm".into(), |(_, _, _, _, unit)| unit.label().into()),
                        measured_distance_mm: calibration.map(|(_, _, measured, _, _)| measured),
                        actual_distance: calibration.map(|(_, _, _, actual, _)| actual),
                        points_mm: calibration.map(|(a, b, _, _, _)| [a, b]),
                    };
                    if let Some(draft) = &mut self.draft {
                        let start = draft.work.pieces.len();
                        draft.work.pieces.extend(imported.pieces);
                        draft.work.pdf_imports.push(record);
                        for piece in &draft.work.pieces[start..] {
                            self.shifts.insert(piece.id.clone(), geometry::pt(0.0, 0.0));
                        }
                        self.piece = start;
                        self.also.clear();
                        self.canvas.fit();
                        self.note = Some(format!(
                            "{count} komponen vector diimport dari halaman {page}"
                        ));
                    } else {
                        let stem = dialog
                            .info
                            .file_name
                            .strip_suffix(".pdf")
                            .or_else(|| dialog.info.file_name.strip_suffix(".PDF"))
                            .unwrap_or(&dialog.info.file_name);
                        let id = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map_or(0, |duration| duration.as_nanos());
                        self.edit(Template {
                            id: format!("pdf-{id}"),
                            name: format!("{stem} (PDF)"),
                            category: "Imported PDF".into(),
                            size: "M".into(),
                            version: 1,
                            pieces: imported.pieces,
                            pdf_imports: vec![record],
                            seams: Vec::new(),
                            artwork_assets: Vec::new(),
                            artworks: Vec::new(),
                            panel_styles: Vec::new(),
                        });
                        // Belum ada di database: tandai belum disimpan.
                        if let Some(draft) = &mut self.draft {
                            draft.saved.pieces.clear();
                        }
                        self.canvas.fit();
                        self.note = Some(format!(
                            "{count} komponen vector diimport sebagai draf baru dari halaman {page}"
                        ));
                    }
                    if !imported.unsupported_operators.is_empty() {
                        self.note = Some(format!(
                            "Import selesai dengan operator PDF yang diabaikan: {}",
                            imported.unsupported_operators.join(", ")
                        ));
                    }
                }
                Err(error) => self.note = Some(format!("Import PDF gagal: {error:#}")),
            }
        } else if keep {
            self.pdf_dialog = Some(dialog);
        }
    }

    pub fn discard(&mut self) {
        self.draft = None;
        self.picked = None;
    }

    fn edit(&mut self, t: Template) {
        self.draft = Some(Draft {
            saved: t.clone(),
            work: t,
            undo: Vec::new(),
            redo: Vec::new(),
        });
        self.picked = None;
        self.piece = 0;
        self.vertex = 0;
        self.also.clear();
        self.shifts.clear();
        self.draw.cancel();
        self.sew.cancel();
        self.seam_selected = None;
        self.selected_vertices.clear();
        self.canvas.fit();
        self.canvas.tool = Tool::Node;
        self.show_library = false;
    }

    fn run(&mut self, library: &Library, command: Command) -> Result<Option<String>> {
        let mut message = None;
        match command {
            Command::Open(entry) => {
                if entry.status == Status::Draft {
                    self.edit(entry.template);
                } else {
                    self.discard();
                    self.picked = Some(*entry);
                    self.canvas.fit();
                    self.canvas.tool = Tool::Select;
                }
            }
            Command::Create => {
                let t = library.create(self.new_name.trim(), self.new_size.trim())?;
                self.new_name.clear();
                self.edit(t);
            }
            Command::NewVersion => {
                if let Some(p) = &self.picked {
                    let t = library.new_version(&p.template.id, &p.template.size)?;
                    self.edit(t);
                }
            }
            Command::NewSize => {
                if let Some(p) = &self.picked {
                    let t = library.new_size(&p.template, self.new_size.trim())?;
                    self.edit(t);
                }
            }
            Command::Retire => {
                if let Some(p) = self.picked.take() {
                    library.retire(&p.template.id, &p.template.size)?;
                    message = Some("Dinonaktifkan untuk project baru".into());
                }
            }
            Command::Save => {
                if let Some(d) = &mut self.draft {
                    library.save_draft(&d.saved.key(), &d.work)?;
                    d.saved = d.work.clone();
                    message = Some("Draf disimpan".into());
                }
            }
            Command::Publish => {
                if let Some(d) = &self.draft {
                    library.publish(&d.saved.key())?;
                    log::info!("Pola diterbitkan: {} v{}", d.saved.name, d.saved.version);
                    message = Some(format!("Versi {} diterbitkan", d.saved.version));
                    self.draft = None;
                }
            }
            Command::Undo => {
                if let Some(d) = &mut self.draft {
                    if d.undo() {
                        self.also.clear();
                    }
                }
            }
            Command::Redo => {
                if let Some(d) = &mut self.draft {
                    if d.redo() {
                        self.also.clear();
                    }
                }
            }
            Command::Close => self.discard(),
        }
        Ok(message)
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Command> {
        use egui::{Event, Key};
        if ctx.wants_keyboard_input() {
            return None;
        }
        let (command, shift, events) =
            ctx.input(|i| (i.modifiers.command, i.modifiers.shift, i.events.clone()));
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        // Salin/potong/tempel datang sebagai event khusus, bukan penekanan tombol.
        let mut copied = false;
        for event in &events {
            match event {
                Event::Copy => {
                    self.copy_selection();
                    copied = true;
                }
                Event::Cut => {
                    self.copy_selection();
                    self.canvas.tool = Tool::Select;
                    self.delete_selection();
                    copied = true;
                }
                Event::Paste(_) => self.paste(self.clipboard.clone(), geometry::pt(20.0, 20.0)),
                _ => {}
            }
        }
        if copied && !self.clipboard.is_empty() {
            // Event tempel hanya muncul bila clipboard sistem berisi teks.
            ctx.copy_text("Komponen Garment Studio".into());
        }
        if command {
            if pressed(Key::Z) {
                return Some(Command::Undo);
            }
            if pressed(Key::Y) {
                return Some(Command::Redo);
            }
            if pressed(Key::S) {
                return Some(Command::Save);
            }
            if pressed(Key::D) {
                self.duplicate();
            }
            if pressed(Key::A) {
                if let Some(d) = &self.draft {
                    self.also = (0..d.work.pieces.len()).collect();
                }
            }
            return None;
        }
        if pressed(Key::Plus) || pressed(Key::Equals) {
            self.canvas.zoom_step = Some(1.25);
        }
        if pressed(Key::Minus) {
            self.canvas.zoom_step = Some(0.8);
        }
        self.draft.as_ref()?;
        for (key, tool) in [
            (Key::V, Tool::Select),
            (Key::N, Tool::Node),
            (Key::R, if shift { Tool::Rotate } else { Tool::Rect }),
            (Key::E, Tool::Ellipse),
            (Key::L, Tool::Line),
            (Key::P, Tool::Pen),
            (Key::J, if shift { Tool::SewFree } else { Tool::Sew }),
            (Key::K, Tool::SewEdit),
            (Key::S, Tool::Scale),
        ] {
            if pressed(key) {
                self.canvas.tool = tool;
                self.show_library = false;
                self.sew.cancel();
            }
        }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            // Pada alat jahit, tombol ini hanya menyentuh jahitan, bukan komponen.
            if !self.canvas.tool.sews() {
                self.delete_selection();
            } else if pressed(Key::Backspace) && self.sew.busy() {
                self.sew.back();
            } else {
                self.delete_seam();
            }
        }
        if pressed(Key::Escape) && !self.draw.cancel() {
            self.also.clear();
            self.selected_vertices.clear();
            self.turning = None;
            self.sew.cancel();
        }
        None
    }

    /// Menggambar seluruh layar admin. Mengembalikan pesan status.
    pub fn show(&mut self, ctx: &egui::Context, library: &Library) -> Result<Option<String>> {
        let before = self.draft.as_ref().map(|d| d.work.clone());
        let mut command = self.shortcuts(ctx);

        toolbar::context_bar(ctx, |ui| self.controls(ui));
        self.pdf_dialog(ctx);
        self.rail(ctx);
        let p = theme::of(ctx.style().visuals.dark_mode);

        egui::SidePanel::right("admin_dock")
            .default_width(290.0)
            .width_range(260.0..=400.0)
            .show(ctx, |ui| {
                widgets::title(ui, "Objek & properti");
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if self.draft.is_none() && self.picked.is_none() {
                            widgets::muted(ui, "Tekan \"Buka pola…\" untuk mulai mengedit.");
                            return;
                        }
                        self.transform_panels(ui);
                        self.seam_panel(ui);
                        if self.draft.is_some() {
                            widgets::section(ui, "Komponen", true, |ui| self.components(ui));
                        }
                        if let Some(c) = self.fields(ui) {
                            command = Some(c);
                        }
                    });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.canvas))
            .show(ctx, |ui| {
                if self.draft.is_none() && self.picked.is_none() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        if widgets::primary(ui, Icon::Open, "Buka pola…", true).clicked() {
                            self.choosing = true;
                        }
                    });
                } else {
                    match self.view_mode {
                        view3d::Mode::Pattern => self.editor(ui),
                        view3d::Mode::Split => {
                            egui::SidePanel::right("admin_split3d")
                                .default_width(ui.available_width() * 0.45)
                                .width_range(260.0..=ui.available_width() * 0.75)
                                .show_inside(ui, |ui| self.model(ui));
                            self.editor(ui);
                        }
                        view3d::Mode::Model => self.model(ui),
                    }
                }
            });
        command = self.open_dialog(ctx, library)?.or(command);
        command = self.queued.take().or(command);
        command = self.confirm_dialog(ctx).or(command);

        // Satu langkah urungkan per gerakan.
        if let (Some(d), Some(before)) = (&mut self.draft, before) {
            if d.work != before && !self.gesture {
                d.record(before);
                self.gesture = true;
            }
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            self.gesture = false;
        }
        match command {
            Some(c) => self.run(library, c),
            None => Ok(self.note.take()),
        }
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        if self.draft.is_none() && self.picked.is_none() {
            return;
        }
        if let (Some(d), Some(world)) = (&self.draft, self.canvas.cursor) {
            if let Some(shift) = d
                .work
                .pieces
                .get(self.piece)
                .and_then(|p| self.shifts.get(&p.id))
            {
                let (x, y) = (world.x - shift.x, world.y - shift.y);
                widgets::muted(ui, format!("X {x:.1}  Y {y:.1} mm"));
                ui.separator();
            }
        }
        if let Some(zoom) = self.canvas.zoom_percent() {
            widgets::muted(ui, format!("Zoom {zoom:.0}%"));
            ui.separator();
        }
        let unit = if self.canvas.grid_cm { "cm" } else { "mm" };
        let grid = if self.canvas.grid { "aktif" } else { "mati" };
        let snap = if self.snap_grid { " · Snap 1 mm" } else { "" };
        widgets::muted(ui, format!("Satuan {unit} · Grid {grid}{snap}"));
        if self.draft.is_some() {
            ui.separator();
            let p = theme::palette(ui);
            if self.is_dirty() {
                widgets::badge(ui, Icon::Warning, "Belum disimpan", p.warning);
            } else {
                widgets::badge(ui, Icon::Check, "Tersimpan", p.success);
            }
        }
    }

    pub fn status_left(&self, ui: &mut egui::Ui) {
        let template = self
            .draft
            .as_ref()
            .map(|d| &d.work)
            .or(self.picked.as_ref().map(|p| &p.template));
        let Some(template) = template else {
            widgets::muted(ui, "Tekan \"Buka pola…\" untuk mulai mengedit.");
            return;
        };
        status_bar::field(ui, self.canvas.tool.name());
        status_bar::field(ui, format!("{} {}", template.name, template.size));
        if let Some(piece) = template.pieces.get(self.piece) {
            status_bar::field(ui, piece.name.as_str());
        }
        if self.canvas.tool == Tool::Node {
            let detail = self
                .draft
                .as_ref()
                .and_then(|draft| draft.work.pieces.get(self.piece))
                .and_then(|piece| piece.outline.get(self.vertex))
                .map(|vertex| format!("Simpul {} · {:?}", self.vertex + 1, vertex.handle_mode));
            status_bar::field(
                ui,
                detail.unwrap_or_else(|| format!("{} titik dipilih", self.selected_vertices.len())),
            );
        }
        widgets::muted(ui, self.canvas.tool.hint());
    }

    fn transform_panels(&mut self, ui: &mut egui::Ui) {
        let tool = self.canvas.tool;
        if !matches!(tool, Tool::Scale | Tool::Rotate) {
            return;
        }
        let Some(template) = self.draft.as_ref().map(|d| d.work.clone()) else {
            return;
        };
        let shifts = self.shifts_for(&template.pieces);
        let selection = self.selection(template.pieces.len());
        let (lo, hi) = transform::bounds(&template, &selection, &shifts);
        widgets::title(ui, tool.name());
        widgets::muted(ui, format!("{} komponen terpilih", selection.len()));
        let op = if tool == Tool::Scale {
            self.transform.scale_panel(ui, hi.x - lo.x, hi.y - lo.y)
        } else {
            self.transform.rotate_panel(ui)
        };
        if let Some(op) = op {
            self.operate(op);
        }
        ui.separator();
    }

    fn detect_categories(&mut self) {
        let Some(draft) = &mut self.draft else { return };
        let mut high_confidence = 0;
        for (index, piece) in draft.work.pieces.iter_mut().enumerate() {
            let candidate = recognition::detect_piece(index, piece);
            if candidate.confidence == recognition::Confidence::High {
                piece.category = candidate.suggested_category;
                high_confidence += 1;
            }
        }
        self.note = Some(format!(
            "Analisis selesai: {high_confidence} kategori dikenali dari label; bentuk lain perlu ditinjau manual."
        ));
    }

    fn components(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.draft else { return };
        let mut detect = false;
        ui.horizontal(|ui| {
            ui.label("Cari");
            ui.add(egui::TextEdit::singleline(&mut self.piece_query).desired_width(120.0));
            egui::ComboBox::from_id_salt("piece-category-filter")
                .selected_text(
                    self.piece_filter
                        .map_or("Semua kategori", PieceCategory::label),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.piece_filter, None, "Semua kategori");
                    for category in PieceCategory::ALL {
                        ui.selectable_value(
                            &mut self.piece_filter,
                            Some(category),
                            category.label(),
                        );
                    }
                });
        });
        if widgets::button(ui, Icon::Search, "Analisis kandidat pola").clicked() {
            detect = true;
        }
        let mut select = None;
        for (i, p) in d.work.pieces.iter_mut().enumerate() {
            if !widgets::matches(&self.piece_query, &[&p.name, p.category.label()])
                || self
                    .piece_filter
                    .is_some_and(|category| category != p.category)
            {
                continue;
            }
            ui.horizontal(|ui| {
                let (eye, tip) = if p.visible {
                    (Icon::Eye, "Sembunyikan")
                } else {
                    (Icon::EyeOff, "Tampilkan")
                };
                if widgets::tool_button(ui, Size::Small, eye, tip, true, false).clicked() {
                    p.visible = !p.visible;
                }
                let (lock, tip) = if p.locked {
                    (Icon::Lock, "Buka kunci")
                } else {
                    (Icon::Unlock, "Kunci (tidak bisa diseret)")
                };
                if widgets::tool_button(ui, Size::Small, lock, tip, true, p.locked).clicked() {
                    p.locked = !p.locked;
                }
                let on = self.piece == i || self.also.contains(&i);
                if ui.selectable_label(on, &p.name).clicked() {
                    select = Some((i, ui.input(|input| input.modifiers.shift)));
                }
                widgets::muted(ui, p.category.label());
            });
        }
        if detect {
            self.detect_categories();
        }
        if let Some((i, extend)) = select {
            self.choose(i, extend);
        }
        let Some(d) = &mut self.draft else { return };
        let mut copy_wanted = false;
        let count = d.work.pieces.len();
        self.piece = self.piece.min(count.saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            if widgets::icon_button(ui, Icon::Plus, "Komponen baru", count < 64, false).clicked() {
                let n = next_piece(&d.work);
                d.work.pieces.push(Piece::rectangle(
                    format!("piece-{n}"),
                    &format!("Komponen {n}"),
                    200.0,
                    200.0,
                ));
                self.piece = d.work.pieces.len() - 1;
                self.vertex = 0;
                self.selected_vertices.clear();
                self.canvas.fit();
            }
            if widgets::icon_button(
                ui,
                Icon::Duplicate,
                "Duplikat terpilih (Ctrl+D)",
                true,
                false,
            )
            .clicked()
            {
                copy_wanted = true;
            }
            if widgets::icon_button(ui, Icon::Up, "Naikkan urutan", self.piece > 0, false).clicked()
            {
                self.also.clear();
                d.work.pieces.swap(self.piece, self.piece - 1);
                self.piece -= 1;
            }
            let down = self.piece + 1 < d.work.pieces.len();
            if widgets::icon_button(ui, Icon::Down, "Turunkan urutan", down, false).clicked() {
                self.also.clear();
                d.work.pieces.swap(self.piece, self.piece + 1);
                self.piece += 1;
            }
            let many = d.work.pieces.len() > 1;
            if widgets::icon_button(
                ui,
                Icon::Trash,
                "Hapus komponen (bisa diurangkan)",
                many,
                false,
            )
            .clicked()
            {
                self.also.clear();
                d.work.pieces.remove(self.piece);
                self.piece = self.piece.min(d.work.pieces.len() - 1);
                self.selected_vertices.clear();
            }
        });
        if copy_wanted {
            self.duplicate();
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) -> Option<Command> {
        let confirm = self.confirm?;
        let (text, label) = match confirm {
            Confirm::Retire => ("Nonaktifkan pola ini untuk project baru?", "Nonaktifkan"),
            Confirm::Discard => ("Draf pola belum disimpan. Buang perubahan?", "Buang"),
        };
        let mut command = None;
        let response = widgets::modal(ctx, "admin_confirm").show(ctx, |ui| {
            ui.set_width(380.0);
            widgets::title(ui, "Konfirmasi");
            ui.label(text);
            ui.horizontal(|ui| {
                if widgets::danger(ui, Icon::Warning, label).clicked() {
                    command = Some(match confirm {
                        Confirm::Retire => Command::Retire,
                        Confirm::Discard => Command::Close,
                    });
                }
                ui.button("Batal").clicked()
            })
            .inner
        });
        if command.is_some() || response.inner || response.should_close() {
            self.confirm = None;
        }
        command
    }

    fn fields(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let mut command = None;
        let p = theme::palette(ui);
        if let Some(picked) = &self.picked {
            widgets::title(
                ui,
                &format!(
                    "{} {} v{}",
                    picked.template.name, picked.template.size, picked.template.version
                ),
            );
            let (icon, status) = status_label(picked.status);
            widgets::badge(ui, icon, status, p.muted);
            widgets::note(ui, Icon::Lock, "Versi terbit tidak bisa diubah.", p.muted);
            if widgets::primary(ui, Icon::Plus, "Buat versi baru", true).clicked() {
                command = Some(Command::NewVersion);
            }
            ui.add(egui::TextEdit::singleline(&mut self.new_size).hint_text("Ukuran baru"));
            if widgets::button(ui, Icon::Duplicate, "Salin ke ukuran").clicked() {
                command = Some(Command::NewSize);
            }
            if picked.status == Status::Published
                && widgets::danger(ui, Icon::Archive, "Nonaktifkan").clicked()
            {
                self.confirm = Some(Confirm::Retire);
            }
            return command;
        }
        let Some(d) = &mut self.draft else {
            widgets::empty_state(
                ui,
                Icon::Node,
                "Belum ada pola dibuka",
                "Tekan \"Buka pola…\".",
            );
            return None;
        };
        let errors = validate(&d.work);
        let dirty = d.work != d.saved;
        widgets::title(ui, &format!("Draf versi {}", d.work.version));
        if !errors.is_empty() {
            widgets::badge(ui, Icon::Alert, "Pola tidak valid", p.error);
        } else if dirty {
            widgets::badge(ui, Icon::Warning, "Belum disimpan", p.warning);
        } else {
            widgets::badge(ui, Icon::Check, "Tersimpan", p.success);
        }
        let save_reason = if !errors.is_empty() {
            "Pola masih punya galat validasi."
        } else {
            "Tidak ada perubahan untuk disimpan."
        };
        let publish_reason = if !errors.is_empty() {
            "Pola masih punya galat validasi."
        } else {
            "Simpan draf dulu sebelum menerbitkan."
        };
        ui.horizontal(|ui| {
            if widgets::primary(ui, Icon::Save, "Simpan draf", dirty && errors.is_empty())
                .on_disabled_hover_text(save_reason)
                .clicked()
            {
                command = Some(Command::Save);
            }
            if ui
                .add_enabled_ui(!dirty && errors.is_empty(), |ui| {
                    widgets::button(ui, Icon::Publish, "Terbitkan")
                })
                .inner
                .on_disabled_hover_text(publish_reason)
                .clicked()
            {
                command = Some(Command::Publish);
            }
        });
        // Alasan tombol nonaktif ditulis, tidak hanya lewat tooltip.
        if !errors.is_empty() {
            widgets::muted(ui, "Simpan dan Terbitkan nonaktif: lihat Validasi.");
        } else if !dirty {
            widgets::muted(ui, "Simpan nonaktif: tidak ada perubahan.");
        } else {
            widgets::muted(ui, "Terbitkan nonaktif: simpan draf dulu.");
        }
        let close = if dirty { "Buang perubahan" } else { "Tutup" };
        if widgets::button(ui, Icon::Close, close).clicked() {
            if dirty {
                self.confirm = Some(Confirm::Discard);
            } else {
                command = Some(Command::Close);
            }
        }
        if !errors.is_empty() {
            widgets::section(ui, "Validasi", true, |ui| {
                for e in &errors {
                    widgets::note(ui, Icon::Alert, &e.to_string(), p.error);
                }
            });
        }
        widgets::section(ui, "Umum", false, |ui| {
            ui.label("Nama template");
            ui.text_edit_singleline(&mut d.work.name);
            ui.label("Kategori");
            ui.text_edit_singleline(&mut d.work.category);
            ui.label("Ukuran");
            ui.add_enabled(
                d.work.version == 1,
                egui::TextEdit::singleline(&mut d.work.size),
            )
            .on_disabled_hover_text("Ukuran hanya bisa diubah pada versi 1.");
        });
        let piece = d.work.pieces.get_mut(self.piece)?;
        ui.separator();
        widgets::muted(ui, "Komponen terpilih");
        ui.add(egui::TextEdit::singleline(&mut piece.name).desired_width(f32::INFINITY));
        egui::ComboBox::from_id_salt("piece-category")
            .selected_text(piece.category.label())
            .show_ui(ui, |ui| {
                for category in PieceCategory::ALL {
                    ui.selectable_value(&mut piece.category, category, category.label());
                }
            });
        widgets::section(ui, "Transform", true, |ui| {
            let (lo, _) = piece.bounds();
            let mut position = [lo.x, lo.y];
            ui.horizontal(|ui| {
                ui.label("Kiri atas (mm)");
                let x = ui
                    .add(egui::DragValue::new(&mut position[0]).prefix("X "))
                    .changed();
                let y = ui
                    .add(egui::DragValue::new(&mut position[1]).prefix("Y "))
                    .changed();
                if x || y {
                    piece.translate(geometry::pt(position[0] - lo.x, position[1] - lo.y));
                }
            });
        });
        widgets::section(ui, "Dimensi", true, |ui| {
            let (lo, hi) = piece.bounds();
            ui.label(format!(
                "{:.1} × {:.1} cm",
                (hi.x - lo.x) / 10.0,
                (hi.y - lo.y) / 10.0
            ));
            ui.label(format!(
                "Luas {:.1} cm² · Keliling {:.1} cm",
                piece.area() / 100.0,
                piece.perimeter() / 10.0
            ));
        });
        self.vertex = self.vertex.min(piece.outline.len().saturating_sub(1));
        let i = self.vertex;
        let old = piece.outline.get(i)?.edge.clone();
        widgets::section(ui, "Kontur", true, |ui| {
            ui.label(format!("Titik {} dari {}", i + 1, piece.outline.len()));
            let mut point = piece.outline[i].point;
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut point.x)
                        .prefix("X ")
                        .suffix(" mm"),
                );
                ui.add(
                    egui::DragValue::new(&mut point.y)
                        .prefix("Y ")
                        .suffix(" mm"),
                );
            });
            if point != piece.outline[i].point {
                move_vertex(piece, i, point);
            }
            let mut edge = old.clone();
            ui.horizontal(|ui| {
                ui.label("Nama sisi");
                ui.text_edit_singleline(&mut edge);
            });
            // Nama ganda atau kosong ditolak agar notch tidak berpindah sisi.
            if edge != old && !edge.is_empty() && piece.outline.iter().all(|v| v.edge != edge) {
                for n in piece.notches.iter_mut().filter(|n| n.edge == old) {
                    n.edge = edge.clone();
                }
                piece.outline[i].edge = edge;
            }
            if let Some(length) = piece.edge_length(&piece.outline[i].edge) {
                ui.label(format!("Panjang sisi: {:.2} cm", length / 10.0));
            }
            ui.checkbox(&mut self.snap_grid, "Snap titik 1 mm");
        });
        let edge = piece.outline.get(i)?.edge.clone();
        let size = d.work.size.clone();
        let piece = d.work.pieces.get_mut(self.piece)?;
        widgets::section(ui, "Kampuh", false, |ui| props::allowance(ui, piece, i));
        widgets::section(ui, "Grainline", false, |ui| props::grainline(ui, piece));
        widgets::section(ui, "Notch", false, |ui| props::notches(ui, piece, &edge));
        widgets::section(ui, "Anotasi", false, |ui| {
            props::annotation(ui, piece, &size)
        });
        widgets::section(ui, "Garis konstruksi", false, |ui| {
            widgets::muted(ui, format!("{} garis", piece.internal_lines.len()));
            if widgets::button(ui, Icon::Plus, "Garis konstruksi").clicked() {
                add_construction_line(piece);
            }
        });
        command
    }

    /// Perintah yang berlaku untuk titik atau komponen terpilih.
    fn rail(&mut self, ctx: &egui::Context) {
        let tool = self.canvas.tool;
        let draft = self.draft.is_some();
        let open = draft || self.picked.is_some();
        let grain = self
            .draft
            .as_ref()
            .and_then(|d| d.work.pieces.get(self.piece))
            .is_some_and(|p| p.grainline.is_some());
        let curved = self
            .draft
            .as_ref()
            .and_then(|d| d.work.pieces.get(self.piece))
            .and_then(|p| p.outline.get(self.vertex))
            .is_some_and(|v| v.curve.is_some());
        let view = |icon, tip, t: Tool| {
            if open {
                item(icon, tip, Rail::Use(t)).active(tool == t)
            } else {
                unavailable(icon, "Buka pola dulu")
            }
        };
        let edit = |icon, tip, action| {
            if draft {
                item(icon, tip, action)
            } else {
                unavailable(icon, "Buka draf untuk mengedit pola")
            }
        };
        let general = vec![
            view(Icon::Select, "Pilih komponen", Tool::Select),
            if draft {
                item(Icon::Node, "Edit titik", Rail::Use(Tool::Node)).active(tool == Tool::Node)
            } else {
                unavailable(Icon::Node, "Edit titik — buka draf dulu")
            },
            view(
                Icon::Pan,
                "Geser kanvas (juga Spasi+seret / tombol tengah)",
                Tool::Pan,
            ),
            view(
                Icon::Zoom,
                "Zoom: klik / Shift+klik (juga roda mouse)",
                Tool::Zoom,
            ),
        ];
        let pattern = vec![
            edit(
                Icon::AddVertex,
                "Tambah titik di sisi terpilih",
                Rail::AddVertex,
            ),
            edit(
                Icon::Bezier,
                "Ubah sisi terpilih: lurus ↔ lengkung Bézier",
                Rail::ToggleCurve,
            ),
            if curved {
                edit(
                    Icon::SplitCurve,
                    "Belah kurva terpilih di tengah",
                    Rail::AddVertex,
                )
            } else {
                unavailable(Icon::SplitCurve, "Belah kurva — pilih sisi lengkung dulu")
            },
            unavailable(
                Icon::Measure,
                "Ukur — belum tersedia; lihat panjang sisi di toolbar",
            ),
            edit(
                Icon::Construction,
                "Tambah garis konstruksi",
                Rail::Construction,
            ),
            if grain {
                unavailable(
                    Icon::Grainline,
                    "Grainline sudah ada — seret ujungnya di kanvas",
                )
            } else {
                edit(Icon::Grainline, "Tambah grainline", Rail::Grainline)
            },
            edit(Icon::Notch, "Tambah notch di sisi terpilih", Rail::Notch),
            edit(Icon::Seam, "Tampilkan/sembunyikan garis kampuh", Rail::Seam),
        ];
        let make = |icon, tip, t: Tool| {
            if draft {
                item(icon, tip, Rail::Use(t)).active(tool == t)
            } else {
                unavailable(icon, "Buka draf untuk menggambar")
            }
        };
        let toggle = |icon, tip, action, on: bool| {
            if open {
                item(icon, tip, action).active(on)
            } else {
                unavailable(icon, "Buka pola dulu")
            }
        };
        let sew = vec![
            make(Icon::Sew, "Jahit segmen (J)", Tool::Sew),
            make(Icon::SewFree, "Jahit bebas (Shift+J)", Tool::SewFree),
            make(Icon::SewEdit, "Edit jahitan (K)", Tool::SewEdit),
            if draft && self.seam_selected.is_some() {
                item(Icon::Trash, "Hapus jahitan terpilih", Rail::DeleteSeam)
            } else {
                unavailable(Icon::Trash, "Hapus jahitan — pilih jahitan dulu")
            },
            toggle(
                Icon::SewShow,
                "Tampilkan semua jahitan",
                Rail::ShowSeams,
                !self.hide_seams,
            ),
            toggle(
                Icon::SewDirection,
                "Tampilkan arah jahit",
                Rail::ShowDirection,
                !self.sew.hide_direction,
            ),
        ];
        let shape = vec![
            make(Icon::Rectangle, "Persegi (R)", Tool::Rect),
            make(Icon::Rounded, "Persegi bulat", Tool::Rounded),
            make(Icon::Ellipse, "Elips (E)", Tool::Ellipse),
            make(Icon::Circle, "Lingkaran", Tool::Circle),
            make(Icon::Polygon, "Poligon", Tool::Polygon),
        ];
        let drawing = vec![
            make(Icon::Line, "Garis dalam (L)", Tool::Line),
            make(Icon::Polyline, "Polyline dalam", Tool::Polyline),
            make(Icon::Pencil, "Pensil", Tool::Pencil),
            make(Icon::Pen, "Pena Bezier (P)", Tool::Pen),
        ];
        let change = vec![
            make(Icon::Scale, "Skala (S)", Tool::Scale),
            make(Icon::Rotate, "Rotasi dan cermin (Shift+R)", Tool::Rotate),
        ];
        let groups = [general, sew, shape, drawing, change, pattern];
        let Some(chosen) = toolbar::rail(ctx, &groups) else {
            return;
        };
        match chosen {
            Rail::Use(tool) => {
                self.canvas.tool = tool;
                self.show_library = false;
                self.drag = None;
                self.drag_vertices.clear();
                self.sew.cancel();
            }
            Rail::Seam => self.canvas.seam_allowance = !self.canvas.seam_allowance,
            Rail::DeleteSeam => self.delete_seam(),
            Rail::ShowSeams => self.hide_seams = !self.hide_seams,
            Rail::ShowDirection => self.sew.hide_direction = !self.sew.hide_direction,
            edit => {
                let Some(work) = self.draft.as_mut().map(|d| &mut d.work) else {
                    return;
                };
                let Some(piece) = work.pieces.get(self.piece) else {
                    return;
                };
                let i = self.vertex.min(piece.outline.len().saturating_sub(1));
                if matches!(edit, Rail::AddVertex) {
                    work.split_edge_at(self.piece, i, 0.5);
                }
                let Some(piece) = work.pieces.get_mut(self.piece) else {
                    return;
                };
                match edit {
                    Rail::AddVertex => {
                        self.vertex = i + 1;
                        self.selected_vertices.clear();
                        self.selected_vertices.insert(i + 1);
                    }
                    Rail::ToggleCurve => toggle_curve(piece, i),
                    Rail::Construction => add_construction_line(piece),
                    Rail::Grainline => add_grainline(piece),
                    Rail::Notch => {
                        let edge = piece.outline[i].edge.clone();
                        add_notch(piece, &edge);
                    }
                    Rail::Use(_)
                    | Rail::Seam
                    | Rail::DeleteSeam
                    | Rail::ShowSeams
                    | Rail::ShowDirection => {}
                }
            }
        }
    }

    /// Isi toolbar kontekstual sesuai alat aktif.
    fn controls(&mut self, ui: &mut egui::Ui) {
        let tool = self.canvas.tool;
        if self.draft.is_none() && self.picked.is_none() {
            widgets::muted(ui, "Pattern Designer — belum ada pola dibuka");
            return;
        }
        let button = |ui: &mut egui::Ui, icon, tip: &str, enabled: bool| {
            widgets::icon_button(ui, icon, tip, enabled, false).clicked()
        };
        let mode = self.view_mode;
        view3d::mode_switch(ui, &mut self.view_mode);
        if mode != self.view_mode {
            self.canvas.fit();
        }
        ui.separator();
        if widgets::icon_button(
            ui,
            Icon::Open,
            "Import Pattern PDF",
            self.draft.is_some(),
            false,
        )
        .clicked()
        {
            self.choose_pdf();
        }
        ui.separator();
        let mut focus = None;
        let mut split = None;
        if let Some(d) = &mut self.draft {
            if button(ui, Icon::Undo, "Urungkan", !d.undo.is_empty()) {
                self.queued = Some(Command::Undo);
            }
            if button(ui, Icon::Redo, "Ulangi", !d.redo.is_empty()) {
                self.queued = Some(Command::Redo);
            }
            ui.separator();
            let pieces = d.work.pieces.clone();
            let shifts = self.shifts_for(&pieces);
            let Some(d) = &mut self.draft else { return };
            if let Some(piece) = d.work.pieces.get_mut(self.piece) {
                let (lo, hi) = piece.bounds();
                let shift = shifts[self.piece];
                focus = Some((
                    crate::canvas::shifted(lo, shift),
                    crate::canvas::shifted(hi, shift),
                ));
                let i = self.vertex.min(piece.outline.len().saturating_sub(1));
                match tool {
                    Tool::Node => {
                        let mut point = piece.outline[i].point;
                        widgets::muted(ui, "Titik");
                        ui.add(
                            egui::DragValue::new(&mut point.x)
                                .prefix("X ")
                                .suffix(" mm"),
                        );
                        ui.add(
                            egui::DragValue::new(&mut point.y)
                                .prefix("Y ")
                                .suffix(" mm"),
                        );
                        if point != piece.outline[i].point {
                            move_vertex(piece, i, point);
                        }
                        if self.selected_vertices.len() == 2 {
                            let mut selected: Vec<usize> =
                                self.selected_vertices.iter().copied().collect();
                            selected.sort_unstable();
                            let first = piece.outline[selected[0]].point;
                            let second = piece.outline[selected[1]].point;
                            let delta = geometry::pt(second.x - first.x, second.y - first.y);
                            let current = delta.distance(geometry::pt(0.0, 0.0));
                            let mut distance = current;
                            ui.horizontal(|ui| {
                                ui.label("Jarak");
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut distance)
                                            .range(0.1..=100_000.0)
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    let direction = if current > 1e-9 {
                                        geometry::pt(delta.x / current, delta.y / current)
                                    } else {
                                        geometry::pt(1.0, 0.0)
                                    };
                                    move_vertex(
                                        piece,
                                        selected[1],
                                        geometry::pt(
                                            first.x + direction.x * distance,
                                            first.y + direction.y * distance,
                                        ),
                                    );
                                }
                            });
                        }
                        if button(ui, Icon::AddVertex, "Tambah titik", true) {
                            split = Some(i);
                            self.vertex = i + 1;
                            self.selected_vertices.clear();
                            self.selected_vertices.insert(i + 1);
                        }
                        let can_remove = piece.outline.len() > 3;
                        if button(
                            ui,
                            Icon::RemoveVertex,
                            "Hapus titik terpilih (minimal 3 titik)",
                            can_remove,
                        ) {
                            let mut remove: Vec<usize> = if self.selected_vertices.is_empty() {
                                vec![i]
                            } else {
                                self.selected_vertices.iter().copied().collect()
                            };
                            remove.sort_unstable_by(|a, b| b.cmp(a));
                            for index in remove {
                                if piece.outline.len() <= 3 {
                                    break;
                                }
                                piece.remove_vertex(index);
                            }
                            self.vertex = self.vertex.min(piece.outline.len() - 1);
                            self.selected_vertices.clear();
                            self.selected_vertices.insert(self.vertex);
                        }
                        let index = self.vertex.min(piece.outline.len().saturating_sub(1));
                        let curved = piece.outline[index].curve.is_some();
                        let tip = if curved {
                            "Jadikan sisi lurus"
                        } else {
                            "Jadikan sisi lengkung"
                        };
                        if widgets::icon_button(ui, Icon::Bezier, tip, true, curved).clicked() {
                            toggle_curve(piece, index);
                        }
                        ui.separator();
                        widgets::muted(ui, "Tipe simpul");
                        let modes = [
                            (HandleMode::Corner, "Sudut"),
                            (HandleMode::Smooth, "Halus"),
                            (HandleMode::Symmetric, "Simetris"),
                        ];
                        let mut selected_mode = piece.outline[index].handle_mode;
                        ui.horizontal(|ui| {
                            for (mode, label) in modes {
                                if ui.selectable_label(selected_mode == mode, label).clicked() {
                                    selected_mode = mode;
                                }
                            }
                        });
                        if selected_mode != piece.outline[index].handle_mode {
                            piece.set_handle_mode(index, selected_mode);
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Pecah pegangan").clicked() {
                                piece.set_handle_mode(index, HandleMode::Corner);
                            }
                            if ui.button("Gabung pegangan").clicked() {
                                piece.set_handle_mode(index, HandleMode::Smooth);
                            }
                        });
                        ui.separator();
                        if let Some(length) = piece.edge_length(&piece.outline[index].edge) {
                            widgets::muted(ui, format!("Sisi {:.2} cm", length / 10.0));
                        }
                        widgets::muted(ui, "Kampuh");
                        ui.add(
                            egui::DragValue::new(&mut piece.seam_allowance)
                                .range(0.0..=50.0)
                                .suffix(" mm"),
                        );
                    }
                    Tool::Select => {
                        let mut position = [lo.x, lo.y];
                        let x = ui
                            .add(egui::DragValue::new(&mut position[0]).prefix("X "))
                            .changed();
                        let y = ui
                            .add(egui::DragValue::new(&mut position[1]).prefix("Y "))
                            .changed();
                        if x || y {
                            piece.translate(geometry::pt(position[0] - lo.x, position[1] - lo.y));
                        }
                        widgets::muted(
                            ui,
                            format!(
                                "L {:.1} cm   T {:.1} cm",
                                (hi.x - lo.x) / 10.0,
                                (hi.y - lo.y) / 10.0
                            ),
                        );
                        ui.separator();
                        if button(ui, Icon::Rotate, "Putar 90°", true) {
                            piece.rotate_clockwise();
                        }
                        if button(ui, Icon::MirrorH, "Cermin kiri/kanan", true) {
                            piece.mirror_horizontal();
                        }
                        if button(ui, Icon::MirrorV, "Cermin atas/bawah", true) {
                            piece.mirror_vertical();
                        }
                        let (icon, tip) = if piece.locked {
                            (Icon::Lock, "Buka kunci")
                        } else {
                            (Icon::Unlock, "Kunci (tidak bisa diseret)")
                        };
                        if widgets::icon_button(ui, icon, tip, true, piece.locked).clicked() {
                            piece.locked = !piece.locked;
                        }
                        let (icon, tip) = if piece.visible {
                            (Icon::Eye, "Sembunyikan")
                        } else {
                            (Icon::EyeOff, "Tampilkan")
                        };
                        if button(ui, icon, tip, true) {
                            piece.visible = !piece.visible;
                        }
                    }
                    Tool::Rounded => {
                        widgets::muted(ui, "Radius sudut");
                        ui.add(
                            egui::DragValue::new(&mut self.draw.radius)
                                .range(0.0..=1000.0)
                                .suffix(" mm"),
                        );
                    }
                    _ => widgets::muted(ui, tool.name()),
                }
                if matches!(tool, Tool::Node | Tool::Select) {
                    ui.separator();
                }
            }
            if let Some(edge) = split {
                d.work.split_edge_at(self.piece, edge, 0.5);
            }
        } else {
            widgets::muted(ui, "Versi terbit (baca saja)");
            ui.separator();
        }
        if button(ui, Icon::ZoomOut, "Perkecil", true) {
            self.canvas.zoom_step = Some(0.8);
        }
        if button(ui, Icon::ZoomIn, "Perbesar", true) {
            self.canvas.zoom_step = Some(1.25);
        }
        if button(ui, Icon::Fit, "Paskan semua", true) {
            self.canvas.fit();
        }
        if button(ui, Icon::Focus, "Zoom ke komponen", focus.is_some()) {
            if let Some((lo, hi)) = focus {
                self.canvas.zoom_to_selection(lo, hi);
            }
        }
        ui.separator();
        ui.menu_button("Tampilan", |ui| {
            ui.checkbox(&mut self.canvas.grid, "Grid");
            ui.checkbox(&mut self.canvas.grid_cm, "Satuan cm");
            ui.checkbox(&mut self.canvas.rulers, "Penggaris");
            ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
            ui.checkbox(&mut self.canvas.seam_allowance, "Kampuh");
            ui.checkbox(&mut self.canvas.notches, "Notch");
            ui.checkbox(&mut self.canvas.grainline, "Grainline");
            ui.checkbox(&mut self.canvas.construction_lines, "Garis dalam");
        });
    }

    fn turn(
        &mut self,
        ui: &egui::Ui,
        frame: &crate::canvas::Frame,
        shifts: &[Point],
        selection: &[usize],
    ) {
        let Some(d) = &mut self.draft else { return };
        let base = self.turning.as_ref().map_or(&d.work, |t| &t.0);
        let (lo, hi) = transform::bounds(base, selection, shifts);
        let pivot = self.transform.pivot(lo, hi);
        let centre = frame.screen(pivot);
        let color = theme::palette(ui).accent;
        frame
            .painter
            .circle_stroke(centre, 6.0, Stroke::new(1.5_f32, color));
        frame.painter.circle_filled(centre, 2.0, color);
        let origin = ui.input(|i| i.pointer.press_origin());
        let pointer = frame.response.interact_pointer_pos();
        let angle = |at: egui::Pos2| {
            let v = at - centre;
            f64::from(v.y).atan2(f64::from(v.x))
        };
        if frame.response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(at) = origin {
                self.pivot_drag = at.distance(centre) <= HIT;
                if !self.pivot_drag {
                    // Pivot dikunci selama memutar agar tidak bergeser mengikuti kotak batas.
                    self.transform.custom = Some(pivot);
                    self.turning = Some((d.work.clone(), angle(at)));
                }
            }
        }
        if let Some(at) = pointer.filter(|_| frame.response.dragged()) {
            if self.pivot_drag {
                self.transform.custom = Some(frame.world(at));
            } else if let Some((start, from)) = &self.turning {
                let mut degrees = (angle(at) - from).to_degrees();
                if ui.input(|i| i.modifiers.shift) {
                    degrees = (degrees / 15.0).round() * 15.0;
                }
                let mut next = start.clone();
                match transform::apply(&mut next, selection, shifts, pivot, Op::Rotate(degrees)) {
                    Ok(()) => d.work = next,
                    Err(e) => self.note = Some(e),
                }
            }
        }
        if frame.response.drag_stopped() {
            self.pivot_drag = false;
            self.turning = None;
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        if let Some(picked) = self.picked.as_ref().map(|entry| &entry.template) {
            let shifts = crate::canvas::layout(&picked.pieces);
            let items: Vec<_> = picked.pieces.iter().zip(shifts).collect();
            let selected = Some(self.piece);
            let frame = self.canvas.show(ui, &items, selected, &[]);
            if frame.response.clicked() && self.canvas.tool == Tool::Select {
                if let Some(at) = frame.response.interact_pointer_pos() {
                    let world = frame.world(at);
                    if let Some(hit) = items.iter().position(|(piece, shift)| {
                        let local = geometry::pt(world.x - shift.x, world.y - shift.y);
                        geometry::contains(&piece.polygon(), local)
                    }) {
                        self.piece = hit;
                    }
                }
            }
            return;
        }
        let tool = self.canvas.tool;
        let p = theme::palette(ui);
        // Belah sisi dijalankan setelah pinjaman komponen selesai, lewat template agar
        // jahitan ikut dipindahkan.
        let mut split = None;
        let Some(d) = &mut self.draft else { return };
        if d.work.pieces.is_empty() {
            return;
        }
        self.piece = self.piece.min(d.work.pieces.len() - 1);
        let pieces = d.work.pieces.clone();
        let shifts = self.shifts_for(&pieces);
        let selection = self.selection(pieces.len());
        let Some(d) = &mut self.draft else { return };
        let items: Vec<_> = d.work.pieces.iter().zip(shifts.iter().copied()).collect();
        let selected_shift = shifts[self.piece];
        let mut handles = Vec::new();
        // Pegangan titik hanya ada pada alat Edit titik.
        if tool == Tool::Node {
            let piece = &d.work.pieces[self.piece];
            let show_node = |i: usize| {
                self.selected_vertices.contains(&i)
                    || (self.selected_vertices.is_empty() && i == self.vertex)
            };
            for i in 0..piece.outline.len() {
                if !show_node(i) {
                    continue;
                }
                if let Some([outgoing, _]) = piece.outline[i].curve {
                    handles.push((Handle::Control(i, 0), outgoing));
                }
                let previous = (i + piece.outline.len() - 1) % piece.outline.len();
                if let Some([_, incoming]) = piece.outline[previous].curve {
                    handles.push((Handle::Control(previous, 1), incoming));
                }
            }
            if let Some(grain) = piece.grainline {
                handles.extend(
                    grain
                        .iter()
                        .enumerate()
                        .map(|(k, p)| (Handle::Grain(k), *p)),
                );
            }
            handles.extend(
                piece
                    .outline
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (Handle::Vertex(i), v.point)),
            );
        } else if tool == Tool::Select {
            let (lo, hi) = d.work.pieces[self.piece].bounds();
            let mid_x = (lo.x + hi.x) / 2.0;
            let mid_y = (lo.y + hi.y) / 2.0;
            handles.extend([
                (Handle::Resize(ResizeHandle::TopLeft), lo),
                (Handle::Resize(ResizeHandle::Top), geometry::pt(mid_x, lo.y)),
                (
                    Handle::Resize(ResizeHandle::TopRight),
                    geometry::pt(hi.x, lo.y),
                ),
                (
                    Handle::Resize(ResizeHandle::Right),
                    geometry::pt(hi.x, mid_y),
                ),
                (Handle::Resize(ResizeHandle::BottomRight), hi),
                (
                    Handle::Resize(ResizeHandle::Bottom),
                    geometry::pt(mid_x, hi.y),
                ),
                (
                    Handle::Resize(ResizeHandle::BottomLeft),
                    geometry::pt(lo.x, hi.y),
                ),
                (
                    Handle::Resize(ResizeHandle::Left),
                    geometry::pt(lo.x, mid_y),
                ),
            ]);
        }
        let mut display_handles: Vec<Point> = handles
            .iter()
            .map(|(_, point)| crate::canvas::shifted(*point, selected_shift))
            .collect();
        if tool == Tool::SewEdit {
            display_handles.extend(sew::handles(&d.work, &shifts, self.seam_selected));
        }
        let world_of = |i: usize| -> Vec<Point> {
            pieces[i]
                .polygon()
                .into_iter()
                .map(|p| crate::canvas::shifted(p, shifts[i]))
                .collect()
        };
        self.canvas.capture = tool.draws() || tool == Tool::Rotate;
        self.canvas.solid = if tool == Tool::Select {
            selection.iter().map(|&i| world_of(i)).collect()
        } else {
            Vec::new()
        };
        let frame = self
            .canvas
            .show(ui, &items, Some(self.piece), &display_handles);
        drop(items);
        let template = d.work.clone();
        self.sew_overlay(ui, &frame, &template, &shifts);
        let Some(d) = &mut self.draft else { return };
        for &i in selection
            .iter()
            .filter(|&&i| i != self.piece || selection.len() > 1)
        {
            let line = world_of(i).into_iter().map(|p| frame.screen(p)).collect();
            frame.painter.add(egui::Shape::closed_line(
                line,
                Stroke::new(2.0_f32, p.accent),
            ));
        }

        let pointer = frame.response.interact_pointer_pos();
        let origin = ui.input(|i| i.pointer.press_origin());
        let click_at = origin.or(pointer);
        let piece_under_pointer = click_at.and_then(|at| {
            let world = frame.world(at);
            d.work.pieces.iter().enumerate().find_map(|(index, other)| {
                let shift = shifts[index];
                let local = geometry::pt(world.x - shift.x, world.y - shift.y);
                geometry::contains(&other.polygon(), local).then_some(index)
            })
        });
        if tool.draws() {
            if let Some(drawn) = self.draw.update(ui, &frame, tool) {
                self.insert(drawn);
            }
            return;
        }
        self.draw.cancel();
        if tool.sews() {
            self.sew_input(ui, &frame, &shifts);
            return;
        }
        self.sew.cancel();
        if tool == Tool::Rotate {
            self.turn(ui, &frame, &shifts, &selection);
            return;
        }
        if tool == Tool::Scale {
            let (lo, hi) = transform::bounds(&d.work, &selection, &shifts);
            let at = frame.screen(self.transform.pivot(lo, hi));
            frame
                .painter
                .circle_stroke(at, 5.0, Stroke::new(1.5_f32, p.accent));
        }
        if matches!(tool, Tool::Select | Tool::Scale) && frame.response.clicked() {
            if let Some(index) = piece_under_pointer {
                let extend = ui.input(|input| input.modifiers.shift);
                self.choose(index, extend);
            }
            return;
        }
        if tool == Tool::Select {
            // Seret badan komponen = geser; seret pegangan = ubah ukuran (di bawah).
            let on_handle = origin.is_some_and(|at| {
                display_handles
                    .iter()
                    .any(|&h| frame.screen(h).distance(at) <= HIT)
            });
            if frame.response.drag_started_by(egui::PointerButton::Primary) && !on_handle {
                if let (Some(index), Some(at)) = (piece_under_pointer, origin) {
                    if !selection.contains(&index) {
                        self.choose(index, false);
                    }
                    self.moving = Some(frame.world(at));
                }
            }
            if let (Some(last), Some(at)) = (self.moving, pointer) {
                let now = frame.world(at);
                if now != last {
                    self.operate(Op::Move(now.x - last.x, now.y - last.y));
                    self.moving = Some(now);
                }
            }
            if frame.response.drag_stopped() {
                self.moving = None;
            }
            if self.moving.is_some() {
                return;
            }
        }
        if !matches!(tool, Tool::Select | Tool::Node) {
            return;
        }
        let Some(d) = &mut self.draft else { return };
        let piece = &mut d.work.pieces[self.piece];
        let screen = |point| frame.screen(crate::canvas::shifted(point, selected_shift));
        for (i, vertex) in piece.outline.iter().enumerate() {
            let show_node = self.selected_vertices.contains(&i)
                || (self.selected_vertices.is_empty() && i == self.vertex);
            if !show_node {
                continue;
            }
            if let Some([control, _]) = vertex.curve {
                frame.painter.line_segment(
                    [screen(vertex.point), screen(control)],
                    Stroke::new(1.0_f32, p.accent),
                );
            }
            let previous = (i + piece.outline.len() - 1) % piece.outline.len();
            if let Some([_, control]) = piece.outline[previous].curve {
                frame.painter.line_segment(
                    [screen(piece.outline[i].point), screen(control)],
                    Stroke::new(1.0_f32, p.accent),
                );
            }
        }
        for &(handle, point) in &handles {
            // Titik sisi berbentuk persegi, titik kontrol dan grainline bulat.
            let outline = Stroke::new(1.0_f32, p.text);
            match handle {
                Handle::Vertex(i) => {
                    let fill = if self.selected_vertices.contains(&i) {
                        p.accent
                    } else {
                        p.piece
                    };
                    frame.painter.rect(
                        egui::Rect::from_center_size(screen(point), egui::vec2(9.0, 9.0)),
                        0.0,
                        fill,
                        outline,
                        egui::StrokeKind::Middle,
                    );
                }
                Handle::Resize(_) => {
                    frame.painter.rect_filled(
                        egui::Rect::from_center_size(screen(point), egui::vec2(8.0, 8.0)),
                        1.0,
                        p.canvas,
                    );
                    frame.painter.rect_stroke(
                        egui::Rect::from_center_size(screen(point), egui::vec2(8.0, 8.0)),
                        1.0,
                        outline,
                        egui::StrokeKind::Middle,
                    );
                }
                _ => {
                    frame.painter.circle(screen(point), 4.0, p.piece, outline);
                }
            }
        }

        let hit = |at: egui::Pos2| {
            handles
                .iter()
                .rev()
                .find(|(_, point)| screen(*point).distance(at) <= HIT)
                .map(|(h, _)| *h)
        };
        if frame.response.drag_started() {
            self.drag = origin.and_then(hit);
            self.drag_axis = None;
            self.drag_bounds = matches!(self.drag, Some(Handle::Resize(_))).then(|| piece.bounds());
            self.drag_start = origin.map(|at| {
                let world = frame.world(at);
                geometry::pt(world.x - selected_shift.x, world.y - selected_shift.y)
            });
        }
        if tool == Tool::Node && (frame.response.drag_started() || frame.response.clicked()) {
            if let Some(at) = origin.or(pointer) {
                if let Some(Handle::Vertex(i)) = hit(at) {
                    let shift = ui.input(|input| input.modifiers.shift);
                    if shift {
                        if !self.selected_vertices.insert(i) {
                            self.selected_vertices.remove(&i);
                        }
                    } else if !self.selected_vertices.contains(&i) {
                        self.selected_vertices.clear();
                        self.selected_vertices.insert(i);
                    }
                    self.vertex = i;
                    if frame.response.drag_started() {
                        self.drag_vertices = self
                            .selected_vertices
                            .iter()
                            .map(|&index| (index, piece.outline[index].point))
                            .collect();
                    }
                } else if hit(at).is_none() {
                    if let Some((index, t, distance)) =
                        closest_edge(piece, &frame, selected_shift, at)
                    {
                        if self.selected_vertices.len() == 1
                            && distance <= HIT
                            && (0.02..0.98).contains(&t)
                        {
                            split = Some((self.piece, index, t));
                            self.vertex = index + 1;
                            self.selected_vertices.clear();
                            self.selected_vertices.insert(index + 1);
                        } else if let Some(index) = piece_under_pointer {
                            self.piece = index;
                            self.vertex = 0;
                            self.selected_vertices.clear();
                        } else {
                            self.selected_vertices.clear();
                        }
                    } else {
                        self.selected_vertices.clear();
                    }
                }
            }
        }
        if let (Some(handle), Some(at), Some(start), true) = (
            self.drag,
            pointer,
            self.drag_start,
            frame.response.dragged(),
        ) {
            let world = frame.world(at);
            let mut local = geometry::pt(world.x - selected_shift.x, world.y - selected_shift.y);
            if !piece.locked {
                match handle {
                    Handle::Vertex(active) => {
                        let initial = self
                            .drag_vertices
                            .iter()
                            .find(|(index, _)| *index == active)
                            .map(|(_, point)| *point)
                            .unwrap_or(piece.outline[active].point);
                        let mut delta = geometry::pt(local.x - start.x, local.y - start.y);
                        if ui.input(|input| input.modifiers.shift) {
                            let axis = *self.drag_axis.get_or_insert_with(|| {
                                if delta.x.abs() >= delta.y.abs() {
                                    DragAxis::Horizontal
                                } else {
                                    DragAxis::Vertical
                                }
                            });
                            match axis {
                                DragAxis::Horizontal => delta.y = 0.0,
                                DragAxis::Vertical => delta.x = 0.0,
                            }
                        } else {
                            self.drag_axis = None;
                        }
                        if self.snap_grid {
                            let target = geometry::pt(
                                (initial.x + delta.x).round(),
                                (initial.y + delta.y).round(),
                            );
                            delta = geometry::pt(target.x - initial.x, target.y - initial.y);
                        }
                        for &(index, point) in &self.drag_vertices {
                            move_vertex(
                                piece,
                                index,
                                geometry::pt(point.x + delta.x, point.y + delta.y),
                            );
                        }
                    }
                    Handle::Control(index, control) => {
                        if self.snap_grid {
                            local = geometry::pt(local.x.round(), local.y.round());
                        }
                        piece.move_control(index, control, local);
                    }
                    Handle::Grain(end) => {
                        if self.snap_grid {
                            local = geometry::pt(local.x.round(), local.y.round());
                        }
                        if let Some(grainline) = &mut piece.grainline {
                            grainline[end] = local;
                        }
                    }
                    Handle::Resize(resize) => {
                        if let Some(original) = self.drag_bounds {
                            let (new_lo, new_hi) = resize_bounds(
                                original,
                                resize,
                                local,
                                ui.input(|input| input.modifiers.shift),
                            );
                            piece.scale_to_bounds(new_lo, new_hi);
                        }
                    }
                }
            }
        }
        if frame.response.drag_stopped() {
            self.drag = None;
            self.drag_start = None;
            self.drag_axis = None;
            self.drag_vertices.clear();
            self.drag_bounds = None;
        }
        if let Some((piece, edge, t)) = split {
            d.work.split_edge_at(piece, edge, t);
        }
    }

    fn model(&mut self, ui: &mut egui::Ui) {
        let template = self
            .draft
            .as_ref()
            .map(|d| &d.work)
            .or(self.picked.as_ref().map(|p| &p.template));
        if let Some(template) = template {
            self.view3d.show(
                ui,
                template,
                &HashSet::new(),
                Some(self.piece),
                self.seam_selected,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sewing_edits_are_restored_by_draft_undo_and_redo() {
        use garment_pattern::sewing::{self, Segment};
        let base = garment_pattern::basic_tee_m();
        let mut d = Draft {
            saved: base.clone(),
            work: base.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
        };
        let step = |d: &mut Draft, change: &dyn Fn(&mut Template)| {
            let before = d.work.clone();
            change(&mut d.work);
            d.record(before);
            d.work.clone()
        };
        let added = step(&mut d, &|t| {
            sewing::add_sides(
                t,
                vec![Segment::part("front", "sisi_kanan", 0.0, 0.5)],
                vec![Segment::part("back", "sisi_kiri", 0.5, 1.0)],
                true,
            )
            .unwrap();
        });
        let split = step(&mut d, &|t| {
            let edge = t.pieces[0]
                .outline
                .iter()
                .position(|v| v.edge == "sisi_kanan")
                .unwrap();
            t.split_edge_at(0, edge, 0.25).unwrap();
        });
        assert_eq!(split.seams[0].a.len(), 2);
        let removed = step(&mut d, &|t| t.seams.clear());
        assert!(d.undo());
        assert_eq!(d.work, split);
        assert!(d.undo());
        assert_eq!(d.work, added);
        assert!(d.undo());
        assert_eq!(d.work, base);
        assert!(d.redo() && d.redo() && d.redo());
        assert_eq!(d.work, removed);
    }

    #[test]
    fn edge_hit_distance_is_measured_from_the_pointer() {
        let (a, b) = (egui::pos2(0.0, 0.0), egui::pos2(100.0, 0.0));
        assert_eq!(super::segment_distance(egui::pos2(50.0, 80.0), a, b), 80.0);
        assert_eq!(super::segment_distance(egui::pos2(0.0, 30.0), a, b), 30.0);
    }

    #[test]
    fn node_edit_is_restored_by_draft_undo_and_redo() {
        let template = garment_pattern::basic_tee_m();
        let mut draft = Draft {
            saved: template.clone(),
            work: template,
            undo: Vec::new(),
            redo: Vec::new(),
        };
        let before = draft.work.clone();
        draft.work.pieces[0].outline[0].curve =
            Some([geometry::pt(180.0, -20.0), geometry::pt(340.0, -20.0)]);
        draft.work.pieces[0].set_handle_mode(0, HandleMode::Smooth);
        let edited = draft.work.clone();
        draft.record(before.clone());
        assert!(draft.undo());
        assert_eq!(draft.work, before);
        assert!(draft.redo());
        assert_eq!(draft.work, edited);
    }
}
