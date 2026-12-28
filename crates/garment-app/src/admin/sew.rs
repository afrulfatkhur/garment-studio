//! Alat Jahit, gambar hubungan jahit, dan panel pengelolaannya.
use super::{closest_edge, Admin};
use crate::{
    canvas::{shifted, Frame, HIT},
    icons::Icon,
    theme,
    toolbar::Tool,
    widgets,
};
use eframe::egui::{self, Color32, Shape, Stroke};
use garment_pattern::{
    sewing::{self, EdgeRef, Issue, SeamPair},
    Point, Template,
};

/// Warna pasangan; nomor ID tetap ditulis sehingga tidak bergantung pada warna.
fn color(id: u32) -> Color32 {
    const COLORS: [(u8, u8, u8); 5] = [
        (214, 51, 132),
        (16, 152, 104),
        (217, 119, 6),
        (124, 92, 230),
        (8, 145, 178),
    ];
    let (r, g, b) = COLORS[id as usize % COLORS.len()];
    Color32::from_rgb(r, g, b)
}

fn describe(t: &Template, e: &EdgeRef) -> String {
    let name = t
        .pieces
        .iter()
        .find(|p| p.id == e.piece)
        .map_or("(hilang)", |p| p.name.as_str());
    match e.length(t) {
        Some(mm) => format!("{name} · {} · {:.1} cm", e.edge, mm / 10.0),
        None => format!("{name} · {} · tidak ada", e.edge),
    }
}

impl Admin {
    /// Gambar sisi terpasang, garis penghubung, dan sisi pertama yang dipilih.
    pub(super) fn sew_overlay(&self, ui: &egui::Ui, frame: &Frame, t: &Template, shifts: &[Point]) {
        let sewing = self.canvas.tool == Tool::Sew;
        if !sewing && self.hide_seams {
            return;
        }
        let shift = |id: &str| {
            t.pieces
                .iter()
                .position(|p| p.id == id && p.visible)
                .map(|i| shifts[i])
        };
        let edge = |e: &EdgeRef, s: Point, stroke: Stroke| {
            if let Some(line) = e.line(t) {
                let points = line
                    .into_iter()
                    .map(|p| frame.screen(shifted(p, s)))
                    .collect();
                frame.painter.add(Shape::line(points, stroke));
            }
        };
        for pair in t.seams.iter().filter(|p| p.enabled) {
            let (Some(sa), Some(sb)) = (shift(&pair.a.piece), shift(&pair.b.piece)) else {
                continue;
            };
            let c = color(pair.id);
            let width = if self.seam_selected == Some(pair.id) {
                5.0
            } else {
                3.0
            };
            edge(&pair.a, sa, Stroke::new(width, c));
            edge(&pair.b, sb, Stroke::new(width, c));
            let links = sewing::matched(t, pair, 5);
            for (k, (a, b)) in links.iter().enumerate() {
                let (a, b) = (frame.screen(shifted(*a, sa)), frame.screen(shifted(*b, sb)));
                frame.painter.extend(Shape::dashed_line(
                    &[a, b],
                    Stroke::new(1.0_f32, c),
                    6.0,
                    4.0,
                ));
                if k == 2 {
                    let middle = a + (b - a) * 0.5;
                    frame
                        .painter
                        .circle_filled(middle, 9.0, theme::palette(ui).surface);
                    frame.painter.text(
                        middle,
                        egui::Align2::CENTER_CENTER,
                        pair.id,
                        egui::FontId::proportional(12.0),
                        c,
                    );
                }
            }
        }
        if let Some(first) = self.sew_first.as_ref().filter(|_| sewing) {
            if let Some(s) = shift(&first.piece) {
                edge(first, s, Stroke::new(5.0_f32, theme::palette(ui).accent));
            }
        }
    }

    /// Klik sisi pertama lalu sisi kedua. Sorotan mengikuti penunjuk.
    pub(super) fn sew_input(&mut self, ui: &egui::Ui, frame: &Frame, shifts: &[Point]) {
        let Some(d) = &mut self.draft else { return };
        let Some(at) = frame.response.hover_pos() else {
            return;
        };
        let found = d
            .work
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| p.visible)
            .filter_map(|(i, p)| {
                closest_edge(p, frame, shifts[i], at).map(|(e, _, dist)| (i, e, dist))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .filter(|found| found.2 <= HIT);
        let Some((i, e, _)) = found else { return };
        let piece = &d.work.pieces[i];
        let edge = EdgeRef {
            piece: piece.id.clone(),
            edge: piece.outline[e].edge.clone(),
        };
        let line = piece
            .edge_line(e)
            .into_iter()
            .map(|p| frame.screen(shifted(p, shifts[i])))
            .collect();
        frame.painter.add(Shape::line(
            line,
            Stroke::new(3.0_f32, theme::palette(ui).accent),
        ));
        egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new("sew_edge"), |ui| {
            ui.label(describe(&d.work, &edge))
        });
        if !frame.response.clicked() {
            return;
        }
        // Klik pada sisi yang sudah dijahit memilih pasangannya.
        if let Some(pair) = d.work.seams.iter().find(|s| s.a == edge || s.b == edge) {
            self.seam_selected = Some(pair.id);
            return;
        }
        match self.sew_first.take() {
            None => self.sew_first = Some(edge),
            Some(first) if first == edge => {}
            Some(first) => match sewing::add(&mut d.work, first, edge) {
                Ok(id) => self.seam_selected = Some(id),
                Err(e) => self.note = Some(e),
            },
        }
    }

