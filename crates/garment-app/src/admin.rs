//! Pattern Admin (hanya dengan `--admin`): draf, edit geometri, terbitkan.
use crate::canvas::{Canvas, BLUE, HIT};
use anyhow::Result;
use eframe::egui::{self, Color32, Stroke};
use garment_pattern::{geometry, validate, Entry, Library, Notch, Piece, Point, Status, Template};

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
    drag: Option<Handle>,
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
    // Pegangan kurva di kedua sisi ikut bergerak bersama titiknya.
    if let Some(c) = &mut piece.outline[i].curve {
        shift(&mut c[0]);
    }
    if let Some(c) = &mut piece.outline[(i + n - 1) % n].curve {
        shift(&mut c[1]);
    }
    piece.outline[i].point = to;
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
        for (i, p) in d.work.pieces.iter().enumerate() {
            if ui.selectable_label(self.piece == i, &p.name).clicked() {
                self.piece = i;
                self.vertex = 0;
                self.canvas.fit();
            }
        }
        ui.horizontal(|ui| {
            if ui.button("+ Komponen").clicked() {
                let n = (1..)
                    .find(|n| d.work.pieces.iter().all(|p| p.id != format!("piece-{n}")))
                    .unwrap_or(1);
                let piece =
                    Piece::rectangle(format!("piece-{n}"), &format!("Komponen {n}"), 200.0, 200.0);
                d.work.pieces.push(piece);
                self.piece = d.work.pieces.len() - 1;
                self.vertex = 0;
                self.canvas.fit();
            }
            if ui
                .add_enabled(d.work.pieces.len() > 1, egui::Button::new("Hapus komponen"))
                .clicked()
            {
                d.work
                    .pieces
                    .remove(self.piece.min(d.work.pieces.len() - 1));
                self.piece = 0;
                self.vertex = 0;
            }
        });
        self.piece = self.piece.min(d.work.pieces.len().saturating_sub(1));
        let piece = d.work.pieces.get_mut(self.piece)?;
        ui.separator();
        ui.text_edit_singleline(&mut piece.name);
        ui.horizontal(|ui| {
            ui.label("Kampuh mm");
            ui.add(egui::DragValue::new(&mut piece.seam_allowance).range(0.0..=50.0));
        });
        ui.horizontal(|ui| {
            ui.label("Bahan");
            ui.text_edit_singleline(&mut piece.material);
        });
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
            }
            if ui
                .add_enabled(piece.outline.len() > 3, egui::Button::new("Hapus titik"))
                .clicked()
            {
                piece.remove_vertex(i);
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
        }
        command
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let zero = geometry::pt(0.0, 0.0);
        if let Some(p) = &self.picked {
            let items: Vec<_> = p
                .template
                .pieces
                .iter()
                .zip(crate::canvas::layout(&p.template.pieces))
                .collect();
            self.canvas.show(ui, &items, None, &[]);
            return;
        }
        let Some(d) = &mut self.draft else { return };
        let Some(piece) = d.work.pieces.get_mut(self.piece) else {
            return;
        };
        let mut handles = Vec::new();
        for (i, v) in piece.outline.iter().enumerate() {
            if let Some([a, b]) = v.curve {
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
        let points: Vec<Point> = handles.iter().map(|(_, p)| *p).collect();
        let frame = self.canvas.show(ui, &[(piece, zero)], None, &points);

        for (i, v) in piece.outline.iter().enumerate() {
            if let Some([a, b]) = v.curve {
                let end = piece.outline[(i + 1) % piece.outline.len()].point;
                for (c, from) in [(a, v.point), (b, end)] {
                    let line = [frame.screen(from), frame.screen(c)];
                    frame.painter.line_segment(line, Stroke::new(1.0_f32, BLUE));
                }
            }
        }
        for &(h, p) in &handles {
            let color = match h {
                Handle::Vertex(i) if i == self.vertex => BLUE,
                Handle::Vertex(_) => Color32::from_rgb(45, 48, 54),
                _ => Color32::from_rgb(150, 170, 200),
            };
            frame.painter.circle_filled(frame.screen(p), 5.0, color);
        }

        let pointer = frame.response.interact_pointer_pos();
        // Titik tekan awal, bukan posisi setelah ambang seret.
        let origin = ui.input(|i| i.pointer.press_origin());
        let hit = |at: egui::Pos2| {
            handles
                .iter()
                .rev()
                .find(|(_, p)| frame.screen(*p).distance(at) <= HIT)
                .map(|(h, _)| *h)
        };
        if frame.response.drag_started() {
            self.drag = origin.and_then(hit);
        }
        if frame.response.drag_started() || frame.response.clicked() {
            if let Some(Handle::Vertex(i)) = origin.or(pointer).and_then(hit) {
                self.vertex = i;
            }
        }
        if let (Some(handle), Some(at), true) = (self.drag, pointer, frame.response.dragged()) {
            // Snap 1 mm.
            let w = frame.world(at);
            let w = geometry::pt(w.x.round(), w.y.round());
            match handle {
                Handle::Vertex(i) => move_vertex(piece, i, w),
                Handle::Control(i, k) => {
                    if let Some(c) = &mut piece.outline[i].curve {
                        c[k] = w;
                    }
                }
                Handle::Grain(k) => {
                    if let Some(g) = &mut piece.grainline {
                        g[k] = w;
                    }
                }
            }
        }
        if frame.response.drag_stopped() {
            self.drag = None;
        }
    }
}
