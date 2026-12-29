//! Alat jahit (segmen, bebas, edit), gambar hubungan jahit di kanvas, dan panel propertinya.
//! Semua perubahan hanya menyentuh rujukan jahitan; geometri pola tidak diubah.
use super::Admin;
use crate::{
    canvas::{shifted, Frame, HIT},
    icons::Icon,
    theme::{self, seam_color},
    toolbar::Tool,
    widgets,
};
use eframe::egui::{self, Pos2, Shape, Stroke};
use garment_pattern::{
    assembly::assemble,
    geometry,
    sewing::{self, Issue, SeamPair, Segment, Side},
    Point, Template,
};

/// Titik pada sisi komponen: (komponen, sisi, fraksi panjang).
type Pick = (usize, usize, f64);

#[derive(Default)]
pub(super) struct SewState {
    /// Sisi yang sedang dikumpulkan.
    a: Side,
    b: Side,
    /// Sisi A sudah selesai; klik berikutnya untuk sisi B.
    on_b: bool,
    /// Jahit bebas: titik awal ruas yang menunggu titik akhir.
    start: Option<Pick>,
    hover: Option<u32>,
    /// Ujung ruas yang sedang diseret: (jahitan, sisi B?, ruas, ujung akhir?).
    drag: Option<(u32, bool, usize, bool)>,
    /// Klik tepi berikutnya menambah ruas ke jahitan yang sudah ada.
    append: Option<(u32, bool)>,
    pub(super) hide_direction: bool,
}

impl SewState {
    pub(super) fn busy(&self) -> bool {
        !self.a.is_empty() || self.start.is_some() || self.append.is_some()
    }

    /// Batalkan pilihan yang sedang berjalan.
    pub(super) fn cancel(&mut self) {
        *self = Self {
            hide_direction: self.hide_direction,
            ..Self::default()
        };
    }

    /// Backspace: mundur satu langkah.
    pub(super) fn back(&mut self) {
        if self.start.take().is_some() {
        } else if self.on_b && self.b.is_empty() {
            self.on_b = false;
            self.a.pop();
        } else if self.on_b {
            self.b.pop();
        } else {
            self.a.pop();
        }
    }
}

fn describe(t: &Template, s: &Segment) -> String {
    let name = t
        .pieces
        .iter()
        .find(|p| p.id == s.piece)
        .map_or("(hilang)", |p| p.name.as_str());
    match s.length(t) {
        Some(mm) => format!("{name} · {} · {:.1} cm", s.edge, mm / 10.0),
        None => format!("{name} · {} · tidak ada", s.edge),
    }
}

/// Sisi komponen terdekat dari penunjuk, dengan ujung yang menempel ke simpul.
fn pick(t: &Template, frame: &Frame, shifts: &[Point], at: Pos2) -> Option<Pick> {
    let world = frame.world(at);
    let mut best: Option<(Pick, f32)> = None;
    for (i, piece) in t.pieces.iter().enumerate().filter(|(_, p)| p.visible) {
        let local = geometry::pt(world.x - shifts[i].x, world.y - shifts[i].y);
        for e in 0..piece.outline.len() {
            let line = piece.edge_line(e);
            let (f, mm) = sewing::project(&line, local);
            let px = mm as f32 * frame.camera.scale;
            if px <= HIT && best.is_none_or(|b| px < b.1) {
                let length = (geometry::length(&line) as f32 * frame.camera.scale).max(1.0);
                let snap = f64::from((HIT / length).min(0.25));
                let f = if f < snap {
                    0.0
                } else if f > 1.0 - snap {
                    1.0
                } else {
                    f
                };
                best = Some(((i, e, f), px));
            }
        }
    }
    best.map(|b| b.0)
}