    pub(super) fn seam_panel(&mut self, ui: &mut egui::Ui) {
        let sewing_tool = self.canvas.tool == Tool::Sew;
        let Some(d) = &mut self.draft else { return };
        let t = &mut d.work;
        let title = format!("Jahitan ({})", t.seams.len());
        let p = theme::palette(ui);
        egui::CollapsingHeader::new(title)
            .id_salt("seams")
            .default_open(false)
            .open(sewing_tool.then_some(true))
            .show(ui, |ui| {
                let mut show = !self.hide_seams;
                if ui.checkbox(&mut show, "Tampilkan semua jahitan").changed() {
                    self.hide_seams = !show;
                }
                if sewing_tool {
                    match &self.sew_first {
                        Some(first) => {
                            widgets::muted(ui, format!("Sisi A: {}", describe(t, first)));
                            widgets::muted(ui, "Klik sisi B · Esc batal");
                        }
                        None => widgets::muted(ui, "Klik sisi A di kanvas."),
                    }
                }
                let mut remove = None;
                for i in 0..t.seams.len() {
                    let pair: SeamPair = t.seams[i].clone();
                    let selected = self.seam_selected == Some(pair.id);
                    let problems = sewing::issues(t, &pair);
                    let mark = if problems.is_empty() { "" } else { "  ⚠" };
                    let off = if pair.enabled { "" } else { " (nonaktif)" };
                    let label = egui::RichText::new(format!("Jahitan #{}{off}{mark}", pair.id))
                        .color(color(pair.id));
                    if ui.selectable_label(selected, label).clicked() {
                        self.seam_selected = (!selected).then_some(pair.id);
                    }
                    for issue in &problems {
                        let text = match issue {
                            Issue::Missing => "Sisi atau komponen sudah tidak ada".into(),
                            Issue::Mismatch(mm) => format!(
                                "Selisih {:+.1} cm di luar toleransi (setelah ease)",
                                mm / 10.0
                            ),
                            Issue::Changed => "Pola berubah sejak dipasangkan".into(),
                        };
                        widgets::note(ui, Icon::Warning, &text, p.warning);
                    }
                    if !selected {
                        continue;
                    }
                    ui.indent(("seam", pair.id), |ui| {
                        widgets::muted(ui, format!("A: {}", describe(t, &pair.a)));
                        widgets::muted(ui, format!("B: {}", describe(t, &pair.b)));
                        let lengths = (pair.a.length(t), pair.b.length(t));
                        if let (Some(a), Some(b)) = lengths {
                            ui.label(format!("Selisih A − B: {:+.2} cm", (a - b) / 10.0));
                        }
                        let seam = &mut t.seams[i];
                        ui.checkbox(&mut seam.enabled, "Aktif");
                        ui.checkbox(&mut seam.reversed, "Balik arah");
                        ui.horizontal(|ui| {
                            let l = ui.label("Ease (A − B)");
                            let mut cm = seam.ease_mm / 10.0;
                            if ui
                                .add(egui::DragValue::new(&mut cm).speed(0.05).suffix(" cm"))
                                .labelled_by(l.id)
                                .changed()
                            {
                                seam.ease_mm = cm * 10.0;
                            }
                        });
                        if ui.button("Tukar A ↔ B").clicked() {
                            std::mem::swap(&mut seam.a, &mut seam.b);
                            seam.lengths_mm.swap(0, 1);
                            seam.ease_mm = -seam.ease_mm;
                        }
                        if let (Some(a), Some(b)) = lengths {
                            if problems.contains(&Issue::Changed)
                                && ui.button("Terima panjang baru").clicked()
                            {
                                seam.lengths_mm = [a, b];
                            }
                        }
                        if widgets::danger(ui, Icon::Trash, "Hapus jahitan").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    t.seams.remove(i);
                    self.seam_selected = None;
                }
                let loose: Vec<&str> = sewing::unsewn(t).iter().map(|p| p.name.as_str()).collect();
                if !loose.is_empty() {
                    widgets::muted(ui, format!("Belum punya pasangan: {}", loose.join(", ")));
                }
            });
    }
}
