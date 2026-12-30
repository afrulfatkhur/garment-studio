//! Kerangka Welcome Screen: header, navigasi kiri, dan tombol utama.
use crate::{icons, icons::Icon, theme};
use eframe::egui::{self, vec2, Color32, Rect, RichText, Sense};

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

pub fn header(ctx: &egui::Context) {
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::TopBottomPanel::top("welcome_header")
        .frame(
            egui::Frame::new()
                .fill(p.toolbar)
                .inner_margin(egui::Margin::symmetric(20, 12)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                ui.painter().rect_filled(rect, 4, p.primary);
                icons::paint(ui.painter(), rect.shrink(6.0), Icon::Library, p.on_primary);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let name = RichText::new("Garment Studio").family(theme::semibold());
                    ui.label(name.size(20.0));
                    ui.label(RichText::new("Mockup garmen 3D").small().color(p.muted));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let version = format!("Versi {}", env!("CARGO_PKG_VERSION"));
                    ui.label(RichText::new(version).small().color(p.muted));
                });
            });
        });
}

fn nav_row(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool) -> bool {
    let p = theme::palette(ui);
    let size = vec2(ui.available_width(), 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, text) = if active {
        (p.selected, p.on_selected)
    } else if response.hovered() || response.has_focus() {
        (p.hover, p.text)
    } else {
        (Color32::TRANSPARENT, p.text)
    };
    ui.painter().rect_filled(rect, 2, fill);
    if active {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, 0, p.accent);
    }
    let icon_rect = Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(16.0, 16.0));
    icons::paint(ui.painter(), icon_rect, icon, text);
    ui.painter().text(
        rect.left_center() + vec2(40.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text,
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label));
    response.clicked()
}

pub fn nav(ctx: &egui::Context, current: Item) -> Option<Item> {
    let mut chosen = None;
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::SidePanel::left("welcome_nav")
        .exact_width(196.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(p.toolbar)
                .inner_margin(egui::Margin::symmetric(8, 8)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut row = |ui: &mut egui::Ui, icon, label, item| {
                if nav_row(ui, icon, label, current == item) {
                    chosen = Some(item);
                }
            };
            row(ui, Icon::Home, "Mulai", Item::Start);
            row(ui, Icon::History, "Semua Project", Item::Projects);
            ui.separator();
            row(ui, Icon::Open, "Open Project…", Item::Open);
            row(ui, Icon::Library, "Library Template", Item::Library);
            ui.separator();
            row(ui, Icon::New, "Project pola baru", Item::PatternProject);
            row(ui, Icon::Library, "Pattern Library (lama)", Item::Patterns);
            ui.separator();
            row(ui, Icon::Info, "Tentang", Item::About);
        });
    chosen
}

/// Perintah utama Welcome Screen: baris ringkas, bukan kartu besar.
pub fn start_link(ui: &mut egui::Ui, icon: Icon, label: &str, hint: &str) -> bool {
    let p = theme::palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(260.0, 44.0), Sense::click());
    let hovered = response.hovered() || response.has_focus();
    if hovered {
        ui.painter().rect_filled(rect, 2, p.hover);
    }
    let icon_rect = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(24.0, 24.0));
    icons::paint(ui.painter(), icon_rect, icon, p.accent);
    ui.painter().text(
        rect.left_center() + vec2(44.0, -8.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(14.0, theme::semibold()),
        p.text,
    );
    ui.painter().text(
        rect.left_center() + vec2(44.0, 10.0),
        egui::Align2::LEFT_CENTER,
        hint,
        egui::FontId::proportional(11.5),
        p.muted,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.clicked()
}
