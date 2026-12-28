//! Dialog membuka atau membuat pola dari dalam Pattern Designer.
use super::{status_label, Admin, Command};
use crate::{icons::Icon, widgets};
use eframe::egui;
use garment_pattern::Library;

impl Admin {
    pub(super) fn open_dialog(
        &mut self,
        ctx: &egui::Context,
        library: &Library,
    ) -> anyhow::Result<Option<Command>> {
        if !self.choosing {
            return Ok(None);
        }
        let entries = library.all()?;
        let mut command = None;
        let response = egui::Modal::new(egui::Id::new("open_pattern")).show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::title(ui, "Buka pola");
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for entry in &entries {
                        let t = &entry.template;
                        let (_, status) = status_label(entry.status);
                        let label = format!("{} {} · v{} · {status}", t.name, t.size, t.version);
                        if ui.selectable_label(false, label).clicked() {
                            command = Some(Command::Open(Box::new(entry.clone())));
                        }
                    }
                });
            ui.separator();
            ui.label("Pola baru");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .hint_text("Nama")
                        .desired_width(220.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_size)
                        .hint_text("Ukuran")
                        .desired_width(70.0),
                );
                let ready = !self.new_name.trim().is_empty() && !self.new_size.trim().is_empty();
                if ui
                    .add_enabled_ui(ready, |ui| widgets::button(ui, Icon::Plus, "Buat"))
                    .inner
                    .on_disabled_hover_text("Isi nama dan ukuran")
                    .clicked()
                {
                    command = Some(Command::Create);
                }
            });
            ui.button("Batal").clicked()
        });
        if command.is_some() || response.inner || response.should_close() {
            self.choosing = false;
        }
        Ok(command)
    }
}
