//! Pattern Admin (hanya dengan `--admin`): draf, edit geometri, terbitkan.
use crate::{
    canvas::{Canvas, HIT},
    theme,
    widgets::{self, icon},
};
use anyhow::Result;
use eframe::egui::{self, Stroke};
use garment_pattern::{geometry, validate, Entry, Library, Notch, Piece, Point, Status, Template};
use std::collections::HashSet;

struct Draft {
    saved: Template,
    work: Template,
    undo: Vec<Template>,
    redo: Vec<Template>,
}

#[derive(Clone, Copy)]
enum Handle {
    Vertex(usize),
    Control(usize, usize),
    Grain(usize),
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
    snap_grid: bool,
    gesture: bool,
    canvas: Canvas,
    new_name: String,
    new_size: String,
    query: String,
    confirm: Option<Confirm>,
    /// Perintah dari toolbar kanvas, dijalankan setelah semua panel digambar.
    queued: Option<Command>,
}

#[derive(Clone, Copy)]
enum Confirm {
    Retire,
    Discard,
}

enum Command {
    Open(Entry),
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

fn move_vertex(piece: &mut Piece, i: usize, to: Point) {
    let n = piece.outline.len();
    let from = piece.outline[i].point;
    let shift = |p: &mut Point| {
        p.x += to.x - from.x;
        p.y += to.y - from.y;
    };
    if let Some(c) = &mut piece.outline[i].curve {
        shift(&mut c[0]);
    }
    if let Some(c) = &mut piece.outline[(i + n - 1) % n].curve {
        shift(&mut c[1]);
    }
    piece.outline[i].point = to;
}

fn closest_edge(
    piece: &Piece,
    frame: &crate::canvas::Frame,
    shift: Point,
    at: egui::Pos2,
) -> Option<(usize, f64, f32)> {
    let mut closest = None;
    for i in 0..piece.outline.len() {
        let line = piece.edge_line(i);
        for (segment, points) in line.windows(2).enumerate() {
            let a = frame.screen(crate::canvas::shifted(points[0], shift));
            let b = frame.screen(crate::canvas::shifted(points[1], shift));
            let delta = b - a;
            let length = delta.length_sq();
            let along = if length > 0.0 {
                ((at - a).dot(delta) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = a.distance(a + delta * along);
            let t = (segment as f64 + f64::from(along)) / (line.len() - 1) as f64;
            if closest.is_none_or(|candidate: (usize, f64, f32)| distance < candidate.2) {
                closest = Some((i, t, distance));
            }
        }
    }
    closest
}

fn status_label(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Draft => (icon::DESIGNER, "Draf"),
        Status::Published => (icon::CHECK, "Terbit"),
        Status::Retired => (icon::ARCHIVE, "Nonaktif"),
    }
}

fn next_piece(t: &Template) -> usize {
    (1..)
        .find(|n| t.pieces.iter().all(|p| p.id != format!("piece-{n}")))
        .unwrap_or(1)
}

impl Admin {
    pub fn is_dirty(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.work != d.saved)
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
        self.selected_vertices.clear();
        self.canvas.fit();
    }

    fn run(&mut self, library: &Library, command: Command) -> Result<Option<String>> {
        let mut message = None;
        match command {
            Command::Open(entry) => {
                if self.is_dirty() {
                    anyhow::bail!("Simpan atau urungkan draf yang sedang diedit dulu");
                }
                if entry.status == Status::Draft {
                    self.edit(entry.template);
                } else {
                    self.draft = None;
                    self.picked = Some(entry);
                    self.piece = 0;
                    self.selected_vertices.clear();
                    self.canvas.fit();
                }
            }
            Command::Create => {
                if self.is_dirty() {
                    anyhow::bail!("Simpan atau urungkan draf yang sedang diedit dulu");
                }
                let t = library.create(self.new_name.trim(), self.new_size.trim())?;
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
                    if let Some(previous) = d.undo.pop() {
                        d.redo.push(std::mem::replace(&mut d.work, previous));
                    }
                }
            }
            Command::Redo => {
                if let Some(d) = &mut self.draft {
                    if let Some(next) = d.redo.pop() {
                        d.undo.push(std::mem::replace(&mut d.work, next));
                    }
                }
            }
            Command::Close => self.discard(),
        }
        Ok(message)
    }

