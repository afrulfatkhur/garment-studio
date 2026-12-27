//! Pattern Admin (hanya dengan `--admin`): draf, edit geometri, terbitkan.
use crate::canvas::{Canvas, BLUE, HIT};
use anyhow::Result;
use eframe::egui::{self, Color32, Stroke};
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
            .default_width(200.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.strong("Pattern Designer");
                    for e in &entries {
                        let t = &e.template;
                        let label =
                            format!("{} {} v{} ({:?})", t.name, t.size, t.version, e.status);
                        if ui.button(label).clicked() {
                            command = Some(Command::Open(e.clone()));
                        }
                    }
                    ui.separator();
                    ui.label("Nama");
                    ui.text_edit_singleline(&mut self.new_name);
                    ui.label("Ukuran");
                    ui.text_edit_singleline(&mut self.new_size);
                    if ui.button("Template baru").clicked() {
                        command = Some(Command::Create);
                    }
                });
            });

        egui::SidePanel::right("admin_edit")
            .min_width(300.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(c) = self.fields(ui) {
                        command = Some(c);
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| self.editor(ui));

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

    fn fields(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let mut command = None;
        if let Some(p) = &self.picked {
            ui.strong(format!(
                "{} {} v{}",
                p.template.name, p.template.size, p.template.version
            ));
            ui.label("Versi terbit tidak bisa diubah.");
            if ui.button("Buat versi baru").clicked() {
                command = Some(Command::NewVersion);
            }
            if ui.button("Salin ke ukuran (isi di kiri)").clicked() {
                command = Some(Command::NewSize);
            }
            if p.status == Status::Published && ui.button("Nonaktifkan").clicked() {
                command = Some(Command::Retire);
            }
            return command;
        }
        let Some(d) = &mut self.draft else {
            ui.label("Pilih template di kiri.");
            return None;
        };
        let errors = validate(&d.work);
        let dirty = d.work != d.saved;
        ui.strong(format!("Draf versi {}", d.work.version));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(dirty && errors.is_empty(), egui::Button::new("Simpan draf"))
                .clicked()
            {
                command = Some(Command::Save);
            }
            if ui
                .add_enabled(!dirty && errors.is_empty(), egui::Button::new("Terbitkan"))
                .clicked()
            {
                command = Some(Command::Publish);
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!d.undo.is_empty(), egui::Button::new("Urungkan"))
                .clicked()
            {
                command = Some(Command::Undo);
            }
            let redo = egui::Button::new("Ulangi");
            if ui.add_enabled(!d.redo.is_empty(), redo).clicked() {
                command = Some(Command::Redo);
            }
            if ui
                .button(if dirty { "Buang perubahan" } else { "Tutup" })
                .clicked()
            {
                command = Some(Command::Close);
            }
        });
        for e in &errors {
            ui.colored_label(Color32::from_rgb(170, 50, 50), e);
        }
        ui.separator();
        ui.label("Nama template");
        ui.text_edit_singleline(&mut d.work.name);
        ui.label("Kategori");
        ui.text_edit_singleline(&mut d.work.category);
        ui.label("Ukuran");
        ui.add_enabled(
            d.work.version == 1,
            egui::TextEdit::singleline(&mut d.work.size),
        );
        ui.separator();
        ui.strong("Komponen");
        for (i, p) in d.work.pieces.iter().enumerate() {
            if ui.selectable_label(self.piece == i, &p.name).clicked() {
                self.piece = i;
                self.vertex = 0;
                self.selected_vertices.clear();
                self.canvas.fit();
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(d.work.pieces.len() < 64, egui::Button::new("+ Baru"))
                .clicked()
            {
                let n = (1..)
                    .find(|n| d.work.pieces.iter().all(|p| p.id != format!("piece-{n}")))
                    .unwrap_or(1);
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
            if ui
                .add_enabled(d.work.pieces.len() > 1, egui::Button::new("Duplikat"))
                .clicked()
            {
                let mut copy = d.work.pieces[self.piece.min(d.work.pieces.len() - 1)].clone();
                let n = (1..)
                    .find(|n| d.work.pieces.iter().all(|p| p.id != format!("piece-{n}")))
                    .unwrap_or(1);
                copy.id = format!("piece-{n}");
                copy.name = format!("{} salinan", copy.name);
                d.work.pieces.push(copy);
                self.piece = d.work.pieces.len() - 1;
                self.vertex = 0;
                self.selected_vertices.clear();
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.piece > 0, egui::Button::new("Naik"))
                .clicked()
            {
                d.work.pieces.swap(self.piece, self.piece - 1);
                self.piece -= 1;
            }
            if ui
                .add_enabled(
                    self.piece + 1 < d.work.pieces.len(),
                    egui::Button::new("Turun"),
                )
                .clicked()
            {
                d.work.pieces.swap(self.piece, self.piece + 1);
                self.piece += 1;
            }
            if ui
                .add_enabled(d.work.pieces.len() > 1, egui::Button::new("Hapus"))
                .clicked()
            {
                d.work
                    .pieces
                    .remove(self.piece.min(d.work.pieces.len() - 1));
                self.piece = self.piece.min(d.work.pieces.len() - 1);
                self.selected_vertices.clear();
            }
        });
        self.piece = self.piece.min(d.work.pieces.len().saturating_sub(1));
        let piece = d.work.pieces.get_mut(self.piece)?;
        ui.separator();
        ui.text_edit_singleline(&mut piece.name);
        ui.horizontal(|ui| {
            ui.checkbox(&mut piece.visible, "Tampil");
            ui.checkbox(&mut piece.locked, "Kunci");
        });
        let (lo, hi) = piece.bounds();
        let mut position = [lo.x, lo.y];
        ui.horizontal(|ui| {
            ui.label("Posisi kiri atas mm");
            let x_changed = ui.add(egui::DragValue::new(&mut position[0])).changed();
            let y_changed = ui.add(egui::DragValue::new(&mut position[1])).changed();
            if x_changed || y_changed {
                piece.translate(geometry::pt(position[0] - lo.x, position[1] - lo.y));
            }
        });
        ui.label(format!(
            "Ukuran {:.1} × {:.1} cm",
            (hi.x - lo.x) / 10.0,
            (hi.y - lo.y) / 10.0
        ));
        if ui.button("Zoom ke komponen").clicked() {
            self.canvas
                .zoom_to_selection(piece.bounds().0, piece.bounds().1);
        }
        ui.horizontal(|ui| {
            ui.label("Kampuh mm");
            ui.add(egui::DragValue::new(&mut piece.seam_allowance).range(0.0..=50.0));
        });
        ui.horizontal(|ui| {
            ui.label("Bahan");
            ui.text_edit_singleline(&mut piece.material);
        });
        ui.horizontal(|ui| {
            if ui.button("Putar 90°").clicked() {
                piece.rotate_clockwise();
            }
            if ui.button("Cermin kiri/kanan").clicked() {
                piece.mirror_horizontal();
            }
            if ui.button("Cermin atas/bawah").clicked() {
                piece.mirror_vertical();
            }
        });
        ui.horizontal(|ui| {
            if piece.grainline.is_none() && ui.button("+ Grainline").clicked() {
                let (lo, hi) = piece.bounds();
                let x = (lo.x + hi.x) / 2.0;
                piece.grainline =
                    Some([geometry::pt(x, lo.y + 10.0), geometry::pt(x, hi.y - 10.0)]);
            }
            if ui.button("+ Garis konstruksi").clicked() {
                let (lo, hi) = piece.bounds();
                let y = (lo.y + hi.y) / 2.0;
                piece
                    .internal_lines
                    .push(vec![geometry::pt(lo.x, y), geometry::pt(hi.x, y)]);
            }
        });
        ui.checkbox(&mut self.snap_grid, "Snap titik 1 mm");
        self.vertex = self.vertex.min(piece.outline.len().saturating_sub(1));
        let i = self.vertex;
        let old = piece.outline.get(i)?.edge.clone();
        ui.separator();
        ui.label(format!("Titik {} dari {}", i + 1, piece.outline.len()));
        let mut point = piece.outline[i].point;
        ui.horizontal(|ui| {
            ui.label("x, y (mm)");
            ui.add(egui::DragValue::new(&mut point.x));
            ui.add(egui::DragValue::new(&mut point.y));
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
        ui.horizontal(|ui| {
            if ui.button("Tambah titik").clicked() {
                piece.split_edge(i);
                self.vertex = i + 1;
                self.selected_vertices.clear();
                self.selected_vertices.insert(i + 1);
            }
            if ui
                .add_enabled(
                    piece.outline.len() > 3,
                    egui::Button::new("Hapus titik terpilih"),
                )
                .clicked()
            {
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
        });
        if let Some(v) = piece.outline.get(i) {
            let label = if v.curve.is_some() {
                "Jadikan lurus"
            } else {
                "Jadikan lengkung"
            };
            if ui.button(label).clicked() {
                let [_, c1, c2, _] = piece.control_points(i);
                let curve = &mut piece.outline[i].curve;
                *curve = if curve.is_some() {
                    None
                } else {
                    Some([c1, c2])
                };
            }
        }
        if let Some(edge) = piece.outline.get(i).map(|v| v.edge.clone()) {
            ui.horizontal(|ui| {
                if ui.button("+ Notch").clicked() {
                    piece.notches.push(Notch {
                        edge: edge.clone(),
                        t: 0.5,
                    });
                }
                if ui.button("Hapus notch sisi").clicked() {
                    piece.notches.retain(|n| n.edge != edge);
                }
            });
            if let Some(length) = piece.edge_length(&edge) {
                ui.label(format!("Panjang sisi: {:.2} cm", length / 10.0));
            }
        }
        command
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        if let Some(picked) = self.picked.as_ref().map(|entry| &entry.template) {
            let shifts = crate::canvas::layout(&picked.pieces);
            let items: Vec<_> = picked.pieces.iter().zip(shifts).collect();
            self.canvas.show(ui, &items, None, &[]);
            return;
        }
        let Some(d) = &mut self.draft else { return };
        ui.horizontal(|ui| {
            if ui.button("Fit kanvas").clicked() {
                self.canvas.fit();
            }
            ui.checkbox(&mut self.canvas.grid, "Grid");
            ui.checkbox(&mut self.canvas.grid_cm, "cm");
            ui.checkbox(&mut self.canvas.dimensions, "Dimensi cm");
            ui.checkbox(&mut self.canvas.seam_allowance, "Kampuh");
            ui.checkbox(&mut self.canvas.notches, "Notch");
            ui.checkbox(&mut self.canvas.grainline, "Grainline");
            ui.checkbox(&mut self.canvas.construction_lines, "Garis dalam");
            if let Some(zoom) = self.canvas.zoom_percent() {
                ui.label(format!("{zoom:.0}%"));
            }
        });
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
                    frame
                        .painter
                        .line_segment([screen(from), screen(control)], Stroke::new(1.0_f32, BLUE));
                }
            }
        }
        for &(handle, point) in &handles {
            let color = match handle {
                Handle::Vertex(i) if self.selected_vertices.contains(&i) => BLUE,
                Handle::Vertex(_) => Color32::from_rgb(45, 48, 54),
                _ => Color32::from_rgb(150, 170, 200),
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
                        } else {
                            if let Some(index) = piece_under_pointer {
                                self.piece = index;
                                self.vertex = 0;
                                self.selected_vertices.clear();
                            } else {
                                self.selected_vertices.clear();
                            }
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
        if let Some(at) = pointer {
            let world = frame.world(at);
            let local = geometry::pt(world.x - selected_shift.x, world.y - selected_shift.y);
            frame.painter.text(
                frame.response.rect.left_top() + egui::vec2(12.0, 12.0),
                egui::Align2::LEFT_TOP,
                format!("X {:.1} mm   Y {:.1} mm", local.x, local.y),
                egui::FontId::proportional(12.0),
                Color32::DARK_GRAY,
            );
        }
        if frame.response.drag_stopped() {
            self.drag = None;
            self.drag_start = None;
            self.drag_vertices.clear();
        }
    }
}
