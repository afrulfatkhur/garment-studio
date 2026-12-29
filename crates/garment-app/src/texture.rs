//! Tekstur desain per komponen untuk tampilan 3D, disusun dengan aturan yang sama seperti
//! kanvas 2D: warna/gradasi panel, gambar latar penuh panel, lalu artwork menurut layer.
//!
//! Piksel (0,0) = pojok kiri-atas kotak batas komponen; sama dengan UV di `garment_mesh::solid`.
//! Desain sumber tidak diubah: hanya diskalakan ke kerapatan tekstur.
use garment_pattern::{ArtworkInstance, PanelStyle, Piece, Template};
use image::{imageops, Rgba, RgbaImage};
use std::{collections::HashMap, sync::Arc};

/// Warna kain bila panel belum diberi warna.
pub const FABRIC: [u8; 4] = [235, 235, 235, 255];
/// Sisi terpanjang tekstur per komponen.
pub const MAX_SIDE: u32 = 2048;

/// Hasil dekode aset; `None` bila berkasnya rusak.
#[derive(Default)]
pub struct Images(HashMap<String, Option<Arc<RgbaImage>>>);

impl Images {
    fn get(&mut self, t: &Template, id: &str) -> Option<Arc<RgbaImage>> {
        let asset = t.artwork_assets.iter().find(|a| a.id == id)?;
        if asset.bytes.is_empty() {
            return None;
        }
        self.0
            .entry(format!("{id}:{}", asset.bytes.len()))
            .or_insert_with(|| {
                image::load_from_memory(&asset.bytes)
                    .ok()
                    .map(|i| Arc::new(i.to_rgba8()))
            })
            .clone()
    }
}

fn style<'a>(t: &'a Template, piece: &Piece) -> Option<&'a PanelStyle> {
    t.panel_styles.iter().find(|s| s.piece_id == piece.id)
}

/// Artwork milik komponen ini, dari lapisan terbawah.
fn layers<'a>(t: &'a Template, piece: &Piece) -> Vec<&'a ArtworkInstance> {
    let mut list: Vec<_> = t
        .artworks
        .iter()
        .filter(|a| a.piece_id == piece.id && !a.hidden)
        .collect();
    list.sort_by_key(|a| a.layer);
    list
}

/// Kunci cache: berubah hanya bila sesuatu yang memengaruhi tekstur komponen berubah.
pub fn stamp(t: &Template, piece: &Piece) -> String {
    let size = |id: &str| {
        t.artwork_assets
            .iter()
            .find(|a| a.id == id)
            .map_or(0, |a| a.bytes.len())
    };
    let style = style(t, piece);
    let background = style
        .and_then(|s| s.background_asset_id.as_deref())
        .map_or(0, size);
    let art: Vec<_> = layers(t, piece)
        .iter()
        .map(|a| (*a, size(&a.asset_id)))
        .collect();
    format!("{:?}{style:?}{background}{art:?}", piece.bounds())
}

/// Piksel per mm: mengikuti aset paling tajam, dibatasi `max_side`.
fn density(t: &Template, piece: &Piece, images: &mut Images, max_side: u32) -> f64 {
    let (lo, hi) = piece.bounds();
    let (w, h) = ((hi.x - lo.x).max(1.0), (hi.y - lo.y).max(1.0));
    let mut wanted = 1.0_f64;
    if let Some(id) = style(t, piece).and_then(|s| s.background_asset_id.as_deref()) {
        if let Some(image) = images.get(t, id) {
            wanted = wanted
                .max(f64::from(image.width()) / w)
                .max(f64::from(image.height()) / h);
        }
    }
    for art in layers(t, piece) {
        if let Some(image) = images.get(t, &art.asset_id) {
            wanted = wanted.max(f64::from(image.width()) / art.width_mm.abs().max(1.0));
        }
    }
    wanted.min(f64::from(max_side) / w.max(h))
}

fn over(under: &mut Rgba<u8>, top: [u8; 4], opacity: f64) {
    let a = f64::from(top[3]) / 255.0 * opacity.clamp(0.0, 1.0);
    for (u, &t) in under.0.iter_mut().zip(&top).take(3) {
        *u = (f64::from(t) * a + f64::from(*u) * (1.0 - a)).round() as u8;
    }
}

