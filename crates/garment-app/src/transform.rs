//! Panel Skala dan Rotasi, serta penerapannya ke satu atau banyak komponen.
use crate::{icons::Icon, widgets};
use eframe::egui;
use garment_pattern::{geometry, shapes, validate, Point, Template};

pub struct Transform {
    pub sx: f64,
    pub sy: f64,
    pub lock: bool,
    /// Titik acuan pada kotak batas: 0 = awal, 1 = tengah, 2 = akhir.
    pub anchor: (u8, u8),
    /// Pivot bebas hasil seretan (koordinat dunia).
    pub custom: Option<Point>,
    pub angle: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            sx: 100.0,
            sy: 100.0,
            lock: true,
            anchor: (1, 1),
            custom: None,
            angle: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Op {
    Scale(f64, f64),
    Rotate(f64),
    Flip(bool),
    Move(f64, f64),
}

/// Kotak batas seleksi dalam koordinat dunia.
pub fn bounds(t: &Template, selection: &[usize], shifts: &[Point]) -> (Point, Point) {
    let corners: Vec<Point> = selection
        .iter()
        .flat_map(|&i| {
            let (lo, hi) = t.pieces[i].bounds();
            let s = shifts[i];
            [
                geometry::pt(lo.x + s.x, lo.y + s.y),
                geometry::pt(hi.x + s.x, hi.y + s.y),
            ]
        })
        .collect();
    geometry::bounds(&corners)
}

/// Terapkan ke komponen terpilih yang tidak terkunci. Ditolak seluruhnya bila
/// hasilnya menambah galat validasi.
pub fn apply(
    t: &mut Template,
    selection: &[usize],
    shifts: &[Point],
    pivot: Point,
    op: Op,
) -> Result<(), String> {
    let mut next = t.clone();
    let mut changed = false;
    for &i in selection {
        let piece = &mut next.pieces[i];
        if piece.locked {
            continue;
        }
        changed = true;
        let local = geometry::pt(pivot.x - shifts[i].x, pivot.y - shifts[i].y);
        match op {
            Op::Scale(sx, sy) => {
                if !(sx.is_finite() && sy.is_finite() && sx > 0.0 && sy > 0.0) {
                    return Err("Skala harus lebih besar dari 0%".into());
                }
                shapes::scale(piece, local, sx, sy);
            }
            Op::Rotate(degrees) => shapes::rotate(piece, local, degrees),
            Op::Flip(horizontal) => shapes::flip(piece, local, horizontal),
            Op::Move(x, y) => piece.translate(geometry::pt(x, y)),
        }
    }
    if !changed {
        return Err("Komponen terpilih terkunci".into());
    }
    let before = validate(t);
    if let Some(error) = validate(&next).into_iter().find(|e| !before.contains(e)) {
        return Err(format!("Transformasi ditolak — {error}"));
    }
    *t = next;
    Ok(())
}

impl Transform {
    pub fn pivot(&self, lo: Point, hi: Point) -> Point {
        let at = |a: f64, b: f64, k: u8| a + (b - a) * f64::from(k) / 2.0;
        self.custom.unwrap_or(geometry::pt(
            at(lo.x, hi.x, self.anchor.0),
            at(lo.y, hi.y, self.anchor.1),
        ))
    }

    fn anchor_grid(&mut self, ui: &mut egui::Ui) {
        ui.label("Titik acuan");
        egui::Grid::new("anchor")
            .spacing(egui::vec2(2.0, 2.0))
            .show(ui, |ui| {
                for y in 0..3 {
                    for x in 0..3 {
                        let on = self.custom.is_none() && self.anchor == (x, y);
                        if ui.radio(on, "").clicked() {
                            self.anchor = (x, y);
                            self.custom = None;
                        }
                    }
                    ui.end_row();
                }
            });
    }