fn screen_line(
    t: &Template,
    frame: &Frame,
    shifts: &[Point],
    segment: &Segment,
) -> Option<Vec<Pos2>> {
    let (i, _) = segment.locate(t)?;
    if !t.pieces[i].visible {
        return None;
    }
    let line = segment.line(t)?;
    Some(
        line.into_iter()
            .map(|p| frame.screen(shifted(p, shifts[i])))
            .collect(),
    )
}

fn arrow(painter: &egui::Painter, line: &[Pos2], backwards: bool, color: egui::Color32) {
    let mut points: Vec<Pos2> = line.to_vec();
    if backwards {
        points.reverse();
    }
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * 0.62;
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if left <= d && d > 0.0 {
            let tip = w[0] + (w[1] - w[0]) * (left / d);
            let back = (w[0] - w[1]).normalized() * 11.0;
            let side = back.rot90() * 0.55;
            painter.add(Shape::convex_polygon(
                vec![tip, tip + back + side, tip + back - side],
                color,
                Stroke::NONE,
            ));
            return;
        }
        left -= d;
    }
}

/// Lencana nomor di tengah garis penghubung, sekaligus sasaran klik.
fn badge_at(t: &Template, frame: &Frame, shifts: &[Point], pair: &SeamPair) -> Option<Pos2> {
    let links = sewing::matched(t, pair, 3);
    let link = links.get(1)?;
    let a = frame.screen(shifted(link.a, shifts[link.a_piece]));
    let b = frame.screen(shifted(link.b, shifts[link.b_piece]));
    Some(a + (b - a) * 0.5)
}

/// Posisi lencana semua jahitan; yang bertumpuk digeser ke bawah.
fn badges(t: &Template, frame: &Frame, shifts: &[Point]) -> Vec<(u32, Pos2)> {
    let mut placed: Vec<(u32, Pos2)> = Vec::new();
    for pair in &t.seams {
        let Some(mut at) = badge_at(t, frame, shifts, pair) else {
            continue;
        };
        while placed.iter().any(|(_, p)| p.distance(at) < 22.0) {
            at.y += 23.0;
        }
        placed.push((pair.id, at));
    }
    placed
}

/// Ujung ruas jahitan terpilih (koordinat dunia); menyeretnya tidak menggeser kanvas.
pub(super) fn handles(t: &Template, shifts: &[Point], selected: Option<u32>) -> Vec<Point> {
    let Some(seam) = t.seams.iter().find(|s| Some(s.id) == selected) else {
        return Vec::new();
    };
    seam.a
        .iter()
        .chain(&seam.b)
        .filter_map(|s| {
            let (i, _) = s.locate(t)?;
            let line = s.line(t)?;
            Some([line[0], line[line.len() - 1]].map(|p| shifted(p, shifts[i])))
        })
        .flatten()
        .collect()
}

impl Admin {
    pub(super) fn delete_seam(&mut self) {
        let Some(id) = self.seam_selected.take() else {
            return;
        };
        if let Some(d) = &mut self.draft {
            d.work.seams.retain(|s| s.id != id);
        }
        self.sew.cancel();
    }

