//! Token warna, tipografi, dan spasi untuk tema terang dan gelap.
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle, Theme,
};
use std::{path::Path, sync::Arc};

pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub sidebar: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub selected: Color32,
    pub hover: Color32,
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
    bg: rgb(0xF5F7FA),
    surface: rgb(0xFFFFFF),
    sidebar: rgb(0xFFFFFF),
    text: rgb(0x202938),
    muted: rgb(0x667085),
    border: rgb(0xE4E7EC),
    accent: rgb(0x2563EB),
    on_accent: rgb(0xFFFFFF),
    selected: rgb(0xDCE8FD),
    hover: rgb(0xEEF2F8),
    success: rgb(0x16A34A),
    warning: rgb(0xD97706),
    error: rgb(0xDC2626),
    grid: rgb(0xEAECF0),
    faint: rgb(0x98A2B3),
};

pub const DARK: Palette = Palette {
    bg: rgb(0x111827),
    surface: rgb(0x182230),
    sidebar: rgb(0x151E2B),
    text: rgb(0xF3F4F6),
    muted: rgb(0x9CA3AF),
    border: rgb(0x2D3748),
    accent: rgb(0x60A5FA),
    on_accent: rgb(0x0B1220),
    selected: rgb(0x23395C),
    hover: rgb(0x222E40),
    success: rgb(0x4ADE80),
    warning: rgb(0xFBBF24),
    error: rgb(0xF87171),
    grid: rgb(0x243042),
    faint: rgb(0x718096),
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
    let data: [(&str, &'static [u8]); 3] = [
        ("inter", include_bytes!("../assets/Inter-Regular.ttf")),
        (
            "inter-semibold",
            include_bytes!("../assets/Inter-SemiBold.ttf"),
        ),
        ("lucide", include_bytes!("../assets/lucide.ttf")),
    ];
    for (name, bytes) in data {
        let mut font = FontData::from_static(bytes);
        if name == "lucide" {
            // Ikon Lucide duduk di atas garis dasar; turunkan agar sejajar teks.
            font.tweak.y_offset_factor = 0.12;
        }
        f.font_data.insert(name.into(), Arc::new(font));
    }
    let proportional = f.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    proportional.insert(1, "lucide".into());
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
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.hover;
    v.window_stroke = egui::Stroke::new(1.0_f32, p.border);
    v.selection.bg_fill = p.selected;
    v.selection.stroke = egui::Stroke::new(1.5_f32, p.accent);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    let radius = egui::CornerRadius::same(6);
    let w = &mut v.widgets;
    for (state, fill, border) in [
        (&mut w.noninteractive, p.surface, p.border),
        (&mut w.inactive, p.surface, p.border),
        (&mut w.hovered, p.hover, p.accent),
        (&mut w.active, p.selected, p.accent),
        (&mut w.open, p.hover, p.border),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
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
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            s.spacing.interact_size.y = 30.0;
            s.spacing.window_margin = egui::Margin::same(20);
            s.text_styles = [
                (TextStyle::Heading, FontId::new(24.0, semibold())),
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(13.5)),
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Monospace, FontId::monospace(13.0)),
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

#[cfg(test)]
mod tests {
    use super::*;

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
