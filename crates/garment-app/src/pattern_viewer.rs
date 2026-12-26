//! Garment Studio workspace: pattern-first editing with a clean three-panel layout.
use eframe::egui;
use garment_pattern::{PatternPiece, PatternTemplate, Point2};

pub fn show(
    ui: &mut egui::Ui, template: &mut PatternTemplate, selected: &mut usize,
    selected_vertex: &mut Option<usize>, undo: &mut Vec<PatternTemplate>, redo: &mut Vec<PatternTemplate>,
    zoom: &mut f32, pan: &mut egui::Vec2, show_grid: &mut bool, show_labels: &mut bool,
    show_dimensions: &mut bool, visible: &mut [bool; 5], preview_3d: &mut bool,
    dragging_vertex: &mut bool,
) {
    if template.pieces.is_empty() {
        ui.centered_and_justified(|ui| ui.label("Template belum memiliki komponen pola."));
        return;
    }
    *selected = (*selected).min(template.pieces.len() - 1);
    let full = ui.available_size();
    let left_w = 176.0_f32.min((full.x * 0.20).max(148.0));
    let right_w = 248.0_f32.min((full.x * 0.27).max(210.0));
    let center_w = (full.x - left_w - right_w - 24.0).max(260.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("WORKSPACE").size(10.0).strong().color(egui::Color32::from_rgb(105, 119, 137)));
            ui.heading("Pattern Studio");
        });
        ui.add_space(12.0);
        ui.separator();
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(&template.name).strong());
            ui.label(egui::RichText::new(format!("{}  ·  Size {}  ·  v{}", template.garment, template.size, template.version)).size(11.0).color(egui::Color32::GRAY));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("LOCAL PROJECT").size(10.0).color(egui::Color32::GRAY));
            ui.label(egui::RichText::new("●").color(egui::Color32::from_rgb(54, 155, 112)));
        });
    });
    ui.add_space(8.0);
    ui.separator();

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(left_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new("GARMENT").size(10.0).strong().color(egui::Color32::GRAY));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&template.garment).size(16.0).strong());
            ui.label(egui::RichText::new(format!("{} · {} mm", template.size, template.units)).size(11.0).color(egui::Color32::GRAY));
            ui.add_space(18.0);
            ui.label(egui::RichText::new("PATTERN PIECES").size(10.0).strong().color(egui::Color32::GRAY));
            ui.add_space(6.0);
            for (i, piece) in template.pieces.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut visible[i.min(4)], "");
                    let selected_row = *selected == i;
                    let label = if selected_row {
                        egui::RichText::new(&piece.name).strong().color(egui::Color32::from_rgb(43, 105, 173))
                    } else { egui::RichText::new(&piece.name) };
                    if ui.selectable_label(selected_row, label).clicked() {
                        *selected = i;
                        *selected_vertex = None;
                    }
                });
            }
            ui.add_space(18.0);
            ui.label(egui::RichText::new("DISPLAY").size(10.0).strong().color(egui::Color32::GRAY));
            ui.checkbox(show_grid, "Grid");
            ui.checkbox(show_labels, "Nama bagian");
            ui.checkbox(show_dimensions, "Dimensi");
            ui.add_space(12.0);
            ui.label(egui::RichText::new("TOOLS").size(10.0).strong().color(egui::Color32::GRAY));
            ui.label(egui::RichText::new("Pilih titik pada pola untuk mengedit geometri.").size(11.0).color(egui::Color32::GRAY));
        });
        ui.separator();

        ui.allocate_ui_with_layout(egui::vec2(center_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(!*preview_3d, "2D PATTERN").clicked() { *preview_3d = false; }
                if ui.selectable_label(*preview_3d, "3D PREVIEW").clicked() { *preview_3d = true; }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Fit view").clicked() { *zoom = 1.0; *pan = egui::Vec2::ZERO; }
                    if ui.button("+").clicked() { *zoom = (*zoom + 0.1).min(3.0); }
                    if ui.button("−").clicked() { *zoom = (*zoom - 0.1).max(0.4); }
                    ui.label(format!("{:.0}%", *zoom * 100.0));
                });
            });
            ui.add_space(6.0);
            let canvas_h = (full.y - 54.0).max(260.0);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(center_w, canvas_h), egui::Sense::drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(246, 248, 251));
            painter.rect_stroke(rect, 8.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(224, 230, 237)), egui::StrokeKind::Inside);

            if !*preview_3d {
                if *dragging_vertex == false && response.drag_started() {
                    if let Some(pointer) = response.interact_pointer_pos() {
                        if let Some(index) = hit_test_vertex(pointer, rect, &template.pieces[*selected], *selected, *zoom, *pan) {
                            *selected_vertex = Some(index);
                            undo.push(template.clone());
                            redo.clear();
                            *dragging_vertex = true;
                        }
                    }
                }
                if response.dragged() {
                    if *dragging_vertex {
                        if let (Some(index), Some(pointer)) = (*selected_vertex, response.interact_pointer_pos()) {
                            if let Some(point) = screen_to_piece(pointer, rect, &template.pieces[*selected], *selected, *zoom, *pan) {
                                if let Some(vertex) = template.pieces[*selected].outline.get_mut(index) {
                                    vertex.x = point.x;
                                    vertex.y = point.y;
                                }
                            }
                        }
                    } else { *pan += response.drag_delta(); }
                }
                if response.drag_stopped() { *dragging_vertex = false; }
                if response.hovered() {
                    let delta = ui.input(|i| i.smooth_scroll_delta.y);
                    if delta.abs() > 0.0 { *zoom = (*zoom + delta * 0.001).clamp(0.4, 3.0); }
                }
                if *show_grid { draw_grid(&painter, rect, *zoom); }
                let mut area = rect.shrink(24.0);
                area.set_center(area.center() + *pan);
                area.set_width(area.width() * *zoom);
                area.set_height(area.height() * *zoom);
                draw_pieces(&painter, area, &template.pieces, *selected, visible, *show_labels, *show_dimensions);
                painter.text(rect.left_top() + egui::vec2(14.0, 12.0), egui::Align2::LEFT_TOP,
                    "2D PATTERN LAYOUT", egui::FontId::proportional(10.0), egui::Color32::from_rgb(125, 139, 156));
            } else {
                draw_mock_garment(&painter, rect);
                painter.text(rect.left_top() + egui::vec2(14.0, 12.0), egui::Align2::LEFT_TOP,
                    "3D MOCKUP PREVIEW · STATIC", egui::FontId::proportional(10.0), egui::Color32::from_rgb(125, 139, 156));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!undo.is_empty(), egui::Button::new("Undo")).clicked() {
                    if let Some(prev) = undo.pop() { redo.push(template.clone()); *template = prev; *selected_vertex = None; }
                }
                if ui.add_enabled(!redo.is_empty(), egui::Button::new("Redo")).clicked() {
                    if let Some(next) = redo.pop() { undo.push(template.clone()); *template = next; *selected_vertex = None; }
                }
                ui.label(egui::RichText::new("Drag titik untuk membentuk outline · Scroll untuk zoom · Drag area kosong untuk pan").size(10.0).color(egui::Color32::GRAY));
            });
        });
        ui.separator();

        ui.allocate_ui_with_layout(egui::vec2(right_w, full.y), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add_space(6.0);
            ui.heading("Properties");
            ui.label(egui::RichText::new("PATTERN INSPECTOR").size(10.0).color(egui::Color32::GRAY));
            ui.separator();
            let piece = &template.pieces[*selected];
            ui.label(egui::RichText::new(&piece.name).size(16.0).strong());
            ui.label(egui::RichText::new(format!("ID  {}", piece.id)).size(11.0).color(egui::Color32::GRAY));
            if let Some((a, b)) = piece.bounds() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Width");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{:.1} mm", b.x-a.x)); });
                });
                ui.horizontal(|ui| {
                    ui.label("Height");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{:.1} mm", b.y-a.y)); });
                });
                ui.horizontal(|ui| {
                    ui.label("Area");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("{:.0} mm²", piece.area_mm2())); });
                });
            }
            ui.separator();
            ui.label(egui::RichText::new("OUTLINE POINTS").size(10.0).strong().color(egui::Color32::GRAY));
            let mut edits: Vec<(usize, f32, f32)> = Vec::new();
            egui::ScrollArea::vertical().max_height((full.y - 270.0).max(120.0)).show(ui, |ui| {
                for (i, point) in template.pieces[*selected].outline.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(*selected_vertex == Some(i), format!("P{}", i+1)).clicked() { *selected_vertex = Some(i); }
                        let mut x = point.x;
                        let mut y = point.y;
                        let mut changed = false;
                        changed |= ui.add_sized([72.0, 22.0], egui::DragValue::new(&mut x).speed(0.5)).changed();
                        changed |= ui.add_sized([72.0, 22.0], egui::DragValue::new(&mut y).speed(0.5)).changed();
                        if changed { edits.push((i, x, y)); }
                    });
                }
            });
            if !edits.is_empty() {
                undo.push(template.clone());
                redo.clear();
                for (i, x, y) in edits {
                    if let Some(point) = template.pieces[*selected].outline.get_mut(i) { point.x = x; point.y = y; }
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Add point").clicked() {
                    let len = template.pieces[*selected].outline.len();
                    if len >= 3 {
                        let points = &template.pieces[*selected].outline;
                        let mut longest = (0usize, -1.0_f32);
                        for i in 0..len {
                            let a = points[i]; let b = points[(i+1)%len];
                            let distance = (a.x-b.x).powi(2) + (a.y-b.y).powi(2);
                            if distance > longest.1 { longest = (i, distance); }
                        }
                        let i = longest.0; let a = points[i]; let b = points[(i+1)%len];
                        undo.push(template.clone()); redo.clear();
                        template.pieces[*selected].outline.insert(i+1, Point2 { x:(a.x+b.x)*0.5, y:(a.y+b.y)*0.5 });
                        *selected_vertex = Some(i+1);
                    }
                }
                let can_remove = template.pieces[*selected].outline.len() > 3 && selected_vertex.is_some();
                if ui.add_enabled(can_remove, egui::Button::new("Remove")).clicked() {
                    let index = selected_vertex.unwrap();
                    undo.push(template.clone()); redo.clear();
                    template.pieces[*selected].outline.remove(index);
                    *selected_vertex = None;
                }
            });
            if let Err(error) = template.validate() {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::from_rgb(190, 65, 65), format!("Invalid pattern: {error}"));
            }
        });
    });
}

