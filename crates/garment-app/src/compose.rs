//! Susunan gambar mockup: latar, pakaian, bayangan, dan catatan. Pratinjau di layar dan file
//! hasil ekspor memakai perhitungan yang sama.
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{imageops, GrayImage, Rgba, RgbaImage};
use std::sync::Arc;

/// Tinggi kanvas yang ditempati 1 cm pakaian (kaos 70 cm ≈ 64% tinggi).
pub const PER_CM: f32 = 0.0091;
/// Ukuran kanvas bila pengguna belum memasang latar.
pub const DEFAULT_CANVAS: [u32; 2] = [2000, 1900];
const SHADOW_SIDE: u32 = 256;
const SHADOW_PAD: u32 = 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Top,
    Bottom,
    /// Gambar buatan pengguna; tidak ikut disusun otomatis.
    Picture,
}

#[derive(Clone)]
pub struct Layer {
    pub label: String,
    pub kind: Kind,
    pub image: Arc<RgbaImage>,
    pub shadow: Arc<RgbaImage>,
    /// Titik tengah, sebagai pecahan lebar dan tinggi kanvas.
    pub center: [f32; 2],
    /// Tinggi, sebagai pecahan tinggi kanvas.
    pub height: f32,
}

impl Layer {
    pub fn new(label: String, kind: Kind, image: RgbaImage, height: f32) -> Self {
        let shadow = Arc::new(shadow(&image));
        Self {
            label,
            kind,
            image: Arc::new(image),
            shadow,
            center: [0.5, 0.5],
            height,
        }
    }

    /// Persegi `[x, y, lebar, tinggi]` dalam piksel kanvas.
    pub fn rect(&self, canvas: [u32; 2]) -> [f32; 4] {
        let h = self.height * canvas[1] as f32;
        let w = h * self.image.width() as f32 / self.image.height() as f32;
        let x = self.center[0] * canvas[0] as f32 - w / 2.0;
        let y = self.center[1] * canvas[1] as f32 - h / 2.0;
        [x, y, w, h]
    }

    /// Persegi bayangan untuk pakaian di `rect`, sedikit lebih rendah dari pakaiannya.
    pub fn shadow_rect(&self, canvas: [u32; 2]) -> [f32; 4] {
        let [x, y, w, h] = self.rect(canvas);
        let inner = |full: u32| (full - 2 * SHADOW_PAD) as f32;
        let sx = w / inner(self.shadow.width());
        let sy = h / inner(self.shadow.height());
        let pad = SHADOW_PAD as f32;
        [
            x - pad * sx,
            y - pad * sy + h * 0.012,
            self.shadow.width() as f32 * sx,
            self.shadow.height() as f32 * sy,
        ]
    }

    /// Apakah titik kanvas mengenai bagian yang tidak tembus.
    pub fn hit(&self, canvas: [u32; 2], point: [f32; 2]) -> bool {
        let [x, y, w, h] = self.rect(canvas);
        let (u, v) = ((point[0] - x) / w, (point[1] - y) / h);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return false;
        }
        let px = (u * self.image.width() as f32) as u32;
        let py = (v * self.image.height() as f32) as u32;
        self.image.get_pixel(px, py).0[3] > 16
    }
}

/// Bayangan lembut dari siluet, resolusi rendah.
fn shadow(image: &RgbaImage) -> RgbaImage {
    let scale = SHADOW_SIDE as f32 / image.width().max(image.height()).max(1) as f32;
    let size = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    let (w, h) = (size(image.width()), size(image.height()));
    let small = imageops::thumbnail(image, w, h);
    let mut alpha = GrayImage::new(w + 2 * SHADOW_PAD, h + 2 * SHADOW_PAD);
    for (x, y, p) in small.enumerate_pixels() {
        alpha.put_pixel(x + SHADOW_PAD, y + SHADOW_PAD, image::Luma([p.0[3]]));
    }
    let blurred = imageops::blur(&alpha, 6.0);
    RgbaImage::from_fn(blurred.width(), blurred.height(), |x, y| {
        let a = blurred.get_pixel(x, y).0[0] as u32 * 90 / 255;
        Rgba([0, 0, 0, a as u8])
    })
}

