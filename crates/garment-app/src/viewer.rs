//! Viewer baca-saja: rel alat, dok komponen dan properti, serta kanvas.
use crate::{
    canvas::{layout, shifted, Canvas},
    icons::Icon,
    status_bar,
    toolbar::{self, item, unavailable, Item, Tool},
    widgets::{self, Size},
};
use eframe::egui;
use garment_pattern::{geometry, Piece, Template};

#[derive(Default)]
pub struct Viewer {
    canvas: Canvas,
    selected: Option<usize>,
    /// Komponen yang disembunyikan (indeks).
    hidden: std::collections::HashSet<usize>,
}

/// Alat artwork dan 3D yang belum ada; ditampilkan nonaktif dengan alasannya.
fn planned() -> [Vec<Item<Tool>>; 2] {
    macro_rules! later {
        ($icon:ident, $name:literal) => {
            unavailable(
                Icon::$icon,
                concat!($name, " — belum tersedia di versi ini"),
            )
        };
    }
    [
        vec![
            later!(SelectArtwork, "Pilih artwork"),
            later!(ImportImage, "Impor gambar"),
            later!(MoveArtwork, "Pindahkan artwork"),
            later!(Scale, "Skala"),
            later!(Rotate, "Putar artwork"),
            later!(Text, "Teks"),
            later!(Rectangle, "Persegi"),
            later!(Ellipse, "Elips"),
            later!(Fill, "Warna isian"),
        ],
        vec![
            later!(Orbit, "Putar kamera 3D"),
            later!(CameraPan, "Geser kamera 3D"),
            later!(CameraZoom, "Zoom kamera 3D"),
            later!(CameraReset, "Atur ulang kamera"),
            later!(ViewFront, "Tampak depan"),
            later!(ViewBack, "Tampak belakang"),
        ],
    ]
}

impl Viewer {
    /// `project` menambahkan kelompok artwork dan 3D pada rel.
    pub fn rail(&mut self, ctx: &egui::Context, project: bool) {
        let tool = self.canvas.tool;
        let mut groups = vec![vec![
            item(Icon::Select, "Pilih komponen", Tool::Select).active(tool == Tool::Select),
            unavailable(Icon::Node, "Edit titik — hanya di Pattern Designer"),
            unavailable(Icon::Move, "Pindahkan komponen — hanya di Pattern Designer"),
            item(
                Icon::Pan,
                "Geser kanvas (juga Spasi+seret / tombol tengah)",
                Tool::Pan,
            )
            .active(tool == Tool::Pan),
            item(
                Icon::Zoom,
                "Zoom: klik / Shift+klik (juga roda mouse)",
                Tool::Zoom,
            )
            .active(tool == Tool::Zoom),
            unavailable(Icon::Measure, "Ukur — belum tersedia; lihat dok Pengukuran"),
        ]];
        if project {
            groups.extend(planned());
        }
        if let Some(chosen) = toolbar::rail(ctx, &groups) {
            self.canvas.tool = chosen;
        }
    }

    /// Kontrol toolbar atas untuk kanvas dan komponen terpilih.
    pub fn controls(&mut self, ui: &mut egui::Ui, template: &Template) {
        if let Some((i, piece)) = self
            .selected
            .and_then(|i| template.pieces.get(i).map(|p| (i, p)))
        {
            let (lo, hi) = piece.bounds();
            widgets::muted(
                ui,
                format!(
                    "L {:.1} cm   T {:.1} cm",
                    (hi.x - lo.x) / 10.0,
                    (hi.y - lo.y) / 10.0
                ),
            );
            self.visibility(ui, i, Size::Bar);
            ui.separator();
        }
        if widgets::icon_button(ui, Icon::ZoomOut, "Perkecil", true, false).clicked() {
            self.canvas.zoom_step = Some(0.8);
        }
        if widgets::icon_button(ui, Icon::ZoomIn, "Perbesar", true, false).clicked() {
            self.canvas.zoom_step = Some(1.25);
        }
        if widgets::icon_button(ui, Icon::Fit, "Paskan semua", true, false).clicked() {
            self.canvas.fit();
        }
        ui.separator();
        ui.menu_button("Tampilan", |ui| {
            ui.checkbox(&mut self.canvas.grid, "Grid");
            ui.checkbox(&mut self.canvas.grid_cm, "Satuan cm");
            ui.checkbox(&mut self.canvas.rulers, "Penggaris");
            ui.checkbox(&mut self.canvas.names, "Nama bagian");
            ui.checkbox(&mut self.canvas.dimensions, "Dimensi");
        });
    }

