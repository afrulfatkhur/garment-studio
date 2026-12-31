//! Kerangka Welcome Screen: sidebar, header berwarna, dan kartu ringkasan.
use crate::{icons, icons::Icon, theme, widgets};
use eframe::egui::{
    self, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind,
};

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

/// Angka nyata untuk lencana sidebar dan kartu ringkasan.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub projects: usize,
    pub templates: usize,
    pub fabrics: usize,
    pub recovery: usize,
}

fn nav_row(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, count: usize) -> bool {
    let p = theme::palette(ui);
    let size = vec2(ui.available_width(), 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, text) = if active {
        (p.primary, p.on_primary)
    } else if response.hovered() || response.has_focus() {
        (p.hover, p.text)
    } else {
        (Color32::TRANSPARENT, p.text)
    };
    ui.painter().rect_filled(rect, 8, fill);
    let icon_rect = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(17.0, 17.0));
    icons::paint(ui.painter(), icon_rect, icon, text);
    ui.painter().text(
        rect.left_center() + vec2(40.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        text,
    );
    if count > 0 && !active {
        let at = rect.right_center() - vec2(18.0, 0.0);
        let badge = Rect::from_center_size(at, vec2(24.0, 20.0));
        ui.painter().rect_filled(badge, 6, p.selected);
        let font = FontId::proportional(11.5);
        let number = count.to_string();
        ui.painter()
            .text(at, Align2::CENTER_CENTER, number, font, p.on_selected);
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label));
    response.clicked()
}

pub fn nav(ctx: &egui::Context, current: Item, counts: Counts) -> Option<Item> {
    let mut chosen = None;
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::SidePanel::left("welcome_nav")
        .exact_width(212.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(p.toolbar)
                .inner_margin(egui::Margin::symmetric(12, 12)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.vertical_centered(|ui| {
                widgets::logo(ui, 72.0);
                ui.add_space(4.0);
                let mut name = egui::text::LayoutJob::default();
                for (text, color) in [("Garment", p.accent), ("Studio", p.text)] {
                    let font = FontId::new(20.0, theme::semibold());
                    name.append(text, 0.0, egui::TextFormat::simple(font, color));
                }
                ui.label(name);
                let version = format!("Versi {}", env!("CARGO_PKG_VERSION"));
                ui.label(RichText::new(version).small().color(p.muted));
            });
            ui.add_space(10.0);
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
            row(ui, Icon::Open, "Open Project…", Item::Open, 0);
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

/// Kartu putih berisi ikon, nama, angka, dan keterangan; seluruhnya bisa diklik.
fn stat_card(
    ui: &mut egui::Ui,
    width: f32,
    icon: Icon,
    label: &str,
    count: usize,
    hint: &str,
    clickable: bool,
) -> bool {
    let p = theme::palette(ui);
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 92.0), sense);
    let edge = if clickable && (response.hovered() || response.has_focus()) {
        p.accent
    } else {
        p.border
    };
    let painter = ui.painter_at(rect);
    let stroke = Stroke::new(1.0_f32, edge);
    painter.rect(rect, 10, p.surface, stroke, StrokeKind::Inside);
    let icon_rect = Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(18.0, 18.0));
    icons::paint(&painter, icon_rect, icon, p.accent);
    let text = |at, value: String, font, color| {
        painter.text(at, Align2::LEFT_CENTER, value, font, color);
    };
    text(
        icon_rect.right_center() + vec2(9.0, 0.0),
        label.into(),
        FontId::proportional(13.0),
        p.text,
    );
    text(
        rect.min + vec2(14.0, 54.0),
        count.to_string(),
        FontId::new(22.0, theme::semibold()),
        p.text,
    );
    text(
        rect.min + vec2(14.0, 77.0),
        hint.into(),
        FontId::proportional(11.5),
        p.muted,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{label}: {count}"))
    });
    response.clicked()
}

#[derive(Clone, Copy)]
pub enum Pick {
    NewProject,
    Projects,
    Library,
}

/// Header soft pink dengan judul, tombol utama, dan empat kartu ringkasan.
pub fn hero(ui: &mut egui::Ui, counts: Counts) -> Option<Pick> {
    let p = theme::palette(ui);
    let mut picked = None;
    egui::Frame::new()
        .fill(p.primary)
        .corner_radius(14)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let title = RichText::new("Beranda").family(theme::semibold());
                    ui.label(title.size(24.0).color(p.on_primary));
                    let hint = "Lanjutkan project atau mulai mockup jersey baru.";
                    ui.label(RichText::new(hint).color(p.on_primary));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = RichText::new("+  Project Baru").family(theme::semibold());
                    let button = egui::Button::new(text.color(p.text))
                        .fill(p.surface)
                        .min_size(vec2(140.0, 36.0));
                    if ui.add(button).clicked() {
                        picked = Some(Pick::NewProject);
                    }
                });
            });
            ui.add_space(12.0);
            // Empat sebaris bila muat, selain itu dua.
            let gap = 10.0;
            let columns = if ui.available_width() >= 700.0 { 4 } else { 2 };
            let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
            let cards = [
                (
                    Icon::History,
                    "Project",
                    counts.projects,
                    "di daftar terbaru",
                    Some(Pick::Projects),
                ),
                (
                    Icon::Library,
                    "Template",
                    counts.templates,
                    "di Library",
                    Some(Pick::Library),
                ),
                (Icon::Fill, "Kain", counts.fabrics, "siap dipakai", None),
                (
                    Icon::Warning,
                    "Pemulihan",
                    counts.recovery,
                    "belum disimpan",
                    None,
                ),
            ];
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for row in cards.chunks(columns) {
                ui.horizontal(|ui| {
                    for &(icon, label, count, hint, pick) in row {
                        if stat_card(ui, width, icon, label, count, hint, pick.is_some()) {
                            picked = pick.or(picked);
                        }
                    }
                });
            }
        });
    picked
}
