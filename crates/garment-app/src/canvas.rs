//! Kanvas pola 2D: kamera, grid, penggaris, dan gambar komponen. Skala sama untuk semua komponen.
use crate::{
    theme::{self, Palette},
    toolbar::Tool,
};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use garment_pattern::{geometry, NotchKind, Piece, Point, Template};

const RULER: f32 = 22.0;
/// Jarak tangkap pegangan dalam piksel.
pub const HIT: f32 = 9.0;

/// `scale` dalam piksel per milimeter; `offset` posisi layar titik (0,0) relatif kanvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub scale: f32,
    pub offset: Vec2,
}

impl Camera {
    pub fn to_screen(self, origin: Pos2, p: Point) -> Pos2 {
        origin + self.offset + vec2(p.x as f32, p.y as f32) * self.scale
    }

    pub fn to_world(self, origin: Pos2, s: Pos2) -> Point {
        let v = (s - origin - self.offset) / self.scale;
        geometry::pt(f64::from(v.x), f64::from(v.y))
    }

    /// Perbesar dengan titik di bawah kursor tetap di tempat.
    pub fn zoom_at(&mut self, origin: Pos2, at: Pos2, factor: f32) {
        let new = (self.scale * factor).clamp(0.05, 20.0);
        let local = at - origin;
        self.offset = local - (local - self.offset) * (new / self.scale);
        self.scale = new;
    }

    pub fn fit(lo: Point, hi: Point, size: Vec2, margin: f32) -> Self {
        let world = vec2((hi.x - lo.x).max(1.0) as f32, (hi.y - lo.y).max(1.0) as f32);
        let free = (size - Vec2::splat(margin * 2.0)).max(Vec2::splat(10.0));
        let scale = (free.x / world.x).min(free.y / world.y).clamp(0.05, 20.0);
        let center = vec2((lo.x + hi.x) as f32, (lo.y + hi.y) as f32) * 0.5;
        Self {
            scale,
            offset: size * 0.5 - center * scale,
        }
    }
}

/// Susun komponen berbaris tanpa mengubah skala. Hasil: pergeseran tiap komponen.
pub fn layout(pieces: &[Piece]) -> Vec<Point> {
    const ROW: f64 = 1400.0;
    const GAP: f64 = 80.0;
    let (mut x, mut y, mut tallest) = (0.0, 0.0, 0.0_f64);
    pieces
        .iter()
        .map(|p| {
            let (lo, hi) = p.bounds();
            let (w, h) = (hi.x - lo.x, hi.y - lo.y);
            if x > 0.0 && x + w > ROW {
                x = 0.0;
                y += tallest + GAP;
                tallest = 0.0;
            }
            let shift = geometry::pt(x - lo.x, y - lo.y);
            x += w + GAP;
            tallest = tallest.max(h);
            shift
        })
        .collect()
}

pub fn shifted(p: Point, by: Point) -> Point {
    geometry::pt(p.x + by.x, p.y + by.y)
}

fn extent(items: &[(&Piece, Point)]) -> (Point, Point) {
    let corners: Vec<Point> = items
        .iter()
        .flat_map(|(p, shift)| {
            let (lo, hi) = p.bounds();
            [shifted(lo, *shift), shifted(hi, *shift)]
        })
        .collect();
    geometry::bounds(&corners)
}

