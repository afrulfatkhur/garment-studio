//! Alur desain lewat CorelDRAW: ekspor pola 1:1 ke PDF, lalu impor hasil editan
//! dan tempelkan sebagai gambar latar tiap komponen.
use crate::canvas::layout;
use anyhow::{bail, Context, Result};
use garment_pattern::{ArtworkAsset, PanelStyle, Point, Template};
use image::{imageops, RgbaImage};
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, Stream,
};
use std::{io::Cursor, sync::Arc};

const MARGIN: f64 = 20.0;
const PT_PER_MM: f64 = 72.0 / 25.4;
/// Sisi terpanjang render halaman dan tekstur per komponen (piksel).
const PAGE_PIXELS: f64 = 6000.0;
const PIECE_PIXELS: u32 = 2048;
const PREFIX: &str = "corel-";

/// Posisi tiap komponen di halaman (mm, asal kiri atas). Ditentukan hanya oleh
/// pola, sehingga ekspor dan impor selalu memakai peta yang sama.
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    /// Geseran dari koordinat komponen ke koordinat halaman.
    pub shifts: Vec<Point>,
}

pub fn sheet(t: &Template) -> Sheet {
    let shifts = layout(&t.pieces);
    let boxes: Vec<(Point, Point)> = t
        .pieces
        .iter()
        .zip(&shifts)
        .map(|(p, s)| {
            let (lo, hi) = p.bounds();
            (point(lo.x + s.x, lo.y + s.y), point(hi.x + s.x, hi.y + s.y))
        })
        .collect();
    let corners: Vec<Point> = boxes.iter().flat_map(|b| [b.0, b.1]).collect();
    let (lo, hi) = garment_pattern::geometry::bounds(&corners);
    Sheet {
        width: hi.x - lo.x + 2.0 * MARGIN,
        height: hi.y - lo.y + 2.0 * MARGIN,
        shifts: shifts
            .into_iter()
            .map(|s| point(s.x - lo.x + MARGIN, s.y - lo.y + MARGIN))
            .collect(),
    }
}

fn point(x: f64, y: f64) -> Point {
    garment_pattern::geometry::pt(x, y)
}

