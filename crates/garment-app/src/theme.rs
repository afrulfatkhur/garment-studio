//! Token warna, tipografi, dan spasi untuk tema terang dan gelap.
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle, Theme,
};
use std::{path::Path, sync::Arc};

pub struct Palette {
    /// Latar aplikasi (layar tanpa kanvas).
    pub bg: Color32,
    /// Menu, toolbar, rel alat, dan status bar.
    pub toolbar: Color32,
    /// Panel dok, dialog, dan kartu.
    pub surface: Color32,
    /// Ruang kerja kanvas.
    pub canvas: Color32,
    /// Isi komponen pola di kanvas.
    pub piece: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    /// Garis penanda pilihan dan fokus.
    pub accent: Color32,
    /// Isi tombol utama dan teks di atasnya.
    pub primary: Color32,
    pub on_primary: Color32,
    /// Latar alat aktif.
    pub selected: Color32,
    /// Teks pada item terpilih.
    pub on_selected: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub grid: Color32,
    pub faint: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const LIGHT: Palette = Palette {
    bg: rgb(0xE9EAEC),
    toolbar: rgb(0xF4F4F4),
    surface: rgb(0xFAFAFA),
    canvas: rgb(0xDADDE1),
    piece: rgb(0xFFFFFF),
    text: rgb(0x242424),
    muted: rgb(0x5E5E5E),
    border: rgb(0xC8C8C8),
    accent: rgb(0x3B82F6),
    primary: rgb(0x2563EB),
    on_primary: rgb(0xFFFFFF),
    selected: rgb(0xDCEBFA),
    on_selected: rgb(0x174EA6),
    hover: rgb(0xE6E7E9),
    pressed: rgb(0xD4D6DA),
    success: rgb(0x15803D),
    warning: rgb(0xB45309),
    error: rgb(0xC81E1E),
    grid: rgb(0xCBCFD5),
    faint: rgb(0x6B7280),
};

pub const DARK: Palette = Palette {
    bg: rgb(0x252525),
    toolbar: rgb(0x303030),
    surface: rgb(0x2B2B2B),
    canvas: rgb(0x1E1E1E),
    piece: rgb(0x2B2B2B),
    text: rgb(0xEAEAEA),
    muted: rgb(0xA8A8A8),
    border: rgb(0x454545),
    accent: rgb(0x60A5FA),
    primary: rgb(0x60A5FA),
    on_primary: rgb(0x10151C),
    selected: rgb(0x3B4655),
    on_selected: rgb(0xBFDBFE),
    hover: rgb(0x3A3A3A),
    pressed: rgb(0x474747),
    success: rgb(0x4ADE80),
    warning: rgb(0xFBBF24),
    error: rgb(0xF88B8B),
    grid: rgb(0x2C2C2C),
    faint: rgb(0x8A8A8A),
};

pub fn of(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn palette(ui: &egui::Ui) -> &'static Palette {
    of(ui.visuals().dark_mode)
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let data: [(&str, &'static [u8]); 2] = [
        ("inter", include_bytes!("../assets/Inter-Regular.ttf")),
        (
            "inter-semibold",
            include_bytes!("../assets/Inter-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in data {
        f.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let proportional = f.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    let mut strong = proportional.clone();
    strong[0] = "inter-semibold".into();
    f.families.insert(semibold(), strong);
    f
}

fn visuals(p: &Palette, dark: bool) -> egui::Visuals {
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.surface;
    v.window_fill = p.surface;
    // Latar kolom isian.
    v.extreme_bg_color = p.piece;
    if dark {
        v.extreme_bg_color = p.canvas;
    }
    v.faint_bg_color = p.hover;
    v.window_stroke = egui::Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = egui::CornerRadius::same(4);
    v.menu_corner_radius = egui::CornerRadius::same(3);
    v.selection.bg_fill = p.selected;
    v.selection.stroke = egui::Stroke::new(1.0_f32, p.on_selected);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    let radius = egui::CornerRadius::same(2);
    let w = &mut v.widgets;
    for (state, fill, weak, border) in [
        (&mut w.noninteractive, p.surface, p.surface, p.border),
        (&mut w.inactive, p.hover, p.toolbar, p.border),
        (&mut w.hovered, p.hover, p.hover, p.faint),
        (&mut w.active, p.pressed, p.pressed, p.accent),
        (&mut w.open, p.hover, p.hover, p.border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = weak;
        state.bg_stroke = egui::Stroke::new(1.0_f32, border);
        state.fg_stroke.color = p.text;
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    v
}

/// Pasang font dan kedua gaya sekali saat mulai; egui memilih sesuai tema.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for (theme, dark) in [(Theme::Light, false), (Theme::Dark, true)] {
        ctx.style_mut_of(theme, |s| {
            s.visuals = visuals(of(dark), dark);
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
            s.spacing.button_padding = egui::vec2(8.0, 3.0);
            s.spacing.interact_size = egui::vec2(32.0, 24.0);
            s.spacing.indent = 12.0;
            s.spacing.icon_width = 14.0;
            s.spacing.window_margin = egui::Margin::same(14);
            s.spacing.menu_margin = egui::Margin::same(4);
            s.text_styles = [
                (TextStyle::Heading, FontId::new(17.0, semibold())),
                (TextStyle::Body, FontId::proportional(13.0)),
                (TextStyle::Button, FontId::proportional(13.0)),
                (TextStyle::Small, FontId::proportional(11.5)),
                (TextStyle::Monospace, FontId::monospace(12.0)),
            ]
            .into();
        });
    }
}

/// Pilihan tema disimpan sebagai berkas teks kecil; database tidak disentuh.
pub fn load(path: &Path) -> egui::ThemePreference {
    match std::fs::read_to_string(path).as_deref().map(str::trim) {
        Ok("light") => egui::ThemePreference::Light,
        Ok("dark") => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

pub fn save(path: &Path, preference: egui::ThemePreference) {
    let text = match preference {
        egui::ThemePreference::Light => "light",
        egui::ThemePreference::Dark => "dark",
        egui::ThemePreference::System => "system",
    };
    if let Err(e) = std::fs::write(path, text) {
        log::warn!("Pilihan tema gagal disimpan: {e}");
    }
}

/// Warna pasangan jahit; nomor tetap ditulis sehingga tidak bergantung pada warna.
pub fn seam_color(id: u32) -> Color32 {
    const COLORS: [(u8, u8, u8); 5] = [
        (214, 51, 132),
        (16, 152, 104),
        (217, 119, 6),
        (124, 92, 230),
        (8, 145, 178),
    ];
    let (r, g, b) = COLORS[id as usize % COLORS.len()];
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let part = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_and_icons_are_readable_in_both_themes() {
        for p in [&LIGHT, &DARK] {
            for back in [p.bg, p.toolbar, p.surface, p.hover, p.selected, p.pressed] {
                assert!(contrast(p.text, back) >= 4.5);
            }
            for back in [p.bg, p.toolbar, p.surface] {
                assert!(contrast(p.muted, back) >= 4.5);
                assert!(contrast(p.error, back) >= 4.5);
            }
            assert!(contrast(p.on_primary, p.primary) >= 4.5);
            assert!(contrast(p.on_selected, p.selected) >= 4.5);
            // Penanda non-teks: garis alat aktif dan garis komponen.
            assert!(contrast(p.accent, p.toolbar) >= 3.0);
            assert!(contrast(p.faint, p.piece) >= 3.0);
        }
    }

    #[test]
    fn preference_roundtrips_and_defaults_to_system() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.txt");
        assert_eq!(load(&path), egui::ThemePreference::System);
        for p in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            save(&path, p);
            assert_eq!(load(&path), p);
        }
    }
}
