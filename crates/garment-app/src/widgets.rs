//! Komponen antarmuka yang dipakai di semua layar.
use crate::{
    icons::{self, Icon},
    theme::{self, palette},
};
use eframe::egui::{self, vec2, Color32, Rect, RichText, Sense, Stroke, StrokeKind};

/// Ukuran tombol dan ikon.
#[derive(Clone, Copy)]
pub enum Size {
    /// Rel alat kiri.
    Tool,
    /// Toolbar atas.
    Bar,
    /// Baris daftar di dok.
    Small,
}

impl Size {
    pub const fn metrics(self) -> (f32, f32) {
        match self {
            Size::Tool => (28.0, 18.0),
            Size::Bar => (24.0, 16.0),
            Size::Small => (22.0, 14.0),
        }
    }
}

pub fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).family(theme::semibold()).size(13.5));
}

pub fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    let color = palette(ui).muted;
    ui.label(RichText::new(text).small().color(color));
}

/// Logo Garment Studio.
pub const LOGO: &[u8] = include_bytes!("../assets/logo.png");

/// Logo dalam kotak `size`. Diperkecil sekali per ukuran piksel agar tetap tajam.
pub fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Garment Studio"));
    let pixels = (size * ui.ctx().pixels_per_point()).round() as u32;
    let id = egui::Id::new(("logo", pixels));
    let cached: Option<egui::TextureHandle> = ui.data(|d| d.get_temp(id));
    let texture = cached.or_else(|| {
        let image = image::load_from_memory(LOGO).ok()?;
        let filter = image::imageops::FilterType::Lanczos3;
        let small = image.resize_exact(pixels, pixels, filter).to_rgba8();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [pixels as usize, pixels as usize],
            small.as_raw(),
        );
        let texture = ui
            .ctx()
            .load_texture(format!("logo-{pixels}"), color, Default::default());
        ui.data_mut(|d| d.insert_temp(id, texture.clone()));
        Some(texture)
    });
    if let Some(texture) = texture {
        let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, uv, Color32::WHITE);
    }
}

/// Ikon tanpa interaksi.
pub fn glyph(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if ui.is_rect_visible(rect) {
        icons::paint(ui.painter(), rect, icon, color);
    }
    response
}

/// Baris pesan berikon.
pub fn note(ui: &mut egui::Ui, icon: Icon, text: &str, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        glyph(ui, icon, 14.0, color);
        ui.colored_label(color, text);
    });
}

fn labeled(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    fill: Option<(Color32, Color32)>,
    line: Option<Color32>,
) -> egui::Response {
    let padding = ui.spacing().button_padding;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(
        galley.size().x + padding.x * 2.0 + 20.0,
        (galley.size().y + padding.y * 2.0).max(ui.spacing().interact_size.y),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let style = *ui.style().interact(&response);
        let interacting = response.hovered() || response.has_focus();
        let (back, color, border) = match fill {
            // Tombol utama tetap berisi warna; fokus dan hover ditandai garis tepi.
            Some((back, color)) => {
                let edge = if interacting { palette(ui).text } else { back };
                (back, color, Stroke::new(1.0_f32, edge))
            }
            None => {
                let color = line.unwrap_or(style.fg_stroke.color);
                let border = match line {
                    Some(line) if !interacting => Stroke::new(1.0_f32, line),
                    _ => style.bg_stroke,
                };
                (style.weak_bg_fill, color, border)
            }
        };
        let painter = ui.painter();
        painter.rect(rect, style.corner_radius, back, border, StrokeKind::Inside);
        let icon_rect = Rect::from_min_size(
            egui::pos2(rect.left() + padding.x, rect.center().y - 7.0),
            vec2(14.0, 14.0),
        );
        icons::paint(painter, icon_rect, icon, color);
        let at = egui::pos2(
            icon_rect.right() + 6.0,
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(at, galley, color);
    }
    response
}

pub fn button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    labeled(ui, icon, label, None, None)
}

/// Tombol utama. `enabled = false` wajib disertai alasan lewat `on_disabled_hover_text`.
pub fn primary(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let p = palette(ui);
    ui.add_enabled_ui(enabled, |ui| {
        labeled(ui, icon, label, Some((p.primary, p.on_primary)), None)
    })
    .inner
}

pub fn danger(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let color = palette(ui).error;
    labeled(ui, icon, label, None, Some(color))
}