    pub(super) fn sew_overlay(&self, ui: &egui::Ui, frame: &Frame, t: &Template, shifts: &[Point]) {
        let sewing_tool = self.canvas.tool.sews();
        let colors = theme::palette(ui);
        let positions = badges(t, frame, shifts);
        for pair in t.seams.iter() {
            let selected = self.seam_selected == Some(pair.id);
            let hovered = sewing_tool && self.sew.hover == Some(pair.id);
            if self.hide_seams && !selected && !hovered {
                continue;
            }
            let problems = !sewing::issues(t, pair).is_empty();
            let c = if pair.enabled {
                seam_color(pair.id)
            } else {
                colors.faint
            };
            let width: f32 = match (selected, hovered) {
                (true, _) => 5.0,
                (_, true) => 4.0,
                _ => 2.5,
            };
            for (side, is_b) in [(&pair.a, false), (&pair.b, true)] {
                for segment in side.iter() {
                    let Some(line) = screen_line(t, frame, shifts, segment) else {
                        continue;
                    };
                    if !self.sew.hide_direction && (sewing_tool || selected) {
                        arrow(&frame.painter, &line, is_b && pair.reversed, c);
                    }
                    if selected && self.canvas.tool == Tool::SewEdit {
                        for p in [line[0], line[line.len() - 1]] {
                            frame
                                .painter
                                .circle(p, 5.0, colors.surface, Stroke::new(2.0_f32, c));
                        }
                    }
                    frame.painter.add(Shape::line(line, Stroke::new(width, c)));
                }
            }
            // Garis penghubung lengkap hanya untuk yang dipilih atau disorot agar tidak ramai.
            let count = if selected || hovered { 7 } else { 3 };
            for (k, link) in sewing::matched(t, pair, count).iter().enumerate() {
                if count == 3 && k != 1 {
                    continue;
                }
                if !t.pieces[link.a_piece].visible || !t.pieces[link.b_piece].visible {
                    continue;
                }
                let a = frame.screen(shifted(link.a, shifts[link.a_piece]));
                let b = frame.screen(shifted(link.b, shifts[link.b_piece]));
                frame.painter.extend(Shape::dashed_line(
                    &[a, b],
                    Stroke::new(1.0_f32, c),
                    6.0,
                    4.0,
                ));
            }
            if let Some(&(_, middle)) = positions.iter().find(|b| b.0 == pair.id) {
                let ring = if problems { colors.warning } else { c };
                frame
                    .painter
                    .circle(middle, 10.0, colors.surface, Stroke::new(2.0_f32, ring));
                let text = if problems {
                    format!("{}!", pair.id)
                } else {
                    pair.id.to_string()
                };
                frame.painter.text(
                    middle,
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(12.0),
                    colors.text,
                );
            }
        }
        if !sewing_tool {
            return;
        }
        for (side, label) in [(&self.sew.a, "A"), (&self.sew.b, "B")] {
            for (k, segment) in side.iter().enumerate() {
                let Some(line) = screen_line(t, frame, shifts, segment) else {
                    continue;
                };
                if !self.sew.hide_direction {
                    arrow(&frame.painter, &line, false, colors.accent);
                }
                let middle = line[line.len() / 2 - usize::from(line.len() == 2)];
                let middle = if line.len() == 2 {
                    middle + (line[1] - line[0]) * 0.5
                } else {
                    middle
                };
                frame
                    .painter
                    .add(Shape::line(line, Stroke::new(5.0_f32, colors.accent)));
                frame.painter.text(
                    middle - egui::vec2(0.0, 8.0),
                    egui::Align2::CENTER_BOTTOM,
                    format!("{label}{}", k + 1),
                    egui::FontId::proportional(13.0),
                    colors.text,
                );
            }
        }
        if let Some((i, e, f)) = self.sew.start {
            if let Some(piece) = t.pieces.get(i).filter(|p| e < p.outline.len()) {
                let p = sewing::point_along(&piece.edge_line(e), f);
                frame.painter.circle(
                    frame.screen(shifted(p, shifts[i])),
                    6.0,
                    colors.accent,
                    Stroke::new(1.5_f32, colors.surface),
                );
            }
        }
    }

