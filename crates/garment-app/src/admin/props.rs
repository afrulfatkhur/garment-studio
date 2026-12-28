//! Kampuh per sisi, notch, grainline, dan anotasi komponen terpilih.
use crate::{icons::Icon, theme, widgets};
use eframe::egui;
use garment_pattern::{geometry, Notch, NotchKind, Piece};

fn cm(ui: &mut egui::Ui, label: &str, mm: &mut f64) {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        let mut value = *mm / 10.0;
        let field = egui::DragValue::new(&mut value)
            .range(0.0..=5.0)
            .speed(0.05)
            .max_decimals(2)
            .suffix(" cm");
        if ui.add(field).labelled_by(l.id).changed() {
            *mm = value * 10.0;
        }
    });
}

pub fn allowance(ui: &mut egui::Ui, piece: &mut Piece, i: usize) {
    cm(ui, "Semua sisi", &mut piece.seam_allowance);
    let Some(edge) = piece.outline.get(i).map(|v| v.edge.clone()) else {
        return;
    };
    let mut own = piece.allowances.contains_key(&edge);
    if ui
        .checkbox(&mut own, format!("Khusus sisi \"{edge}\""))
        .changed()
    {
        if own {
            piece.allowances.insert(edge.clone(), piece.seam_allowance);
        } else {
            piece.allowances.remove(&edge);
        }
    }
    if let Some(width) = piece.allowances.get_mut(&edge) {
        cm(ui, "Lebar sisi ini", width);
    }
    widgets::muted(ui, "Pilih sisi lewat alat Edit titik.");
    if geometry::self_intersects(&piece.cut_line()) {
        let color = theme::palette(ui).warning;
        widgets::note(ui, Icon::Warning, "Garis potong saling berpotongan.", color);
    }
}

pub fn notches(ui: &mut egui::Ui, piece: &mut Piece, edge: &str) {
    if widgets::button(ui, Icon::Plus, &format!("Notch di sisi {edge}")).clicked() {
        piece.notches.push(Notch {
            edge: edge.into(),
            t: 0.5,
            kind: NotchKind::Single,
        });
    }
    let mut remove = None;
    for (i, notch) in piece.notches.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(&notch.edge);
            let mut percent = notch.t * 100.0;
            let field = egui::DragValue::new(&mut percent)
                .range(0.0..=100.0)
                .max_decimals(1)
                .suffix(" %");
            if ui
                .add(field)
                .on_hover_text("Posisi sepanjang sisi")
                .changed()
            {
                notch.t = percent / 100.0;
            }
            let label = |k| match k {
                NotchKind::Single => "Tunggal",
                NotchKind::Double => "Ganda",
                NotchKind::Special => "Khusus",
            };
            egui::ComboBox::from_id_salt(("notch", i))
                .width(70.0)
                .selected_text(label(notch.kind))
                .show_ui(ui, |ui| {
                    for k in [NotchKind::Single, NotchKind::Double, NotchKind::Special] {
                        ui.selectable_value(&mut notch.kind, k, label(k));
                    }
                });
            if widgets::icon_button(ui, Icon::Trash, "Hapus notch", true, false).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        piece.notches.remove(i);
    }
}

pub fn grainline(ui: &mut egui::Ui, piece: &mut Piece) {
    let Some([a, b]) = piece.grainline else {
        if widgets::button(ui, Icon::Plus, "Grainline").clicked() {
            super::add_grainline(piece);
        }
        return;
    };
    let old = (b.x - a.x).atan2(b.y - a.y).to_degrees();
    let mut angle = old;
    ui.horizontal(|ui| {
        let l = ui.label("Sudut dari vertikal");
        ui.add(egui::DragValue::new(&mut angle).suffix("°").max_decimals(1))
            .labelled_by(l.id);
    });
    if (angle - old).abs() > 1e-6 {
        let mid = a.lerp(b, 0.5);
        let half = a.distance(b) / 2.0;
        let (s, c) = angle.to_radians().sin_cos();
        piece.grainline = Some([
            geometry::pt(mid.x - s * half, mid.y - c * half),
            geometry::pt(mid.x + s * half, mid.y + c * half),
        ]);
    }
    widgets::muted(ui, "Geser lewat kedua ujungnya di kanvas.");
    if widgets::button(ui, Icon::Trash, "Hapus grainline").clicked() {
        piece.grainline = None;
    }
}

pub fn annotation(ui: &mut egui::Ui, piece: &mut Piece, size: &str) {
    ui.label(format!("Ukuran: {size}"));
    ui.horizontal(|ui| {
        let l = ui.label("Jumlah potong");
        ui.add(egui::DragValue::new(&mut piece.quantity).range(1..=999))
            .labelled_by(l.id);
    });
    ui.horizontal(|ui| {
        let l = ui.label("Nomor komponen");
        ui.text_edit_singleline(&mut piece.code).labelled_by(l.id);
    });
    ui.horizontal(|ui| {
        let l = ui.label("Keterangan kain");
        ui.text_edit_singleline(&mut piece.material)
            .labelled_by(l.id);
    });
}
