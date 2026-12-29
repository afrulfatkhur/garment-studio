//! Panel 3D bertebal dari mesh datar: sisi luar, sisi dalam, dan dinding tepi.
//!
//! Konvensi:
//! - Dunia dalam mm, y ke atas, depan garmen menghadap +z (lihat `camera`).
//! - Segitiga berputar berlawanan jarum jam bila dilihat dari luar; normal menghadap keluar.
//! - Ketebalan dibagi rata di kedua sisi permukaan hasil penataan, sehingga ukuran pola
//!   (permukaan tengah) tidak berubah.
//! - UV: (0,0) pojok kiri-atas kotak batas komponen, (1,1) kanan-bawah, v ke bawah seperti
//!   gambar. Tiap sumbu dinormalkan sendiri, sama dengan potongan desain impor dari Corel.
//!   Sisi dalam memakai UV yang sama dengan sisi luar.
use crate::{
    arrange::Placement,
    camera::{add, cross, normalize, scale, sub, Vec3},
    tess::PanelMesh,
};
use garment_pattern::Point;
use std::{collections::HashSet, ops::Range};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// Titik sisi luar, sisi dalam, lalu dinding tepi; ketiganya berurutan.
    pub outer: Range<usize>,
    pub inner: Range<usize>,
    pub walls: Range<usize>,
}