/// Susun pakaian: atasan berjajar, bawahan di tengah bawah dan paling depan.
pub fn arrange(layers: &mut [Layer], canvas: [u32; 2]) {
    layers.sort_by_key(|l| match l.kind {
        Kind::Top => 0,
        Kind::Bottom => 1,
        Kind::Picture => 2,
    });
    let tops = layers.iter().filter(|l| l.kind == Kind::Top).count();
    let bottoms = layers.iter().filter(|l| l.kind == Kind::Bottom).count();
    let spread = |count: usize, i: usize| match count {
        1 => 0.5,
        2 => [0.27, 0.73][i],
        _ => (i as f32 + 0.5) / count as f32,
    };
    let (mut top, mut bottom) = (0, 0);
    for layer in layers {
        match layer.kind {
            Kind::Top => {
                let y = if bottoms > 0 { 0.43 } else { 0.5 };
                layer.center = [spread(tops, top), y];
                top += 1;
            }
            Kind::Bottom => {
                let y = if tops > 0 { 0.66 } else { 0.5 };
                layer.center = [spread(bottoms, bottom), y];
                bottom += 1;
            }
            Kind::Picture => continue,
        }
        // Jaga agar tiga atau lebih pakaian tidak saling menutup.
        let count = if layer.kind == Kind::Top {
            tops
        } else {
            bottoms
        };
        let [_, _, w, _] = layer.rect(canvas);
        // Dua pakaian berpusat di 0,27 dan 0,73: lebar 0,45 menyisakan celah di antaranya.
        let share = if count <= 2 {
            0.45
        } else {
            0.96 / count as f32
        };
        let room = canvas[0] as f32 * share;
        if w > room {
            layer.height *= room / w;
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Note {
    pub enabled: bool,
    pub text: String,
    /// Pojok kiri atas, sebagai pecahan kanvas.
    pub position: [f32; 2],
    /// Tinggi huruf, sebagai pecahan tinggi kanvas.
    pub size: f32,
    pub color: [u8; 3],
}

impl Default for Note {
    fn default() -> Self {
        Self {
            enabled: false,
            text: "NB : ".into(),
            position: [0.04, 0.86],
            size: 0.028,
            color: [215, 25, 40],
        }
    }
}

impl Note {
    /// Teks sebagai gambar tembus pandang; `None` bila catatan mati atau kosong.
    pub fn render(&self, canvas: [u32; 2]) -> Option<RgbaImage> {
        if !self.enabled || self.text.trim().is_empty() {
            return None;
        }
        let bytes = include_bytes!("../assets/Inter-SemiBold.ttf");
        let font = FontRef::try_from_slice(bytes).ok()?;
        let scale = PxScale::from((self.size * canvas[1] as f32).max(4.0));
        let font = font.as_scaled(scale);
        let line_height = font.height() + font.line_gap();
        let mut glyphs = Vec::new();
        let mut width = 1.0_f32;
        let lines: Vec<&str> = self.text.lines().collect();
        for (row, line) in lines.iter().enumerate() {
            let (mut x, y) = (0.0_f32, font.ascent() + row as f32 * line_height);
            let mut previous = None;
            for c in line.chars() {
                let id = font.glyph_id(c);
                if let Some(p) = previous {
                    x += font.kern(p, id);
                }
                glyphs.push(id.with_scale_and_position(scale, ab_glyph::point(x, y)));
                x += font.h_advance(id);
                previous = Some(id);
            }
            width = width.max(x);
        }
        let height = line_height * lines.len() as f32;
        let [r, g, b] = self.color;
        let mut image = RgbaImage::new(width.ceil() as u32 + 2, height.ceil() as u32 + 2);
        for glyph in glyphs {
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|x, y, coverage| {
                let px = bounds.min.x as i64 + x as i64;
                let py = bounds.min.y as i64 + y as i64;
                if px < 0 || py < 0 || px >= image.width() as i64 || py >= image.height() as i64 {
                    return;
                }
                let pixel = image.get_pixel_mut(px as u32, py as u32);
                let a = (coverage.clamp(0.0, 1.0) * 255.0) as u8;
                *pixel = Rgba([r, g, b, a.max(pixel.0[3])]);
            });
        }
        Some(image)
    }
}

pub enum Background {
    Color([u8; 3]),
    Transparent,
    Picture(Arc<RgbaImage>),
}

pub struct Scene {
    pub canvas: [u32; 2],
    pub background: Background,
    pub layers: Vec<Layer>,
    pub shadow: bool,
    pub note: Note,
}

fn place(base: &mut RgbaImage, image: &RgbaImage, [x, y, w, h]: [f32; 4]) {
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    // Layer yang diperbesar jauh melewati kanvas tidak perlu dibuat utuh.
    if w > base.width() * 4 || h > base.height() * 4 {
        return;
    }
    let sized = imageops::resize(image, w, h, imageops::FilterType::CatmullRom);
    imageops::overlay(base, &sized, x.round() as i64, y.round() as i64);
}

/// Gambar akhir pada resolusi kanvas penuh.
pub fn compose(scene: &Scene) -> RgbaImage {
    let [width, height] = scene.canvas;
    let mut base = match &scene.background {
        Background::Color([r, g, b]) => {
            RgbaImage::from_pixel(width, height, Rgba([*r, *g, *b, 255]))
        }
        Background::Transparent => RgbaImage::new(width, height),
        Background::Picture(p) if p.dimensions() == (width, height) => (**p).clone(),
        Background::Picture(p) => {
            imageops::resize(&**p, width, height, imageops::FilterType::CatmullRom)
        }
    };
    for layer in &scene.layers {
        if scene.shadow && layer.kind != Kind::Picture {
            place(&mut base, &layer.shadow, layer.shadow_rect(scene.canvas));
        }
        place(&mut base, &layer.image, layer.rect(scene.canvas));
    }
    if let Some(note) = scene.note.render(scene.canvas) {
        let x = (scene.note.position[0] * width as f32).round() as i64;
        let y = (scene.note.position[1] * height as f32).round() as i64;
        imageops::overlay(&mut base, &note, x, y);
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: Kind) -> Layer {
        let image = RgbaImage::from_pixel(60, 100, Rgba([10, 200, 30, 255]));
        Layer::new("uji".into(), kind, image, 0.6)
    }

    #[test]
    fn front_back_and_shorts_follow_the_reference_layout() {
        let mut layers = vec![block(Kind::Bottom), block(Kind::Top), block(Kind::Top)];
        arrange(&mut layers, [2000, 1900]);
        let centers: Vec<_> = layers.iter().map(|l| l.center).collect();
        assert_eq!(centers, [[0.27, 0.43], [0.73, 0.43], [0.5, 0.66]]);
    }

    #[test]
    fn compose_draws_layers_and_optional_note_over_background() {
        let mut scene = Scene {
            canvas: [400, 300],
            background: Background::Color([1, 2, 3]),
            layers: vec![block(Kind::Top)],
            shadow: true,
            note: Note::default(),
        };
        let plain = compose(&scene);
        assert_eq!(plain.get_pixel(200, 150).0, [10, 200, 30, 255]);
        assert_eq!(plain.get_pixel(5, 5).0, [1, 2, 3, 255]);
        scene.note.enabled = true;
        scene.note.text = "NB : PERHATIKAN".into();
        scene.note.size = 0.08;
        let noted = compose(&scene);
        assert!(noted.pixels().any(|p| p.0 == [215, 25, 40, 255]));
        scene.background = Background::Transparent;
        assert_eq!(compose(&scene).get_pixel(5, 5).0[3], 0);
    }

    #[test]
    fn hit_test_ignores_transparent_pixels() {
        let mut image = RgbaImage::new(10, 10);
        image.put_pixel(5, 5, Rgba([0, 0, 0, 255]));
        let layer = Layer::new("titik".into(), Kind::Picture, image, 1.0);
        assert!(layer.hit([100, 100], [55.0, 55.0]));
        assert!(!layer.hit([100, 100], [15.0, 15.0]));
    }
}