    pub(super) fn sew_input(&mut self, ui: &egui::Ui, frame: &Frame, shifts: &[Point]) {
        let tool = self.canvas.tool;
        let Some(d) = &mut self.draft else { return };
        let t = &mut d.work;
        let pointer = frame.response.interact_pointer_pos();
        if let Some((id, is_b, index, is_end)) = self.sew.drag {
            let moved = pointer.and_then(|at| {
                let seam = t.seams.iter().find(|s| s.id == id)?;
                let segment = if is_b { &seam.b } else { &seam.a }.get(index)?;
                let (i, e) = segment.locate(t)?;
                let world = frame.world(at);
                let local = geometry::pt(world.x - shifts[i].x, world.y - shifts[i].y);
                Some(sewing::project(&t.pieces[i].edge_line(e), local).0)
            });
            if let (Some(f), Some(seam)) = (moved, t.seams.iter_mut().find(|s| s.id == id)) {
                let side = if is_b { &mut seam.b } else { &mut seam.a };
                if let Some(segment) = side.get_mut(index) {
                    let other = if is_end { segment.start } else { segment.end };
                    // Ruas tidak boleh habis.
                    if (f - other).abs() > 0.01 {
                        if is_end {
                            segment.end = f;
                        } else {
                            segment.start = f;
                        }
                    }
                }
                // Rentang yang diubah sengaja bukan "pola berubah".
                accept_lengths(t, id);
            }
            if frame.response.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                self.sew.drag = None;
            }
            return;
        }
        let Some(at) = frame.response.hover_pos() else {
            self.sew.hover = None;
            return;
        };
        let badge = badges(t, frame, shifts)
            .into_iter()
            .find(|(_, c)| c.distance(at) <= 11.0)
            .map(|b| b.0);
        let found = pick(t, frame, shifts, at);
        let on_edge = found
            .and_then(|(i, e, f)| sewing::at(t, &t.pieces[i].id, &t.pieces[i].outline[e].edge, f));
        self.sew.hover = badge.or(on_edge);

