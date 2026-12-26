//! Integrated garment workspace: pattern pieces together, library sidebar and preview panel.
use eframe::egui;
use garment_pattern::{basic_tshirt_m, PatternPiece};

pub fn show(ui: &mut egui::Ui, selected: &mut usize, zoom: &mut f32, pan: &mut egui::Vec2, show_grid: &mut bool) {
    let template = basic_tshirt_m();
    ui.horizontal(|ui| {
        ui.heading("Garment Workspace");
        ui.separator();
        ui.label(format!("{} · Size {} · v{}", template.name, template.size, template.version));
        ui.label("Draft pattern · mm");
    });
    ui.separator();

    let full = ui.available_size();
    let left_w = 190.0_f32.min((full.x * 0.22).max(150.0));
    let right_w = 260.0_f32.min((full.x * 0.28).max(210.0));
    let center_w = (full.x - left_w - right_w - 16.0).max(260.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, full.y),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.heading("Library");
                ui.separator();
                ui.collapsing("GARMENT", |ui| {
                    ui.label("Basic T-Shirt");
                    ui.label("Size M");
                    ui.label("Version 1");
                });
                ui.collapsing("PATTERN PIECES", |ui| {
                    for (i, piece) in template.pieces.iter().enumerate() {
                        if ui.selectable_label(*selected == i, &piece.name).clicked() {
                            *selected = i;
                        }
                    }
                });
                ui.collapsing("MATERIALS", |ui| {
                    ui.label("Fabric");
                    ui.label("Artwork");
                    ui.label("Trims");
                });
                ui.add_space(8.0);
                ui.label("5 pattern pieces");
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(center_w, full.y),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.horizontal(|ui| {
                    ui.heading("2D Pattern");
                    ui.separator();
                    ui.label("All pieces · layout view");
                });
                ui.horizontal(|ui| {
                    if ui.button("−").clicked() { *zoom = (*zoom - 0.1).max(0.5); }
                    ui.label(format!("{:.0}%", *zoom * 100.0));
                    if ui.button("+").clicked() { *zoom = (*zoom + 0.1).min(2.5); }
                    ui.checkbox(show_grid, "Grid");
                    if ui.button("Reset").clicked() {
                        *zoom = 1.0;
                        *pan = egui::Vec2::ZERO;
                    }
                    ui.small("Scroll: zoom · Drag: pan");
                });
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(center_w, (full.y - 92.0).max(260.0)),
                    egui::Sense::drag(),
                );
                if response.dragged() { *pan += response.drag_delta(); }
                if response.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.0 { *zoom = (*zoom + scroll * 0.001).clamp(0.5, 2.5); }
                }
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 5.0, egui::Color32::from_rgb(24, 27, 32));
                if *show_grid { draw_grid(&painter, rect, *zoom); }
                let mut content = rect.shrink(18.0);
                content.set_center(content.center() + *pan);
                content.set_width(content.width() * *zoom);
                content.set_height(content.height() * *zoom);
                draw_all_pieces(&painter, content, &template.pieces, *selected);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, full.y),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.heading("Preview");
                ui.separator();
                ui.horizontal(|ui| {
                    ui.selectable_label(true, "3D");
                    ui.selectable_label(false, "2D");
                });
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(right_w, (full.y - 80.0).max(240.0)),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 5.0, egui::Color32::from_rgb(238, 240, 243));
                draw_garment_placeholder(&painter, rect.shrink(18.0));
                ui.label("3D simulation belum aktif");
                ui.small("Preview ini sementara berupa ilustrasi 2D.");
            },
        );
    });
}

fn draw_grid(painter: &egui::Painter, rect: egui::Rect, zoom: f32) {
    let step = (24.0 * zoom).clamp(12.0, 48.0);
    let color = egui::Color32::from_gray(54);
    let mut x = rect.left();
    while x <= rect.right() {
        painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(0.5, color));
        x += step;
    }
    let mut y = rect.top();
    while y <= rect.bottom() {
        painter.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], egui::Stroke::new(0.5, color));
        y += step;
    }
}

