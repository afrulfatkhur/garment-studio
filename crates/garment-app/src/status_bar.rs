//! Status bar ringkas di bawah jendela.
use crate::{theme, toolbar, widgets::muted};
use eframe::egui;

/// `left` digambar dari kiri, `right` dari kanan (urutan terbalik).
pub fn show(
    ctx: &egui::Context,
    right: impl FnOnce(&mut egui::Ui),
    left: impl FnOnce(&mut egui::Ui),
) {
    egui::TopBottomPanel::bottom("status")
        .frame(toolbar::frame(ctx))
        .show(ctx, |ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    right(ui);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                        left(ui);
                    });
                });
            });
        });
}

/// Satu keterangan dengan pemisah.
pub fn field(ui: &mut egui::Ui, text: impl Into<String>) {
    muted(ui, text);
    let color = theme::palette(ui).border;
    ui.colored_label(color, "|");
}
