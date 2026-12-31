//! Layar admin "Library Kain": impor peta kain sekali, lalu dipakai di project mana pun.
use crate::{icons::Icon, studio::Studio, theme, widgets};
use eframe::egui::{self, Color32, RichText};
use garment_core::{
    fabrics::{Fabric, NewFabric},
    studio::{MAP_SCALE, MAX_NORMAL_STRENGTH},
};
use rfd::FileDialog;
use std::{collections::HashMap, path::PathBuf};

const THUMBNAIL: u32 = 128;

pub struct FabricScreen {
    name: String,
    normal: Option<PathBuf>,
    roughness: Option<PathBuf>,
    scale: f32,
    strength: f32,
    gloss: f32,
    make_default: bool,
    /// Kain yang sedang diubah.
    editing: Option<Fabric>,
    thumbnails: HashMap<PathBuf, Option<egui::TextureHandle>>,
    message: Option<Result<String, String>>,
}

impl Default for FabricScreen {
    fn default() -> Self {
        Self {
            name: String::new(),
            normal: None,
            roughness: None,
            scale: 0.1,
            strength: 1.0,
            gloss: 0.5,
            make_default: false,
            editing: None,
            thumbnails: HashMap::new(),
            message: None,
        }
    }
}

fn pick(ui: &mut egui::Ui, label: &str, value: &mut Option<PathBuf>) {
    ui.label(label);
    ui.horizontal(|ui| {
        if ui.button("Pilih…").clicked() {
            if let Some(path) = FileDialog::new()
                .add_filter("Gambar", &["png", "jpg", "jpeg"])
                .pick_file()
            {
                *value = Some(path);
            }
        }
        if value.is_some() && ui.button("Lepas").clicked() {
            *value = None;
        }
        let name = value
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| "tidak ada".into(), |n| n.to_string_lossy().into_owned());
        ui.add(egui::Label::new(name).truncate());
    });
}

fn sliders(ui: &mut egui::Ui, scale: &mut f32, strength: &mut f32, gloss: &mut f32) {
    let percent = |ui: &mut egui::Ui, value: &mut f32, lo: f32, hi: f32, label: &str| {
        let mut shown = *value * 100.0;
        let slider = egui::Slider::new(&mut shown, lo * 100.0..=hi * 100.0)
            .logarithmic(lo > 0.0)
            .max_decimals(1)
            .suffix("%")
            .text(label);
        if ui.add(slider).changed() {
            *value = (shown / 100.0).clamp(lo, hi);
        }
    };
    percent(
        ui,
        scale,
        *MAP_SCALE.start(),
        *MAP_SCALE.end(),
        "Ukuran motif",
    );
    percent(ui, strength, 0.0, MAX_NORMAL_STRENGTH, "Ketebalan");
    percent(ui, gloss, 0.0, 1.0, "Kilap kain");
}