/// PDF satu halaman ukuran asli; outline tetap vektor (kurva Bezier utuh).
pub fn export(t: &Template) -> Result<Vec<u8>> {
    let sheet = sheet(t);
    if sheet.width.max(sheet.height) * PT_PER_MM > 14_400.0 {
        bail!("Susunan pola melebihi batas halaman PDF (508 cm)");
    }
    let mut ops = vec![Operation::new("w", vec![0.5.into()])];
    for (piece, shift) in t.pieces.iter().zip(&sheet.shifts) {
        let at = |p: Point| -> Vec<Object> {
            vec![
                (((p.x + shift.x) * PT_PER_MM) as f32).into(),
                (((sheet.height - p.y - shift.y) * PT_PER_MM) as f32).into(),
            ]
        };
        let Some(first) = piece.outline.first() else {
            continue;
        };
        ops.push(Operation::new("m", at(first.point)));
        for i in 0..piece.outline.len() {
            let [_, c1, c2, end] = piece.control_points(i);
            if piece.outline[i].curve.is_some() {
                ops.push(Operation::new("c", [at(c1), at(c2), at(end)].concat()));
            } else {
                ops.push(Operation::new("l", at(end)));
            }
        }
        ops.push(Operation::new("s", vec![]));
        // Nama ditulis di bawah outline, di luar area cetak komponen.
        let (lo, hi) = piece.bounds();
        let name: String = piece.name.chars().filter(char::is_ascii).collect();
        ops.extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 24.into()]),
            Operation::new("Td", at(point(lo.x, hi.y + 12.0))),
            Operation::new("Tj", vec![Object::string_literal(name)]),
            Operation::new("ET", vec![]),
        ]);
    }

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let content = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations: ops }.encode()?,
    ));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content,
    });
    let size: Vec<Object> = vec![
        0.into(),
        0.into(),
        ((sheet.width * PT_PER_MM) as f32).into(),
        ((sheet.height * PT_PER_MM) as f32).into(),
    ];
    doc.objects.insert(
        pages_id,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            "Resources" => resources, "MediaBox" => size,
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

/// Ukuran halaman (mm) harus sama dengan ekspor; toleransi 1%.
fn check_size(width: f64, height: f64, sheet: &Sheet) -> Result<()> {
    let off = |a: f64, b: f64| (a - b).abs() / b > 0.01;
    if off(width, sheet.width) || off(height, sheet.height) {
        bail!(
            "Ukuran halaman {:.1} × {:.1} cm tidak sama dengan ekspor {:.1} × {:.1} cm. \
             Di Corel jangan ubah ukuran halaman dan matikan bleed.",
            width / 10.0,
            height / 10.0,
            sheet.width / 10.0,
            sheet.height / 10.0
        );
    }
    Ok(())
}

fn render_pdf(bytes: Vec<u8>, sheet: &Sheet) -> Result<RgbaImage> {
    use hayro::{hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE};
    let pdf =
        Pdf::new(Arc::new(bytes)).map_err(|e| anyhow::anyhow!("PDF tidak bisa dibaca: {e:?}"))?;
    let page = pdf
        .pages()
        .iter()
        .next()
        .context("PDF tidak punya halaman")?;
    let (w, h) = page.render_dimensions();
    check_size(f64::from(w) / PT_PER_MM, f64::from(h) / PT_PER_MM, sheet)?;
    let scale = (PAGE_PIXELS / f64::from(w.max(h))) as f32;
    let pixmap = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &Default::default(),
        &Default::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    RgbaImage::from_raw(width, height, pixmap.data_as_u8_slice().to_vec())
        .context("Hasil render PDF tidak valid")
}

/// Terima PDF (halaman pertama) atau PNG/JPG berbingkai sama dengan halaman ekspor.
/// Mengembalikan jumlah komponen yang diberi desain.
pub fn import(t: &mut Template, bytes: Vec<u8>, stamp: u128) -> Result<usize> {
    let sheet = sheet(t);
    let image = if bytes.starts_with(b"%PDF") {
        render_pdf(bytes, &sheet)?
    } else {
        let image = image::load_from_memory(&bytes)
            .context("Berkas bukan PDF, PNG, atau JPG")?
            .to_rgba8();
        let ratio = f64::from(image.width()) / f64::from(image.height());
        check_size(sheet.height * ratio, sheet.height, &sheet)?;
        image
    };
    let per_mm = f64::from(image.width()) / sheet.width;
    let mut designs = Vec::new();
    for (piece, shift) in t.pieces.iter().zip(&sheet.shifts) {
        let (lo, hi) = piece.bounds();
        let px = |mm: f64| (mm * per_mm).round().max(0.0) as u32;
        let (x, y) = (px(lo.x + shift.x), px(lo.y + shift.y));
        let width = px(hi.x - lo.x).min(image.width().saturating_sub(x)).max(1);
        let height = px(hi.y - lo.y).min(image.height().saturating_sub(y)).max(1);
        let mut part = imageops::crop_imm(&image, x, y, width, height).to_image();
        let longest = width.max(height);
        if longest > PIECE_PIXELS {
            let k = f64::from(PIECE_PIXELS) / f64::from(longest);
            part = imageops::resize(
                &part,
                (f64::from(width) * k).round().max(1.0) as u32,
                (f64::from(height) * k).round().max(1.0) as u32,
                imageops::FilterType::Triangle,
            );
        }
        let mut png = Vec::new();
        part.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)?;
        designs.push((piece.id.clone(), piece.name.clone(), part.dimensions(), png));
    }

    // Desain Corel sebelumnya diganti agar berkas project tidak terus membesar.
    t.artwork_assets.retain(|a| !a.id.starts_with(PREFIX));
    for style in &mut t.panel_styles {
        if style
            .background_asset_id
            .as_ref()
            .is_some_and(|id| id.starts_with(PREFIX))
        {
            style.background_asset_id = None;
        }
    }
    let count = designs.len();
    for (i, (piece_id, name, (width_px, height_px), bytes)) in designs.into_iter().enumerate() {
        let id = format!("{PREFIX}{stamp}-{i}");
        t.artwork_assets.push(ArtworkAsset {
            id: id.clone(),
            name: format!("Desain {name}"),
            mime: "image/png".into(),
            width_px,
            height_px,
            bytes,
        });
        match t.panel_styles.iter_mut().find(|s| s.piece_id == piece_id) {
            Some(style) => style.background_asset_id = Some(id),
            None => t.panel_styles.push(PanelStyle {
                piece_id,
                base_rgba: [235, 235, 235, 255],
                gradient: None,
                background_asset_id: Some(id),
            }),
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::basic_tee_m;

    #[test]
    fn exported_pdf_comes_back_onto_every_piece() {
        let mut t = basic_tee_m();
        let pdf = export(&t).unwrap();
        assert_eq!(import(&mut t, pdf.clone(), 1).unwrap(), t.pieces.len());
        assert_eq!(t.artwork_assets.len(), t.pieces.len());
        // Impor ulang mengganti desain lama, tidak menumpuk.
        import(&mut t, pdf, 2).unwrap();
        assert_eq!(t.artwork_assets.len(), t.pieces.len());
    }

    #[test]
    fn colour_painted_over_one_piece_lands_only_there() {
        let mut t = basic_tee_m();
        let s = sheet(&t);
        let (lo, hi) = t.pieces[1].bounds();
        let k = 2.0;
        let mut image = RgbaImage::from_pixel(
            (s.width * k).round() as u32,
            (s.height * k).round() as u32,
            image::Rgba([255, 255, 255, 255]),
        );
        let red = image::Rgba([200, 0, 0, 255]);
        for y in ((lo.y + s.shifts[1].y) * k) as u32..((hi.y + s.shifts[1].y) * k) as u32 {
            for x in ((lo.x + s.shifts[1].x) * k) as u32..((hi.x + s.shifts[1].x) * k) as u32 {
                image.put_pixel(x, y, red);
            }
        }
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        import(&mut t, png, 1).unwrap();
        let centre = |i: usize| {
            let part = image::load_from_memory(&t.artwork_assets[i].bytes)
                .unwrap()
                .to_rgba8();
            *part.get_pixel(part.width() / 2, part.height() / 2)
        };
        assert_eq!(centre(1), red);
        assert_ne!(centre(0), red);
    }

    #[test]
    fn wrong_page_size_is_refused_without_changes() {
        let mut t = basic_tee_m();
        let mut png = Vec::new();
        RgbaImage::new(100, 100)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let before = t.clone();
        assert!(import(&mut t, png, 1).is_err());
        assert_eq!(t, before);
    }
}
