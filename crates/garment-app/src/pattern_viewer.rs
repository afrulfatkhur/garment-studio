//! Integrated garment workspace and first-pass pattern geometry inspector.
use eframe::egui;
use garment_pattern::{PatternPiece, PatternTemplate, Point2};

pub fn show(
    ui: &mut egui::Ui, template: &mut PatternTemplate, selected: &mut usize,
    selected_vertex: &mut Option<usize>, undo: &mut Vec<PatternTemplate>, redo: &mut Vec<PatternTemplate>,
    zoom: &mut f32, pan: &mut egui::Vec2, show_grid: &mut bool, show_labels: &mut bool,
    show_dimensions: &mut bool, visible: &mut [bool; 5], preview_3d: &mut bool,
    dragging_vertex: &mut bool,
) {
    if template.pieces.is_empty() { ui.label("Template tidak memiliki komponen."); return; }
    *selected = (*selected).min(template.pieces.len()-1);
    ui.horizontal(|ui| {
        ui.heading("Garment Workspace"); ui.separator();
        ui.label(format!("{} · Size {} · v{} · mm",template.name,template.size,template.version));
    });
    ui.separator();
    let full=ui.available_size();
    let lw=165.0_f32.min((full.x*0.18).max(130.0));
    let rw=235.0_f32.min((full.x*0.25).max(195.0));
    let cw=(full.x-lw-rw-20.0).max(230.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(lw,full.y),egui::Layout::top_down(egui::Align::Min),|ui|{
            ui.heading("Library"); ui.separator();
            ui.collapsing("GARMENT",|ui|{ui.label(&template.name);ui.label(format!("Size {}",template.size));});
            ui.collapsing("PATTERN PIECES",|ui|{
                for (i,piece) in template.pieces.iter().enumerate(){
                    ui.horizontal(|ui|{
                        ui.checkbox(&mut visible[i.min(4)],"");
                        if ui.selectable_label(*selected==i,&piece.name).clicked(){*selected=i;*selected_vertex=None;}
                    });
                }
            });
            ui.collapsing("MATERIALS",|ui|{ui.label("Fabric library");ui.label("Material properties");});
            ui.collapsing("ARTWORK",|ui|{ui.label("Artwork library");ui.label("Placement tools — planned");});
            ui.collapsing("TRIMS",|ui|{ui.label("Collar and details");});
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(cw,full.y),egui::Layout::top_down(egui::Align::Min),|ui|{
            ui.heading("2D Pattern");
            ui.horizontal_wrapped(|ui|{
                if ui.button("Undo").clicked(){if let Some(prev)=undo.pop(){redo.push(template.clone());*template=prev;*selected_vertex=None;}}
                if ui.button("Redo").clicked(){if let Some(next)=redo.pop(){undo.push(template.clone());*template=next;*selected_vertex=None;}}
                if ui.button("−").clicked(){*zoom=(*zoom-0.1).max(0.4);}
                if ui.button("+").clicked(){*zoom=(*zoom+0.1).min(3.0);}
                ui.label(format!("{:.0}%",*zoom*100.0));
                ui.checkbox(show_grid,"Grid");ui.checkbox(show_labels,"Labels");ui.checkbox(show_dimensions,"Dimensions");
                if ui.button("Reset View").clicked(){*zoom=1.0;*pan=egui::Vec2::ZERO;}
            });
            let (rect,response)=ui.allocate_exact_size(egui::vec2(cw,(full.y-75.0).max(220.0)),egui::Sense::drag());
            if response.drag_started() {
                *dragging_vertex = false;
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
            if response.hovered(){let d=ui.input(|i|i.smooth_scroll_delta.y);if d.abs()>0.0{*zoom=(*zoom+d*0.001).clamp(0.4,3.0);}}
            let painter=ui.painter_at(rect);painter.rect_filled(rect,5.0,egui::Color32::from_rgb(24,27,32));
            if *show_grid{draw_grid(&painter,rect,*zoom);}
            let mut area=rect.shrink(20.0);area.set_center(area.center()+*pan);area.set_width(area.width()* *zoom);area.set_height(area.height()* *zoom);
            draw_pieces(&painter,area,&template.pieces,*selected,visible,*show_labels,*show_dimensions);
        });
        ui.separator();
        ui.allocate_ui_with_layout(egui::vec2(rw,full.y),egui::Layout::top_down(egui::Align::Min),|ui|{
            ui.heading("Inspector");
            ui.horizontal(|ui|{if ui.selectable_label(!*preview_3d,"2D").clicked(){*preview_3d=false;}if ui.selectable_label(*preview_3d,"3D").clicked(){*preview_3d=true;}});
            ui.horizontal(|ui|{
                if ui.add_enabled(!undo.is_empty(),egui::Button::new("↶ Undo")).on_hover_text("Batalkan perubahan terakhir").clicked(){
                    if let Some(prev)=undo.pop(){redo.push(template.clone());*template=prev;*selected_vertex=None;}
                }
                if ui.add_enabled(!redo.is_empty(),egui::Button::new("↷ Redo")).on_hover_text("Ulangi perubahan yang dibatalkan").clicked(){
                    if let Some(next)=redo.pop(){undo.push(template.clone());*template=next;*selected_vertex=None;}
                }
            });
            ui.separator();
            let piece=&template.pieces[*selected];
            ui.strong(&piece.name);ui.label(format!("ID: {}",piece.id));
            if let Some((a,b))=piece.bounds(){ui.label(format!("W {:.1} mm · H {:.1} mm",b.x-a.x,b.y-a.y));}
            ui.label(format!("Area {:.0} mm²",piece.area_mm2()));
            ui.separator();ui.strong("Edit outline coordinates");
            let mut edits:Vec<(usize,f32,f32)>=Vec::new();
            egui::ScrollArea::vertical().max_height((full.y-260.0).max(100.0)).show(ui,|ui|{
                for (i,p) in template.pieces[*selected].outline.iter().enumerate(){
                    ui.horizontal(|ui|{
                        ui.selectable_value(selected_vertex,Some(i),format!("P{}", i+1)).on_hover_text("Pilih titik ini");
                        let mut x=p.x;let mut y=p.y;
                        let mut changed=false;
                        ui.label("X");
                        changed|=ui.add_sized([68.0,22.0],egui::DragValue::new(&mut x).speed(0.5)).on_hover_text("Ubah koordinat horizontal dalam mm").changed();
                        ui.label("Y");
                        changed|=ui.add_sized([68.0,22.0],egui::DragValue::new(&mut y).speed(0.5)).on_hover_text("Ubah koordinat vertikal dalam mm").changed();
                        if changed{edits.push((i,x,y));}
                    });
                }
            });
            if !edits.is_empty(){
                undo.push(template.clone());redo.clear();
                for (i,x,y) in edits{if let Some(p)=template.pieces[*selected].outline.get_mut(i){p.x=x;p.y=y;}}
            }
            ui.horizontal(|ui|{
                if ui.button("Add midpoint").clicked(){
                    let idx=template.pieces[*selected].outline.len();
                    if idx>=3{
                        let pts=&template.pieces[*selected].outline;
                        let mut best=(0usize,-1.0f32);
                        for i in 0..idx{let a=pts[i];let b=pts[(i+1)%idx];let d=(a.x-b.x).powi(2)+(a.y-b.y).powi(2);if d>best.1{best=(i,d);}}
                        let i=best.0;let a=pts[i];let b=pts[(i+1)%idx];
                        let mid=Point2{x:(a.x+b.x)*0.5,y:(a.y+b.y)*0.5};
                        undo.push(template.clone());redo.clear();
                        template.pieces[*selected].outline.insert(i+1,mid);*selected_vertex=Some(i+1);
                    }
                }
                let removable=template.pieces[*selected].outline.len()>3 && selected_vertex.is_some();
                if ui.add_enabled(removable,egui::Button::new("Remove point")).clicked(){
                    let i=selected_vertex.unwrap();undo.push(template.clone());redo.clear();
                    template.pieces[*selected].outline.remove(i);*selected_vertex=None;
                }
            });
            if *preview_3d{ui.separator();ui.label("3D preview belum aktif — tahap simulasi berikutnya.");}
            if let Err(e)=template.validate(){ui.colored_label(egui::Color32::LIGHT_RED,format!("Pola tidak valid: {e}"));}
        });
    });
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
