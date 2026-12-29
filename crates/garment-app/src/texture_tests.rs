//! Pemetaan desain ke permukaan 3D: letak, orientasi, transparansi, dan kesinambungan.
use super::*;
use crate::design;
use garment_mesh::{camera, garment, pose, solid};
use garment_pattern::{assembly::assemble, basic_tee_m_sewn, ArtworkAsset, PanelGradient};
use std::io::Cursor;

const RED: [u8; 4] = [220, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 220, 255];

fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

fn asset(t: &mut Template, id: &str, image: &RgbaImage) {
    t.artwork_assets.push(ArtworkAsset {
        id: id.into(),
        name: id.into(),
        mime: "image/png".into(),
        width_px: image.width(),
        height_px: image.height(),
        bytes: png(image),
    });
}

/// Kiri merah, kanan biru, bawah transparan.
fn marker() -> RgbaImage {
    RgbaImage::from_fn(200, 100, |x, y| {
        Rgba(if y >= 75 {
            [0, 0, 0, 0]
        } else if x < 100 {
            RED
        } else {
            BLUE
        })
    })
}

fn art(piece: &str, asset: &str, x: f64, y: f64) -> ArtworkInstance {
    ArtworkInstance {
        id: format!("{piece}-{asset}"),
        asset_id: asset.into(),
        piece_id: piece.into(),
        x_mm: x,
        y_mm: y,
        width_mm: 200.0,
        height_mm: 100.0,
        rotation_deg: 0.0,
        flip_x: false,
        flip_y: false,
        locked: false,
        hidden: false,
        opacity: 1.0,
        layer: 0,
    }
}

fn texture(t: &Template, piece: usize) -> RgbaImage {
    compose(
        t,
        &t.pieces[piece],
        &mut Images::default(),
        MAX_SIDE,
        &mut Vec::new(),
    )
}

/// Warna tekstur pada titik pola.
fn at(t: &Template, image: &RgbaImage, piece: usize, x: f64, y: f64) -> [u8; 4] {
    let (lo, hi) = t.pieces[piece].bounds();
    let px = ((x - lo.x) / (hi.x - lo.x) * f64::from(image.width())) as u32;
    let py = ((y - lo.y) / (hi.y - lo.y) * f64::from(image.height())) as u32;
    image
        .get_pixel(px.min(image.width() - 1), py.min(image.height() - 1))
        .0
}

#[test]
fn artwork_lands_on_its_own_panel_at_the_right_place() {
    let mut t = basic_tee_m_sewn();
    asset(&mut t, "m", &marker());
    for (i, id) in ["front", "back", "sleeve-left", "sleeve-right"]
        .iter()
        .enumerate()
    {
        let (lo, _) = t.pieces[i].bounds();
        let mut only = t.clone();
        only.artworks = vec![art(id, "m", lo.x + 50.0, lo.y + 100.0)];
        for other in 0..4 {
            let image = texture(&only, other);
            let got = at(&only, &image, other, lo.x + 100.0, lo.y + 130.0);
            assert_eq!(got == RED, other == i, "{id} di komponen {other}: {got:?}");
        }
        let image = texture(&only, i);
        assert_eq!(at(&only, &image, i, lo.x + 200.0, lo.y + 130.0), BLUE);
    }
}

#[test]
fn transparency_shows_the_panel_colour_and_opacity_blends() {
    let mut t = basic_tee_m_sewn();
    asset(&mut t, "m", &marker());
    t.panel_styles.push(PanelStyle {
        piece_id: "front".into(),
        base_rgba: [0, 120, 0, 255],
        gradient: None,
        background_asset_id: None,
    });
    let mut a = art("front", "m", 100.0, 100.0);
    a.opacity = 0.5;
    t.artworks = vec![a];
    let image = texture(&t, 0);
    assert_eq!(at(&t, &image, 0, 150.0, 190.0), [0, 120, 0, 255]);
    assert_eq!(at(&t, &image, 0, 150.0, 130.0), [110, 60, 0, 255]);
}

