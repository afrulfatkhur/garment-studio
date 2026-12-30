//! Rel alat vertikal, bingkai toolbar, dan alat kanvas.
use crate::{
    icons::Icon,
    theme,
    widgets::{self, Size},
};
use eframe::egui;

/// Alat yang menentukan arti klik dan seretan di kanvas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Node,
    Pan,
    Zoom,
    Rect,
    Rounded,
    Ellipse,
    Circle,
    Polygon,
    Line,
    Polyline,
    Pencil,
    Pen,
    Scale,
    Rotate,
    Sew,
    SewFree,
    SewEdit,
}

impl Tool {
    pub fn sews(self) -> bool {
        matches!(self, Tool::Sew | Tool::SewFree | Tool::SewEdit)
    }

    /// Alat yang membuat bentuk baru.
    pub fn draws(self) -> bool {
        use Tool::*;
        matches!(
            self,
            Rect | Rounded | Ellipse | Circle | Polygon | Line | Polyline | Pencil | Pen
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Pilih komponen",
            Tool::Node => "Edit titik",
            Tool::Pan => "Geser kanvas",
            Tool::Zoom => "Zoom",
            Tool::Rect => "Persegi",
            Tool::Rounded => "Persegi bulat",
            Tool::Ellipse => "Elips",
            Tool::Circle => "Lingkaran",
            Tool::Polygon => "Poligon",
            Tool::Line => "Garis",
            Tool::Polyline => "Polyline",
            Tool::Pencil => "Pensil",
            Tool::Pen => "Pena Bezier",
            Tool::Scale => "Skala",
            Tool::Rotate => "Rotasi",
            Tool::Sew => "Jahit segmen",
            Tool::SewFree => "Jahit bebas",
            Tool::SewEdit => "Edit jahitan",
        }
    }

    /// Petunjuk singkat untuk status bar.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Select => "Klik memilih · Shift+klik pilih banyak · seret menggeser · kotak kecil mengubah ukuran",
            Tool::Node => {
                "Seret simpul/handle · Shift+klik multi-select · klik sisi menyisipkan simpul"
            }
            Tool::Pan => "Seret untuk menggeser · roda mouse untuk zoom",
            Tool::Zoom => "Klik untuk memperbesar · Shift+klik untuk memperkecil",
            Tool::Rect | Tool::Rounded | Tool::Ellipse | Tool::Circle => {
                "Seret untuk menggambar · Shift proporsional · Ctrl dari tengah · Esc batal"
            }
            Tool::Line => "Seret di dalam komponen · Shift sudut 45° · Ctrl dari tengah",
            Tool::Polygon | Tool::Polyline => {
                "Klik menambah titik · Enter / klik ganda selesai · Esc batal"
            }
            Tool::Pencil => "Seret bebas · akhiri di titik awal untuk menutup bentuk",
            Tool::Pen => "Klik / seret menambah jangkar · klik jangkar pertama atau Enter menutup",
            Tool::Scale => "Atur ukuran di dok kanan, lalu Terapkan skala",
            Tool::Sew => {
                "Klik sisi A lalu sisi B · Shift+klik menambah ruas · Backspace mundur · Esc batal"
            }
            Tool::SewFree => {
                "Klik awal & akhir sisi A, lalu awal & akhir sisi B · Shift = tambah ruas · Ctrl = arah panjang"
            }
            Tool::SewEdit => "Klik jahitan · seret ujung ruas · Delete menghapus jahitan",
            Tool::Rotate => "Seret untuk memutar · Shift snap 15° · seret pivot untuk memindahkan",
        }
    }
}

pub struct Item<A> {
    icon: Icon,
    tip: &'static str,
    /// `None` = belum tersedia atau tidak berlaku sekarang.
    action: Option<A>,
    active: bool,
    /// Pilihan yang muncul ke samping bila alat ditekan.
    flyout: Vec<(A, &'static str)>,
}

pub fn item<A>(icon: Icon, tip: &'static str, action: A) -> Item<A> {
    Item {
        icon,
        tip,
        action: Some(action),
        active: false,
        flyout: Vec::new(),
    }
}

/// Alat nonaktif; `tip` wajib menjelaskan alasannya.
pub fn unavailable<A>(icon: Icon, tip: &'static str) -> Item<A> {
    Item {
        icon,
        tip,
        action: None,
        active: false,
        flyout: Vec::new(),
    }
}

impl<A> Item<A> {
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
}

/// Satu tombol berisi banyak pilihan: tekan (tahan), lalu lepas di atas pilihannya atau klik.
pub fn menu<A>(icon: Icon, tip: &'static str, flyout: Vec<(A, &'static str)>) -> Item<A> {
    Item {
        icon,
        tip,
        action: None,
        active: false,
        flyout,
    }
}

