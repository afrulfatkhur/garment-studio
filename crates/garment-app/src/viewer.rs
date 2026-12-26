//! Viewer baca-saja: daftar komponen, kanvas, dan ukuran komponen terpilih.
use crate::canvas::{layout, shifted, Canvas};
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
            .default_width(160.0)
            .show(ctx, |ui| {
                ui.strong(format!("{} {}", template.name, template.size));
                ui.label(format!("Versi {}", template.version));
                ui.separator();
                for (i, piece) in template.pieces.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let mut visible = !self.hidden.contains(&i);
                        if ui.checkbox(&mut visible, "").changed() && !self.hidden.remove(&i) {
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
                ui.separator();
                ui.checkbox(&mut self.canvas.grid, "Grid");
                ui.checkbox(&mut self.canvas.rulers, "Penggaris (cm)");
                ui.checkbox(&mut self.canvas.names, "Nama bagian");
                ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
                if ui.button("Paskan").clicked() {
                    self.canvas.fit();
                }
            });
        egui::SidePanel::right("properties")
            .default_width(200.0)
            .show(ctx, |ui| {
                match self.selected.and_then(|i| template.pieces.get(i)) {
                    Some(piece) => properties(ui, piece),
                    None => {
                        ui.label("Klik komponen untuk melihat ukurannya.");
                    }
                }
            });
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, template: &Template) {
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
    ui.label(format!(
        "{:.1} × {:.1} cm",
        (hi.x - lo.x) / 10.0,
        (hi.y - lo.y) / 10.0
    ));
    ui.label(format!(
        "Luas {:.0} cm²",
        geometry::signed_area(&poly).abs() / 100.0
    ));
    ui.label(format!("Kampuh {:.0} mm", piece.seam_allowance));
    ui.label(&piece.material);
    ui.separator();
    egui::ScrollArea::vertical().show(ui, |ui| {
        for v in &piece.outline {
            let length = piece.edge_length(&v.edge).unwrap_or(0.0);
            ui.label(format!("{}: {:.1} cm", v.edge, length / 10.0));
        }
    });
}
