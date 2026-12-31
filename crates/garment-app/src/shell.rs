//! Bagian tata letak workspace: tab project, perintah toolbar, dan palet warna.
use crate::{
    icons::{self, Icon},
    theme, toolbar, widgets,
};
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
    NewDocument,
    Menu(u64, TabCommand),
}

/// Perintah menu klik kanan pada tab project.
#[derive(Clone, Copy, PartialEq)]
pub enum TabCommand {
    Save,
    SaveAs,
    Rename,
    Duplicate,
    Close,
    CloseOthers,
    CloseAll,
    Reveal,
}

pub struct Document {
    pub key: u64,
    pub name: String,
    pub dirty: bool,
    pub active: bool,
    pub saved_to_disk: bool,
}

/// Satu tab: nama, titik "belum disimpan", dan tombol tutup di dalam satu bidang.
/// `dirty = None` berarti tab halaman (impor FBX): tanpa tombol tutup.
fn tab(ui: &mut egui::Ui, name: &str, dirty: Option<bool>, active: bool) -> (egui::Response, bool) {
    let closable = dirty.is_some();
    let dirty = dirty == Some(true);
    let p = theme::palette(ui);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = if active { p.text } else { p.muted };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(150.0);
    let galley = ui.fonts(|f| f.layout_job(job));
    let extra = if closable { 44.0 } else { 20.0 };
    let size = egui::vec2(galley.size().x + extra, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let close_rect = egui::Rect::from_center_size(
        rect.right_center() - egui::vec2(13.0, 0.0),
        egui::vec2(18.0, 18.0),
    );
    let close = closable.then(|| {
        ui.interact(close_rect, response.id.with("close"), Sense::click())
            .on_hover_text("Tutup tab")
    });
    let over_close = close.as_ref().is_some_and(|c| c.hovered() || c.has_focus());
    let fill = if active {
        p.surface
    } else if response.hovered() || response.has_focus() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4, fill);
    if active {
        let line = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 2.0));
        painter.rect_filled(line, 1, p.accent);
    }
    let at = egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, color);
    if over_close {
        painter.rect_filled(close_rect, 4, p.pressed);
    }
    if dirty && !over_close {
        painter.circle_filled(close_rect.center(), 3.5, p.accent);
    } else if closable {
        icons::paint(painter, close_rect.shrink(3.0), Icon::Close, p.muted);
    }
    let label = if dirty {
        format!("{name} (belum disimpan)")
    } else {
        name.to_owned()
    };
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &label));
    let clicked = close.is_some_and(|close| {
        close.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Tutup {name}"))
        });
        close.clicked()
    });
    (response, clicked)
}

/// Tab project di bar atas, ditambah tab impor bila wizard terbuka.
pub fn tabs<T: Copy>(
    ui: &mut egui::Ui,
    screens: &[(T, String, bool)],
    documents: &[Document],
) -> Option<Tab<T>> {
    let mut chosen = None;
    ui.spacing_mut().item_spacing.x = 2.0;
    for (value, label, active) in screens {
        if tab(ui, label, None, *active).0.clicked() {
            chosen = Some(Tab::Screen(*value));
        }
    }
    let many = documents.len() > 1;
    for doc in documents {
        let (response, close) = tab(ui, &doc.name, Some(doc.dirty), doc.active);
        if close || response.middle_clicked() {
            chosen = Some(Tab::Menu(doc.key, TabCommand::Close));
        } else if response.clicked() {
            chosen = Some(Tab::Document(doc.key));
        }
        response.context_menu(|ui| {
            let mut entry = |ui: &mut egui::Ui, on, label: &str, keys: &str, command| {
                if widgets::menu_item(ui, on, label, keys) {
                    chosen = Some(Tab::Menu(doc.key, command));
                }
            };
            entry(ui, true, "Simpan", "Ctrl+S", TabCommand::Save);
            entry(
                ui,
                true,
                "Simpan sebagai…",
                "Ctrl+Shift+S",
                TabCommand::SaveAs,
            );
            entry(ui, true, "Ganti nama…", "", TabCommand::Rename);
            entry(ui, true, "Duplikat project…", "", TabCommand::Duplicate);
            ui.separator();
            entry(ui, true, "Tutup", "", TabCommand::Close);
            entry(ui, many, "Tutup yang lain", "", TabCommand::CloseOthers);
            entry(ui, true, "Tutup semua", "", TabCommand::CloseAll);
            ui.separator();
            entry(
                ui,
                doc.saved_to_disk,
                "Tampilkan di File Explorer",
                "",
                TabCommand::Reveal,
            );
        });
    }
    if !documents.is_empty()
        && widgets::icon_button(ui, Icon::Plus, "Project 3D baru (Ctrl+N)", true, false).clicked()
    {
        chosen = Some(Tab::NewDocument);
    }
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

/// Perintah berkas pada toolbar.
#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Home,
    Library,
    New,
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    ImportDesign,
    ImportModel,
    Export,
}

pub struct Enabled {
    pub project: bool,
    pub undo: bool,
    pub redo: bool,
    pub design: bool,
    pub admin: bool,
}

/// Kelompok berkas, edit, dan impor/ekspor; ikon saja, nama ada di tooltip.
pub fn commands(ui: &mut egui::Ui, on: &Enabled) -> Option<Command> {
    let mut chosen = None;
    let mut button = |ui: &mut egui::Ui, icon, tip: &str, enabled, command| {
        if widgets::icon_button(ui, icon, tip, enabled, false).clicked() {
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
    ui.separator();
    button(
        ui,
        Icon::New,
        "Project 3D baru (Ctrl+N)",
        true,
        Command::New,
    );
    button(ui, Icon::Open, "Buka project (Ctrl+O)", true, Command::Open);
    button(ui, Icon::Save, "Simpan (Ctrl+S)", on.project, Command::Save);
    button(
        ui,
        Icon::SaveAs,
        "Simpan sebagai (Ctrl+Shift+S)",
        on.project,
        Command::SaveAs,
    );
    ui.separator();
    button(ui, Icon::Undo, "Urungkan (Ctrl+Z)", on.undo, Command::Undo);
    button(ui, Icon::Redo, "Ulangi (Ctrl+Y)", on.redo, Command::Redo);
    ui.separator();
    button(
        ui,
        Icon::ImportImage,
        "Impor desain ke project",
        on.design,
        Command::ImportDesign,
    );
    if on.admin {
        button(
            ui,
            Icon::ImportModel,
            "Impor model FBX (admin)",
            true,
            Command::ImportModel,
        );
    }
    button(
        ui,
        Icon::ExportImage,
        "Ekspor gambar (JPEG/PNG)",
        true,
        Command::Export,
    );
    chosen
}