fn draw_all_pieces(
    painter: &egui::Painter,
    rect: egui::Rect,
    pieces: &[PatternPiece],
    selected: usize,
) {
    let slots = [
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * 0.04, rect.top() + rect.height() * 0.04),
            egui::pos2(rect.left() + rect.width() * 0.48, rect.top() + rect.height() * 0.60),
        ),
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * 0.52, rect.top() + rect.height() * 0.04),
            egui::pos2(rect.left() + rect.width() * 0.96, rect.top() + rect.height() * 0.60),
        ),
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * 0.03, rect.top() + rect.height() * 0.63),
            egui::pos2(rect.left() + rect.width() * 0.27, rect.bottom() - 4.0),
        ),
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * 0.29, rect.top() + rect.height() * 0.63),
            egui::pos2(rect.left() + rect.width() * 0.53, rect.bottom() - 4.0),
        ),
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * 0.56, rect.top() + rect.height() * 0.66),
            egui::pos2(rect.right() - 4.0, rect.bottom() - 4.0),
        ),
    ];
    for (i, piece) in pieces.iter().enumerate() {
        draw_piece(painter, slots[i], piece, i == selected);
    }
}

fn draw_piece(painter: &egui::Painter, rect: egui::Rect, piece: &PatternPiece, selected: bool) {
    let Some((min, max)) = piece.bounds() else { return };
    let width = (max.x - min.x).max(1.0);
    let height = (max.y - min.y).max(1.0);
    let scale = (rect.width() / width).min(rect.height() / height).max(0.001);
    let drawn = egui::vec2(width * scale, height * scale);
    let origin = rect.center() - drawn * 0.5;
    let points: Vec<egui::Pos2> = piece.outline.iter().map(|p| {
        egui::pos2(origin.x + (p.x - min.x) * scale, origin.y + (p.y - min.y) * scale)
    }).collect();
    let fill = if selected { egui::Color32::from_rgb(102, 153, 205) } else { egui::Color32::from_rgb(205, 216, 229) };
    let stroke = if selected { egui::Color32::from_rgb(150, 195, 245) } else { egui::Color32::from_rgb(125, 145, 166) };
    painter.add(egui::Shape::convex_polygon(points, fill, egui::Stroke::new(1.8, stroke)));
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 2.0),
        egui::Align2::CENTER_BOTTOM,
        &piece.name,
        egui::FontId::proportional(11.0),
        egui::Color32::WHITE,
    );
}

fn draw_garment_placeholder(painter: &egui::Painter, rect: egui::Rect) {
    let w = rect.width() * 0.62;
    let h = rect.height() * 0.78;
    let left = rect.center().x - w * 0.5;
    let top = rect.center().y - h * 0.48;
    let p = [
        egui::pos2(left + w * 0.28, top),
        egui::pos2(left + w * 0.05, top + h * 0.12),
        egui::pos2(left, top + h * 0.34),
        egui::pos2(left + w * 0.16, top + h * 0.42),
        egui::pos2(left + w * 0.23, top + h * 0.29),
        egui::pos2(left + w * 0.23, top + h),
        egui::pos2(left + w * 0.77, top + h),
        egui::pos2(left + w * 0.77, top + h * 0.29),
        egui::pos2(left + w * 0.84, top + h * 0.42),
        egui::pos2(left + w, top + h * 0.34),
        egui::pos2(left + w * 0.95, top + h * 0.12),
        egui::pos2(left + w * 0.72, top),
        egui::pos2(rect.center().x + w * 0.13, top + h * 0.10),
        egui::pos2(rect.center().x, top + h * 0.17),
        egui::pos2(rect.center().x - w * 0.13, top + h * 0.10),
    ];
    painter.add(egui::Shape::convex_polygon(
        p.to_vec(),
        egui::Color32::from_rgb(193, 199, 207),
        egui::Stroke::new(2.0, egui::Color32::from_rgb(105, 116, 129)),
    ));
}