/// Lama tahan sampai daftar pilihan muncul tanpa harus melepas tombol.
const HOLD: f64 = 0.25;

fn show_flyout<A: Copy>(
    ui: &mut egui::Ui,
    button: &egui::Response,
    entries: &[(A, &'static str)],
) -> Option<A> {
    // Tanda segitiga kecil: tombol ini menyimpan pilihan lain.
    let corner = button.rect.right_bottom() - egui::vec2(3.0, 3.0);
    let color = ui.visuals().text_color();
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            corner,
            corner - egui::vec2(6.0, 0.0),
            corner - egui::vec2(0.0, 6.0),
        ],
        color,
        egui::Stroke::NONE,
    ));
    let id = button.id.with("flyout");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if button.clicked() {
        open = true;
    }
    if button.is_pointer_button_down_on() {
        let held = ui.input(|i| i.time - i.pointer.press_start_time().unwrap_or(i.time));
        if held >= HOLD {
            open = true;
        } else {
            ui.ctx().request_repaint();
        }
    }
    let mut chosen = None;
    if open {
        let (released, pressed, pointer, escape) = ui.input(|i| {
            (
                i.pointer.any_released(),
                i.pointer.any_pressed(),
                i.pointer.interact_pos(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(button.rect.right_top() + egui::vec2(6.0, 0.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(190.0);
                    for &(action, label) in entries {
                        let size = egui::vec2(ui.available_width(), 26.0);
                        let row = ui.add(egui::Button::new(label).min_size(size));
                        // Lepas di atas baris setelah menahan tombol kamera.
                        let dropped = released && pointer.is_some_and(|p| row.rect.contains(p));
                        if row.clicked() || dropped {
                            chosen = Some(action);
                        }
                    }
                });
            });
        let outside = pressed
            && pointer.is_some_and(|p| !area.response.rect.contains(p) && !button.rect.contains(p));
        if chosen.is_some() || outside || escape {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, open));
    chosen
}

/// Bingkai toolbar, menu, dan status bar.
pub fn frame(ctx: &egui::Context) -> egui::Frame {
    let p = theme::of(ctx.style().visuals.dark_mode);
    egui::Frame::new()
        .fill(p.toolbar)
        .inner_margin(egui::Margin::symmetric(6, 3))
}

/// Toolbar kontekstual di atas ruang kerja.
pub fn context_bar<R>(ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::TopBottomPanel::top("context")
        .frame(frame(ctx))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_min_height(Size::Bar.metrics().0);
                ui.spacing_mut().item_spacing.x = 4.0;
                add(ui)
            })
            .inner
        })
        .inner
}

/// Rel alat di kiri. Menjadi dua kolom bila jendela terlalu pendek.
pub fn rail<A: Copy>(ctx: &egui::Context, groups: &[Vec<Item<A>>]) -> Option<A> {
    const GAP: f32 = 2.0;
    let side = Size::Tool.metrics().0;
    let count: usize = groups.iter().map(Vec::len).sum();
    let needed = count as f32 * (side + GAP) + groups.len() as f32 * 9.0;
    // Kira-kira tinggi menu, toolbar, dan status bar.
    let columns = if needed > ctx.screen_rect().height() - 160.0 {
        2
    } else {
        1
    };
    let width = columns as f32 * side + (columns - 1) as f32 * GAP;
    let mut chosen = None;
    egui::SidePanel::left("tools")
        .exact_width(width + 8.0)
        .resizable(false)
        .frame(frame(ctx).inner_margin(egui::Margin::symmetric(4, 4)))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                for (g, group) in groups.iter().enumerate() {
                    if g > 0 {
                        ui.separator();
                    }
                    for row in group.chunks(columns) {
                        ui.horizontal(|ui| {
                            for item in row {
                                let response = widgets::tool_button(
                                    ui,
                                    Size::Tool,
                                    item.icon,
                                    item.tip,
                                    item.action.is_some() || !item.flyout.is_empty(),
                                    item.active,
                                );
                                if !item.flyout.is_empty() {
                                    if let Some(action) = show_flyout(ui, &response, &item.flyout) {
                                        chosen = Some(action);
                                    }
                                } else if response.clicked() {
                                    chosen = item.action;
                                }
                            }
                        });
                    }
                }
            });
        });
    chosen
}
