//! Dialog masuk mode admin dan ganti kata sandi.
use eframe::egui;
use garment_core::AdminLock;

#[derive(Default)]
pub struct Gate {
    password: String,
    again: String,
    error: Option<String>,
    /// Ganti kata sandi, bukan masuk.
    change: bool,
    focused: bool,
}

pub enum Outcome {
    Stay,
    Cancel,
    Enter,
    Changed,
}

impl Gate {
    pub fn change() -> Self {
        Self {
            change: true,
            ..Self::default()
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, lock: &AdminLock) -> Outcome {
        // Belum ada kata sandi: yang pertama masuk membuatnya.
        let create = self.change || !lock.is_set();
        let title = if self.change {
            "Ganti kata sandi admin"
        } else {
            "Masuk mode admin"
        };
        let mut outcome = Outcome::Stay;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(300.0);
                if create {
                    ui.label("Buat kata sandi admin (minimal 6 karakter).");
                } else {
                    ui.label("Kata sandi admin");
                }
                let field = |text| egui::TextEdit::singleline(text).password(true);
                let first = ui.add(field(&mut self.password).hint_text("Kata sandi"));
                if !self.focused {
                    first.request_focus();
                    self.focused = true;
                }
                if create {
                    ui.add(field(&mut self.again).hint_text("Ulangi kata sandi"));
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let label = if self.change { "Simpan" } else { "Masuk" };
                    if ui.button(label).clicked() || enter {
                        outcome = self.submit(lock, create);
                    }
                    if ui.button("Batal").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        outcome = Outcome::Cancel;
                    }
                });
            });
        outcome
    }

    fn submit(&mut self, lock: &AdminLock, create: bool) -> Outcome {
        let result = if !create {
            match lock.verify(&self.password) {
                Ok(true) => Ok(()),
                Ok(false) => Err("Kata sandi salah".to_owned()),
                Err(e) => Err(format!("{e:#}")),
            }
        } else if self.password != self.again {
            Err("Kedua isian tidak sama".to_owned())
        } else {
            lock.set(&self.password).map_err(|e| format!("{e:#}"))
        };
        match result {
            Ok(()) if self.change => Outcome::Changed,
            Ok(()) => Outcome::Enter,
            Err(e) => {
                self.error = Some(e);
                Outcome::Stay
            }
        }
    }
}
