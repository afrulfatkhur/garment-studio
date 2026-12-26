//! Halaman Template Library.
use crate::canvas;
use eframe::egui;
use garment_pattern::Template;

pub enum Choice {
    Select(Box<Template>),
    Preview(Box<Template>),
}

pub fn show(ui: &mut egui::Ui, templates: &[Template]) -> Option<Choice> {
    let mut choice = None;
    ui.heading("Template Library");
    if templates.is_empty() {
        ui.label("Belum ada template yang diterbitkan.");
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for t in templates {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::WHITE)
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(280.0);
                            canvas::preview(ui, t, egui::vec2(280.0, 220.0));
                            ui.strong(&t.name);
                            ui.label(format!(
                                "Ukuran {} · versi {} · {} komponen",
                                t.size,
                                t.version,
                                t.pieces.len()
                            ));
                            ui.horizontal(|ui| {
                                if ui.button("Select Template").clicked() {
                                    choice = Some(Choice::Select(Box::new(t.clone())));
                                }
                                if ui.button("Lihat pola").clicked() {
                                    choice = Some(Choice::Preview(Box::new(t.clone())));
                                }
                            });
                        });
                    });
            }
        });
    });
    choice
}