fn draw_mock_garment(p: &egui::Painter, rect: egui::Rect) {
    let center = rect.center();
    let scale = (rect.width() * 0.62 / 360.0).min(rect.height() * 0.72 / 440.0);
    let pts = [
        egui::pos2(center.x-75.0*scale, center.y-190.0*scale),
        egui::pos2(center.x-145.0*scale, center.y-145.0*scale),
        egui::pos2(center.x-180.0*scale, center.y-45.0*scale),
        egui::pos2(center.x-125.0*scale, center.y-20.0*scale),
        egui::pos2(center.x-95.0*scale, center.y-95.0*scale),
        egui::pos2(center.x-95.0*scale, center.y+205.0*scale),
        egui::pos2(center.x+95.0*scale, center.y+205.0*scale),
        egui::pos2(center.x+95.0*scale, center.y-95.0*scale),
        egui::pos2(center.x+125.0*scale, center.y-20.0*scale),
        egui::pos2(center.x+180.0*scale, center.y-45.0*scale),
        egui::pos2(center.x+145.0*scale, center.y-145.0*scale),
        egui::pos2(center.x+75.0*scale, center.y-190.0*scale),
    ];
    p.add(egui::Shape::convex_polygon(pts.to_vec(), egui::Color32::from_rgb(239, 242, 246), egui::Stroke::new(2.0, egui::Color32::from_rgb(115, 130, 148))));
    p.text(center, egui::Align2::CENTER_CENTER, "3D preview engine is next milestone", egui::FontId::proportional(12.0), egui::Color32::from_rgb(95, 109, 126));
}

