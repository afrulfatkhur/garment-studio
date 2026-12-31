//! Layar awal gaya aplikasi desain: daftar halaman di kiri, mulai dan project terbaru di kanan.
use crate::{icons, icons::Icon, theme, widgets};
use eframe::egui::{self, vec2, Align2, Color32, FontId, Rect, RichText, Sense};

#[derive(Clone, Copy, PartialEq)]
pub enum Item {
    Start,
    Projects,
    Library,
    Open,
    Patterns,
    PatternProject,
    About,
}

/// Angka nyata di samping nama halaman.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub projects: usize,
    pub templates: usize,
}

fn nav_row(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, count: usize) -> bool {
    let p = theme::palette(ui);
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if active {
        p.selected
    } else if response.hovered() || response.has_focus() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    let text = if active { p.on_selected } else { p.text };
    ui.painter().rect_filled(rect, 0, fill);
    if active {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, 0, p.accent);
    }
    let icon_rect = Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(16.0, 16.0));
    icons::paint(ui.painter(), icon_rect, icon, text);
    let font = FontId::proportional(12.5);
    let at = rect.left_center() + vec2(34.0, 0.0);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, label, font.clone(), text);
    if count > 0 {
        let at = rect.right_center() - vec2(10.0, 0.0);
        let number = count.to_string();
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, number, font, p.muted);
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label));
    response.clicked()
}

pub fn nav(ctx: &egui::Context, current: Item, counts: Counts) -> Option<Item> {
    let mut chosen = None;
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::SidePanel::left("welcome_nav")
        .exact_width(196.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(p.toolbar)
                .inner_margin(egui::Margin::symmetric(0, 8)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut row = |ui: &mut egui::Ui, icon, label, item, count| {
                if nav_row(ui, icon, label, current == item, count) {
                    chosen = Some(item);
                }
            };
            row(ui, Icon::Home, "Beranda", Item::Start, 0);
            row(
                ui,
                Icon::History,
                "Semua Project",
                Item::Projects,
                counts.projects,
            );
            row(
                ui,
                Icon::Library,
                "Library Template",
                Item::Library,
                counts.templates,
            );
            row(ui, Icon::Open, "Buka Project…", Item::Open, 0);
            ui.separator();
            row(ui, Icon::New, "Project pola baru", Item::PatternProject, 0);
            row(
                ui,
                Icon::Library,
                "Pattern Library (lama)",
                Item::Patterns,
                0,
            );
            ui.separator();
            row(ui, Icon::Info, "Tentang", Item::About, 0);
        });
    chosen
}

#[derive(Clone, Copy)]
pub enum Pick {
    NewProject,
    Open,
}

/// Judul dengan logo dan dua tindakan awal.
pub fn start(ui: &mut egui::Ui) -> Option<Pick> {
    let mut picked = None;
    ui.horizontal(|ui| {
        widgets::logo(ui, 36.0);
        ui.add_space(4.0);
        let title = RichText::new("Garment Studio").family(theme::semibold());
        ui.label(title.size(22.0));
        widgets::muted(ui, format!("Versi {}", env!("CARGO_PKG_VERSION")));
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 30.0;
        if widgets::primary(ui, Icon::New, "Project baru dari template…", true).clicked() {
            picked = Some(Pick::NewProject);
        }
        if widgets::button(ui, Icon::Open, "Buka project…").clicked() {
            picked = Some(Pick::Open);
        }
    });
    picked
}