#[allow(clippy::too_many_arguments)]
fn draw_piece(
    painter: &egui::Painter,
    piece: &Piece,
    screen: impl Fn(Point) -> Pos2,
    colors: &Palette,
    selected: bool,
    detail: bool,
    seam_allowance: bool,
    construction_lines: bool,
    grainline: bool,
    notches: bool,
) {
    let poly = piece.polygon();
    let points: Vec<Pos2> = poly.iter().map(|&p| screen(p)).collect();
    let fill = if selected {
        colors.selected
    } else {
        colors.piece
    };
    let mut mesh = egui::Mesh::default();
    for &p in &points {
        mesh.colored_vertex(p, fill);
    }
    for [a, b, c] in geometry::triangulate(&poly) {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(Shape::mesh(mesh));
    let seam = Stroke::new(1.5_f32, if selected { colors.accent } else { colors.text });
    painter.add(Shape::closed_line(points, seam));
    if !detail {
        return;
    }
    let thin = Stroke::new(1.0_f32, colors.faint);
    if seam_allowance && (piece.seam_allowance > 0.0 || !piece.allowances.is_empty()) {
        // Garis potong putus-putus agar berbeda dari garis jahit tanpa bergantung warna.
        let mut cut: Vec<Pos2> = piece.cut_line().into_iter().map(&screen).collect();
        cut.extend(cut.first().copied());
        painter.extend(Shape::dashed_line(&cut, thin, 7.0, 4.0));
    }
    if construction_lines {
        for line in &piece.internal_lines {
            painter.add(Shape::line(line.iter().map(|&p| screen(p)).collect(), thin));
        }
        for path in &piece.internal_paths {
            let points: Vec<_> = path.tessellate(24).into_iter().map(&screen).collect();
            if points.len() > 1 {
                if path.is_closed() {
                    painter.add(Shape::closed_line(points, thin));
                } else {
                    painter.add(Shape::line(points, thin));
                }
            }
        }
    }
    if grainline {
        if let Some([a, b]) = piece.grainline {
            // Kepala panah berukuran tetap, tidak membesar mengikuti panjang garis.
            let (from, to) = (screen(a), screen(b));
            let line = Stroke::new(1.0_f32, colors.faint);
            let back = (from - to).normalized() * 8.0;
            let side = back.rot90() * 0.5;
            painter.line_segment([from, to], line);
            painter.line_segment([to, to + back + side], line);
            painter.line_segment([to, to + back - side], line);
        }
    }
    if notches {
        for notch in &piece.notches {
            if let Some(p) = piece.notch_point(notch) {
                let at = screen(p);
                match notch.kind {
                    NotchKind::Single => {
                        painter.circle_filled(at, 3.0, colors.text);
                    }
                    NotchKind::Double => {
                        for dx in [-4.0, 4.0] {
                            painter.circle_filled(at + vec2(dx, 0.0), 3.0, colors.text);
                        }
                    }
                    NotchKind::Special => {
                        painter.circle_stroke(at, 5.0, Stroke::new(1.5_f32, colors.text));
                    }
                }
            }
        }
    }
}

/// Gambar kecil untuk kartu template.
pub fn preview(ui: &mut egui::Ui, template: &Template, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let items: Vec<(&Piece, Point)> = template
        .pieces
        .iter()
        .zip(layout(&template.pieces))
        .collect();
    let (lo, hi) = extent(&items);
    let camera = Camera::fit(lo, hi, rect.size(), 8.0);
    let painter = ui.painter_at(rect);
    let colors = theme::palette(ui);
    for (piece, shift) in items {
        let screen = |p| camera.to_screen(rect.min, shifted(p, shift));
        draw_piece(
            &painter, piece, screen, colors, false, false, false, false, false, false,
        );
    }
}

pub struct Canvas {
    pub tool: Tool,
    camera: Option<Camera>,
    fit_request: Option<(Point, Point)>,
    /// Seretan yang sedang berjalan dimulai di atas pegangan, jadi tidak menggeser kanvas.
    grabbed: bool,
    pub grid: bool,
    pub grid_cm: bool,
    pub rulers: bool,
    pub names: bool,
    pub dimensions: bool,
    pub seam_allowance: bool,
    pub notches: bool,
    pub grainline: bool,
    pub construction_lines: bool,
    /// Faktor zoom dari tombol toolbar, diterapkan di tengah kanvas.
    pub zoom_step: Option<f32>,
    /// Alat aktif memakai seretan sendiri, jadi kanvas tidak digeser.
    pub capture: bool,
    /// Area (mm, dunia) yang bila diseret tidak menggeser kanvas.
    pub solid: Vec<Vec<Point>>,
    /// Posisi penunjuk di atas kanvas, untuk status bar.
    pub cursor: Option<Point>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            tool: Tool::default(),
            camera: None,
            fit_request: None,
            grabbed: false,
            grid: true,
            grid_cm: false,
            rulers: true,
            names: true,
            dimensions: false,
            seam_allowance: true,
            notches: true,
            grainline: true,
            construction_lines: true,
            zoom_step: None,
            capture: false,
            solid: Vec::new(),
            cursor: None,
        }
    }
}

pub struct Frame {
    pub response: egui::Response,
    pub camera: Camera,
    pub painter: egui::Painter,
}