/// Tombol ikon. Tooltip wajib, juga sebagai nama untuk pembaca layar.
pub fn tool_button(
    ui: &mut egui::Ui,
    size: Size,
    icon: Icon,
    tip: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    let (side, glyph) = size.metrics();
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
            if ui.is_rect_visible(rect) {
                let p = palette(ui);
                let style = *ui.style().interact(&response);
                let painter = ui.painter();
                let pressed = response.is_pointer_button_down_on();
                if selected {
                    let fill = if pressed { p.pressed } else { p.selected };
                    let border = Stroke::new(1.0_f32, p.accent);
                    painter.rect(rect, style.corner_radius, fill, border, StrokeKind::Inside);
                } else if enabled && (response.hovered() || response.has_focus() || pressed) {
                    let (fill, border) = (style.weak_bg_fill, style.bg_stroke);
                    painter.rect(rect, style.corner_radius, fill, border, StrokeKind::Inside);
                }
                if response.has_focus() {
                    let ring = Stroke::new(2.0_f32, p.accent);
                    painter.rect_stroke(rect, style.corner_radius, ring, StrokeKind::Inside);
                }
                let icon_rect = Rect::from_center_size(rect.center(), vec2(glyph, glyph));
                icons::paint(painter, icon_rect, icon, p.text);
            }
            response
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, tip)
    });
    response.on_hover_text(tip).on_disabled_hover_text(tip)
}

/// Tombol ikon ukuran toolbar.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    tip: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    tool_button(ui, Size::Bar, icon, tip, enabled, selected)
}

/// Dialog dengan jarak tepi yang lega.
pub fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    let frame = egui::Frame::popup(&ctx.style()).inner_margin(14);
    egui::Modal::new(egui::Id::new(id)).frame(frame)
}

pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(2)
        .inner_margin(12)
        .show(ui, add)
        .inner
}

/// Label status: warna hanya pada ikon, teks tetap kontras penuh.
pub fn badge(ui: &mut egui::Ui, icon: Icon, text: &str, color: Color32) -> egui::Response {
    // Baris kanan-ke-kiri (status bar) diisi terbalik agar ikon tetap di depan teks.
    let reversed = ui.layout().prefer_right_to_left();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if reversed {
            ui.label(RichText::new(text).small());
            glyph(ui, icon, 14.0, color);
        } else {
            glyph(ui, icon, 14.0, color);
            ui.label(RichText::new(text).small());
        }
    })
    .response
}

/// Butir menu teks dengan shortcut di kanan; menutup menu bila diklik.
pub fn menu_item(ui: &mut egui::Ui, enabled: bool, label: &str, shortcut: &str) -> bool {
    let button = egui::Button::new(label).shortcut_text(shortcut);
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

/// Bilah judul selebar dok. `open = None` berarti judul docker yang tidak bisa dilipat.
fn header_bar(ui: &mut egui::Ui, title: &str, open: Option<bool>) -> egui::Response {
    let p = palette(ui);
    let sense = match open {
        Some(_) => Sense::click(),
        None => Sense::hover(),
    };
    let size = vec2(ui.available_width(), 22.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hot = open.is_some() && (response.hovered() || response.has_focus());
    let fill = if hot { p.hover } else { p.header };
    let edge = Stroke::new(1.0_f32, p.border);
    ui.painter().rect(rect, 0, fill, edge, StrokeKind::Inside);
    let mut x = rect.left() + 6.0;
    if let Some(open) = open {
        let c = egui::pos2(x + 4.0, rect.center().y);
        let points = if open {
            [vec2(-4.0, -2.0), vec2(4.0, -2.0), vec2(0.0, 3.0)]
        } else {
            [vec2(-2.0, -4.0), vec2(3.0, 0.0), vec2(-2.0, 4.0)]
        };
        ui.painter().add(egui::Shape::convex_polygon(
            points.iter().map(|&v| c + v).collect(),
            p.muted,
            Stroke::NONE,
        ));
        x += 14.0;
    }
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::new(12.5, theme::semibold()),
        p.text,
    );
    response
}

/// Judul docker di puncak dok kanan.
pub fn docker_title(ui: &mut egui::Ui, title: &str) {
    header_bar(ui, title, None);
}

/// Bagian dok yang bisa dilipat: bilah judul rata selebar dok, isinya di bawahnya.
pub fn section(ui: &mut egui::Ui, title: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.make_persistent_id(title);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let response = header_bar(ui, title, Some(state.is_open()));
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::CollapsingHeader,
            true,
            state.is_open(),
            title,
        )
    });
    if response.clicked() {
        state.toggle(ui);
    }
    state.show_body_unindented(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            });
    });
}

pub fn empty_state(ui: &mut egui::Ui, icon: Icon, title_text: &str, hint: &str) {
    let color = palette(ui).muted;
    ui.vertical_centered(|ui| {
        ui.add_space(20.0);
        glyph(ui, icon, 32.0, color);
        title(ui, title_text);
        ui.label(RichText::new(hint).color(color));
        ui.add_space(20.0);
    });
}

pub fn search(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    let row = vec2(width + 56.0, ui.spacing().interact_size.y);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    // Ukuran tetap agar urutannya sama di baris kanan-ke-kiri.
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let color = palette(ui).muted;
        glyph(ui, Icon::Search, 14.0, color);
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        );
        if !text.is_empty()
            && tool_button(ui, Size::Small, Icon::Close, "Hapus pencarian", true, false).clicked()
        {
            text.clear();
        }
    });
}

pub fn matches(query: &str, fields: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(&query))
}