#[test]
fn flip_rotation_layer_and_hidden_behave_as_named() {
    let mut t = basic_tee_m_sewn();
    asset(&mut t, "m", &marker());
    let base = art("front", "m", 100.0, 200.0);
    let colour = |t: &Template, x: f64, y: f64| at(t, &texture(t, 0), 0, x, y);

    let mut flipped = base.clone();
    flipped.flip_x = true;
    t.artworks = vec![flipped];
    assert_eq!(colour(&t, 130.0, 230.0), BLUE);

    // Diputar 180°: kiri jadi kanan dan bagian transparan pindah ke atas.
    let mut turned = base.clone();
    turned.rotation_deg = 180.0;
    t.artworks = vec![turned];
    assert_eq!(colour(&t, 130.0, 270.0), BLUE);
    assert_eq!(colour(&t, 130.0, 205.0), FABRIC);

    let mut top = base.clone();
    top.flip_x = true;
    top.layer = 5;
    t.artworks = vec![top.clone(), base.clone()];
    assert_eq!(colour(&t, 130.0, 230.0), BLUE);
    top.hidden = true;
    t.artworks = vec![top, base];
    assert_eq!(colour(&t, 130.0, 230.0), RED);
}

#[test]
fn gradient_and_background_fill_the_whole_panel() {
    let mut t = basic_tee_m_sewn();
    t.panel_styles.push(PanelStyle {
        piece_id: "back".into(),
        base_rgba: RED,
        gradient: Some(PanelGradient {
            start_rgba: RED,
            end_rgba: BLUE,
            angle_deg: 90.0,
        }),
        background_asset_id: None,
    });
    let image = texture(&t, 1);
    let top = image.get_pixel(5, 0).0;
    let bottom = image.get_pixel(5, image.height() - 1).0;
    assert!(top[0] > 210 && top[2] < 10 && bottom[2] > 210 && bottom[0] < 10);

    asset(
        &mut t,
        "bg",
        &RgbaImage::from_fn(200, 100, |x, _| Rgba(if x < 100 { RED } else { BLUE })),
    );
    t.panel_styles[0].background_asset_id = Some("bg".into());
    let image = texture(&t, 1);
    assert_eq!(image.get_pixel(5, 5).0, RED);
    assert_eq!(image.get_pixel(image.width() - 5, 5).0, BLUE);
}

#[test]
fn resolution_follows_the_source_and_is_capped() {
    let mut t = basic_tee_m_sewn();
    let (lo, hi) = t.pieces[0].bounds();
    let ratio = (hi.x - lo.x) / (hi.y - lo.y);
    asset(&mut t, "big", &RgbaImage::from_pixel(3000, 4100, Rgba(RED)));
    t.panel_styles.push(PanelStyle {
        piece_id: "front".into(),
        base_rgba: FABRIC,
        gradient: None,
        background_asset_id: Some("big".into()),
    });
    let image = texture(&t, 0);
    assert_eq!(image.width().max(image.height()), MAX_SIDE);
    let got = f64::from(image.width()) / f64::from(image.height());
    assert!((got - ratio).abs() < 0.01, "proporsi berubah: {got}");
    let levels = mipmaps(image);
    assert_eq!(levels.last().unwrap().dimensions(), (1, 1));
}

#[test]
fn broken_images_are_reported_and_leave_the_fabric() {
    let mut t = basic_tee_m_sewn();
    asset(&mut t, "rusak", &marker());
    t.artwork_assets[0].bytes = b"bukan gambar".to_vec();
    t.artworks = vec![art("front", "rusak", 100.0, 200.0)];
    let mut problems = Vec::new();
    let image = compose(
        &t,
        &t.pieces[0],
        &mut Images::default(),
        MAX_SIDE,
        &mut problems,
    );
    assert_eq!(problems, ["rusak"]);
    assert_eq!(at(&t, &image, 0, 130.0, 230.0), FABRIC);
}