    fn visibility(&mut self, ui: &mut egui::Ui, i: usize, size: Size) {
        let visible = !self.hidden.contains(&i);
        let (icon, tip) = if visible {
            (Icon::Eye, "Sembunyikan komponen")
        } else {
            (Icon::EyeOff, "Tampilkan komponen")
        };
        if widgets::tool_button(ui, size, icon, tip, true, false).clicked()
            && !self.hidden.remove(&i)
        {
            self.hidden.insert(i);
        }
    }

    /// Dok kanan. `header` menggambar bagian project di paling atas.
    pub fn dock(
        &mut self,
        ctx: &egui::Context,
        template: Option<&Template>,
        header: impl FnOnce(&mut egui::Ui),
    ) {
        egui::SidePanel::right("properties")
            .default_width(260.0)
            .width_range(220.0..=380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        header(ui);
                        let Some(template) = template else { return };
                        widgets::section(ui, "Informasi pola", false, |ui| {
                            ui.label(format!("{} {}", template.name, template.size));
                            widgets::muted(
                                ui,
                                format!("{} · versi {}", template.category, template.version),
                            );
                        });
                        widgets::section(ui, "Komponen pola", true, |ui| {
                            for (i, piece) in template.pieces.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    self.visibility(ui, i, Size::Small);
                                    if ui
                                        .selectable_label(self.selected == Some(i), &piece.name)
                                        .clicked()
                                    {
                                        self.selected = Some(i);
                                    }
                                });
                            }
                        });
                        match self.selected.and_then(|i| template.pieces.get(i)) {
                            Some(piece) => properties(ui, piece),
                            None => widgets::muted(ui, "Klik komponen untuk melihat ukurannya."),
                        }
                    });
            });
    }

    pub fn status(&self, ui: &mut egui::Ui) {
        if let Some(p) = self.canvas.cursor {
            widgets::muted(ui, format!("X {:.1}  Y {:.1} mm", p.x, p.y));
            ui.separator();
        }
        if let Some(zoom) = self.canvas.zoom_percent() {
            widgets::muted(ui, format!("Zoom {zoom:.0}%"));
            ui.separator();
        }
        let unit = if self.canvas.grid_cm { "cm" } else { "mm" };
        let grid = if self.canvas.grid { "aktif" } else { "mati" };
        widgets::muted(ui, format!("Satuan {unit} · Grid {grid}"));
    }

    pub fn status_left(&self, ui: &mut egui::Ui, template: &Template) {
        status_bar::field(ui, self.canvas.tool.name());
        let piece = self.selected.and_then(|i| template.pieces.get(i));
        status_bar::field(
            ui,
            piece.map_or("Tidak ada komponen dipilih", |p| p.name.as_str()),
        );
        widgets::muted(ui, self.canvas.tool.hint());
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui, template: &Template) {
        let shifts = layout(&template.pieces);
        let shown: Vec<usize> = (0..template.pieces.len())
            .filter(|i| !self.hidden.contains(i))
            .collect();
        let items: Vec<_> = shown
            .iter()
            .map(|&i| (&template.pieces[i], shifts[i]))
            .collect();
        let selected = shown.iter().position(|&i| self.selected == Some(i));
        let frame = self.canvas.show(ui, &items, selected, &[]);
        if frame.response.clicked() && self.canvas.tool == Tool::Select {
            if let Some(at) = frame.response.interact_pointer_pos() {
                let world = frame.world(at);
                let hit = items.iter().position(|(p, shift)| {
                    let poly: Vec<_> = p
                        .polygon()
                        .into_iter()
                        .map(|q| shifted(q, *shift))
                        .collect();
                    geometry::contains(&poly, world)
                });
                self.selected = hit.map(|i| shown[i]);
            }
        }
    }
}

fn properties(ui: &mut egui::Ui, piece: &Piece) {
    let poly = piece.polygon();
    let (lo, hi) = piece.bounds();
    widgets::section(ui, "Properti", true, |ui| {
        ui.strong(&piece.name);
        ui.label(format!("Kampuh {:.0} mm", piece.seam_allowance));
        ui.label(format!("Bahan: {}", piece.material));
    });
    widgets::section(ui, "Pengukuran", true, |ui| {
        ui.label(format!(
            "{:.1} × {:.1} cm",
            (hi.x - lo.x) / 10.0,
            (hi.y - lo.y) / 10.0
        ));
        ui.label(format!(
            "Luas {:.0} cm²",
            geometry::signed_area(&poly).abs() / 100.0
        ));
        egui::CollapsingHeader::new("Panjang sisi")
            .default_open(false)
            .show(ui, |ui| {
                for v in &piece.outline {
                    let length = piece.edge_length(&v.edge).unwrap_or(0.0);
                    ui.label(format!("{}: {:.1} cm", v.edge, length / 10.0));
                }
            });
    });
}
