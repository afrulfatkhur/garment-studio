//! Daftar project tersimpan: gambar kecil, template, waktu ubah, dan operasi berkas.
use crate::{icons::Icon, theme, widgets};
use eframe::egui::{self, Color32, RichText};
use garment_core::{summary, Summary};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub enum Command {
    Open(PathBuf),
    Rename(PathBuf, String),
    Duplicate(PathBuf),
    Delete(PathBuf),
    Forget(PathBuf),
}

struct Row {
    modified: Option<SystemTime>,
    summary: Option<Summary>,
    texture: Option<egui::TextureHandle>,
}

/// Ukuran tetap tiap gambar kecil, termasuk teks di bawahnya.
pub const TILE: egui::Vec2 = egui::vec2(204.0, 200.0);
const PICTURE: f32 = 144.0;

/// Ringkasan dibaca ulang hanya bila file berubah.
#[derive(Default)]
pub struct Rows(HashMap<PathBuf, Row>);

impl Rows {
    fn row(&mut self, ctx: &egui::Context, path: &Path) -> &Row {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let stale = self.0.get(path).is_none_or(|r| r.modified != modified);
        if stale {
            let summary = summary(path).ok();
            let texture = summary.as_ref().and_then(|s| {
                let image = image::load_from_memory(&s.preview).ok()?.to_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                Some(ctx.load_texture(path.to_string_lossy(), pixels, Default::default()))
            });
            self.0.insert(
                path.to_path_buf(),
                Row {
                    modified,
                    summary,
                    texture,
                },
            );
        }
        &self.0[path]
    }

