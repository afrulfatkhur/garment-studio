//! Viewer baca-saja: daftar komponen, kanvas, dan ukuran komponen terpilih.
use crate::{
    canvas::{layout, shifted, Canvas},
    widgets::{self, icon},
};
use eframe::egui;
use garment_pattern::{geometry, Piece, Template};

#[derive(Default)]
pub struct Viewer {
    canvas: Canvas,
    selected: Option<usize>,
    /// Komponen yang disembunyikan (indeks).
    hidden: std::collections::HashSet<usize>,
}

impl Viewer {
    pub fn panels(&mut self, ctx: &egui::Context, template: &Template) {
        egui::SidePanel::left("pieces")
            .default_width(200.0)
            .width_range(180.0..=280.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    widgets::title(ui, &format!("{} {}", template.name, template.size));
                    widgets::muted(ui, format!("Versi {}", template.version));
                    ui.separator();
                    for (i, piece) in template.pieces.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let visible = !self.hidden.contains(&i);
                            let (glyph, tip) = if visible {
                                (icon::EYE, "Sembunyikan komponen")
                            } else {
                                (icon::EYE_OFF, "Tampilkan komponen")
                            };
                            if widgets::icon_button(ui, glyph, tip, true, false).clicked()
                                && !self.hidden.remove(&i)
                            {
                                self.hidden.insert(i);
                            }
                            if ui
                                .selectable_label(self.selected == Some(i), &piece.name)
                                .clicked()
                            {
                                self.selected = Some(i);
                            }
                        });
                    }
                });
            });
        egui::SidePanel::right("properties")
            .default_width(240.0)
            .width_range(200.0..=320.0)
            .show(ctx, |ui| {
                widgets::title(ui, "Properti");
                match self.selected.and_then(|i| template.pieces.get(i)) {
                    Some(piece) => properties(ui, piece),
                    None => widgets::muted(ui, "Klik komponen untuk melihat ukurannya."),
                }
            });
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        if let Some(zoom) = self.canvas.zoom_percent() {
            widgets::muted(ui, format!("Zoom {zoom:.0}%"));
            ui.separator();
        }
        let unit = if self.canvas.grid_cm { "cm" } else { "mm" };
        let grid = if self.canvas.grid { "aktif" } else { "mati" };
        widgets::muted(ui, format!("Satuan {unit} · Grid {grid}"));
        if let Some(p) = self.canvas.cursor {
            ui.separator();
            widgets::muted(ui, format!("X {:.1}  Y {:.1} mm", p.x, p.y));
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if widgets::icon_button(ui, icon::ZOOM_OUT, "Perkecil", true, false).clicked() {
                self.canvas.zoom_step = Some(0.8);
            }
            if widgets::icon_button(ui, icon::ZOOM_IN, "Perbesar", true, false).clicked() {
                self.canvas.zoom_step = Some(1.25);
            }
            if widgets::icon_button(ui, icon::FIT, "Paskan semua", true, false).clicked() {
                self.canvas.fit();
            }
            ui.separator();
            ui.checkbox(&mut self.canvas.grid, "Grid");
            ui.checkbox(&mut self.canvas.grid_cm, "cm");
            ui.checkbox(&mut self.canvas.rulers, "Penggaris");
            ui.checkbox(&mut self.canvas.names, "Nama bagian");
            ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
        });
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, template: &Template) {
        self.controls(ui);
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
        if frame.response.clicked() {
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

fn properties(ui: &mut egui::Ui, piece: &Piece) {
    let poly = piece.polygon();
    let (lo, hi) = piece.bounds();
    ui.strong(&piece.name);
    egui::ScrollArea::vertical().show(ui, |ui| {
        widgets::section(ui, "Dimensi", true, |ui| {
            ui.label(format!(
                "{:.1} × {:.1} cm",
                (hi.x - lo.x) / 10.0,
                (hi.y - lo.y) / 10.0
            ));
            ui.label(format!(
                "Luas {:.0} cm²",
                geometry::signed_area(&poly).abs() / 100.0
            ));
        });
        widgets::section(ui, "Umum", true, |ui| {
            ui.label(format!("Kampuh {:.0} mm", piece.seam_allowance));
            ui.label(format!("Bahan: {}", piece.material));
        });
        widgets::section(ui, "Panjang sisi", false, |ui| {
            for v in &piece.outline {
                let length = piece.edge_length(&v.edge).unwrap_or(0.0);
                ui.label(format!("{}: {:.1} cm", v.edge, length / 10.0));
            }
        });
    });
}
