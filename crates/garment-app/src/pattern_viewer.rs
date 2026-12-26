//! Integrated garment workspace and first-pass geometry editor.
use eframe::egui;
use garment_pattern::{PatternPiece, PatternTemplate, Point2};

pub fn show(
    ui: &mut egui::Ui,
    template: &mut PatternTemplate,
    selected: &mut usize,
    selected_vertex: &mut Option<usize>,
    undo: &mut Vec<PatternTemplate>,
    redo: &mut Vec<PatternTemplate>,
    zoom: &mut f32,
    pan: &mut egui::Vec2,
    show_grid: &mut bool,
    show_labels: &mut bool,
    show_dimensions: &mut bool,
    visible: &mut [bool; 5],
    preview_3d: &mut bool,
) {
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
    let right_w = 245.0_f32.min((full.x * 0.26).max(205.0));
    let center_w = (full.x - left_w - right_w - 20.0).max(240.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(left_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.heading("Library");
            ui.separator();
            ui.collapsing("GARMENT", |ui| {
                ui.label(&template.name);
                ui.label(format!("Size {} · Version {}", template.size, template.version));
                ui.label("Unit: millimeter");
            });
            ui.collapsing("PATTERN PIECES", |ui| {
                for (i, piece) in template.pieces.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut visible[i.min(4)], "");
                        if ui.selectable_label(*selected == i, &piece.name).clicked() {
                            *selected = i;
                            *selected_vertex = None;
                        }
                    });
                }
            });
            ui.collapsing("MATERIALS", |ui| { ui.label("Fabric library"); ui.label("Material properties"); });
            ui.collapsing("ARTWORK", |ui| { ui.label("Artwork library"); ui.label("Placement tools — planned"); });
            ui.collapsing("TRIMS", |ui| { ui.label("Collar"); ui.label("Labels and details"); });
            ui.separator();
            ui.label(format!("{} / {} visible", visible.iter().filter(|v| **v).count(), template.pieces.len()));
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(center_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| { ui.heading("2D Pattern"); ui.separator(); ui.small("Geometry editor"); });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Undo").on_hover_text("Ctrl+Z").clicked() {
                    if let Some(previous) = undo.pop() { redo.push(template.clone()); *template = previous; *selected_vertex = None; }
                }
                if ui.button("Redo").on_hover_text("Ctrl+Y").clicked() {
                    if let Some(next) = redo.pop() { undo.push(template.clone()); *template = next; *selected_vertex = None; }
                }
                if ui.button("−").clicked() { *zoom = (*zoom - 0.1).max(0.4); }
                if ui.button("+").clicked() { *zoom = (*zoom + 0.1).min(3.0); }
                ui.label(format!("{:.0}%", *zoom * 100.0));
                ui.checkbox(show_grid, "Grid");
                ui.checkbox(show_labels, "Labels");
                ui.checkbox(show_dimensions, "Dimensions");
                if ui.button("Reset View").clicked() { *zoom = 1.0; *pan = egui::Vec2::ZERO; }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Edit:");
                if ui.button("Add midpoint").clicked() {
                    let piece = &template.pieces[*selected];
                    if piece.outline.len() >= 3 {
                        let mut best = (0usize, 0.0f32);
                        for i in 0..piece.outline.len() {
                            let p = piece.outline[i]; let q = piece.outline[(i+1)%piece.outline.len()];
                            let d = (p.x-q.x).powi(2)+(p.y-q.y).powi(2);
                            if d > best.1 { best = (i,d); }
                        }
                        undo.push(template.clone()); redo.clear();
                        let piece = &mut template.pieces[*selected];
                        let p = piece.outline[best.0]; let q = piece.outline[(best.0+1)%piece.outline.len()];
                        piece.outline.insert(best.0+1, Point2 { x:(p.x+q.x)*0.5, y:(p.y+q.y)*0.5 });
                        *selected_vertex = Some(best.0+1);
                    }
                }
                let can_remove = template.pieces[*selected].outline.len() > 3;
                if ui.add_enabled(can_remove, egui::Button::new("Remove selected point")).clicked() {
                    if let Some(index) = *selected_vertex {
                        if index < template.pieces[*selected].outline.len() {
                            undo.push(template.clone()); redo.clear();
                            template.pieces[*selected].outline.remove(index);
                            *selected_vertex = None;
                        }
                    }
                }
            });
            let (rect, response) = ui.allocate_exact_size(egui::vec2(center_w, (full.y - 116.0).max(220.0)), egui::Sense::drag());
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
            let piece = &mut template.pieces[*selected];
            ui.strong(&piece.name);
            ui.label(format!("ID: {}", piece.id));
            if let Some((min,max)) = piece.bounds() {
                ui.label(format!("Width: {:.1} mm",max.x-min.x));
                ui.label(format!("Height: {:.1} mm",max.y-min.y));
            }
            ui.label(format!("Area: {:.0} mm²",piece.area_mm2()));
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Outline points");
                if ui.button("Add").clicked() {
                    undo.push(template.clone()); redo.clear();
                    let p = piece.outline[0];
                    piece.outline.push(Point2 { x:p.x+1.0,y:p.y+1.0 });
                    *selected_vertex = Some(piece.outline.len()-1);
                }
            });
            egui::ScrollArea::vertical().max_height((full.y-245.0).max(100.0)).show(ui, |ui| {
                for (i, point) in piece.outline.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(*selected_vertex == Some(i), format!("P{}",i+1)).clicked() { *selected_vertex=Some(i); }
                        let mut changed = false;
                        changed |= ui.add(egui::DragValue::new(&mut point.x).speed(0.5).prefix("X ")).changed();
                        changed |= ui.add(egui::DragValue::new(&mut point.y).speed(0.5).prefix("Y ")).changed();
                        if changed {
                            if undo.last().is_none_or(|last| last != template) { undo.push(template.clone()); }
                            redo.clear();
                        }
                    });
                }
            });
            ui.separator();
            if *preview_3d {
                ui.label("3D preview");
                let (r,_) = ui.allocate_exact_size(egui::vec2(right_w-8.0,125.0),egui::Sense::hover());
                let p=ui.painter_at(r); p.rect_filled(r,4.0,egui::Color32::from_rgb(238,240,243));
                draw_garment_placeholder(&p,r.shrink(10.0));
                ui.small("Placeholder — simulation belum aktif");
            }
            if let Err(error) = template.validate() { ui.colored_label(egui::Color32::LIGHT_RED,format!("Pola tidak valid: {error}")); }
        });
    });
}

