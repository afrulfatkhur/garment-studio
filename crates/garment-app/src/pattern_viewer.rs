//! Integrated garment workspace with pattern layout and an inspection panel.
use eframe::egui;
use garment_pattern::{basic_tshirt_m, PatternPiece};

pub fn show(
    ui: &mut egui::Ui,
    selected: &mut usize,
    zoom: &mut f32,
    pan: &mut egui::Vec2,
    show_grid: &mut bool,
    show_labels: &mut bool,
    show_dimensions: &mut bool,
    visible: &mut [bool; 5],
    preview_3d: &mut bool,
) {
    let template = basic_tshirt_m();
    *selected = (*selected).min(template.pieces.len().saturating_sub(1));
    ui.horizontal(|ui| {
        ui.heading("Garment Workspace");
        ui.separator();
        ui.label(format!("{} · Size {} · v{}", template.name, template.size, template.version));
        ui.label("Draft geometry · mm");
    });
    ui.separator();

    let full = ui.available_size();
    let left_w = 170.0_f32.min((full.x * 0.18).max(135.0));
    let right_w = 225.0_f32.min((full.x * 0.24).max(190.0));
    let center_w = (full.x - left_w - right_w - 20.0).max(240.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(left_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.heading("Library");
            ui.separator();
            ui.collapsing("GARMENT", |ui| {
                ui.label("Basic T-Shirt");
                ui.label("Size M · Version 1");
                ui.label("Unit: millimeter");
            });
            ui.collapsing("PATTERN PIECES", |ui| {
                for (i, piece) in template.pieces.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut visible[i], "");
                        if ui.selectable_label(*selected == i, &piece.name).clicked() {
                            *selected = i;
                        }
                    });
                }
            });
            ui.collapsing("MATERIALS", |ui| {
                ui.label("Fabric library");
                ui.label("Material properties");
            });
            ui.collapsing("ARTWORK", |ui| {
                ui.label("Artwork library");
                ui.label("Placement tools (next)");
            });
            ui.collapsing("TRIMS", |ui| {
                ui.label("Collar");
                ui.label("Labels and details");
            });
            ui.separator();
            ui.label(format!("{} / 5 visible", visible.iter().filter(|v| **v).count()));
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(center_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.heading("2D Pattern");
                ui.separator();
                ui.small("Layout workspace");
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("−").clicked() { *zoom = (*zoom - 0.1).max(0.4); }
                if ui.button("+").clicked() { *zoom = (*zoom + 0.1).min(3.0); }
                ui.label(format!("{:.0}%", *zoom * 100.0));
                ui.checkbox(show_grid, "Grid");
                ui.checkbox(show_labels, "Labels");
                ui.checkbox(show_dimensions, "Dimensions");
                if ui.button("Fit / Reset").clicked() {
                    *zoom = 1.0;
                    *pan = egui::Vec2::ZERO;
                }
            });
            let (rect, response) = ui.allocate_exact_size(egui::vec2(center_w, (full.y - 76.0).max(240.0)), egui::Sense::drag());
            if response.dragged() { *pan += response.drag_delta(); }
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 0.0 { *zoom = (*zoom + scroll * 0.001).clamp(0.4, 3.0); }
            }
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 5.0, egui::Color32::from_rgb(24, 27, 32));
            if *show_grid { draw_grid(&painter, rect, *zoom); }
            let mut content = rect.shrink(22.0);
            content.set_center(content.center() + *pan);
            content.set_width(content.width() * *zoom);
            content.set_height(content.height() * *zoom);
            draw_all_pieces(&painter, content, &template.pieces, *selected, visible, *show_labels, *show_dimensions);
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(right_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.heading("Inspector");
            ui.horizontal(|ui| {
                if ui.selectable_label(!*preview_3d, "2D").clicked() { *preview_3d = false; }
                if ui.selectable_label(*preview_3d, "3D").clicked() { *preview_3d = true; }
            });
            ui.separator();
            let piece = &template.pieces[*selected];
            ui.strong(&piece.name);
            ui.label(format!("ID: {}", piece.id));
            if let Some((min, max)) = piece.bounds() {
                ui.label(format!("Width: {:.1} mm", max.x - min.x));
                ui.label(format!("Height: {:.1} mm", max.y - min.y));
            }
            ui.label(format!("Area: {:.0} mm²", piece.area_mm2()));
            ui.label(format!("Vertices: {}", piece.outline.len()));
            ui.separator();
            ui.strong("Outline points");
            egui::ScrollArea::vertical().max_height((full.y - 220.0).max(100.0)).show(ui, |ui| {
                for (i, point) in piece.outline.iter().enumerate() {
                    ui.label(format!("P{}   X {:>7.1}   Y {:>7.1}", i + 1, point.x, point.y));
                }
            });
            ui.separator();
            if *preview_3d {
                ui.label("3D preview");
                let (r, _) = ui.allocate_exact_size(egui::vec2(right_w - 8.0, 150.0), egui::Sense::hover());
                let p = ui.painter_at(r);
                p.rect_filled(r, 4.0, egui::Color32::from_rgb(238, 240, 243));
                draw_garment_placeholder(&p, r.shrink(10.0));
                ui.small("Placeholder · simulation belum aktif");
            } else {
                ui.label("2D inspection aktif");
                ui.small("Pilih komponen di Library untuk melihat dimensinya.");
            }
        });
    });
}