    /// `width`/`height` ukuran seleksi saat ini (mm).
    pub fn scale_panel(&mut self, ui: &mut egui::Ui, width: f64, height: f64) -> Option<Op> {
        let value = |ui: &mut egui::Ui, label: &str, v: &mut f64, suffix: &str| {
            ui.horizontal(|ui| {
                let l = ui.label(label);
                ui.add(
                    egui::DragValue::new(v)
                        .range(0.1..=100_000.0)
                        .max_decimals(2)
                        .suffix(suffix),
                )
                .labelled_by(l.id)
                .changed()
            })
            .inner
        };
        let (mut w, mut h) = (width * self.sx / 100.0, height * self.sy / 100.0);
        let mut changed = (false, false);
        if value(ui, "Lebar", &mut w, " mm") && width > 0.0 {
            self.sx = w / width * 100.0;
            changed.0 = true;
        }
        if value(ui, "Tinggi", &mut h, " mm") && height > 0.0 {
            self.sy = h / height * 100.0;
            changed.1 = true;
        }
        changed.0 |= value(ui, "Skala X", &mut self.sx, " %");
        changed.1 |= value(ui, "Skala Y", &mut self.sy, " %");
        ui.checkbox(&mut self.lock, "Kunci rasio");
        if self.lock {
            if changed.0 {
                self.sy = self.sx;
            } else if changed.1 {
                self.sx = self.sy;
            }
        }
        self.anchor_grid(ui);
        widgets::muted(ui, "Kampuh tidak ikut diskalakan.");
        let mut op = None;
        ui.horizontal(|ui| {
            if widgets::primary(ui, Icon::Check, "Terapkan skala", true).clicked() {
                op = Some(Op::Scale(self.sx / 100.0, self.sy / 100.0));
            }
            if ui.button("Reset skala").clicked() {
                (self.sx, self.sy) = (100.0, 100.0);
            }
        });
        op
    }

    pub fn rotate_panel(&mut self, ui: &mut egui::Ui) -> Option<Op> {
        let mut op = None;
        ui.horizontal(|ui| {
            let l = ui.label("Sudut");
            ui.add(
                egui::DragValue::new(&mut self.angle)
                    .range(-360.0..=360.0)
                    .suffix("°"),
            )
            .labelled_by(l.id);
            if widgets::primary(ui, Icon::Rotate, "Putar", self.angle != 0.0).clicked() {
                op = Some(Op::Rotate(self.angle));
            }
        });
        ui.horizontal(|ui| {
            for degrees in [90.0, 180.0, 270.0] {
                if ui.button(format!("{degrees}°")).clicked() {
                    op = Some(Op::Rotate(degrees));
                }
            }
        });
        ui.horizontal(|ui| {
            if widgets::button(ui, Icon::MirrorH, "Cermin ↔").clicked() {
                op = Some(Op::Flip(true));
            }
            if widgets::button(ui, Icon::MirrorV, "Cermin ↕").clicked() {
                op = Some(Op::Flip(false));
            }
        });
        self.anchor_grid(ui);
        widgets::muted(
            ui,
            "Seret di kanvas untuk memutar (Shift = 15°). Pivot bisa diseret.",
        );
        op
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::{basic_tee_m, geometry::pt};

    fn shifts(t: &Template) -> Vec<Point> {
        crate::canvas::layout(&t.pieces)
    }

    #[test]
    fn multiple_pieces_scale_about_a_common_pivot() {
        let mut t = basic_tee_m();
        let s = shifts(&t);
        let (lo, hi) = bounds(&t, &[0, 1], &s);
        apply(&mut t, &[0, 1], &s, lo, Op::Scale(0.5, 0.5)).unwrap();
        let (a, b) = bounds(&t, &[0, 1], &s);
        assert!(a.distance(lo) < 0.5);
        assert!(((b.x - a.x) - (hi.x - lo.x) / 2.0).abs() < 0.5);
    }

    #[test]
    fn destructive_scale_and_locked_pieces_are_refused() {
        let mut t = basic_tee_m();
        let s = shifts(&t);
        let original = t.clone();
        assert!(apply(&mut t, &[0], &s, pt(0.0, 0.0), Op::Scale(0.0001, 1.0)).is_err());
        assert!(apply(&mut t, &[0], &s, pt(0.0, 0.0), Op::Scale(0.0, 1.0)).is_err());
        t.pieces[0].locked = true;
        assert!(apply(&mut t, &[0], &s, pt(0.0, 0.0), Op::Rotate(90.0)).is_err());
        t.pieces[0].locked = false;
        assert_eq!(t, original);
    }
}