/// `bounds` adalah `Piece::bounds()`. Ketebalan 0 menghasilkan satu permukaan saja.
pub fn build(
    mesh: &PanelMesh,
    placement: &Placement,
    bounds: (Point, Point),
    thickness_mm: f32,
) -> SurfaceMesh {
    let mid: Vec<Vec3> = mesh.points.iter().map(|&p| placement.point(p)).collect();
    // Segitiga pola berputar positif dengan y ke bawah; di dunia y ke atas jadi terbalik,
    // kecuali pada panel yang dicerminkan.
    let faces: Vec<[u32; 3]> = mesh
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            if placement.mirrored() {
                [a, b, c]
            } else {
                [a, c, b]
            }
        })
        .collect();
    let mut normals = vec![[0.0_f32; 3]; mid.len()];
    for t in &faces {
        let [a, b, c] = t.map(|i| mid[i as usize]);
        // Panjang hasil kali silang sebanding luas, jadi segitiga kecil berbobot kecil.
        let n = cross(sub(b, a), sub(c, a));
        for &i in t {
            normals[i as usize] = add(normals[i as usize], n);
        }
    }
    let normals: Vec<Vec3> = normals.into_iter().map(normalize).collect();
    let (lo, hi) = bounds;
    let uv = |p: &Point| {
        [
            ((p.x - lo.x) / (hi.x - lo.x).max(1e-9)) as f32,
            ((p.y - lo.y) / (hi.y - lo.y).max(1e-9)) as f32,
        ]
    };
    let uvs: Vec<[f32; 2]> = mesh.points.iter().map(uv).collect();
    let half = thickness_mm.max(0.0) / 2.0;
    let count = mid.len() as u32;

    let mut out = SurfaceMesh {
        positions: mid
            .iter()
            .zip(&normals)
            .map(|(&p, &n)| add(p, scale(n, half)))
            .collect(),
        normals: normals.clone(),
        uvs: uvs.clone(),
        indices: faces.concat(),
        outer: 0..mid.len(),
        inner: mid.len()..mid.len(),
        walls: mid.len()..mid.len(),
    };
    if half == 0.0 {
        return out;
    }
    for (&p, &n) in mid.iter().zip(&normals) {
        out.positions.push(add(p, scale(n, -half)));
        out.normals.push(scale(n, -1.0));
    }
    out.uvs.extend_from_slice(&uvs);
    out.indices.extend(
        faces
            .iter()
            .flat_map(|&[a, b, c]| [a, c, b].map(|i| i + count)),
    );
    out.inner = mid.len()..mid.len() * 2;

    // Sisi tepi adalah sisi berarah yang tidak punya pasangan berlawanan.
    let directed: HashSet<(u32, u32)> = faces
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .collect();
    for &[a, b, c] in &faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            if directed.contains(&(j, i)) {
                continue;
            }
            let corners = [i, i + count, j + count, j].map(|k| out.positions[k as usize]);
            let normal = normalize(cross(
                sub(corners[2], corners[0]),
                sub(corners[3], corners[1]),
            ));
            let base = out.positions.len() as u32;
            for (corner, k) in corners.into_iter().zip([i, i, j, j]) {
                out.positions.push(corner);
                out.normals.push(normal);
                out.uvs.push(uvs[k as usize]);
            }
            out.indices
                .extend([0, 1, 2, 0, 2, 3].map(|offset| base + offset));
        }
    }
    out.walls = out.inner.end..out.positions.len();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{arrange::arrange, camera::dot, tess::triangulate};
    use garment_pattern::{assembly::assemble, basic_tee_m, geometry};
    use std::collections::HashMap;

    /// Titik yang berimpit dianggap satu, lalu tiap sisi harus dipakai sekali per arah.
    fn closed(s: &SurfaceMesh) -> bool {
        let weld = |i: u32| s.positions[i as usize].map(|v| (v * 100.0).round() as i64);
        let mut edges: HashMap<_, i32> = HashMap::new();
        for t in s.indices.chunks(3) {
            for k in 0..3 {
                *edges.entry((weld(t[k]), weld(t[(k + 1) % 3]))).or_default() += 1;
            }
        }
        edges
            .iter()
            .all(|((a, b), &n)| n == 1 && edges.get(&(*b, *a)) == Some(&1))
    }

    fn volume(s: &SurfaceMesh) -> f32 {
        s.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| s.positions[i as usize]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    #[test]
    fn thick_panel_is_closed_with_outward_winding_and_exact_volume() {
        let piece = &basic_tee_m().pieces[0];
        let mesh = triangulate(&piece.polygon(), 28.0).unwrap();
        let flat = Placement::Flat {
            origin: [0.0; 3],
            left: 0.0,
            top: 0.0,
        };
        let s = build(&mesh, &flat, piece.bounds(), 4.0);
        assert!(closed(&s));
        let expected = geometry::signed_area(&piece.polygon()).abs() as f32 * 4.0;
        assert!(
            (volume(&s) - expected).abs() < expected * 1e-3,
            "{}",
            volume(&s)
        );
        assert!(s.normals[s.outer.clone()].iter().all(|n| n[2] > 0.99));
        assert!(s.normals[s.inner.clone()].iter().all(|n| n[2] < -0.99));
        assert!(s.normals[s.walls.clone()].iter().all(|n| n[2].abs() < 0.01));
    }

    #[test]
    fn arranged_panels_face_away_from_the_body_and_stay_closed() {
        let t = basic_tee_m();
        let places = arrange(&t, &assemble(&t));
        for (piece, place) in t.pieces.iter().zip(&places) {
            let mesh = triangulate(&piece.polygon(), 28.0).unwrap();
            let s = build(&mesh, place, piece.bounds(), 2.0);
            assert!(closed(&s), "{}", piece.name);
            assert!(volume(&s) > 0.0, "{}", piece.name);
            for i in s.outer.clone() {
                let p = place.point(mesh.points[i]);
                let from_axis = match *place {
                    Placement::Tube { origin, axis, .. } => {
                        let from = sub(p, origin);
                        sub(from, scale(axis, dot(from, axis)))
                    }
                    _ => [p[0], 0.0, p[2]],
                };
                assert!(
                    dot(s.normals[i], from_axis) > 0.0,
                    "{} titik {i}",
                    piece.name
                );
            }
        }
    }

    #[test]
    fn uvs_follow_the_panel_bounds_and_zero_thickness_is_a_single_sheet() {
        let t = basic_tee_m();
        let piece = &t.pieces[4];
        let mesh = triangulate(&piece.polygon(), 70.0).unwrap();
        let place = arrange(&t, &assemble(&t))[4];
        let s = build(&mesh, &place, piece.bounds(), 0.0);
        assert_eq!(s.positions.len(), mesh.points.len());
        assert_eq!(s.indices.len(), mesh.triangles.len() * 3);
        assert_eq!(s.uvs[0], [0.0, 0.0]);
        assert_eq!(s.uvs[2], [1.0, 1.0]);
        assert!(s.uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
    }
}
