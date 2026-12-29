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
    camera::{add, cross, normalize, scale, sub, Vec3},
    garment::Panel,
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
/// Sisi tepi yang tersambung jahitan tidak diberi dinding.
pub fn build(panel: &Panel, bounds: (Point, Point), thickness_mm: f32) -> SurfaceMesh {
    let Panel {
        mesh,
        positions: mid,
        normals,
        sewn,
        ..
    } = panel;
    // Segitiga pola berputar positif dengan y ke bawah; dari luar urutannya a, c, b.
    let faces: Vec<[u32; 3]> = mesh.triangles.iter().map(|&[a, b, c]| [a, c, b]).collect();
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
            .zip(normals)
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
    for (&p, &n) in mid.iter().zip(normals) {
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
            if directed.contains(&(j, i)) || sewn.contains(&(i.min(j), i.max(j))) {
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
    use crate::{camera::dot, garment};
    use garment_pattern::{basic_tee_m, geometry};

    fn volume(s: &SurfaceMesh) -> f32 {
        s.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| s.positions[i as usize]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// Panel datar menghadap +z.
    fn flat(piece: usize) -> Panel {
        let mut t = basic_tee_m();
        t.pieces = vec![t.pieces.swap_remove(piece)];
        let mut panel = garment::build(&t, 28.0).panels.remove(0).unwrap();
        panel.positions = panel
            .mesh
            .points
            .iter()
            .map(|p| [p.x as f32, -p.y as f32, 0.0])
            .collect();
        panel.normals = vec![[0.0, 0.0, 1.0]; panel.positions.len()];
        panel
    }

    #[test]
    fn thick_panel_has_outward_winding_walls_and_exact_volume() {
        let piece = &basic_tee_m().pieces[0];
        let s = build(&flat(0), piece.bounds(), 4.0);
        let expected = geometry::signed_area(&piece.polygon()).abs() as f32 * 4.0;
        assert!(
            (volume(&s) - expected).abs() < expected * 1e-3,
            "{}",
            volume(&s)
        );
        assert!(s.normals[s.inner.clone()].iter().all(|n| n[2] < -0.99));
        assert!(s.normals[s.walls.clone()].iter().all(|n| n[2].abs() < 0.01));
    }

    #[test]
    fn uvs_follow_the_panel_bounds_and_zero_thickness_is_a_single_sheet() {
        let piece = &basic_tee_m().pieces[4];
        let panel = flat(4);
        let s = build(&panel, piece.bounds(), 0.0);
        assert_eq!(s.positions.len(), panel.mesh.points.len());
        assert_eq!(s.indices.len(), panel.mesh.triangles.len() * 3);
        assert_eq!(s.uvs[0], [0.0, 0.0]);
        assert!(s.uvs.contains(&[1.0, 1.0]));
        assert!(s.uvs.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
    }
}
