//! Stiker sablon: tekstur GPU, nilai shader, penyuntingan di kanvas 2D, dan panelnya.
use crate::{model::ModelView, viewer, widgets};
use eframe::{
    egui::{self, Color32, Pos2, Rect, Stroke, Vec2},
    egui_wgpu::RenderState,
    wgpu,
};
use garment_core::studio::{Sticker, StickerKind, MAX_STICKERS, STICKER_WIDTH};
use image::{imageops, RgbaImage};
use std::sync::Arc;

/// Sisi tiap lapisan stiker di GPU.
const SIDE: u32 = 1024;
const PREVIEW_SIDE: u32 = 512;
/// Jari-jari pegangan ubah ukuran di layar.
const HANDLE: f32 = 9.0;

/// Gambar satu stiker yang siap diunggah.
#[derive(Clone)]
pub struct Layer {
    /// Warna dan alfa; piksel tembus diisi warna rata-rata agar tepinya tidak menghitam.
    pub color: Vec<RgbaImage>,
    /// Alfa yang dikaburkan, untuk tonjolan tepi.
    pub height: Vec<RgbaImage>,
    pub preview: Arc<egui::ColorImage>,
}

fn blank() -> RgbaImage {
    RgbaImage::new(SIDE, SIDE)
}

fn bleed(image: &mut RgbaImage) {
    let (mut sum, mut count) = ([0u64; 3], 0u64);
    for p in image.pixels().filter(|p| p.0[3] > 128) {
        for (total, value) in sum.iter_mut().zip(p.0) {
            *total += u64::from(value);
        }
        count += 1;
    }
    let mean = sum.map(|v| (v / count.max(1)) as u8);
    for p in image.pixels_mut().filter(|p| p.0[3] == 0) {
        p.0[..3].copy_from_slice(&mean);
    }
}

fn height(color: &RgbaImage) -> RgbaImage {
    const SMALL: u32 = 256;
    const BORDER: u32 = 8;
    let small = imageops::resize(color, SMALL, SMALL, imageops::FilterType::Triangle);
    // Bingkai kosong agar stiker persegi penuh tetap punya tepi.
    let mut canvas = image::GrayImage::new(SMALL + 2 * BORDER, SMALL + 2 * BORDER);
    for (x, y, p) in small.enumerate_pixels() {
        canvas.put_pixel(x + BORDER, y + BORDER, image::Luma([p.0[3]]));
    }
    let soft = imageops::blur(&canvas, 2.5);
    let cut = imageops::crop_imm(&soft, BORDER, BORDER, SMALL, SMALL).to_image();
    let big = imageops::resize(&cut, SIDE, SIDE, imageops::FilterType::Triangle);
    RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        image::Rgba([0, 0, 0, big.get_pixel(x, y).0[0]])
    })
}

/// Baca gambar satu stiker; dijalankan di thread latar.
pub fn layer(sticker: &Sticker, mipmaps: fn(RgbaImage) -> Vec<RgbaImage>) -> Result<Layer, String> {
    let art = &sticker.image;
    let image = viewer::decode_rgba(&art.bytes, &art.format)
        .map_err(|e| format!("Stiker {} tidak bisa dibuka: {e}", art.file_name))?;
    let scale = (PREVIEW_SIDE as f32 / image.width().max(image.height()) as f32).min(1.0);
    let size = |v: u32| ((v as f32 * scale) as u32).max(1);
    let small = imageops::thumbnail(&image, size(image.width()), size(image.height()));
    let preview = egui::ColorImage::from_rgba_unmultiplied(
        [small.width() as usize, small.height() as usize],
        small.as_raw(),
    );
    let mut color = imageops::resize(&image, SIDE, SIDE, imageops::FilterType::Triangle);
    bleed(&mut color);
    Ok(Layer {
        height: mipmaps(height(&color)),
        color: mipmaps(color),
        preview: Arc::new(preview),
    })
}

