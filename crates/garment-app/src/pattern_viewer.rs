//! Lightweight 2D viewer for the starter pattern template.
use eframe::egui;
use garment_pattern::{basic_tshirt_m, PatternPiece};

pub fn show(ui: &mut egui::Ui, selected: &mut usize) {
    let template = basic_tshirt_m();
    ui.heading("Pattern Viewer");
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{} · Size {} · v{}", template.name, template.size, template.version));
        ui.label("Satuan: mm");
        ui.label("Draft geometry");
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_min_width(150.0);
            ui.strong("Komponen pola");
            for (index, piece) in template.pieces.iter().enumerate() {
                if ui.selectable_label(*selected == index, &piece.name).clicked() {
                    *selected = index;
                }
            }
            ui.add_space(12.0);
            ui.label("5 komponen");
        });
        ui.separator();
        ui.vertical(|ui| {
            let index = (*selected).min(template.pieces.len() - 1);
            *selected = index;
            let piece = &template.pieces[index];
            ui.strong(&piece.name);
            ui.label("Tampilan outline 2D · proporsi berdasarkan koordinat mm");
            let available = ui.available_size();
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(available.x.max(300.0), available.y.max(280.0)),
                egui::Sense::hover(),
            );
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(248, 249, 251));
            draw_piece(&painter, rect.shrink(28.0), piece);
        });
    });
}

fn draw_piece(painter: &egui::Painter, rect: egui::Rect, piece: &PatternPiece) {
    let Some((min, max)) = piece.bounds() else { return };
    let width = (max.x - min.x).max(1.0);
    let height = (max.y - min.y).max(1.0);
    let scale = (rect.width() / width).min(rect.height() / height).max(0.01);
    let drawn = egui::vec2(width * scale, height * scale);
    let origin = rect.center() - drawn * 0.5;
    let points: Vec<egui::Pos2> = piece.outline.iter().map(|p| {
        egui::pos2(origin.x + (p.x - min.x) * scale, origin.y + (p.y - min.y) * scale)
    }).collect();
    painter.add(egui::Shape::convex_polygon(
        points,
        egui::Color32::from_rgb(221, 233, 247),
        egui::Stroke::new(2.0, egui::Color32::from_rgb(57, 91, 132)),
    ));
    painter.text(
        rect.left_top() + egui::vec2(4.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!("{:.0} × {:.0} mm", width, height),
        egui::FontId::proportional(12.0),
        egui::Color32::from_rgb(85, 92, 102),
    );
}