    /// Menggambar seluruh layar admin. Mengembalikan pesan status.
    pub fn show(&mut self, ctx: &egui::Context, library: &Library) -> Result<Option<String>> {
        let entries = library.all()?;
        let mut command = None;
        let before = self.draft.as_ref().map(|d| d.work.clone());

        egui::SidePanel::left("admin_list")
            .default_width(236.0)
            .width_range(220.0..=300.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        widgets::section(ui, "Pola", true, |ui| {
                            if let Some(c) = self.pattern_list(ui, &entries) {
                                command = Some(c);
                            }
                        });
                        if self.draft.is_some() {
                            widgets::section(ui, "Komponen", true, |ui| self.components(ui));
                        }
                    });
            });

        egui::SidePanel::right("admin_edit")
            .default_width(300.0)
            .width_range(280.0..=380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if let Some(c) = self.fields(ui) {
                            command = Some(c);
                        }
                    });
            });

        egui::CentralPanel::default().show(ctx, |ui| self.editor(ui));
        command = self.queued.take().or(command);
        command = self.confirm_dialog(ctx).or(command);

        // Satu langkah urungkan per gerakan.
        if let (Some(d), Some(before)) = (&mut self.draft, before) {
            if d.work != before && !self.gesture {
                d.undo.push(before);
                d.redo.clear();
                d.undo.drain(..d.undo.len().saturating_sub(100));
                self.gesture = true;
            }
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            self.gesture = false;
        }
        match command {
            Some(c) => self.run(library, c),
            None => Ok(None),
        }
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        if let Some(zoom) = self.canvas.zoom_percent() {
            widgets::muted(ui, format!("Zoom {zoom:.0}%"));
            ui.separator();
        }
        let unit = if self.canvas.grid_cm { "cm" } else { "mm" };
        let grid = if self.canvas.grid { "aktif" } else { "mati" };
        let snap = if self.snap_grid { " · Snap 1 mm" } else { "" };
        widgets::muted(ui, format!("Satuan {unit} · Grid {grid}{snap}"));
        let Some(d) = &self.draft else { return };
        if let (Some(world), Some(shift)) = (
            self.canvas.cursor,
            crate::canvas::layout(&d.work.pieces).get(self.piece),
        ) {
            ui.separator();
            let (x, y) = (world.x - shift.x, world.y - shift.y);
            widgets::muted(ui, format!("X {x:.1}  Y {y:.1} mm"));
        }
        ui.separator();
        widgets::muted(
            ui,
            format!("{} titik dipilih", self.selected_vertices.len()),
        );
    }

    fn pattern_list(&mut self, ui: &mut egui::Ui, entries: &[Entry]) -> Option<Command> {
        let mut command = None;
        widgets::search(ui, &mut self.query, "Cari pola", 150.0);
        for e in entries {
            let t = &e.template;
            if !widgets::matches(&self.query, &[&t.name, &t.size, &t.category]) {
                continue;
            }
            let open = self
                .draft
                .as_ref()
                .map(|d| &d.saved)
                .or(self.picked.as_ref().map(|p| &p.template))
                .is_some_and(|o| o.key() == t.key());
            let (glyph, status) = status_label(e.status);
            let label = format!("{} {} · v{}\n{glyph} {status}", t.name, t.size, t.version);
            let button = egui::Button::new(label)
                .selected(open)
                .wrap_mode(egui::TextWrapMode::Wrap)
                .min_size(egui::vec2(ui.available_width(), 44.0));
            if ui.add(button).clicked() {
                command = Some(Command::Open(e.clone()));
            }
        }
        ui.separator();
        let name = ui.label("Nama pola baru");
        ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(f32::INFINITY))
            .labelled_by(name.id);
        let size = ui.label("Ukuran");
        ui.add(egui::TextEdit::singleline(&mut self.new_size).desired_width(f32::INFINITY))
            .labelled_by(size.id);
        if widgets::button(ui, icon::PLUS, "Template baru").clicked() {
            command = Some(Command::Create);
        }
        command
    }

    fn components(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.draft else { return };
        let mut select = None;
        for (i, p) in d.work.pieces.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let (eye, tip) = if p.visible {
                    (icon::EYE, "Sembunyikan")
                } else {
                    (icon::EYE_OFF, "Tampilkan")
                };
                if widgets::icon_button(ui, eye, tip, true, false).clicked() {
                    p.visible = !p.visible;
                }
                let (lock, tip) = if p.locked {
                    (icon::LOCK, "Buka kunci")
                } else {
                    (icon::UNLOCK, "Kunci (tidak bisa diseret)")
                };
                if widgets::icon_button(ui, lock, tip, true, p.locked).clicked() {
                    p.locked = !p.locked;
                }
                if ui.selectable_label(self.piece == i, &p.name).clicked() {
                    select = Some(i);
                }
            });
        }
        if let Some(i) = select {
            self.piece = i;
            self.vertex = 0;
            self.selected_vertices.clear();
            self.canvas.fit();
        }
        let count = d.work.pieces.len();
        self.piece = self.piece.min(count.saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            if widgets::icon_button(ui, icon::PLUS, "Komponen baru", count < 64, false).clicked() {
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
            if widgets::icon_button(ui, icon::COPY, "Duplikat komponen", count > 1, false).clicked()
            {
                let mut copy = d.work.pieces[self.piece].clone();
                copy.id = format!("piece-{}", next_piece(&d.work));
                copy.name = format!("{} salinan", copy.name);
                d.work.pieces.push(copy);
                self.piece = d.work.pieces.len() - 1;
                self.vertex = 0;
                self.selected_vertices.clear();
            }
            if widgets::icon_button(ui, icon::UP, "Naikkan urutan", self.piece > 0, false).clicked()
            {
                d.work.pieces.swap(self.piece, self.piece - 1);
                self.piece -= 1;
            }
            let down = self.piece + 1 < d.work.pieces.len();
            if widgets::icon_button(ui, icon::DOWN, "Turunkan urutan", down, false).clicked() {
                d.work.pieces.swap(self.piece, self.piece + 1);
                self.piece += 1;
            }
            let many = d.work.pieces.len() > 1;
            if widgets::icon_button(
                ui,
                icon::TRASH,
                "Hapus komponen (bisa diurungkan)",
                many,
                false,
            )
            .clicked()
            {
                d.work.pieces.remove(self.piece);
                self.piece = self.piece.min(d.work.pieces.len() - 1);
                self.selected_vertices.clear();
            }
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) -> Option<Command> {
        let confirm = self.confirm?;
        let (text, label) = match confirm {
            Confirm::Retire => ("Nonaktifkan pola ini untuk project baru?", "Nonaktifkan"),
            Confirm::Discard => ("Draf pola belum disimpan. Buang perubahan?", "Buang"),
        };
        let mut command = None;
        let response = egui::Modal::new(egui::Id::new("admin_confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            widgets::title(ui, "Konfirmasi");
            ui.label(text);
            ui.horizontal(|ui| {
                if widgets::danger(ui, icon::WARNING, label).clicked() {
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
            let (glyph, status) = status_label(picked.status);
            widgets::badge(ui, glyph, status, p.muted);
            ui.label(format!("{}  Versi terbit tidak bisa diubah.", icon::LOCK));
            if widgets::primary(ui, icon::PLUS, "Buat versi baru", true).clicked() {
                command = Some(Command::NewVersion);
            }
            if widgets::button(ui, icon::COPY, "Salin ke ukuran (isi di kiri)").clicked() {
                command = Some(Command::NewSize);
            }
            if picked.status == Status::Published
                && widgets::danger(ui, icon::ARCHIVE, "Nonaktifkan").clicked()
            {
                self.confirm = Some(Confirm::Retire);
            }
            return command;
        }
        let Some(d) = &mut self.draft else {
            widgets::empty_state(
                ui,
                icon::DESIGNER,
                "Belum ada pola dibuka",
                "Pilih pola di kiri.",
            );
            return None;
        };
        let errors = validate(&d.work);
        let dirty = d.work != d.saved;
        widgets::title(ui, &format!("Draf versi {}", d.work.version));
        if !errors.is_empty() {
            widgets::badge(ui, icon::ALERT, "Pola tidak valid", p.error);
        } else if dirty {
            widgets::badge(ui, icon::WARNING, "Belum disimpan", p.warning);
        } else {
            widgets::badge(ui, icon::CHECK, "Tersimpan", p.success);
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
            if widgets::primary(ui, icon::SAVE, "Simpan draf", dirty && errors.is_empty())
                .on_disabled_hover_text(save_reason)
                .clicked()
            {
                command = Some(Command::Save);
            }
            if ui
                .add_enabled(
                    !dirty && errors.is_empty(),
                    egui::Button::new(format!("{}  Terbitkan", icon::PUBLISH)),
                )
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
        if widgets::button(ui, icon::CLOSE, close).clicked() {
            if dirty {
                self.confirm = Some(Confirm::Discard);
            } else {
                command = Some(Command::Close);
            }
        }
        if !errors.is_empty() {
            widgets::section(ui, "Validasi", true, |ui| {
                for e in &errors {
                    ui.colored_label(p.error, format!("{}  {e}", icon::ALERT));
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
            ui.horizontal(|ui| {
                ui.label("Bahan");
                ui.text_edit_singleline(&mut piece.material);
            });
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
        widgets::section(ui, "Kampuh", false, |ui| {
            ui.add(
                egui::DragValue::new(&mut piece.seam_allowance)
                    .range(0.0..=50.0)
                    .suffix(" mm"),
            );
        });
        widgets::section(ui, "Grainline", false, |ui| {
            if piece.grainline.is_some() {
                widgets::muted(ui, "Seret kedua ujungnya di kanvas.");
            } else if widgets::button(ui, icon::PLUS, "Grainline").clicked() {
                let (lo, hi) = piece.bounds();
                let x = (lo.x + hi.x) / 2.0;
                piece.grainline =
                    Some([geometry::pt(x, lo.y + 10.0), geometry::pt(x, hi.y - 10.0)]);
            }
        });
        widgets::section(ui, "Notch", false, |ui| {
            widgets::muted(ui, format!("Sisi: {edge}"));
            ui.horizontal(|ui| {
                if widgets::button(ui, icon::PLUS, "Notch").clicked() {
                    piece.notches.push(Notch {
                        edge: edge.clone(),
                        t: 0.5,
                    });
                }
                if widgets::button(ui, icon::TRASH, "Hapus notch sisi").clicked() {
                    piece.notches.retain(|n| n.edge != edge);
                }
            });
        });
        widgets::section(ui, "Garis konstruksi", false, |ui| {
            widgets::muted(ui, format!("{} garis", piece.internal_lines.len()));
            if widgets::button(ui, icon::PLUS, "Garis konstruksi").clicked() {
                let (lo, hi) = piece.bounds();
                let y = (lo.y + hi.y) / 2.0;
                piece
                    .internal_lines
                    .push(vec![geometry::pt(lo.x, y), geometry::pt(hi.x, y)]);
            }
        });
        command
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.draft else { return };
        let shifts = crate::canvas::layout(&d.work.pieces);
        let Some(piece) = d.work.pieces.get_mut(self.piece) else {
            return;
        };
        let i = self.vertex.min(piece.outline.len().saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            let button = |ui: &mut egui::Ui, glyph: &str, tip: &str, enabled: bool| {
                widgets::icon_button(ui, glyph, tip, enabled, false).clicked()
            };
            if button(ui, icon::UNDO, "Urungkan", !d.undo.is_empty()) {
                self.queued = Some(Command::Undo);
            }
            if button(ui, icon::REDO, "Ulangi", !d.redo.is_empty()) {
                self.queued = Some(Command::Redo);
            }
            ui.separator();
            if button(ui, icon::PLUS, "Tambah titik", true) {
                piece.split_edge(i);
                self.vertex = i + 1;
                self.selected_vertices.clear();
                self.selected_vertices.insert(i + 1);
            }
            let can_remove = piece.outline.len() > 3;
            if button(
                ui,
                icon::MINUS,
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
            let curved = piece.outline.get(index).is_some_and(|v| v.curve.is_some());
            let tip = if curved {
                "Jadikan sisi lurus"
            } else {
                "Jadikan sisi lengkung"
            };
            if widgets::icon_button(ui, icon::CURVE, tip, true, curved).clicked() {
                let [_, c1, c2, _] = piece.control_points(index);
                let curve = &mut piece.outline[index].curve;
                *curve = if curve.is_some() {
                    None
                } else {
                    Some([c1, c2])
                };
            }
            ui.separator();
            if button(ui, icon::ROTATE, "Putar 90°", true) {
                piece.rotate_clockwise();
            }
            if button(ui, icon::MIRROR_H, "Cermin kiri/kanan", true) {
                piece.mirror_horizontal();
            }
            if button(ui, icon::MIRROR_V, "Cermin atas/bawah", true) {
                piece.mirror_vertical();
            }
            ui.separator();
            if button(ui, icon::ZOOM_OUT, "Perkecil", true) {
                self.canvas.zoom_step = Some(0.8);
            }
            if button(ui, icon::ZOOM_IN, "Perbesar", true) {
                self.canvas.zoom_step = Some(1.25);
            }
            if button(ui, icon::FIT, "Paskan semua", true) {
                self.canvas.fit();
            }
            if button(ui, icon::FOCUS, "Zoom ke komponen", true) {
                let (lo, hi) = piece.bounds();
                let shift = shifts[self.piece];
                self.canvas.zoom_to_selection(
                    crate::canvas::shifted(lo, shift),
                    crate::canvas::shifted(hi, shift),
                );
            }
            ui.separator();
            ui.menu_button(format!("{}  Tampilan", icon::EYE), |ui| {
                ui.checkbox(&mut self.canvas.grid, "Grid");
                ui.checkbox(&mut self.canvas.grid_cm, "Satuan cm");
                ui.checkbox(&mut self.canvas.rulers, "Penggaris");
                ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
                ui.checkbox(&mut self.canvas.seam_allowance, "Kampuh");
                ui.checkbox(&mut self.canvas.notches, "Notch");
                ui.checkbox(&mut self.canvas.grainline, "Grainline");
                ui.checkbox(&mut self.canvas.construction_lines, "Garis dalam");
            });
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        if let Some(picked) = self.picked.as_ref().map(|entry| &entry.template) {
            let shifts = crate::canvas::layout(&picked.pieces);
            let items: Vec<_> = picked.pieces.iter().zip(shifts).collect();
            self.canvas.show(ui, &items, None, &[]);
            return;
        }
        self.toolbar(ui);
        let p = theme::palette(ui);
        let Some(d) = &mut self.draft else { return };
        if d.work.pieces.is_empty() {
            return;
        }
        self.piece = self.piece.min(d.work.pieces.len() - 1);
        let shifts = crate::canvas::layout(&d.work.pieces);
        let items: Vec<_> = d.work.pieces.iter().zip(shifts.iter().copied()).collect();
        let selected_shift = shifts[self.piece];
        let mut handles = Vec::new();
        if !d.work.pieces.is_empty() {
            let piece = &d.work.pieces[self.piece];
            for (i, vertex) in piece.outline.iter().enumerate() {
                if let Some([a, b]) = vertex.curve {
                    handles.push((Handle::Control(i, 0), a));
                    handles.push((Handle::Control(i, 1), b));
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
        }
        let display_handles: Vec<Point> = handles
            .iter()
            .map(|(_, point)| crate::canvas::shifted(*point, selected_shift))
            .collect();
        let frame = self
            .canvas
            .show(ui, &items, Some(self.piece), &display_handles);
        drop(items);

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
        let piece = &mut d.work.pieces[self.piece];
        let screen = |point| frame.screen(crate::canvas::shifted(point, selected_shift));
        for (i, vertex) in piece.outline.iter().enumerate() {
            if let Some([a, b]) = vertex.curve {
                let end = piece.outline[(i + 1) % piece.outline.len()].point;
                for (control, from) in [(a, vertex.point), (b, end)] {
                    frame.painter.line_segment(
                        [screen(from), screen(control)],
                        Stroke::new(1.0_f32, p.accent),
                    );
                }
            }
        }
        for &(handle, point) in &handles {
            let color = match handle {
                Handle::Vertex(i) if self.selected_vertices.contains(&i) => p.accent,
                Handle::Vertex(_) => p.text,
                _ => p.faint,
            };
            frame.painter.circle_filled(screen(point), 5.0, color);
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
            self.drag_start = origin.map(|at| {
                let world = frame.world(at);
                geometry::pt(world.x - selected_shift.x, world.y - selected_shift.y)
            });
        }
        if frame.response.drag_started() || frame.response.clicked() {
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
                            if let Some(inserted) = piece.split_edge_at(index, t) {
                                self.vertex = inserted;
                                self.selected_vertices.clear();
                                self.selected_vertices.insert(inserted);
                            }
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
                        if let Some(curve) = &mut piece.outline[index].curve {
                            curve[control] = local;
                        }
                    }
                    Handle::Grain(end) => {
                        if self.snap_grid {
                            local = geometry::pt(local.x.round(), local.y.round());
                        }
                        if let Some(grainline) = &mut piece.grainline {
                            grainline[end] = local;
                        }
                    }
                }
            }
        }
        if frame.response.drag_stopped() {
            self.drag = None;
            self.drag_start = None;
            self.drag_vertices.clear();
        }
    }
}
