//! Bagian tata letak bergaya aplikasi desain vektor: toolbar standar, tab dokumen, dan palet warna.
use crate::{icons::Icon, theme, toolbar, widgets};
use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind};

/// Palet: abu-abu, lalu warna dasar yang lazim pada jersey.
pub const COLORS: [[u8; 3]; 32] = [
    [0, 0, 0],
    [38, 38, 38],
    [77, 77, 77],
    [128, 128, 128],
    [179, 179, 179],
    [235, 235, 235],
    [255, 255, 255],
    [0, 24, 68],
    [20, 40, 140],
    [0, 82, 204],
    [56, 130, 196],
    [110, 200, 255],
    [0, 170, 170],
    [0, 92, 62],
    [0, 150, 70],
    [120, 200, 40],
    [215, 240, 0],
    [255, 236, 0],
    [255, 190, 0],
    [255, 130, 0],
    [235, 80, 30],
    [215, 25, 40],
    [160, 10, 35],
    [100, 0, 30],
    [255, 90, 160],
    [200, 30, 140],
    [130, 40, 160],
    [80, 40, 140],
    [120, 75, 40],
    [190, 150, 90],
    [200, 165, 60],
    [240, 225, 200],
];

#[derive(Clone, Copy)]
pub enum Tab<T> {
    Screen(T),
    Document(u64),
    CloseDocument(u64),
    NewDocument,
}

fn tab_button(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let p = theme::of(ui.visuals().dark_mode);
    let button = egui::Button::new(label)
        .fill(if active { p.surface } else { p.hover })
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(egui::CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        });
    ui.add(button)
}

/// Baris tab di atas kanvas: ruang kerja, lalu satu tab per project terbuka.
pub fn tabs<T: Copy>(
    ctx: &egui::Context,
    screens: &[(T, String, bool)],
    documents: &[(u64, String, bool)],
) -> Option<Tab<T>> {
    let mut chosen = None;
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::TopBottomPanel::top("tabs")
        .frame(
            egui::Frame::new()
                .fill(p.toolbar)
                .inner_margin(egui::Margin {
                    left: 6,
                    right: 6,
                    top: 2,
                    bottom: 0,
                }),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.horizontal(|ui| {
                    for (value, label, active) in screens {
                        if tab_button(ui, label, *active).clicked() {
                            chosen = Some(Tab::Screen(*value));
                        }
                    }
                    ui.add_space(10.0);
                    for (key, label, active) in documents {
                        let tab = tab_button(ui, label, *active);
                        if tab.clicked() {
                            chosen = Some(Tab::Document(*key));
                        }
                        let close = tab_button(ui, "×", *active).on_hover_text("Tutup tab");
                        if close.clicked() || tab.middle_clicked() {
                            chosen = Some(Tab::CloseDocument(*key));
                        }
                        ui.add_space(4.0);
                    }
                    if tab_button(ui, "+", false)
                        .on_hover_text("Project 3D baru")
                        .clicked()
                    {
                        chosen = Some(Tab::NewDocument);
                    }
                });
            });
        });
    chosen
}

/// Palet vertikal di tepi kanan. `enabled` hanya bila ada yang bisa diberi warna.
pub fn palette(ctx: &egui::Context, enabled: bool, why_off: &str) -> Option<[u8; 3]> {
    let mut chosen = None;
    egui::SidePanel::right("palette")
        .exact_width(22.0)
        .resizable(false)
        .frame(toolbar::frame(ctx).inner_margin(egui::Margin::symmetric(3, 4)))
        .show(ctx, |ui| {
            let border = theme::palette(ui).border;
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for [r, g, b] in COLORS {
                        let sense = if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        };
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), sense);
                        let mut color = Color32::from_rgb(r, g, b);
                        if !enabled {
                            color = color.gamma_multiply(0.35);
                        }
                        ui.painter().rect(
                            rect,
                            0,
                            color,
                            Stroke::new(1.0_f32, border),
                            StrokeKind::Inside,
                        );
                        let tip = if enabled {
                            format!("Isi warna R{r} G{g} B{b}")
                        } else {
                            why_off.to_owned()
                        };
                        if response.on_hover_text(tip).clicked() {
                            chosen = Some([r, g, b]);
                        }
                    }
                });
        });
    chosen
}

/// Perintah berkas pada toolbar standar.
#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Home,
    Library,
    Export,
    New,
    Open,
    Save,
    SaveAs,
    Duplicate,
    Delete,
    Close,
    ImportModel,
}

pub fn standard_bar(
    ctx: &egui::Context,
    project: bool,
    can_delete: bool,
    admin: bool,
) -> Option<Command> {
    let mut chosen = None;
    egui::TopBottomPanel::top("standard")
        .frame(toolbar::frame(ctx))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let mut button = |ui: &mut egui::Ui, icon, tip: &str, on, command| {
                    if widgets::icon_button(ui, icon, tip, on, false).clicked() {
                        chosen = Some(command);
                    }
                };
                button(ui, Icon::Home, "Beranda", true, Command::Home);
                button(
                    ui,
                    Icon::Library,
                    "Library Template",
                    true,
                    Command::Library,
                );
                button(
                    ui,
                    Icon::ExportImage,
                    "Ekspor gambar (JPEG/PNG)",
                    true,
                    Command::Export,
                );
                ui.separator();
                button(
                    ui,
                    Icon::New,
                    "Project 3D baru (pilih template)",
                    true,
                    Command::New,
                );
                button(ui, Icon::Open, "Buka project (Ctrl+O)", true, Command::Open);
                button(ui, Icon::Save, "Simpan (Ctrl+S)", project, Command::Save);
                button(ui, Icon::SaveAs, "Simpan sebagai", project, Command::SaveAs);
                ui.separator();
                button(
                    ui,
                    Icon::Duplicate,
                    "Duplikat project",
                    project,
                    Command::Duplicate,
                );
                button(
                    ui,
                    Icon::Trash,
                    "Hapus project",
                    can_delete,
                    Command::Delete,
                );
                button(ui, Icon::Close, "Tutup project", project, Command::Close);
                if admin {
                    ui.separator();
                    button(
                        ui,
                        Icon::ImportImage,
                        "Impor model FBX (admin)",
                        true,
                        Command::ImportModel,
                    );
                }
            });
        });
    chosen
}
