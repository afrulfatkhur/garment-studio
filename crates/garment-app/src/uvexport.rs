//! Ekspor panduan UV: PDF vektor untuk CorelDRAW, atau PNG.
use crate::model;
use anyhow::Result;
use garment_mesh::guide::Guide;
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, Stream,
};
use std::path::Path;

/// Sisi halaman bila ukuran asli tidak bisa diperkirakan (mm).
const NOMINAL_MM: f32 = 1000.0;
const PNG_SIDE: u32 = 4096;
const POINTS_PER_MM: f32 = 72.0 / 25.4;

/// Sisi halaman PDF dalam milimeter.
pub fn page_mm(guide: &Guide) -> f32 {
    // Batas halaman PDF adalah 14400 titik (5080 mm).
    guide.side_mm.unwrap_or(NOMINAL_MM).clamp(100.0, 5000.0)
}

/// Halaman persegi berisi garis tepi pola sebagai kurva, bukan gambar.
pub fn pdf(guide: &Guide) -> Result<Document> {
    let side = page_mm(guide) * POINTS_PER_MM;
    let op = |name: &str, values: &[f32]| {
        Operation::new(name, values.iter().map(|&v| Object::Real(v)).collect())
    };
    let mut operations = vec![
        // Hitam murni (K) dengan garis tipis.
        op("K", &[0.0, 0.0, 0.0, 1.0]),
        op("w", &[0.5]),
        op("J", &[1.0]),
        op("j", &[1.0]),
    ];
    // Sumbu Y PDF ke atas, sedangkan v UV ke bawah.
    let at = |p: [f32; 2]| [p[0] * side, side - p[1] * side];
    for path in &guide.paths {
        let closed = path.len() > 2 && path.first() == path.last();
        let points = if closed {
            &path[..path.len() - 1]
        } else {
            path.as_slice()
        };
        for (i, &p) in points.iter().enumerate() {
            operations.push(op(if i == 0 { "m" } else { "l" }, &at(p)));
        }
        if closed {
            operations.push(op("h", &[]));
        }
        operations.push(op("S", &[]));
    }
    let mut document = Document::with_version("1.5");
    let pages = document.new_object_id();
    let content = Content { operations }.encode()?;
    let mut stream = Stream::new(dictionary! {}, content);
    stream.compress()?;
    let content = document.add_object(stream);
    let page = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages,
        "Contents" => content,
        "Resources" => dictionary! {},
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(side), Object::Real(side)],
    });
    document.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page.into()],
            "Count" => 1,
        }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    Ok(document)
}

pub fn save_pdf(guide: &Guide, path: &Path) -> Result<()> {
    pdf(guide)?.save(path)?;
    Ok(())
}

pub fn save_png(guide: &Guide, path: &Path) -> Result<()> {
    let segments: Vec<[[f32; 2]; 2]> = guide
        .paths
        .iter()
        .flat_map(|p| p.windows(2).map(|w| [w[0], w[1]]))
        .collect();
    model::guide_image(&segments, PNG_SIDE).save(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_has_one_square_page_with_vector_paths_at_real_size() {
        let guide = Guide {
            paths: vec![vec![[0.0, 0.0], [0.5, 0.0], [0.5, 0.25], [0.0, 0.0]]],
            side_mm: Some(1000.0),
        };
        let mut bytes = Vec::new();
        pdf(&guide).unwrap().save_to(&mut bytes).unwrap();
        let mut document = Document::load_mem(&bytes).unwrap();
        document.decompress();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 1);
        let page = document.get_dictionary(pages[&1]).unwrap();
        let box_ = page.get(b"MediaBox").unwrap().as_array().unwrap();
        assert!((box_[2].as_float().unwrap() - 2834.6).abs() < 1.0);
        let content = document.get_and_decode_page_content(pages[&1]);
        let ops: Vec<_> = content
            .unwrap()
            .operations
            .into_iter()
            .map(|o| o.operator)
            .collect();
        assert_eq!(&ops[4..], ["m", "l", "l", "h", "S"]);
    }
}
