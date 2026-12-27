//! Keadaan alat gambar: menerima masukan kanvas dan menghasilkan bentuk dalam mm (dunia).
use crate::{
    canvas::{Frame, HIT},
    theme,
    toolbar::Tool,
};
use eframe::egui::{self, Shape, Stroke};
use garment_pattern::{geometry::pt, shapes, Point, Vertex};

pub enum Drawn {
    /// Outline tertutup: menjadi komponen baru.
    Closed(Vec<Vertex>, &'static str),
    /// Jalur terbuka: menjadi garis dalam komponen terpilih.
    Open(Vec<Point>),
}

pub struct Draw {
    tool: Tool,
    start: Option<Point>,
    points: Vec<Point>,
    anchors: Vec<shapes::Anchor>,
    pub radius: f64,
}

impl Default for Draw {
    fn default() -> Self {
        Self {
            tool: Tool::default(),
            start: None,
            points: Vec::new(),
            anchors: Vec::new(),
            radius: 20.0,
        }
    }
}

impl Draw {
    /// Batalkan bentuk yang sedang dibuat. `true` bila memang ada.
    pub fn cancel(&mut self) -> bool {
        let busy = self.start.is_some() || !self.points.is_empty() || !self.anchors.is_empty();
        self.start = None;
        self.points.clear();
        self.anchors.clear();
        busy
    }

    fn finish_path(&mut self, tool: Tool) -> Option<Drawn> {
        let mut points = std::mem::take(&mut self.points);
        points.dedup_by(|a, b| a.distance(*b) < 1.0);
        let anchors = std::mem::take(&mut self.anchors);
        match tool {
            Tool::Polygon if points.len() >= 3 => {
                Some(Drawn::Closed(shapes::polygon(&points), "Poligon"))
            }
            Tool::Polyline if points.len() >= 2 => Some(Drawn::Open(points)),
            Tool::Pen if anchors.len() >= 3 => Some(Drawn::Closed(shapes::pen(&anchors), "Pena")),
            _ => None,
        }
    }