fn piece_slot(r: egui::Rect, index: usize) -> egui::Rect {
    let slots=[
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.04,r.top()+r.height()*0.04),egui::pos2(r.left()+r.width()*0.48,r.top()+r.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.52,r.top()+r.height()*0.04),egui::pos2(r.left()+r.width()*0.96,r.top()+r.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.03,r.top()+r.height()*0.63),egui::pos2(r.left()+r.width()*0.27,r.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.29,r.top()+r.height()*0.63),egui::pos2(r.left()+r.width()*0.53,r.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.56,r.top()+r.height()*0.66),egui::pos2(r.right()-4.0,r.bottom()-4.0))];
    slots[index.min(4)]
}
fn piece_transform(r: egui::Rect, piece: &PatternPiece) -> Option<(Point2, f32, egui::Pos2)> {
    let (min,max)=piece.bounds()?;
    let w=(max.x-min.x).max(1.0); let h=(max.y-min.y).max(1.0);
    let scale=(r.width()/w).min(r.height()/h).max(0.001);
    let size=egui::vec2(w*scale,h*scale);
    Some((min,scale,r.center()-size*0.5))
}
fn hit_test_vertex(pointer: egui::Pos2, canvas: egui::Rect, piece: &PatternPiece, index: usize, zoom: f32, pan: egui::Vec2) -> Option<usize> {
    let mut area=canvas.shrink(20.0); area.set_center(area.center()+pan); area.set_width(area.width()*zoom); area.set_height(area.height()*zoom);
    let slot=piece_slot(area,index);
    let (min,scale,origin)=piece_transform(slot,piece)?;
    piece.outline.iter().enumerate().map(|(i,p)|{
        let pos=egui::pos2(origin.x+(p.x-min.x)*scale,origin.y+(p.y-min.y)*scale);
        (i,pos.distance(pointer))
    }).filter(|(_,d)|*d<=13.0).min_by(|a,b|a.1.total_cmp(&b.1)).map(|(i,_)|i)
}
fn screen_to_piece(pointer: egui::Pos2, canvas: egui::Rect, piece: &PatternPiece, index: usize, zoom: f32, pan: egui::Vec2) -> Option<Point2> {
    let mut area=canvas.shrink(20.0); area.set_center(area.center()+pan); area.set_width(area.width()*zoom); area.set_height(area.height()*zoom);
    let slot=piece_slot(area,index);
    let (min,scale,origin)=piece_transform(slot,piece)?;
    Some(Point2{x:min.x+(pointer.x-origin.x)/scale,y:min.y+(pointer.y-origin.y)/scale})
}
fn draw_grid(p:&egui::Painter,r:egui::Rect,z:f32){
    let step=(20.0*z).clamp(10.0,50.0);let c=egui::Color32::from_gray(53);let mut x=r.left();
    while x<=r.right(){p.line_segment([egui::pos2(x,r.top()),egui::pos2(x,r.bottom())],egui::Stroke::new(0.5_f32,c));x+=step;}
    let mut y=r.top();while y<=r.bottom(){p.line_segment([egui::pos2(r.left(),y),egui::pos2(r.right(),y)],egui::Stroke::new(0.5_f32,c));y+=step;}
}
fn draw_pieces(p:&egui::Painter,r:egui::Rect,pieces:&[PatternPiece],sel:usize,visible:&[bool;5],labels:bool,dims:bool){
    let slots=[
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.04,r.top()+r.height()*0.04),egui::pos2(r.left()+r.width()*0.48,r.top()+r.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.52,r.top()+r.height()*0.04),egui::pos2(r.left()+r.width()*0.96,r.top()+r.height()*0.60)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.03,r.top()+r.height()*0.63),egui::pos2(r.left()+r.width()*0.27,r.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.29,r.top()+r.height()*0.63),egui::pos2(r.left()+r.width()*0.53,r.bottom()-4.0)),
        egui::Rect::from_min_max(egui::pos2(r.left()+r.width()*0.56,r.top()+r.height()*0.66),egui::pos2(r.right()-4.0,r.bottom()-4.0))];
    for(i,piece)in pieces.iter().enumerate(){let j=i.min(4);if visible[j]{draw_piece(p,slots[j],piece,i==sel,labels,dims);}}
}
fn draw_piece(p:&egui::Painter,r:egui::Rect,piece:&PatternPiece,selected:bool,labels:bool,dims:bool){
    let Some((a,b))=piece.bounds()else{return};let w=(b.x-a.x).max(1.0);let h=(b.y-a.y).max(1.0);
    let s=(r.width()/w).min(r.height()/h).max(0.001);let size=egui::vec2(w*s,h*s);let o=r.center()-size*0.5;
    let pts:Vec<egui::Pos2>=piece.outline.iter().map(|v|egui::pos2(o.x+(v.x-a.x)*s,o.y+(v.y-a.y)*s)).collect();
    let fill=if selected{egui::Color32::from_rgb(102,153,205)}else{egui::Color32::from_rgb(205,216,229)};
    let stroke=if selected{egui::Color32::from_rgb(150,195,245)}else{egui::Color32::from_rgb(125,145,166)};
    p.add(egui::Shape::convex_polygon(pts.clone(),fill,egui::Stroke::new(1.8_f32,stroke)));
    if selected{for(i,v)in pts.iter().enumerate(){p.circle_filled(*v,4.0,egui::Color32::from_rgb(245,190,75));p.text(*v+egui::vec2(5.0,-5.0),egui::Align2::LEFT_BOTTOM,format!("{}",i+1),egui::FontId::proportional(9.0),egui::Color32::WHITE);}}
    if labels{p.text(egui::pos2(r.center().x,r.bottom()-2.0),egui::Align2::CENTER_BOTTOM,&piece.name,egui::FontId::proportional(11.0),egui::Color32::WHITE);}
    if dims{p.text(egui::pos2(r.center().x,r.top()+2.0),egui::Align2::CENTER_TOP,format!("{:.0} × {:.0} mm",w,h),egui::FontId::proportional(10.0),egui::Color32::LIGHT_GRAY);}
}