    /// Satu gambar kecil di Welcome Screen. Klik membuka, klik kanan untuk operasi lain.
    pub fn tile(&mut self, ui: &mut egui::Ui, path: &Path, fallback: &str) -> Option<Command> {
        let mut command = None;
        let exists = path.exists();
        let row = self.row(ui.ctx(), path);
        let readable = row.summary.is_some();
        let name = row
            .summary
            .as_ref()
            .map_or(fallback, |s| s.name.as_str())
            .to_owned();
        let age = row.summary.as_ref().and_then(|s| {
            let at = UNIX_EPOCH + Duration::from_secs(s.updated_at);
            (s.updated_at > 0).then(|| ago(at.elapsed().unwrap_or_default()))
        });
        let texture = row.texture.clone();
        let p = theme::palette(ui);
        let (rect, response) = ui.allocate_exact_size(TILE, egui::Sense::click());
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let picture = egui::Rect::from_min_size(rect.min, egui::vec2(TILE.x, PICTURE));
        ui.painter()
            .rect_filled(picture, 2, Color32::from_rgb(224, 225, 228));
        if let Some(texture) = &texture {
            let full = texture.size_vec2();
            let scale = (picture.width() / full.x).min(picture.height() / full.y);
            let inner = egui::Rect::from_center_size(picture.center(), full * scale);
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), inner, uv, Color32::WHITE);
        } else {
            let at = egui::Rect::from_center_size(picture.center(), egui::vec2(40.0, 40.0));
            let gray = Color32::from_rgb(120, 122, 128);
            crate::icons::paint(ui.painter(), at, Icon::Library, gray);
        }
        if response.hovered() || response.has_focus() {
            let ring = egui::Stroke::new(2.0_f32, p.accent);
            ui.painter()
                .rect_stroke(picture, 2, ring, egui::StrokeKind::Outside);
        }
        let location = path
            .parent()
            .map_or_else(String::new, |f| f.display().to_string());
        let (status, color) = if !exists {
            ("File tidak ditemukan".to_owned(), p.warning)
        } else if !readable {
            ("File rusak".to_owned(), p.error)
        } else {
            (
                age.map_or_else(String::new, |a| format!("Diubah {a}")),
                p.muted,
            )
        };
        let text = egui::Rect::from_min_max(picture.left_bottom() + egui::vec2(0.0, 4.0), rect.max);
        let column = egui::Layout::top_down(egui::Align::Min);
        let mut below = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(column));
        below.spacing_mut().item_spacing.y = 0.0;
        let title = RichText::new(&name).family(theme::semibold());
        below.add(egui::Label::new(title).truncate().selectable(false));
        let small = |text: &str, color| RichText::new(text).small().color(color);
        below.add(
            egui::Label::new(small(&location, p.muted))
                .truncate()
                .selectable(false),
        );
        below.add(egui::Label::new(small(&status, color)).selectable(false));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
        let response = response.on_hover_text(format!(
            "{}\nKlik untuk membuka · klik kanan untuk opsi lain",
            path.display()
        ));
        if response.clicked() && exists {
            command = Some(Command::Open(path.to_path_buf()));
        }
        response.context_menu(|ui| {
            let mut entry = |ui: &mut egui::Ui, on: bool, label: &str, value: Command| {
                if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                    command = Some(value);
                    ui.close_menu();
                }
            };
            let own = || path.to_path_buf();
            entry(ui, exists, "Buka", Command::Open(own()));
            entry(
                ui,
                exists && readable,
                "Ganti nama",
                Command::Rename(own(), name.clone()),
            );
            entry(
                ui,
                exists && readable,
                "Duplikat",
                Command::Duplicate(own()),
            );
            entry(ui, exists, "Hapus", Command::Delete(own()));
            entry(ui, true, "Keluarkan dari daftar", Command::Forget(own()));
        });
        command
    }

    /// Satu baris project. `fallback` dipakai bila file tidak terbaca.
    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path, fallback: &str) -> Option<Command> {
        let mut command = None;
        let exists = path.exists();
        let row = self.row(ui.ctx(), path);
        let name = row
            .summary
            .as_ref()
            .map_or(fallback, |s| s.name.as_str())
            .to_owned();
        let template = row.summary.as_ref().map(|s| match &s.template {
            Some((name, version)) => format!("{name} · versi {version}"),
            None => "Project pola".into(),
        });
        let age = row.summary.as_ref().and_then(|s| {
            let at = UNIX_EPOCH + Duration::from_secs(s.updated_at);
            (s.updated_at > 0).then(|| at.elapsed().unwrap_or_default())
        });
        let texture = row.texture.clone();
        let readable = row.summary.is_some();
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                let size = egui::vec2(96.0, 64.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2, Color32::from_rgb(224, 225, 228));
                if let Some(texture) = &texture {
                    let full = texture.size_vec2();
                    let scale = (size.x / full.x).min(size.y / full.y);
                    let inner = egui::Rect::from_center_size(rect.center(), full * scale);
                    ui.painter().image(
                        texture.id(),
                        inner,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&name).family(theme::semibold())).truncate(),
                    );
                    if let Some(template) = &template {
                        widgets::muted(ui, template.clone());
                    }
                    let mut detail = path.display().to_string();
                    if let Some(age) = age {
                        detail = format!("Diubah {} · {detail}", ago(age));
                    }
                    let color = theme::palette(ui).muted;
                    ui.add(
                        egui::Label::new(RichText::new(&detail).small().color(color)).truncate(),
                    )
                    .on_hover_text(&detail);
                    ui.horizontal(|ui| {
                        if !exists {
                            let color = theme::palette(ui).warning;
                            widgets::badge(ui, Icon::Warning, "File tidak ditemukan", color);
                            if ui.button("Keluarkan dari daftar").clicked() {
                                command = Some(Command::Forget(path.to_path_buf()));
                            }
                            return;
                        }
                        if !readable {
                            let color = theme::palette(ui).error;
                            widgets::badge(ui, Icon::Alert, "File rusak", color);
                        }
                        if widgets::button(ui, Icon::Open, "Buka").clicked() {
                            command = Some(Command::Open(path.to_path_buf()));
                        }
                        if ui
                            .add_enabled(readable, egui::Button::new("Ganti nama"))
                            .clicked()
                        {
                            command = Some(Command::Rename(path.to_path_buf(), name.clone()));
                        }
                        if ui
                            .add_enabled(readable, egui::Button::new("Duplikat"))
                            .clicked()
                        {
                            command = Some(Command::Duplicate(path.to_path_buf()));
                        }
                        if widgets::danger(ui, Icon::Trash, "Hapus").clicked() {
                            command = Some(Command::Delete(path.to_path_buf()));
                        }
                    });
                });
            });
        });
        command
    }
}

/// Project di folder bawaan ditambah yang baru dibuka dari tempat lain, terbaru dulu.
pub fn all(folder: &Path, recent: &[(PathBuf, String)]) -> Vec<(PathBuf, String)> {
    let stem = |p: &Path| {
        p.file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
    };
    let mut list: Vec<(PathBuf, String)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("gstudio"))
        })
        .map(|p| {
            let name = stem(&p);
            (p, name)
        })
        .collect();
    for (path, name) in recent {
        if !list.iter().any(|(p, _)| p == path) {
            list.push((path.clone(), name.clone()));
        }
    }
    list.sort_by_key(|(p, _)| {
        std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok())
    });
    list
}

pub fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..=59 => "baru saja".into(),
        s @ 60..=3599 => format!("{} menit lalu", s / 60),
        s @ 3600..=86_399 => format!("{} jam lalu", s / 3600),
        s => format!("{} hari lalu", s / 86_400),
    }
}