        if tool == Tool::SewEdit && frame.response.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
            if let Some(seam) = t.seams.iter().find(|s| Some(s.id) == self.seam_selected) {
                for (side, is_b) in [(&seam.a, false), (&seam.b, true)] {
                    for (index, segment) in side.iter().enumerate() {
                        let Some(line) = screen_line(t, frame, shifts, segment) else {
                            continue;
                        };
                        for (p, is_end) in [(line[0], false), (line[line.len() - 1], true)] {
                            if p.distance(origin) <= HIT + 2.0 {
                                self.sew.drag = Some((seam.id, is_b, index, is_end));
                            }
                        }
                    }
                }
            }
        }

        if badge.is_none() {
            if let Some((i, e, f)) = found {
                let piece = &t.pieces[i];
                let segment = Segment::whole(&piece.id, &piece.outline[e].edge);
                if let Some(line) = screen_line(t, frame, shifts, &segment) {
                    frame.painter.add(Shape::line(
                        line,
                        Stroke::new(2.0_f32, theme::palette(ui).accent),
                    ));
                }
                if tool == Tool::SewFree {
                    let p = sewing::point_along(&piece.edge_line(e), f);
                    frame.painter.circle_stroke(
                        frame.screen(shifted(p, shifts[i])),
                        5.0,
                        Stroke::new(1.5_f32, theme::palette(ui).accent),
                    );
                }
                let text = describe(t, &segment);
                egui::show_tooltip_at_pointer(
                    ui.ctx(),
                    ui.layer_id(),
                    egui::Id::new("sew_edge"),
                    |ui| ui.label(text),
                );
            }
        }
        if !frame.response.clicked() {
            return;
        }
        let (shift, long) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        if let Some(id) = badge {
            self.seam_selected = Some(id);
            return;
        }
        let Some((i, e, f)) = found else {
            if tool == Tool::SewEdit {
                self.seam_selected = None;
            }
            return;
        };
        let whole = Segment::whole(&t.pieces[i].id, &t.pieces[i].outline[e].edge);
        if let Some((id, is_b)) = self.sew.append.take() {
            if let Some(seam) = t.seams.iter_mut().find(|s| s.id == id) {
                if is_b {
                    seam.b.push(whole);
                } else {
                    seam.a.push(whole);
                }
                accept_lengths(t, id);
            }
            return;
        }
        match tool {
            Tool::SewEdit => self.seam_selected = on_edge,
            Tool::Sew => {
                // Klik pertama pada sisi terjahit memilihnya; klik lagi memulai jahitan baru.
                if !self.sew.busy() && !shift && on_edge.is_some() && self.seam_selected != on_edge
                {
                    self.seam_selected = on_edge;
                    return;
                }
                self.seam_selected = None;
                self.collect(vec![whole], shift, None);
            }
            Tool::SewFree => {
                self.seam_selected = None;
                match self.sew.start.take() {
                    None => self.sew.start = Some((i, e, f)),
                    Some(start) if start.0 != i => {
                        self.sew.start = Some(start);
                        self.note = Some(
                            "Titik akhir harus di komponen yang sama dengan titik awal".into(),
                        );
                    }
                    Some(start) => {
                        let path = sewing::path_between(t, i, (start.1, start.2), (e, f), long);
                        if sewing::side_length(t, &path).is_some_and(|l| l >= 1.0) {
                            self.collect(path, shift, Some(false));
                        } else {
                            self.sew.start = Some(start);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Tambahkan ruas ke sisi yang sedang dikumpulkan. `more` menahan sisi tetap terbuka.
    /// `direction` = `None` berarti arah ditentukan otomatis.
    fn collect(&mut self, segments: Side, more: bool, direction: Option<bool>) {
        let Some(d) = &mut self.draft else { return };
        let t = &mut d.work;
        let side = if self.sew.on_b {
            &mut self.sew.b
        } else {
            &mut self.sew.a
        };
        for s in segments {
            if !side.contains(&s) {
                side.push(s);
            }
        }
        if more {
            return;
        }
        if !self.sew.on_b {
            self.sew.on_b = true;
            return;
        }
        let (mut a, mut b) = (self.sew.a.clone(), self.sew.b.clone());
        if direction.is_none() {
            sewing::chain(t, &mut a);
            sewing::chain(t, &mut b);
        }
        let reversed = direction.unwrap_or_else(|| sewing::auto_reversed(t, &a, &b));
        match sewing::add_sides(t, a, b, reversed) {
            Ok(id) => {
                self.seam_selected = Some(id);
                self.sew.cancel();
            }
            Err(e) => {
                self.sew.b.clear();
                self.note = Some(e);
            }
        }
    }

    pub(super) fn seam_panel(&mut self, ui: &mut egui::Ui) {
        let tool = self.canvas.tool;
        let Some(d) = &mut self.draft else { return };
        let t = &mut d.work;
        let title = format!("Jahitan ({})", t.seams.len());
        let p = theme::palette(ui);
        egui::CollapsingHeader::new(egui::RichText::new(title).family(theme::semibold()))
            .id_salt("seams")
            .default_open(false)
            .open(tool.sews().then_some(true))
            .show(ui, |ui| {
                let mut show = !self.hide_seams;
                if ui.checkbox(&mut show, "Tampilkan semua jahitan").changed() {
                    self.hide_seams = !show;
                }
                let mut direction = !self.sew.hide_direction;
                if ui
                    .checkbox(&mut direction, "Tampilkan arah jahit")
                    .changed()
                {
                    self.sew.hide_direction = !direction;
                }
                if matches!(tool, Tool::Sew | Tool::SewFree) {
                    for (side, name) in [(&self.sew.a, "A"), (&self.sew.b, "B")] {
                        for (k, s) in side.iter().enumerate() {
                            widgets::muted(ui, format!("{name}{}: {}", k + 1, describe(t, s)));
                        }
                    }
                    let step = match (tool, self.sew.on_b, self.sew.start.is_some()) {
                        (Tool::Sew, false, _) => "Klik sisi A di kanvas.",
                        (Tool::Sew, true, _) => "Klik sisi B.",
                        (_, false, false) => "Klik titik awal sisi A.",
                        (_, false, true) => "Klik titik akhir sisi A.",
                        (_, true, false) => "Klik titik awal sisi B.",
                        (_, true, true) => "Klik titik akhir sisi B.",
                    };
                    widgets::muted(ui, format!("{step} Shift+klik: tambah ruas."));
                    if self.sew.busy() && ui.button("Batal pilihan").clicked() {
                        self.sew.cancel();
                    }
                }
                if let Some((id, is_b)) = self.sew.append {
                    let side = if is_b { "B" } else { "A" };
                    widgets::muted(ui, format!("Klik sisi untuk ditambahkan ke {side} #{id}."));
                }
                ui.separator();
                for pair in t.seams.clone() {
                    let selected = self.seam_selected == Some(pair.id);
                    let problems = sewing::issues(t, &pair);
                    let mark = if problems.is_empty() {
                        ""
                    } else {
                        "  (periksa)"
                    };
                    let off = if pair.enabled { "" } else { " (nonaktif)" };
                    let label = egui::RichText::new(format!("Jahitan #{}{off}{mark}", pair.id))
                        .color(seam_color(pair.id));
                    if ui.selectable_label(selected, label).clicked() {
                        self.seam_selected = (!selected).then_some(pair.id);
                        self.sew.cancel();
                    }
                }
                if let Some(id) = self.seam_selected {
                    if t.seams.iter().any(|s| s.id == id) {
                        ui.separator();
                        if properties(ui, t, id, &mut self.sew) {
                            self.seam_selected = None;
                        }
                    }
                }
                ui.separator();
                let assembly = assemble(t);
                ui.strong("Perakitan");
                for group in assembly.groups.iter().filter(|g| g.len() > 1) {
                    let names: Vec<&str> =
                        group.iter().map(|&i| t.pieces[i].name.as_str()).collect();
                    widgets::note(ui, Icon::Sew, &names.join(" + "), p.text);
                }
                let loose: Vec<&str> = assembly
                    .unconnected()
                    .into_iter()
                    .map(|i| t.pieces[i].name.as_str())
                    .collect();
                if loose.is_empty() {
                    widgets::note(ui, Icon::Check, "Semua komponen tersambung", p.success);
                } else {
                    widgets::note(
                        ui,
                        Icon::Warning,
                        &format!("Belum dijahit: {}", loose.join(", ")),
                        p.warning,
                    );
                }
            });
        ui.separator();
    }
}

fn accept_lengths(t: &mut Template, id: u32) {
    let Some(i) = t.seams.iter().position(|s| s.id == id) else {
        return;
    };
    if let (Some(a), Some(b)) = (
        sewing::side_length(t, &t.seams[i].a),
        sewing::side_length(t, &t.seams[i].b),
    ) {
        t.seams[i].lengths_mm = [a, b];
    }
}

/// Sifat jahitan terpilih. `true` bila jahitan dihapus.
fn properties(ui: &mut egui::Ui, t: &mut Template, id: u32, state: &mut SewState) -> bool {
    let Some(index) = t.seams.iter().position(|s| s.id == id) else {
        return false;
    };
    let p = theme::palette(ui);
    let mut pair = t.seams[index].clone();
    let before = pair.clone();
    let problems = sewing::issues(t, &pair);
    let a = sewing::side_length(t, &pair.a);
    let b = sewing::side_length(t, &pair.b);
    let cm = |v: Option<f64>| v.map_or("—".into(), |v| format!("{:.2} cm", v / 10.0));
    ui.strong(format!("Sifat jahitan #{id}"));
    egui::Grid::new("seam_lengths")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Panjang A");
            ui.label(cm(a));
            ui.end_row();
            ui.label("Panjang B");
            ui.label(cm(b));
            ui.end_row();
            ui.label("Selisih A − B");
            ui.label(cm(a.zip(b).map(|(a, b)| a - b)));
            ui.end_row();
            let l = ui.label("Ease (A − B)");
            let mut ease = pair.ease_mm / 10.0;
            if ui
                .add(egui::DragValue::new(&mut ease).speed(0.05).suffix(" cm"))
                .labelled_by(l.id)
                .changed()
            {
                pair.ease_mm = ease * 10.0;
            }
            ui.end_row();
        });
    ui.checkbox(&mut pair.enabled, "Aktif");
    ui.checkbox(&mut pair.reversed, "Balik arah");
    if problems.is_empty() {
        widgets::note(ui, Icon::Check, "Valid", p.success);
    }
    for issue in &problems {
        widgets::note(ui, Icon::Warning, &issue.describe(), p.warning);
    }
    if let (Some(a), Some(b)) = (a, b) {
        if problems.iter().any(|i| matches!(i, Issue::Mismatch(_))) {
            if ui.button("Terima selisih sebagai ease").clicked() {
                pair.ease_mm = a - b;
            }
            // Memendekkan rentang sisi yang lebih panjang; bentuk pola tetap.
            if ui.button("Samakan panjang (potong rentang)").clicked() {
                if a - pair.ease_mm > b {
                    sewing::trim_to(t, &mut pair.a, b + pair.ease_mm);
                } else {
                    sewing::trim_to(t, &mut pair.b, a - pair.ease_mm);
                }
                pair.lengths_mm = [
                    sewing::side_length(t, &pair.a).unwrap_or(a),
                    sewing::side_length(t, &pair.b).unwrap_or(b),
                ];
            }
        }
        if problems.contains(&Issue::Changed) && ui.button("Terima panjang baru").clicked() {
            pair.lengths_mm = [a, b];
        }
    }
    let mut ranges_changed = false;
    for (is_b, name) in [(false, "Sisi A"), (true, "Sisi B")] {
        ui.add_space(4.0);
        ui.strong(name);
        let side = if is_b { &mut pair.b } else { &mut pair.a };
        let mut remove = None;
        let mut up = None;
        let count = side.len();
        for (k, segment) in side.iter_mut().enumerate() {
            widgets::muted(ui, format!("{}. {}", k + 1, describe(t, segment)));
            let full = Segment::whole(&segment.piece, &segment.edge).length(t);
            ui.horizontal_wrapped(|ui| {
                if let Some(full) = full {
                    for (value, label) in [(&mut segment.start, "dari"), (&mut segment.end, "ke")] {
                        let l = ui.label(label);
                        let mut at = *value * full / 10.0;
                        let drag = egui::DragValue::new(&mut at)
                            .speed(0.1)
                            .range(0.0..=full / 10.0)
                            .max_decimals(1)
                            .suffix(" cm");
                        if ui.add(drag).labelled_by(l.id).changed() {
                            *value = (at * 10.0 / full).clamp(0.0, 1.0);
                            ranges_changed = true;
                        }
                    }
                }
                if ui
                    .small_button("Balik")
                    .on_hover_text("Balik arah ruas")
                    .clicked()
                {
                    std::mem::swap(&mut segment.start, &mut segment.end);
                }
                if k > 0
                    && ui
                        .small_button("Naik")
                        .on_hover_text("Naikkan urutan")
                        .clicked()
                {
                    up = Some(k);
                }
                if count > 1
                    && ui
                        .small_button("Lepas")
                        .on_hover_text("Lepas ruas")
                        .clicked()
                {
                    remove = Some(k);
                }
            });
        }
        if let Some(k) = up {
            side.swap(k, k - 1);
        }
        if let Some(k) = remove {
            side.remove(k);
            ranges_changed = true;
        }
        if ui.small_button("+ Tambah ruas").clicked() {
            state.append = Some((id, is_b));
        }
    }
    ui.add_space(4.0);
    if ui.button("Tukar A ↔ B").clicked() {
        std::mem::swap(&mut pair.a, &mut pair.b);
        pair.lengths_mm.swap(0, 1);
        pair.ease_mm = -pair.ease_mm;
    }
    let delete = widgets::danger(ui, Icon::Trash, "Hapus jahitan").clicked();
    if delete {
        t.seams.remove(index);
    } else if pair != before {
        t.seams[index] = pair;
        // Rentang yang diubah sengaja bukan "pola berubah".
        if ranges_changed {
            accept_lengths(t, id);
        }
    }
    delete
}
