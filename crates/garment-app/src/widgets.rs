//! Komponen antarmuka yang dipakai di semua layar.
use crate::theme::{self, palette};
use eframe::egui::{self, Color32, RichText, Stroke};

/// Kode glyph Lucide 0.460.
pub mod icon {
    pub const HOUSE: &str = "\u{e0f8}";
    pub const FOLDER_OPEN: &str = "\u{e247}";
    pub const SHAPES: &str = "\u{e4b8}";
    pub const DESIGNER: &str = "\u{e4f6}";
    pub const FILE_PLUS: &str = "\u{e0cd}";
    pub const SAVE: &str = "\u{e151}";
    pub const SAVE_AS: &str = "\u{e0ce}";
    pub const COPY: &str = "\u{e0a2}";
    pub const TRASH: &str = "\u{e18e}";
    pub const SEARCH: &str = "\u{e155}";
    pub const PLUS: &str = "\u{e141}";
    pub const MINUS: &str = "\u{e120}";
    pub const CURVE: &str = "\u{e38f}";
    pub const ROTATE: &str = "\u{e14d}";
    pub const MIRROR_H: &str = "\u{e361}";
    pub const MIRROR_V: &str = "\u{e363}";
    pub const ZOOM_IN: &str = "\u{e1b6}";
    pub const ZOOM_OUT: &str = "\u{e1b7}";
    pub const FIT: &str = "\u{e116}";
    pub const FOCUS: &str = "\u{e29e}";
    pub const UNDO: &str = "\u{e2a1}";
    pub const REDO: &str = "\u{e2a0}";
    pub const LOCK: &str = "\u{e10f}";
    pub const UNLOCK: &str = "\u{e110}";
    pub const EYE: &str = "\u{e0be}";
    pub const EYE_OFF: &str = "\u{e0bf}";
    pub const SUN: &str = "\u{e17c}";
    pub const MOON: &str = "\u{e122}";
    pub const MONITOR: &str = "\u{e121}";
    pub const PANEL_CLOSE: &str = "\u{e21c}";
    pub const PANEL_OPEN: &str = "\u{e21d}";
    pub const CLOSE: &str = "\u{e1b2}";
    pub const CHECK: &str = "\u{e226}";
    pub const ALERT: &str = "\u{e07b}";
    pub const WARNING: &str = "\u{e193}";
    pub const INFO: &str = "\u{e0fe}";
    pub const UP: &str = "\u{e04e}";
    pub const DOWN: &str = "\u{e046}";
    pub const BACK: &str = "\u{e04c}";
    pub const SHIRT: &str = "\u{e1ca}";
    pub const PUBLISH: &str = "\u{e156}";
    pub const ARCHIVE: &str = "\u{e045}";
    pub const HISTORY: &str = "\u{e1f5}";
}

pub fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).family(theme::semibold()).size(16.0));
}

pub fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    let color = palette(ui).muted;
    ui.label(RichText::new(text).small().color(color));
}

pub fn button(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    ui.button(format!("{icon}  {label}"))
}

/// Tombol utama. `enabled = false` wajib disertai alasan lewat `on_disabled_hover_text`.
pub fn primary(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    let p = palette(ui);
    let text = RichText::new(format!("{icon}  {label}")).color(p.on_accent);
    ui.add_enabled(
        enabled,
        egui::Button::new(text).fill(p.accent).stroke(Stroke::NONE),
    )
}

pub fn danger(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    let color = palette(ui).error;
    let text = RichText::new(format!("{icon}  {label}")).color(color);
    ui.add(egui::Button::new(text).stroke(Stroke::new(1.0_f32, color)))
}

/// Tombol ikon 30×30. Tooltip wajib, juga sebagai nama untuk pembaca layar.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    tip: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(16.0))
            .selected(selected)
            .min_size(egui::vec2(30.0, 30.0)),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    response.on_hover_text(tip).on_disabled_hover_text(tip)
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, add)
        .inner
}

/// Label status: warna hanya pada ikon dan garis, teks tetap kontras penuh.
pub fn badge(ui: &mut egui::Ui, icon: &str, text: &str, color: Color32) -> egui::Response {
    egui::Frame::new()
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().interact_size.y = 16.0;
                ui.label(RichText::new(icon).small().color(color));
                ui.label(RichText::new(text).small());
            });
        })
        .response
}

pub fn section(ui: &mut egui::Ui, title: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).family(theme::semibold()))
        .default_open(open)
        .show(ui, add);
}

pub fn empty_state(ui: &mut egui::Ui, icon: &str, title_text: &str, hint: &str) {
    let color = palette(ui).muted;
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(RichText::new(icon).size(32.0).color(color));
        title(ui, title_text);
        ui.label(RichText::new(hint).color(color));
        ui.add_space(24.0);
    });
}

pub fn search(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    let row = egui::vec2(width + 76.0, ui.spacing().interact_size.y);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    // Ukuran tetap agar urutannya sama di baris kanan-ke-kiri.
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let color = palette(ui).muted;
        ui.label(RichText::new(icon::SEARCH).color(color));
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        );
        if !text.is_empty()
            && icon_button(ui, icon::CLOSE, "Hapus pencarian", true, false).clicked()
        {
            text.clear();
        }
    });
}

pub fn matches(query: &str, fields: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(&query))
}
