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
    /// Pengali lebar terhadap perbandingan asli gambar.
    pub stretch: f32,
    /// Putaran searah jarum jam, dalam derajat, di sekitar titik tengah.
    pub angle: f32,
    /// Dibalik mendatar dan tegak.
    pub flip: [bool; 2],
    /// Lebar dan tinggi berubah bersama.
    pub locked: bool,
}

/// Batas ukuran satu gambar, sebagai kelipatan tinggi kanvas.
const SIZE_LIMIT: std::ops::RangeInclusive<f32> = 0.01..=4.0;

/// Putar `point` mengelilingi `center`; sudut positif searah jarum jam di layar.
fn turn(point: [f32; 2], center: [f32; 2], degrees: f32) -> [f32; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    let (x, y) = (point[0] - center[0], point[1] - center[1]);
    [center[0] + x * c - y * s, center[1] + x * s + y * c]
}

/// Empat sudut persegi setelah diputar, urut dari kiri atas searah jarum jam.
pub fn corners([x, y, w, h]: [f32; 4], degrees: f32) -> [[f32; 2]; 4] {
    let center = [x + w / 2.0, y + h / 2.0];
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| turn(p, center, degrees))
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
            stretch: 1.0,
            angle: 0.0,
            flip: [false; 2],
            locked: true,
        }
    }

    /// Lebar dibagi tinggi gambar aslinya.
    fn aspect(&self) -> f32 {
        self.image.width() as f32 / self.image.height().max(1) as f32
    }

    /// Ubah lebar dalam piksel kanvas; tinggi ikut bila rasionya dikunci.
    pub fn set_width(&mut self, canvas: [u32; 2], width: f32) {
        let [x, y, w, h] = self.rect(canvas);
        if self.locked {
            self.set_height(canvas, h * width / w.max(1.0));
        } else {
            let limit = |v: &f32| v * canvas[1] as f32;
            let width = width.clamp(limit(SIZE_LIMIT.start()), limit(SIZE_LIMIT.end()));
            self.stretch = width / (h * self.aspect()).max(f32::EPSILON);
        }
        // Titik kiri atas tetap di tempat, seperti di kotak W/H aplikasi gambar.
        self.set_position(canvas, [x, y]);
    }

    /// Ubah tinggi dalam piksel kanvas; lebar ikut bila rasionya dikunci.
    pub fn set_height(&mut self, canvas: [u32; 2], height: f32) {
        let [x, y, w, _] = self.rect(canvas);
        self.height = (height / canvas[1] as f32).clamp(*SIZE_LIMIT.start(), *SIZE_LIMIT.end());
        if !self.locked {
            let natural = self.height * canvas[1] as f32 * self.aspect();
            self.stretch = w / natural.max(f32::EPSILON);
        }
        self.set_position(canvas, [x, y]);
    }

    /// Letakkan sudut kiri atas (sebelum diputar) di titik kanvas ini.
    pub fn set_position(&mut self, canvas: [u32; 2], [x, y]: [f32; 2]) {
        let [_, _, w, h] = self.rect(canvas);
        self.center = [
            (x + w / 2.0) / canvas[0] as f32,
            (y + h / 2.0) / canvas[1] as f32,
        ];
    }

    /// Kembali ke perbandingan asli, tanpa putaran dan balik.
    pub fn reset_transform(&mut self) {
        (self.stretch, self.angle, self.flip) = (1.0, 0.0, [false; 2]);
    }

    /// Persegi `[x, y, lebar, tinggi]` dalam piksel kanvas.
    pub fn rect(&self, canvas: [u32; 2]) -> [f32; 4] {
        let h = self.height * canvas[1] as f32;
        let w = h * self.aspect() * self.stretch;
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
        let point = turn(point, [x + w / 2.0, y + h / 2.0], -self.angle);
        let (mut u, mut v) = ((point[0] - x) / w, (point[1] - y) / h);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return false;
        }
        if self.flip[0] {
            u = 1.0 - u;
        }
        if self.flip[1] {
            v = 1.0 - v;
        }
        let px = ((u * self.image.width() as f32) as u32).min(self.image.width() - 1);
        let py = ((v * self.image.height() as f32) as u32).min(self.image.height() - 1);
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