/// Motif garis datar pada lembar ekspor harus bertemu di jahitan sisi dan bahu yang sejajar.
#[test]
fn a_corel_sheet_stays_continuous_across_the_side_seams() {
    let mut t = basic_tee_m_sewn();
    let sheet = design::sheet(&t);
    let k = 2.0;
    // Warna hanya bergantung pada tinggi di pola, bukan pada letak komponen di lembar.
    let mut image = RgbaImage::new(
        (sheet.width * k).round() as u32,
        (sheet.height * k).round() as u32,
    );
    let stripe = |y: f64| {
        if ((y / 80.0).floor() as i64).rem_euclid(2) == 0 {
            RED
        } else {
            BLUE
        }
    };
    for (piece, shift) in t.pieces.iter().zip(&sheet.shifts) {
        let (lo, hi) = piece.bounds();
        for py in ((lo.y + shift.y) * k) as u32..((hi.y + shift.y) * k).ceil() as u32 {
            for px in ((lo.x + shift.x) * k) as u32..((hi.x + shift.x) * k).ceil() as u32 {
                if px < image.width() && py < image.height() {
                    image.put_pixel(px, py, Rgba(stripe(f64::from(py) / k - shift.y)));
                }
            }
        }
    }
    design::import(&mut t, png(&image), 7).unwrap();
    let g = garment::build(&t, 28.0);
    let textures = [texture(&t, 0), texture(&t, 1)];
    let mut checked = 0;
    for seam in g.seams.iter().filter(|s| s.seam == 3 || s.seam == 4) {
        for (&(i, u), &(j, v)) in seam.a.iter().zip(&seam.b) {
            let p = g.panels[i].as_ref().unwrap().mesh.points[u as usize];
            let q = g.panels[j].as_ref().unwrap().mesh.points[v as usize];
            // Lewati titik yang berada tepat di batas garis.
            if (p.y % 80.0).min(80.0 - p.y % 80.0) < 3.0 {
                continue;
            }
            let a = at(&t, &textures[i], i, p.x, p.y);
            let b = at(&t, &textures[j], j, q.x, q.y);
            assert_eq!(a, b, "jahitan #{} pada y {}", seam.seam, p.y);
            assert_eq!(a, stripe(p.y));
            checked += 1;
        }
    }
    assert!(checked > 20, "{checked}");
}

/// Dilihat dari luar, u bertambah ke kanan dan v ke bawah: tulisan tidak pernah terbalik.
#[test]
fn no_panel_shows_its_design_mirrored_in_any_pose() {
    let t = basic_tee_m_sewn();
    let g = garment::build(&t, 14.0);
    let roles: Vec<_> = assemble(&t).panels.iter().map(|p| p.role).collect();
    for angle in [0.0, pose::RELAXED] {
        let posed = pose::apply(&g, &roles, angle);
        for (i, panel) in posed.panels.iter().enumerate() {
            let s = solid::build(panel.as_ref().unwrap(), t.pieces[i].bounds(), 0.6);
            let (mut right, mut wrong) = (0.0_f32, 0.0_f32);
            for tri in s.indices.chunks(3) {
                let ids = [tri[0], tri[1], tri[2]].map(|v| v as usize);
                if !ids.iter().all(|v| s.outer.contains(v)) {
                    continue;
                }
                let [a, b, c] = ids.map(|v| s.positions[v]);
                let [ua, ub, uc] = ids.map(|v| s.uvs[v]);
                let n = camera::cross(camera::sub(b, a), camera::sub(c, a));
                let area = camera::dot(n, n).sqrt();
                // Arah putar pada gambar (v ke bawah) dibanding arah putar dilihat dari luar.
                let turn = (ub[0] - ua[0]) * (uc[1] - ua[1]) - (ub[1] - ua[1]) * (uc[0] - ua[0]);
                let outward = camera::dot(
                    n,
                    ids.iter()
                        .fold([0.0; 3], |sum, &v| camera::add(sum, s.normals[v])),
                );
                if (turn < 0.0) == (outward > 0.0) {
                    right += area;
                } else {
                    wrong += area;
                }
            }
            assert!(
                wrong < right * 0.02,
                "{} {angle}°: {wrong} dari {right}",
                t.pieces[i].name
            );
        }
    }
}

/// Latar putih halaman Corel di luar garis pola tidak boleh muncul di tepi panel.
#[test]
fn page_background_outside_the_outline_does_not_reach_the_seams() {
    let mut t = basic_tee_m_sewn();
    let sheet = design::sheet(&t);
    let k = 3.0;
    let mut image = RgbaImage::from_pixel(
        (sheet.width * k).round() as u32,
        (sheet.height * k).round() as u32,
        Rgba([255, 255, 255, 255]),
    );
    let piece = &t.pieces[0];
    let polygon = piece.polygon();
    let shift = sheet.shifts[0];
    for (x, y, p) in image.enumerate_pixels_mut() {
        let at = garment_pattern::geometry::pt(
            (f64::from(x) + 0.5) / k - shift.x,
            (f64::from(y) + 0.5) / k - shift.y,
        );
        if garment_pattern::geometry::contains(&polygon, at) {
            *p = Rgba(RED);
        }
    }
    design::import(&mut t, png(&image), 3).unwrap();
    let image = texture(&t, 0);
    for point in t.pieces[0].polygon() {
        let got = at(&t, &image, 0, point.x, point.y);
        assert!(got[1] < 60, "{point:?}: {got:?}");
    }
}