fn base_color(style: Option<&PanelStyle>, u: f64, v: f64) -> Rgba<u8> {
    let mut color = Rgba(FABRIC);
    let Some(style) = style else { return color };
    match &style.gradient {
        Some(g) => {
            let angle = g.angle_deg.to_radians();
            // Sama dengan kanvas 2D: mendatar atau tegak menurut sudut.
            let k = if angle.cos().abs() >= angle.sin().abs() {
                u
            } else {
                v
            };
            for (i, c) in color.0.iter_mut().enumerate().take(3) {
                let (a, b) = (f64::from(g.start_rgba[i]), f64::from(g.end_rgba[i]));
                *c = (a + (b - a) * k).round() as u8;
            }
        }
        None => over(&mut color, style.base_rgba, 1.0),
    }
    color
}

fn bilinear(image: &RgbaImage, u: f64, v: f64) -> [u8; 4] {
    let (w, h) = image.dimensions();
    let x = (u * f64::from(w) - 0.5).clamp(0.0, f64::from(w - 1));
    let y = (v * f64::from(h) - 0.5).clamp(0.0, f64::from(h - 1));
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - f64::from(x0), y - f64::from(y0));
    let mut sum = [0.0_f64; 4];
    for (px, py, k) in [
        (x0, y0, (1.0 - fx) * (1.0 - fy)),
        (x1, y0, fx * (1.0 - fy)),
        (x0, y1, (1.0 - fx) * fy),
        (x1, y1, fx * fy),
    ] {
        let p = image.get_pixel(px, py).0;
        // Dikalikan alfa agar tepi transparan tidak berbayang gelap.
        let alpha = f64::from(p[3]) / 255.0;
        for c in 0..3 {
            sum[c] += f64::from(p[c]) * alpha * k;
        }
        sum[3] += alpha * k;
    }
    let mut out = [0; 4];
    if sum[3] > 1e-6 {
        for c in 0..3 {
            out[c] = (sum[c] / sum[3]).round() as u8;
        }
        out[3] = (sum[3] * 255.0).round() as u8;
    }
    out
}

/// Diperkecil lebih dulu bila sumber jauh lebih rapat, agar motif halus tidak bergerigi.
fn fit_source(image: &Arc<RgbaImage>, width: f64, height: f64) -> Arc<RgbaImage> {
    let (w, h) = (
        width.round().max(1.0) as u32,
        height.round().max(1.0) as u32,
    );
    if image.width() > w * 3 / 2 || image.height() > h * 3 / 2 {
        Arc::new(imageops::resize(
            image.as_ref(),
            w.min(image.width()),
            h.min(image.height()),
            imageops::FilterType::Triangle,
        ))
    } else {
        image.clone()
    }
}

/// Tekstur satu komponen (buram). `problems` diisi nama aset yang tidak bisa dibaca.
pub fn compose(
    t: &Template,
    piece: &Piece,
    images: &mut Images,
    max_side: u32,
    problems: &mut Vec<String>,
) -> RgbaImage {
    let (lo, hi) = piece.bounds();
    let (w, h) = ((hi.x - lo.x).max(1.0), (hi.y - lo.y).max(1.0));
    let k = density(t, piece, images, max_side);
    let width = ((w * k).round() as u32).clamp(1, max_side);
    let height = ((h * k).round() as u32).clamp(1, max_side);
    let panel = style(t, piece);
    let mut out = RgbaImage::from_fn(width, height, |x, y| {
        base_color(
            panel,
            (f64::from(x) + 0.5) / f64::from(width),
            (f64::from(y) + 0.5) / f64::from(height),
        )
    });
    let mut load = |id: &str, images: &mut Images| {
        let image = images.get(t, id);
        if image.is_none() {
            let name = t
                .artwork_assets
                .iter()
                .find(|a| a.id == id)
                .map_or(id, |a| a.name.as_str());
            problems.push(name.to_owned());
        }
        image
    };

    let background = panel.and_then(|s| s.background_asset_id.as_deref());
    if let Some(id) = background {
        if let Some(image) = load(id, images) {
            let image = fit_source(&image, f64::from(width), f64::from(height));
            for (x, y, pixel) in out.enumerate_pixels_mut() {
                let top = bilinear(
                    &image,
                    (f64::from(x) + 0.5) / f64::from(width),
                    (f64::from(y) + 0.5) / f64::from(height),
                );
                over(pixel, top, 1.0);
            }
        }
    }

    if background.is_some() {
        bleed(&mut out, piece);
    }

    for art in layers(t, piece) {
        let Some(image) = load(&art.asset_id, images) else {
            continue;
        };
        let (aw, ah) = (art.width_mm.abs().max(0.1), art.height_mm.abs().max(0.1));
        let image = fit_source(&image, aw * k, ah * k);
        let (cx, cy) = (art.x_mm + aw / 2.0, art.y_mm + ah / 2.0);
        let (sin, cos) = art.rotation_deg.to_radians().sin_cos();
        // Hanya piksel dalam kotak batas artwork yang sudah diputar.
        let (rx, ry) = (
            (aw * cos.abs() + ah * sin.abs()) / 2.0,
            (aw * sin.abs() + ah * cos.abs()) / 2.0,
        );
        let range = |from: f64, to: f64, size: u32| {
            let at = |mm: f64| (mm.max(0.0) as u32).min(size);
            at((from * k).floor())..at((to * k).ceil())
        };
        for y in range(cy - ry - lo.y, cy + ry - lo.y, height) {
            for x in range(cx - rx - lo.x, cx + rx - lo.x, width) {
                let dx = lo.x + (f64::from(x) + 0.5) / k - cx;
                let dy = lo.y + (f64::from(y) + 0.5) / k - cy;
                let mut u = (dx * cos + dy * sin) / aw + 0.5;
                let mut v = (-dx * sin + dy * cos) / ah + 0.5;
                if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                    continue;
                }
                if art.flip_x {
                    u = 1.0 - u;
                }
                if art.flip_y {
                    v = 1.0 - v;
                }
                over(out.get_pixel_mut(x, y), bilinear(&image, u, v), art.opacity);
            }
        }
    }
    out
}