/// Putar gambar; kanvasnya diperbesar agar sudutnya tidak terpotong. Warna dicampur dengan
/// bobot alfa supaya tepi tidak menghitam.
fn rotate(image: &RgbaImage, degrees: f32) -> RgbaImage {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (s, c) = degrees.to_radians().sin_cos();
    // Pembulatan kecil agar putaran 90° tidak menambah satu piksel.
    let size = |v: f32| (v - 1.0e-3).ceil().max(1.0) as u32;
    let width = size(w * c.abs() + h * s.abs());
    let height = size(w * s.abs() + h * c.abs());
    RgbaImage::from_fn(width, height, |x, y| {
        let at = [x as f32 + 0.5, y as f32 + 0.5];
        let center = [width as f32 / 2.0, height as f32 / 2.0];
        let [px, py] = turn(at, center, -degrees);
        let fx = px - center[0] + w / 2.0 - 0.5;
        let fy = py - center[1] + h / 2.0 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let mut color = [0.0_f32; 3];
        let mut alpha = 0.0_f32;
        for (dx, dy, weight) in [
            (0.0, 0.0, (1.0 - tx) * (1.0 - ty)),
            (1.0, 0.0, tx * (1.0 - ty)),
            (0.0, 1.0, (1.0 - tx) * ty),
            (1.0, 1.0, tx * ty),
        ] {
            let (sx, sy) = (x0 + dx, y0 + dy);
            if sx < 0.0 || sy < 0.0 || sx >= w || sy >= h {
                continue;
            }
            let p = image.get_pixel(sx as u32, sy as u32).0;
            let a = f32::from(p[3]) * weight;
            for k in 0..3 {
                color[k] += f32::from(p[k]) * a;
            }
            alpha += a;
        }
        if alpha <= 0.0 {
            return Rgba([0; 4]);
        }
        let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        let [r, g, b] = color.map(|v| byte(v / alpha));
        Rgba([r, g, b, byte(alpha)])
    })
}

/// Tempel `image` seukuran `rect`, dibalik dan diputar mengelilingi tengahnya.
fn place(
    base: &mut RgbaImage,
    image: &RgbaImage,
    [x, y, w, h]: [f32; 4],
    angle: f32,
    flip: [bool; 2],
) {
    let center = [x + w / 2.0, y + h / 2.0];
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    // Layer yang diperbesar jauh melewati kanvas tidak perlu dibuat utuh.
    if w > base.width() * 4 || h > base.height() * 4 {
        return;
    }
    let mut sized = imageops::resize(image, w, h, imageops::FilterType::CatmullRom);
    if flip[0] {
        imageops::flip_horizontal_in_place(&mut sized);
    }
    if flip[1] {
        imageops::flip_vertical_in_place(&mut sized);
    }
    if angle != 0.0 {
        sized = rotate(&sized, angle);
    }
    let left = (center[0] - sized.width() as f32 / 2.0).round() as i64;
    let top = (center[1] - sized.height() as f32 / 2.0).round() as i64;
    imageops::overlay(base, &sized, left, top);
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
            let rect = layer.shadow_rect(scene.canvas);
            place(&mut base, &layer.shadow, rect, layer.angle, layer.flip);
        }
        let rect = layer.rect(scene.canvas);
        place(&mut base, &layer.image, rect, layer.angle, layer.flip);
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
    fn size_and_position_follow_the_typed_numbers() {
        let canvas = [2000, 1000];
        let mut layer = block(Kind::Top);
        layer.set_position(canvas, [100.0, 50.0]);
        layer.set_width(canvas, 300.0);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        assert!(near(layer.rect(canvas), [100.0, 50.0, 300.0, 500.0]));
        layer.locked = false;
        layer.set_height(canvas, 200.0);
        assert!(near(layer.rect(canvas), [100.0, 50.0, 300.0, 200.0]));
        layer.set_width(canvas, 80.0);
        assert!(near(layer.rect(canvas), [100.0, 50.0, 80.0, 200.0]));
    }

    #[test]
    fn rotation_and_flip_reach_the_exported_picture() {
        let mut image = RgbaImage::from_pixel(40, 10, Rgba([255, 0, 0, 255]));
        for x in 20..40 {
            for y in 0..10 {
                image.put_pixel(x, y, Rgba([0, 0, 255, 255]));
            }
        }
        let mut layer = Layer::new("garis".into(), Kind::Picture, image, 0.1);
        layer.angle = 90.0;
        let scene = |layer: &Layer| Scene {
            canvas: [100, 100],
            background: Background::Transparent,
            layers: vec![layer.clone()],
            shadow: false,
            note: Note::default(),
        };
        // Mendatar 40×10 menjadi tegak 10×40; merah di atas.
        let turned = compose(&scene(&layer));
        assert_eq!(turned.get_pixel(50, 35).0, [255, 0, 0, 255]);
        assert_eq!(turned.get_pixel(50, 65).0, [0, 0, 255, 255]);
        assert_eq!(turned.get_pixel(35, 50).0[3], 0);
        assert!(layer.hit([100, 100], [50.0, 35.0]) && !layer.hit([100, 100], [35.0, 50.0]));
        layer.flip[0] = true;
        assert_eq!(
            compose(&scene(&layer)).get_pixel(50, 35).0,
            [0, 0, 255, 255]
        );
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