/// Semua stiker dalam satu tekstur berlapis: n warna lalu n tinggi.
pub fn upload(
    state: &RenderState,
    layers: &[Option<Layer>],
    mipmaps: fn(RgbaImage) -> Vec<RgbaImage>,
) -> wgpu::TextureView {
    let empty = mipmaps(blank());
    let count = layers.len().max(1);
    let levels = empty.len();
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("stiker"),
        size: wgpu::Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 2 * count as u32,
        },
        mip_level_count: levels as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for slot in 0..2 * count {
        let layer = layers.get(slot % count).and_then(Option::as_ref);
        let images = match layer {
            Some(l) if slot < count => &l.color,
            Some(l) => &l.height,
            None => &empty,
        };
        for (level, image) in images.iter().enumerate().take(levels) {
            let (w, h) = image.dimensions();
            state.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: slot as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                image.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// Nilai shader: (cx, cy, lebar, tinggi) lalu (cos, sin, jenis atau -1, bendera).
pub fn uniform(stickers: &[Sticker]) -> [[f32; 4]; 2 * MAX_STICKERS] {
    let mut out = [[0.0; 4]; 2 * MAX_STICKERS];
    for b in &mut out[MAX_STICKERS..] {
        b[2] = -1.0;
    }
    for (i, s) in stickers.iter().take(MAX_STICKERS).enumerate() {
        out[i] = [s.center[0], s.center[1], s.width, s.height()];
        let (sin, cos) = s.angle.to_radians().sin_cos();
        let kind = StickerKind::ALL.iter().position(|&k| k == s.kind);
        // Dari sisi dalam, layout UV terlihat terbalik; dicerminkan agar tulisannya terbaca.
        let flags = u8::from(s.inside) | u8::from(s.flip != s.inside) << 1;
        out[MAX_STICKERS + i] = [cos, sin, kind.unwrap_or(0) as f32, f32::from(flags)];
    }
    out
}

/// Sudut stiker pada layout UV: kiri atas, kanan atas, kanan bawah, kiri bawah.
pub fn corners(sticker: &Sticker) -> [[f32; 2]; 4] {
    let (sin, cos) = sticker.angle.to_radians().sin_cos();
    let (w, h) = (sticker.width / 2.0, sticker.height() / 2.0);
    [[-w, -h], [w, -h], [w, h], [-w, h]].map(|[x, y]| {
        [
            sticker.center[0] + x * cos - y * sin,
            sticker.center[1] + x * sin + y * cos,
        ]
    })
}

pub fn contains(sticker: &Sticker, at: [f32; 2]) -> bool {
    let (sin, cos) = sticker.angle.to_radians().sin_cos();
    let (x, y) = (at[0] - sticker.center[0], at[1] - sticker.center[1]);
    (x * cos + y * sin).abs() <= sticker.width / 2.0
        && (y * cos - x * sin).abs() <= sticker.height() / 2.0
}

/// Stiker yang sedang dipilih dan diseret.
#[derive(Default)]
pub struct Editor {
    pub selected: Option<usize>,
    drag: Option<Drag>,
    /// Tengah kanvas 2D pada layout UV; tempat stiker baru.
    pub centre: Option<[f32; 2]>,
}

#[derive(Clone, Copy)]
enum Drag {
    /// Selisih titik tengah terhadap penunjuk.
    Move(usize, [f32; 2]),
    Resize(usize),
}

impl Editor {
    /// Gambar stiker di atas layout `square` dan tangani seretannya.
    /// `true` bila seretan ini milik stiker, jadi kanvas tidak ikut digeser.
    pub fn canvas(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        square: Rect,
        view: Rect,
        model: &ModelView,
        stickers: &mut [Sticker],
    ) -> bool {
        let side = square.width().max(1.0);
        let screen = |p: [f32; 2]| square.min + Vec2::new(p[0], p[1]) * side;
        let uv = |p: Pos2| {
            let v = (p - square.min) / side;
            [v.x, v.y]
        };
        let centre = uv(view.center());
        self.centre = Some(centre.map(|v| v.clamp(0.0, 1.0)));
        let handle = |s: &Sticker| screen(corners(s)[2]);
        let hit = |stickers: &[Sticker], selected: Option<usize>, at: Pos2| {
            let resize = selected
                .and_then(|i| stickers.get(i).map(|s| (i, s)))
                .filter(|(_, s)| handle(s).distance(at) <= HANDLE * 1.5);
            if let Some((i, _)) = resize {
                return Some(Drag::Resize(i));
            }
            // Yang paling atas digambar terakhir.
            let found = stickers.iter().rposition(|s| contains(s, uv(at)))?;
            let [x, y] = uv(at);
            let c = stickers[found].center;
            Some(Drag::Move(found, [c[0] - x, c[1] - y]))
        };
        // Klik kanan juga memilih, agar menunya berlaku pada stiker di bawah kursor.
        if response.drag_started() || response.clicked() || response.secondary_clicked() {
            let at = ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()));
            let found = at.and_then(|at| hit(stickers, self.selected, at));
            self.selected = found.map(|d| match d {
                Drag::Move(i, _) | Drag::Resize(i) => i,
            });
            self.drag = found.filter(|_| response.drag_started());
        }
        if let (Some(drag), Some(at)) = (self.drag, response.interact_pointer_pos()) {
            let [x, y] = uv(at);
            match drag {
                Drag::Move(i, [dx, dy]) => {
                    if let Some(s) = stickers.get_mut(i) {
                        s.center = [(x + dx).clamp(0.0, 1.0), (y + dy).clamp(0.0, 1.0)];
                    }
                }
                Drag::Resize(i) => {
                    if let Some(s) = stickers.get_mut(i) {
                        // Jarak ke tengah terhadap setengah diagonal pada lebar satu satuan.
                        let reach = (x - s.center[0]).hypot(y - s.center[1]);
                        let unit = 0.5 * 1f32.hypot(s.height() / s.width);
                        s.width =
                            (reach / unit).clamp(*STICKER_WIDTH.start(), *STICKER_WIDTH.end());
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        let dragging = self.drag.is_some();
        if response.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            self.drag = None;
        }

        let painter = ui.painter_at(view);
        for (i, s) in stickers.iter().enumerate() {
            let points = corners(s).map(screen);
            if let Some(texture) = model.sticker_preview(&s.image.sha256) {
                let mut mesh = egui::Mesh::with_texture(texture.id());
                let us = if s.flip { [1.0, 0.0] } else { [0.0, 1.0] };
                let at = [(us[0], 0.0), (us[1], 0.0), (us[1], 1.0), (us[0], 1.0)];
                for (pos, (u, v)) in points.into_iter().zip(at) {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos,
                        uv: egui::pos2(u, v),
                        color: Color32::WHITE,
                    });
                }
                mesh.indices = vec![0, 1, 2, 0, 2, 3];
                painter.add(egui::Shape::mesh(mesh));
            }
            let chosen = self.selected == Some(i);
            // Oranye putus-putus menandai stiker sisi dalam.
            let color = if s.inside {
                Color32::from_rgb(234, 120, 20)
            } else {
                Color32::from_rgb(37, 99, 235)
            };
            let stroke = Stroke::new(if chosen { 2.0_f32 } else { 1.0 }, color);
            let mut outline = points.to_vec();
            outline.push(points[0]);
            if s.inside {
                painter.extend(egui::Shape::dashed_line(&outline, stroke, 6.0, 4.0));
                painter.text(
                    points[0],
                    egui::Align2::LEFT_BOTTOM,
                    "dalam",
                    egui::FontId::proportional(11.0),
                    color,
                );
            } else if chosen {
                painter.add(egui::Shape::line(outline, stroke));
            }
            if chosen {
                painter.circle(points[2], HANDLE * 0.7, Color32::WHITE, stroke);
            }
        }
        dragging
    }

    /// Panel "Stiker". `side_mm` adalah perkiraan sisi layout UV.
    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        stickers: &mut Vec<Sticker>,
        side_mm: Option<f32>,
        pick: impl FnOnce() -> Option<Result<garment_core::studio::Artwork, String>>,
        error: &mut Option<String>,
    ) {
        let room = stickers.len() < MAX_STICKERS;
        if widgets::primary(ui, crate::icons::Icon::Plus, "Tambah stiker…", room).clicked() {
            match pick() {
                Some(Ok(image)) if image.bytes.len() > garment_core::studio::MAX_STICKER_BYTES => {
                    *error = Some("Gambar stiker terlalu besar (maksimum 20 MB)".into());
                }
                Some(Ok(image)) => {
                    stickers.push(Sticker {
                        kind: StickerKind::default(),
                        image,
                        center: self.centre.unwrap_or([0.5, 0.5]),
                        width: 0.1,
                        angle: 0.0,
                        inside: false,
                        flip: false,
                    });
                    self.selected = Some(stickers.len() - 1);
                }
                Some(Err(e)) => *error = Some(e),
                None => {}
            }
        }
        widgets::muted(
            ui,
            "Gunakan PNG tembus. Di tampilan 2D: seret untuk memindah, tarik bulatan untuk \
             mengubah ukuran.",
        );
        for (i, s) in stickers.iter().enumerate() {
            let side = if s.inside { " · dalam" } else { "" };
            let text = format!("{} · {}{side}", s.kind.label(), s.image.file_name);
            let row = egui::Button::new(text)
                .selected(self.selected == Some(i))
                .truncate();
            if ui.add(row).clicked() {
                self.selected = Some(i);
            }
        }
        let Some(i) = self.selected.filter(|&i| i < stickers.len()) else {
            return;
        };
        ui.separator();
        let s = &mut stickers[i];
        egui::ComboBox::from_label("Bahan")
            .selected_text(s.kind.label())
            .show_ui(ui, |ui| {
                for kind in StickerKind::ALL {
                    ui.selectable_value(&mut s.kind, kind, kind.label());
                }
            });
        // Sentimeter bila skala model diketahui, selain itu persen dari layout.
        let (unit, label) = match side_mm {
            Some(mm) => (mm / 10.0, " cm"),
            None => (100.0, "%"),
        };
        let mut width = s.width * unit;
        let range = STICKER_WIDTH.start() * unit..=STICKER_WIDTH.end() * unit;
        let slider = egui::Slider::new(&mut width, range)
            .logarithmic(true)
            .max_decimals(1)
            .suffix(label)
            .text("Lebar");
        if ui.add(slider).changed() {
            s.width = (width / unit).clamp(*STICKER_WIDTH.start(), *STICKER_WIDTH.end());
        }
        ui.add(
            egui::Slider::new(&mut s.angle, -180.0..=180.0)
                .max_decimals(1)
                .suffix("°")
                .text("Putar"),
        );
        ui.label("Letak sablon");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.inside, false, "Sisi luar");
            ui.selectable_value(&mut s.inside, true, "Sisi dalam");
        });
        ui.checkbox(&mut s.flip, "Cerminkan gambar");
        if ui.button("Hapus stiker").clicked() {
            stickers.remove(i);
            self.selected = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_core::studio::Artwork;

    fn sticker(angle: f32, inside: bool) -> Sticker {
        Sticker {
            kind: StickerKind::Polyflex,
            image: Artwork::new("a.png", "png", 200, 100, vec![1]),
            center: [0.5, 0.5],
            width: 0.2,
            angle,
            inside,
            flip: false,
        }
    }

    #[test]
    fn hit_area_follows_the_rotation() {
        assert!(contains(&sticker(0.0, false), [0.59, 0.5]));
        assert!(!contains(&sticker(0.0, false), [0.5, 0.59]));
        assert!(contains(&sticker(90.0, false), [0.5, 0.59]));
        let [top_left, ..] = corners(&sticker(90.0, false));
        assert!((top_left[0] - 0.55).abs() < 1e-5 && (top_left[1] - 0.4).abs() < 1e-5);
    }

    #[test]
    fn inside_stickers_are_mirrored_so_they_read_from_inside() {
        let out = uniform(&[sticker(0.0, false), sticker(0.0, true)]);
        assert_eq!(out[MAX_STICKERS][3], 0.0);
        assert_eq!(out[MAX_STICKERS + 1][3], 3.0);
        assert_eq!(out[0], [0.5, 0.5, 0.2, 0.1]);
        assert_eq!(out[MAX_STICKERS + 2][2], -1.0);
    }
}