impl FabricScreen {
    fn thumbnail(&mut self, ctx: &egui::Context, path: PathBuf) -> Option<egui::TextureHandle> {
        self.thumbnails
            .entry(path)
            .or_insert_with_key(|path| {
                let image = image::open(path).ok()?;
                let small = image.thumbnail(THUMBNAIL, THUMBNAIL).to_rgba8();
                let size = [small.width() as usize, small.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
                Some(ctx.load_texture(path.to_string_lossy(), pixels, Default::default()))
            })
            .clone()
    }

    fn add(&mut self, studio: &mut Studio) {
        let new = NewFabric {
            name: self.name.clone(),
            normal: self.normal.clone(),
            roughness: self.roughness.clone(),
            scale: self.scale,
            strength: self.strength,
            gloss: self.gloss,
        };
        // Gambar rusak ditolak di sini, bukan saat pengguna memilih kainnya.
        for path in new.normal.iter().chain(&new.roughness) {
            if let Err(e) = image::image_dimensions(path) {
                self.message = Some(Err(format!("{}: {e}", path.display())));
                return;
            }
        }
        let result = studio.fabrics().add(new).and_then(|fabric| {
            if self.make_default {
                studio.fabrics().set_default(Some(&fabric.id))?;
            }
            Ok(fabric)
        });
        match result {
            Ok(fabric) => {
                *self = Self {
                    thumbnails: std::mem::take(&mut self.thumbnails),
                    message: Some(Ok(format!("Kain “{}” ditambahkan", fabric.name))),
                    ..Self::default()
                };
                studio.reload_fabrics();
            }
            Err(e) => self.message = Some(Err(format!("{e:#}"))),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, studio: &mut Studio) {
        egui::SidePanel::right("fabric_form")
            .default_width(300.0)
            .width_range(280.0..=380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.form(ui, studio));
            });
        let p = theme::of(ctx.style().visuals.dark_mode);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(16))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.list(ui, studio));
            });
    }

    fn form(&mut self, ui: &mut egui::Ui, studio: &mut Studio) {
        widgets::section(ui, "Impor kain baru", true, |ui| {
            let label = ui.label("Nama kain");
            let field = egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY);
            ui.add(field).labelled_by(label.id);
            pick(ui, "Peta normal / tekstur rajutan", &mut self.normal);
            widgets::muted(ui, "Gambar abu-abu diubah otomatis menjadi tonjolan.");
            pick(ui, "Peta roughness (opsional)", &mut self.roughness);
            sliders(ui, &mut self.scale, &mut self.strength, &mut self.gloss);
            ui.checkbox(&mut self.make_default, "Jadikan bawaan project baru");
            let ready =
                !self.name.trim().is_empty() && (self.normal.is_some() || self.roughness.is_some());
            if widgets::primary(ui, Icon::Plus, "Tambahkan ke library", ready).clicked() {
                self.add(studio);
            }
        });
        if let Some(fabric) = &mut self.editing {
            let mut done = false;
            let mut save = false;
            widgets::section(ui, "Ubah kain", true, |ui| {
                ui.add(egui::TextEdit::singleline(&mut fabric.name).desired_width(f32::INFINITY));
                sliders(
                    ui,
                    &mut fabric.scale,
                    &mut fabric.strength,
                    &mut fabric.gloss,
                );
                widgets::muted(
                    ui,
                    "Berlaku untuk pilihan baru; project lama tidak berubah.",
                );
                ui.horizontal(|ui| {
                    save = ui.button("Simpan").clicked();
                    done = ui.button("Batal").clicked();
                });
            });
            if save {
                match studio.fabrics().update(fabric) {
                    Ok(()) => {
                        done = true;
                        studio.reload_fabrics();
                    }
                    Err(e) => self.message = Some(Err(format!("{e:#}"))),
                }
            }
            if done {
                self.editing = None;
            }
        }
        match &self.message {
            Some(Ok(text)) => {
                let color = theme::palette(ui).success;
                widgets::note(ui, Icon::Check, text, color);
            }
            Some(Err(text)) => {
                let color = theme::palette(ui).error;
                widgets::note(ui, Icon::Alert, text, color);
            }
            None => {}
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, studio: &mut Studio) {
        ui.heading("Library Kain");
        widgets::muted(ui, "Pengguna memilih kain ini per panel di panel “Kain”.");
        ui.add_space(8.0);
        let all = match studio.fabrics().all() {
            Ok(all) => all,
            Err(e) => {
                ui.label(format!("{e:#}"));
                return;
            }
        };
        if all.is_empty() {
            widgets::empty_state(
                ui,
                Icon::Library,
                "Belum ada kain",
                "Impor kain pertama dari panel kanan.",
            );
        }
        let default = studio.fabrics().default_id();
        for fabric in all {
            let (normal, roughness) = studio.fabrics().files(&fabric);
            let preview = normal.or(roughness.clone());
            let texture = preview.and_then(|p| self.thumbnail(ui.ctx(), p));
            let is_default = default.as_deref() == Some(fabric.id.as_str()) && !fabric.archived;
            let mut change = None;
            let mut duplicate = false;
            let mut edit = false;
            let builder = egui::UiBuilder::new()
                .id_salt(&fabric.id)
                .sense(egui::Sense::click());
            let card = ui.scope_builder(builder, |ui| {
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width().min(620.0));
                    ui.horizontal(|ui| {
                        let size = egui::vec2(72.0, 72.0);
                        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2, Color32::from_gray(128));
                        if let Some(texture) = &texture {
                            let uv =
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                            ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&fabric.name).family(theme::semibold()));
                            let mut facts = vec![format!("motif {:.0}%", fabric.scale * 100.0)];
                            if roughness.is_some() {
                                facts.push("ada peta roughness".into());
                            }
                            if is_default {
                                facts.push("bawaan project baru".into());
                            }
                            if fabric.archived {
                                facts.push("diarsipkan".into());
                            }
                            widgets::muted(ui, facts.join(" · "));
                            ui.horizontal(|ui| {
                                if ui.button("Ubah").clicked() {
                                    self.editing = Some(fabric.clone());
                                }
                                if !fabric.archived {
                                    let label = if is_default {
                                        "Lepas dari bawaan"
                                    } else {
                                        "Jadikan bawaan"
                                    };
                                    if ui.button(label).clicked() {
                                        let id = (!is_default).then_some(fabric.id.as_str());
                                        change = Some(studio.fabrics().set_default(id));
                                    }
                                }
                                let label = if fabric.archived {
                                    "Aktifkan lagi"
                                } else {
                                    "Arsipkan"
                                };
                                if ui
                                    .button(label)
                                    .on_hover_text("Project yang sudah memakainya tetap terbuka")
                                    .clicked()
                                {
                                    let archive = !fabric.archived;
                                    change =
                                        Some(studio.fabrics().set_archived(&fabric.id, archive));
                                }
                            });
                        });
                    });
                })
            });
            card.response.context_menu(|ui| {
                edit = widgets::menu_item(ui, true, "Ubah…", "");
                duplicate = widgets::menu_item(ui, true, "Duplikat", "");
                let label = if is_default {
                    "Lepas dari bawaan"
                } else {
                    "Jadikan bawaan"
                };
                if widgets::menu_item(ui, !fabric.archived, label, "") {
                    let id = (!is_default).then_some(fabric.id.as_str());
                    change = Some(studio.fabrics().set_default(id));
                }
                let label = if fabric.archived {
                    "Aktifkan lagi"
                } else {
                    "Arsipkan"
                };
                if widgets::menu_item(ui, true, label, "") {
                    change = Some(studio.fabrics().set_archived(&fabric.id, !fabric.archived));
                }
            });
            if edit {
                self.editing = Some(fabric.clone());
            }
            if duplicate {
                let (normal, roughness) = studio.fabrics().files(&fabric);
                let copy = NewFabric {
                    name: format!("{} (salinan)", fabric.name),
                    normal,
                    roughness,
                    scale: fabric.scale,
                    strength: fabric.strength,
                    gloss: fabric.gloss,
                };
                change = Some(studio.fabrics().add(copy).map(|_| ()));
            }
            match change {
                Some(Ok(())) => studio.reload_fabrics(),
                Some(Err(e)) => self.message = Some(Err(format!("{e:#}"))),
                None => {}
            }
        }
    }
}