impl Frame {
    pub fn screen(&self, p: Point) -> Pos2 {
        self.camera.to_screen(self.response.rect.min, p)
    }
    pub fn world(&self, s: Pos2) -> Point {
        self.camera.to_world(self.response.rect.min, s)
    }
}

impl Canvas {
    pub fn fit(&mut self) {
        self.camera = None;
        self.fit_request = None;
    }

    pub fn zoom_to_selection(&mut self, lo: Point, hi: Point) {
        self.fit_request = Some((lo, hi));
    }

    pub fn zoom_percent(&self) -> Option<f32> {
        self.camera.map(|camera| camera.scale * 100.0)
    }

    /// Gambar komponen. Seretan yang berawal di salah satu titik `handles` tidak menggeser kanvas.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        items: &[(&Piece, Point)],
        selected: Option<usize>,
        handles: &[Point],
    ) -> Frame {
        let (response, painter) = ui.allocate_painter(
            ui.available_size(),
            egui::Sense::click_and_drag().union(egui::Sense::drag()),
        );
        let rect = response.rect;
        let (lo, hi) = extent(items);
        let fit_bounds = self.fit_request.take().unwrap_or((lo, hi));
        let pan_mode = self.tool == Tool::Pan
            || ui.input(|input| input.pointer.middle_down() || input.key_down(egui::Key::Space));
        let mut camera = self
            .camera
            .unwrap_or_else(|| Camera::fit(fit_bounds.0, fit_bounds.1, rect.size(), 40.0));
        if response.drag_started() {
            let press = ui.input(|input| input.pointer.press_origin());
            self.grabbed = pan_mode
                || self.capture
                || press.is_some_and(|at| {
                    let world = camera.to_world(rect.min, at);
                    self.solid.iter().any(|a| geometry::contains(a, world))
                })
                || press.is_some_and(|at| {
                    handles
                        .iter()
                        .any(|&p| camera.to_screen(rect.min, p).distance(at) <= HIT)
                });
        }
        if response.dragged() && (pan_mode || !self.grabbed) {
            camera.offset += response.drag_delta();
        }
        if let Some(at) = response.hover_pos() {
            let (scroll, pinch) = ui.input(|input| (input.raw_scroll_delta.y, input.zoom_delta()));
            camera.zoom_at(rect.min, at, (scroll * 0.002).exp() * pinch);
        }
        if self.tool == Tool::Zoom && response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let out = ui.input(|input| input.modifiers.shift);
                camera.zoom_at(rect.min, at, if out { 0.8 } else { 1.25 });
            }
        }
        if let Some(factor) = self.zoom_step.take() {
            camera.zoom_at(rect.min, rect.center(), factor);
        }
        self.camera = Some(camera);
        self.cursor = response.hover_pos().map(|at| camera.to_world(rect.min, at));
        let colors = theme::palette(ui);
        painter.rect_filled(rect, 0.0, colors.canvas);

        let grid_steps = if self.grid_cm {
            [10.0, 50.0, 100.0, 500.0, 1000.0, 5000.0]
        } else {
            [1.0, 10.0, 50.0, 100.0, 500.0, 1000.0]
        };
        let step = grid_steps
            .into_iter()
            .find(|s| *s as f32 * camera.scale >= 40.0)
            .unwrap_or(1000.0);
        let unit_scale = if self.grid_cm { 10.0 } else { 1.0 };
        let unit_suffix = if self.grid_cm { " cm" } else { " mm" };

        // Jarak garis dipilih agar tidak terlalu rapat.
        let (min, max) = (
            camera.to_world(rect.min, rect.min),
            camera.to_world(rect.min, rect.max),
        );
        let ticks = |a: f64, b: f64| {
            let first = (a / step).ceil() as i64;
            (first..=(b / step).floor() as i64).map(move |i| i as f64 * step)
        };
        if self.grid {
            let line = Stroke::new(1.0_f32, colors.grid);
            for x in ticks(min.x, max.x) {
                let sx = camera.to_screen(rect.min, geometry::pt(x, 0.0)).x;
                painter.vline(sx, rect.y_range(), line);
            }
            for y in ticks(min.y, max.y) {
                let sy = camera.to_screen(rect.min, geometry::pt(0.0, y)).y;
                painter.hline(rect.x_range(), sy, line);
            }
        }
        for (i, (piece, shift)) in items.iter().enumerate() {
            if !piece.visible {
                continue;
            }
            let screen = |p| camera.to_screen(rect.min, shifted(p, *shift));
            draw_piece(
                &painter,
                piece,
                screen,
                colors,
                selected == Some(i),
                true,
                self.seam_allowance,
                self.construction_lines,
                self.grainline,
                self.notches,
            );
            let (lo, hi) = piece.bounds();
            let mut label = Vec::new();
            if self.names {
                let mut name = piece.name.clone();
                if !piece.code.is_empty() {
                    name = format!("{} · {name}", piece.code);
                }
                if piece.quantity > 1 {
                    name = format!("{name} ×{}", piece.quantity);
                }
                label.push(name);
            }
            if self.dimensions {
                let (w, h) = (hi.x - lo.x, hi.y - lo.y);
                label.push(format!("{:.1} × {:.1} cm", w / 10.0, h / 10.0));
            }
            let under = screen(geometry::pt(
                (lo.x + hi.x) / 2.0,
                hi.y + piece.seam_allowance,
            ));
            painter.text(
                under + vec2(0.0, 4.0),
                Align2::CENTER_TOP,
                label.join("  "),
                FontId::proportional(13.0),
                colors.text,
            );
        }
        // Penggaris digambar terakhir agar tidak tertimpa komponen.
        if self.rulers {
            let bar = colors.toolbar;
            let edge = Stroke::new(1.0_f32, colors.border);
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width(), RULER)),
                0.0,
                bar,
            );
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(RULER, rect.height())),
                0.0,
                bar,
            );
            painter.hline(rect.x_range(), rect.top() + RULER, edge);
            painter.vline(rect.left() + RULER, rect.y_range(), edge);
            let label = |at: Pos2, anchor: Align2, value: f64| {
                painter.text(
                    at,
                    anchor,
                    format!("{:.0}", value / unit_scale),
                    FontId::proportional(9.5),
                    colors.muted,
                );
            };
            for x in ticks(min.x, max.x) {
                let sx = camera.to_screen(rect.min, geometry::pt(x, 0.0)).x;
                if sx > rect.left() + RULER {
                    painter.vline(sx, rect.top() + 14.0..=rect.top() + RULER, edge);
                    label(pos2(sx + 2.0, rect.top() + 2.0), Align2::LEFT_TOP, x);
                }
            }
            for y in ticks(min.y, max.y) {
                let sy = camera.to_screen(rect.min, geometry::pt(0.0, y)).y;
                if sy > rect.top() + RULER {
                    painter.hline(rect.left() + 14.0..=rect.left() + RULER, sy, edge);
                    label(pos2(rect.left() + 1.0, sy - 1.0), Align2::LEFT_BOTTOM, y);
                }
            }
            painter.text(
                rect.min + Vec2::splat(RULER / 2.0),
                Align2::CENTER_CENTER,
                unit_suffix.trim(),
                FontId::proportional(9.5),
                colors.muted,
            );
        }
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, colors.border),
            egui::StrokeKind::Inside,
        );
        Frame {
            response,
            camera,
            painter,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::basic_tee_m;

    #[test]
    fn zoom_keeps_cursor_point_and_roundtrips() {
        let origin = pos2(100.0, 50.0);
        let mut c = Camera::fit(
            geometry::pt(0.0, 0.0),
            geometry::pt(1000.0, 500.0),
            vec2(800.0, 600.0),
            0.0,
        );
        let at = pos2(300.0, 200.0);
        let before = c.to_world(origin, at);
        c.zoom_at(origin, at, 3.0);
        assert!(before.distance(c.to_world(origin, at)) < 0.01);
        let p = geometry::pt(123.0, 45.0);
        assert!(p.distance(c.to_world(origin, c.to_screen(origin, p))) < 0.01);
    }

    #[test]
    fn layout_does_not_overlap() {
        let t = basic_tee_m();
        let boxes: Vec<(Point, Point)> = t
            .pieces
            .iter()
            .zip(layout(&t.pieces))
            .map(|(p, s)| (shifted(p.bounds().0, s), shifted(p.bounds().1, s)))
            .collect();
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(a.1.x <= b.0.x || b.1.x <= a.0.x || a.1.y <= b.0.y || b.1.y <= a.0.y);
            }
        }
    }
}