fn draw_grid(p:&egui::Painter,rect:egui::Rect,zoom:f32) {
    let step=(20.0*zoom).clamp(10.0,50.0); let c=egui::Color32::from_gray(53);
    let mut x=rect.left(); while x<=rect.right(){p.line_segment([egui::pos2(x,rect.top()),egui::pos2(x,rect.bottom())],egui::Stroke::new(0.5,c));x+=step;}
    let mut y=rect.top(); while y<=rect.bottom(){p.line_segment([egui::pos2(rect.left(),y),egui::pos2(rect.right(),y)],egui::Stroke::new(0.5,c));y+=step;}
}
fn draw_all_pieces(p:&egui::Painter,rect:egui::Rect,pieces:&[PatternPiece],selected:usize,visible:&[bool;5],labels:bool,dimensions:bool) {
    let slots=[
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.04,rect.top()+rect.height()*0.04),egui::pos2(rect.left()+rect.width()*0.48,rect.top()+rect.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.52,rect.top()+rect.height()*0.04),egui::pos2(rect.left()+rect.width()*0.96,rect.top()+rect.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.03,rect.top()+rect.height()*0.63),egui::pos2(rect.left()+rect.width()*0.27,rect.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.29,rect.top()+rect.height()*0.63),egui::pos2(rect.left()+rect.width()*0.53,rect.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(rect.left()+rect.width()*0.56,rect.top()+rect.height()*0.66),egui::pos2(rect.right()-4.0,rect.bottom()-4.0))];
    for(i,piece) in pieces.iter().enumerate(){if visible[i.min(4)]{draw_piece(p,slots[i.min(4)],piece,i==selected,labels,dimensions, i==selected && *selected < pieces.len());}}
}
fn draw_piece(p:&egui::Painter,rect:egui::Rect,piece:&PatternPiece,selected:bool,labels:bool,dimensions:bool,show_points:bool) {
    let Some((min,max))=piece.bounds() else{return}; let w=(max.x-min.x).max(1.0);let h=(max.y-min.y).max(1.0);
    let scale=(rect.width()/w).min(rect.height()/h).max(0.001);let size=egui::vec2(w*scale,h*scale);let origin=rect.center()-size*0.5;
    let pts:Vec<egui::Pos2>=piece.outline.iter().map(|v|egui::pos2(origin.x+(v.x-min.x)*scale,origin.y+(v.y-min.y)*scale)).collect();
    let fill=if selected{egui::Color32::from_rgb(102,153,205)}else{egui::Color32::from_rgb(205,216,229)};
    let stroke=if selected{egui::Color32::from_rgb(150,195,245)}else{egui::Color32::from_rgb(125,145,166)};
    p.add(egui::Shape::convex_polygon(pts.clone(),fill,egui::Stroke::new(1.8,stroke)));
    if show_points { for (i,pt) in pts.iter().enumerate(){p.circle_filled(*pt,3.5,egui::Color32::from_rgb(245,190,75));p.text(*pt+egui::vec2(5.0,-5.0),egui::Align2::LEFT_BOTTOM,format!("{}",i+1),egui::FontId::proportional(9.0),egui::Color32::WHITE);} }
    if labels{p.text(egui::pos2(rect.center().x,rect.bottom()-2.0),egui::Align2::CENTER_BOTTOM,&piece.name,egui::FontId::proportional(11.0),egui::Color32::WHITE);}
    if dimensions{p.text(egui::pos2(rect.center().x,rect.top()+2.0),egui::Align2::CENTER_TOP,format!("{:.0} × {:.0} mm",w,h),egui::FontId::proportional(10.0),egui::Color32::LIGHT_GRAY);}
}
fn draw_garment_placeholder(p:&egui::Painter,rect:egui::Rect) {
    let w=rect.width()*0.62;let h=rect.height()*0.78;let l=rect.center().x-w*0.5;let t=rect.center().y-h*0.48;
    let pts=[egui::pos2(l+w*0.28,t),egui::pos2(l+w*0.05,t+h*0.12),egui::pos2(l,t+h*0.34),egui::pos2(l+w*0.16,t+h*0.42),egui::pos2(l+w*0.23,t+h*0.29),egui::pos2(l+w*0.23,t+h),egui::pos2(l+w*0.77,t+h),egui::pos2(l+w*0.77,t+h*0.29),egui::pos2(l+w*0.84,t+h*0.42),egui::pos2(l+w,t+h*0.34),egui::pos2(l+w*0.95,t+h*0.12),egui::pos2(l+w*0.72,t),egui::pos2(rect.center().x+w*0.13,t+h*0.10),egui::pos2(rect.center().x,t+h*0.17),egui::pos2(rect.center().x-w*0.13,t+h*0.10)];
    p.add(egui::Shape::convex_polygon(pts.to_vec(),egui::Color32::from_rgb(193,199,207),egui::Stroke::new(2.0,egui::Color32::from_rgb(105,116,129))));
}