fn draw_grid(p: &egui::Painter, rect: egui::Rect, zoom: f32) {
    let step = (20.0 * zoom).clamp(10.0, 50.0);
    let color = egui::Color32::from_gray(53);
    let mut x = rect.left();
    while x <= rect.right() {
        p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], egui::Stroke::new(0.5, color));
        x += step;
    }
    let mut y = rect.top();
    while y <= rect.bottom() {
        p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], egui::Stroke::new(0.5, color));
        y += step;
    }
}

fn draw_all_pieces(p: &egui::Painter, rect: egui::Rect, pieces: &[PatternPiece], selected: usize, visible: &[bool; 5], labels: bool, dimensions: bool) {
    let slots = [
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.04,rect.top()+rect.height()*0.04),egui::pos2(rect.left()+rect.width()*0.48,rect.top()+rect.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.52,rect.top()+rect.height()*0.04),egui::pos2(rect.left()+rect.width()*0.96,rect.top()+rect.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.03,rect.top()+rect.height()*0.63),egui::pos2(rect.left()+rect.width()*0.27,rect.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.29,rect.top()+rect.height()*0.63),egui::pos2(rect.left()+rect.width()*0.53,rect.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.56,rect.top()+rect.height()*0.66),egui::pos2(rect.right()-4.0,rect.bottom()-4.0)),
    ];
    for (i, piece) in pieces.iter().enumerate() {
        if visible[i] { draw_piece(p, slots[i], piece, i == selected, labels, dimensions); }
    }
}

fn draw_piece(p: &egui::Painter, rect: egui::Rect, piece: &PatternPiece, selected: bool, labels: bool, dimensions: bool) {
    let Some((min, max)) = piece.bounds() else { return };
    let width = (max.x - min.x).max(1.0);
    let height = (max.y - min.y).max(1.0);
    let scale = (rect.width()/width).min(rect.height()/height).max(0.001);
    let size = egui::vec2(width*scale,height*scale);
    let origin = rect.center()-size*0.5;
    let pts: Vec<egui::Pos2> = piece.outline.iter().map(|v| egui::pos2(origin.x+(v.x-min.x)*scale,origin.y+(v.y-min.y)*scale)).collect();
    let fill = if selected { egui::Color32::from_rgb(102,153,205) } else { egui::Color32::from_rgb(205,216,229) };
    let stroke = if selected { egui::Color32::from_rgb(150,195,245) } else { egui::Color32::from_rgb(125,145,166) };
    p.add(egui::Shape::convex_polygon(pts,fill,egui::Stroke::new(1.8,stroke)));
    if labels {
        p.text(egui::pos2(rect.center().x,rect.bottom()-2.0),egui::Align2::CENTER_BOTTOM,&piece.name,egui::FontId::proportional(11.0),egui::Color32::WHITE);
    }
    if dimensions {
        p.text(egui::pos2(rect.center().x,rect.top()+2.0),egui::Align2::CENTER_TOP,format!("{:.0} × {:.0} mm",width,height),egui::FontId::proportional(10.0),egui::Color32::LIGHT_GRAY);
    }
}

fn draw_garment_placeholder(p: &egui::Painter, rect: egui::Rect) {
    let w=rect.width()*0.62; let h=rect.height()*0.78;
    let left=rect.center().x-w*0.5; let top=rect.center().y-h*0.48;
    let pts=[
        egui::pos2(left+w*0.28,top),egui::pos2(left+w*0.05,top+h*0.12),
        egui::pos2(left,top+h*0.34),egui::pos2(left+w*0.16,top+h*0.42),
        egui::pos2(left+w*0.23,top+h*0.29),egui::pos2(left+w*0.23,top+h),
        egui::pos2(left+w*0.77,top+h),egui::pos2(left+w*0.77,top+h*0.29),
        egui::pos2(left+w*0.84,top+h*0.42),egui::pos2(left+w,top+h*0.34),
        egui::pos2(left+w*0.95,top+h*0.12),egui::pos2(left+w*0.72,top),
        egui::pos2(rect.center().x+w*0.13,top+h*0.10),egui::pos2(rect.center().x,top+h*0.17),
        egui::pos2(rect.center().x-w*0.13,top+h*0.10),
    ];
    p.add(egui::Shape::convex_polygon(pts.to_vec(),egui::Color32::from_rgb(193,199,207),egui::Stroke::new(2.0,egui::Color32::from_rgb(105,116,129))));
}
