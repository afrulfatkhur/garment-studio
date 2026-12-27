//! Halaman Pattern Library.
use crate::{
    canvas, theme,
    widgets::{self, icon},
};
use eframe::egui::{self, RichText};
use garment_pattern::Template;

pub enum Choice {
    Select(Box<Template>),
    Preview(Box<Template>),
}

#[derive(Default)]
pub struct Filter {
    query: String,
}

pub fn show(ui: &mut egui::Ui, templates: &[Template], filter: &mut Filter) -> Option<Choice> {
    let mut choice = None;
    ui.horizontal(|ui| {
        ui.heading("Pattern Library");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::search(ui, &mut filter.query, "Cari nama, kategori, ukuran", 240.0);
        });
    });
    if templates.is_empty() {
        widgets::empty_state(
            ui,
            icon::SHAPES,
            "Belum ada pola yang diterbitkan",
            "Pola muncul di sini setelah diterbitkan.",
        );
        return None;
    }
    let shown: Vec<&Template> = templates
        .iter()
        .filter(|t| widgets::matches(&filter.query, &[&t.name, &t.category, &t.size]))
        .collect();
    if shown.is_empty() {
        widgets::muted(ui, "Tidak ada pola yang cocok.");
    }
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in shown {
                    ui.allocate_ui_with_layout(
                        egui::vec2(314.0, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            widgets::card(ui, |ui| {
                                ui.set_width(280.0);
                                canvas::preview(ui, t, egui::vec2(280.0, 200.0));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&t.name).family(theme::semibold()).size(16.0),
                                    )
                                    .truncate(),
                                );
                                widgets::muted(
                                    ui,
                                    format!(
                                        "{} · Ukuran {} · v{} · {} komponen",
                                        t.category,
                                        t.size,
                                        t.version,
                                        t.pieces.len()
                                    ),
                                );
                                let color = theme::palette(ui).success;
                                widgets::badge(ui, icon::CHECK, "Terbit", color);
                                ui.horizontal(|ui| {
                                    if widgets::primary(ui, icon::FILE_PLUS, "Pakai", true)
                                        .clicked()
                                    {
                                        choice = Some(Choice::Select(Box::new(t.clone())));
                                    }
                                    if widgets::button(ui, icon::EYE, "Lihat pola").clicked() {
                                        choice = Some(Choice::Preview(Box::new(t.clone())));
                                    }
                                });
                            });
                        },
                    );
                }
            });
        });
    choice
}