/// Piksel setipis ini di dalam garis pola ikut diisi ulang (tepi antialias, garis outline).
const INSET: i64 = 2;
/// Jarak isian warna tepi ke luar pola.
const BLEED: usize = 24;

/// Warna tepi pola diteruskan ke luar, seperti bleed cetak, agar latar halaman Corel tidak
/// muncul sebagai bintik di jahitan. Bagian dalam pola tidak diubah.
fn bleed(image: &mut RgbaImage, piece: &Piece) {
    let (lo, hi) = piece.bounds();
    let (w, h) = (image.width() as usize, image.height() as usize);
    let (sx, sy) = (
        w as f64 / (hi.x - lo.x).max(1.0),
        h as f64 / (hi.y - lo.y).max(1.0),
    );
    let polygon = piece.polygon();
    let mut inside = vec![false; w * h];
    for y in 0..h {
        let at = lo.y + (y as f64 + 0.5) / sy;
        let mut cuts: Vec<f64> = (0..polygon.len())
            .filter_map(|i| {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                ((a.y <= at) != (b.y <= at))
                    .then(|| (a.x + (b.x - a.x) * (at - a.y) / (b.y - a.y) - lo.x) * sx)
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.as_chunks::<2>().0 {
            let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
            let to = ((pair[1] - 0.5).floor().max(-1.0) + 1.0) as usize;
            for x in from..to.min(w) {
                inside[y * w + x] = true;
            }
        }
    }
    let neighbours = |i: usize| {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
            .into_iter()
            .filter(|&(x, y)| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h)
            .map(move |(x, y)| y as usize * w + x as usize)
    };
    // Kikis beberapa piksel; tepi gambar dianggap tepi pola.
    let mut known = inside.clone();
    for i in 0..w * h {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        let near = [(-INSET, 0), (INSET, 0), (0, -INSET), (0, INSET)];
        known[i] = inside[i]
            && near.iter().all(|&(dx, dy)| {
                let (u, v) = (x + dx, y + dy);
                u >= 0
                    && v >= 0
                    && (u as usize) < w
                    && (v as usize) < h
                    && inside[v as usize * w + u as usize]
            });
    }
    let mut front: Vec<usize> = (0..w * h)
        .filter(|&i| known[i] && neighbours(i).any(|j| !known[j]))
        .collect();
    for _ in 0..BLEED {
        let mut next = Vec::new();
        for &i in &front {
            let color = *image.get_pixel((i % w) as u32, (i / w) as u32);
            for j in neighbours(i) {
                if !known[j] {
                    known[j] = true;
                    image.put_pixel((j % w) as u32, (j / w) as u32, color);
                    next.push(j);
                }
            }
        }
        front = next;
    }
}

/// Rantai mipmap sampai 1 piksel.
pub fn mipmaps(top: RgbaImage) -> Vec<RgbaImage> {
    let mut levels = vec![top];
    loop {
        let last = &levels[levels.len() - 1];
        let (w, h) = last.dimensions();
        if w == 1 && h == 1 {
            return levels;
        }
        let next = imageops::resize(
            last,
            (w / 2).max(1),
            (h / 2).max(1),
            imageops::FilterType::Triangle,
        );
        levels.push(next);
    }
}

#[cfg(test)]
#[path = "texture_tests.rs"]
mod tests;