    pub fn update(&mut self, ui: &egui::Ui, frame: &Frame, tool: Tool) -> Option<Drawn> {
        if tool != self.tool {
            self.cancel();
            self.tool = tool;
        }
        if !tool.draws() {
            return None;
        }
        let (shift, ctrl, enter, pressed, down) = ui.input(|i| {
            (
                i.modifiers.shift,
                i.modifiers.command,
                i.key_pressed(egui::Key::Enter),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
            )
        });
        let response = &frame.response;
        let typing = ui.ctx().wants_keyboard_input();
        let at = response.interact_pointer_pos().or(response.hover_pos());
        let pointer = at.map(|p| frame.world(p));
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .map(|p| frame.world(p));
        let mut done = None;
        match tool {
            Tool::Rect | Tool::Rounded | Tool::Ellipse | Tool::Circle | Tool::Line => {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.start = origin;
                }
                if let (Some(start), Some(end)) = (self.start, pointer) {
                    let result = self.drag_shape(tool, start, end, shift, ctrl);
                    if response.drag_stopped() {
                        self.start = None;
                        // Seretan terlalu kecil dianggap tidak sengaja.
                        if start.distance(end) >= 2.0 {
                            done = Some(result);
                        }
                    }
                }
            }
            Tool::Pencil => {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.points = origin.into_iter().collect();
                }
                if let Some(p) = pointer.filter(|_| response.dragged() && !self.points.is_empty()) {
                    self.points.push(p);
                }
                if response.drag_stopped() {
                    let raw = std::mem::take(&mut self.points);
                    let close = f64::from(HIT / frame.camera.scale);
                    let closed = raw.len() > 4 && raw[0].distance(raw[raw.len() - 1]) <= close;
                    let mut points = shapes::simplify(&raw, f64::from(2.0 / frame.camera.scale));
                    points.dedup_by(|a, b| a.distance(*b) < 1.0);
                    if closed && points.len() >= 4 {
                        points.pop();
                        done = Some(Drawn::Closed(shapes::polygon(&points), "Pensil"));
                    } else if points.len() >= 2 {
                        done = Some(Drawn::Open(points));
                    }
                }
            }
            Tool::Polygon | Tool::Polyline => {
                if response.clicked() {
                    if let Some(mut p) = pointer {
                        if let Some(&last) = self.points.last() {
                            if shift {
                                p = shapes::snap_angle(last, p, 45.0);
                            }
                        }
                        self.points.push(p);
                    }
                }
                if response.double_clicked() || (enter && !typing) {
                    done = self.finish_path(tool);
                }
            }
            Tool::Pen => {
                if let Some(p) = pointer {
                    if pressed && response.hovered() {
                        let first = self.anchors.first().map(|a| frame.screen(a.point));
                        if self.anchors.len() >= 3
                            && first.zip(at).is_some_and(|(a, b)| a.distance(b) <= HIT)
                        {
                            done = self.finish_path(tool);
                        } else {
                            self.anchors.push(shapes::Anchor {
                                point: p,
                                handle: p,
                            });
                        }
                    } else if down && response.dragged() {
                        if let Some(anchor) = self.anchors.last_mut() {
                            anchor.handle = p;
                        }
                    }
                }
                if done.is_none() && enter && !typing {
                    done = self.finish_path(tool);
                }
            }
            _ => {}
        }
        self.paint(ui, frame, tool, pointer, shift, ctrl);
        done
    }

    fn drag_shape(&self, tool: Tool, start: Point, end: Point, shift: bool, ctrl: bool) -> Drawn {
        if tool == Tool::Line {
            let end = if shift {
                shapes::snap_angle(start, end, 45.0)
            } else {
                end
            };
            let start = if ctrl {
                pt(2.0 * start.x - end.x, 2.0 * start.y - end.y)
            } else {
                start
            };
            return Drawn::Open(vec![start, end]);
        }
        let (lo, hi) = shapes::drag_box(start, end, shift || tool == Tool::Circle, ctrl);
        match tool {
            Tool::Rounded => Drawn::Closed(
                shapes::rounded_rectangle(lo, hi, self.radius),
                "Kotak bulat",
            ),
            Tool::Ellipse => Drawn::Closed(shapes::ellipse(lo, hi), "Elips"),
            Tool::Circle => Drawn::Closed(shapes::ellipse(lo, hi), "Lingkaran"),
            _ => Drawn::Closed(shapes::rectangle(lo, hi), "Persegi"),
        }
    }

    fn paint(
        &self,
        ui: &egui::Ui,
        frame: &Frame,
        tool: Tool,
        pointer: Option<Point>,
        shift: bool,
        ctrl: bool,
    ) {
        let p = theme::palette(ui);
        let stroke = Stroke::new(1.5_f32, p.accent);
        let line = |points: &[Point], closed: bool| {
            let points = points.iter().map(|&q| frame.screen(q)).collect();
            frame.painter.add(if closed {
                Shape::closed_line(points, stroke)
            } else {
                Shape::line(points, stroke)
            });
        };
        let outline = |vertices: Vec<Vertex>| {
            let mut piece = garment_pattern::Piece::rectangle(String::new(), "", 1.0, 1.0);
            piece.outline = vertices;
            line(&piece.polygon(), true);
        };
        if let (Some(start), Some(end)) = (self.start, pointer) {
            match self.drag_shape(tool, start, end, shift, ctrl) {
                Drawn::Closed(vertices, _) => outline(vertices),
                Drawn::Open(points) => line(&points, false),
            }
        }
        if !self.points.is_empty() {
            let mut preview = self.points.clone();
            if tool != Tool::Pencil {
                preview.extend(pointer);
            }
            line(&preview, false);
        }
        if self.anchors.len() > 1 {
            let mut vertices = shapes::pen(&self.anchors);
            // Sisi penutup belum ada sampai jalur ditutup.
            vertices.pop();
            for (i, v) in vertices.iter().enumerate() {
                let end = self.anchors[i + 1].point;
                match v.curve {
                    Some([a, b]) => {
                        let steps: Vec<Point> = (0..=24)
                            .map(|k| {
                                let t = f64::from(k) / 24.0;
                                garment_pattern::geometry::cubic([v.point, a, b, end], t)
                            })
                            .collect();
                        line(&steps, false);
                    }
                    None => line(&[v.point, end], false),
                }
            }
        }
        for a in &self.anchors {
            line(&[a.point, a.handle], false);
            frame
                .painter
                .circle_filled(frame.screen(a.point), 4.0, p.accent);
        }
    }
}
