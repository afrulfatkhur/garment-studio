//! Halaman Pattern Library.
use crate::{canvas, icons::Icon, theme, widgets};
use eframe::egui::{self, RichText};
use garment_pattern::{Entry, Status, Template};

pub enum Choice {
    Select(Box<Template>),
    Preview(Box<Template>),
}

#[derive(Default)]
pub struct Filter {
    query: String,
    category: Option<String>,
    status: Option<Status>,
}

pub fn show(ui: &mut egui::Ui, entries: &[Entry], filter: &mut Filter) -> Option<Choice> {
    let mut choice = None;
    ui.horizontal_wrapped(|ui| {
        ui.heading("Pattern Library");
        widgets::search(ui, &mut filter.query, "Cari nama, kategori, ukuran", 240.0);
    });
    if entries.is_empty() {
        widgets::empty_state(
            ui,
            Icon::Library,
            "Belum ada pola yang diterbitkan",
            "Pola muncul di sini setelah diterbitkan.",
        );
        return None;
    }
    let categories: Vec<&str> = entries
        .iter()
        .map(|e| e.template.category.as_str())
        .filter(|category| !category.is_empty())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("library-category")
            .selected_text(filter.category.as_deref().unwrap_or("Semua kategori"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter.category, None, "Semua kategori");
                for category in &categories {
                    ui.selectable_value(
                        &mut filter.category,
                        Some((*category).to_owned()),
                        *category,
                    );
                }
            });
        egui::ComboBox::from_id_salt("library-status")
            .selected_text(match filter.status {
                None => "Semua status",
                Some(Status::Published) => "Terbit",
                Some(Status::Draft) => "Draft",
                Some(Status::Retired) => "Nonaktif",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter.status, None, "Semua status");
                ui.selectable_value(&mut filter.status, Some(Status::Published), "Terbit");
                ui.selectable_value(&mut filter.status, Some(Status::Draft), "Draft");
                ui.selectable_value(&mut filter.status, Some(Status::Retired), "Nonaktif");
            });
    });
    let shown: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            widgets::matches(
                &filter.query,
                &[&e.template.name, &e.template.category, &e.template.size],
            )
        })
        .filter(|e| {
            filter
                .category
                .as_deref()
                .is_none_or(|c| c == e.template.category)
        })
        .filter(|e| filter.status.is_none_or(|status| status == e.status))
        .collect();
    if shown.is_empty() {
        widgets::muted(ui, "Tidak ada pola yang cocok.");
    }
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let columns = (ui.available_width() / 280.0).floor().max(1.0) as usize;
            for row in shown.chunks(columns) {
                ui.columns(columns, |cells| {
                    for (cell, entry) in cells.iter_mut().zip(row) {
                        let t = &entry.template;
                        cell.allocate_ui_with_layout(
                            egui::vec2(cell.available_width(), 304.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                widgets::card(ui, |ui| {
                                    ui.set_min_height(288.0);
                                    canvas::preview(ui, t, egui::vec2(ui.available_width(), 170.0));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&t.name).family(theme::semibold()),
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
                                    let (status_label, status_color) = match entry.status {
                                        Status::Published => ("Terbit", theme::palette(ui).success),
                                        Status::Draft => ("Draft", theme::palette(ui).warning),
                                        Status::Retired => ("Nonaktif", theme::palette(ui).muted),
                                    };
                                    widgets::badge(ui, Icon::Check, status_label, status_color);
                                    ui.with_layout(
                                        egui::Layout::bottom_up(egui::Align::Min),
                                        |ui| {
                                            ui.horizontal(|ui| {
                                                if widgets::primary(ui, Icon::New, "Pakai", true)
                                                    .clicked()
                                                {
                                                    choice =
                                                        Some(Choice::Select(Box::new(t.clone())));
                                                }
                                                if widgets::button(ui, Icon::Eye, "Lihat pola")
                                                    .clicked()
                                                {
                                                    choice =
                                                        Some(Choice::Preview(Box::new(t.clone())));
                                                }
                                            });
                                        },
                                    );
                                });
                            },
                        );
                    }
                });
                ui.add_space(10.0);
            }
        });
    choice
}
