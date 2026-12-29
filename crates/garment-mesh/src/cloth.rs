//! Fondasi simulasi kain: parameter bahan, pengaturan, dan batasan (constraint) yang
//! diturunkan dari mesh serta jahitan. BELUM ADA SOLVER FISIKA; tidak ada drape yang dihitung.
use crate::{arrange::Placement, camera::Vec3, tess::PanelMesh};
use garment_pattern::{assembly::Assembly, sewing, Point, Template};
use std::collections::HashMap;

/// Sifat bahan. Kekakuan 0..1; belum dikalibrasi terhadap kain nyata.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fabric {
    pub thickness_mm: f32,
    pub weight_gsm: f32,
    pub stretch: f32,
    pub shear: f32,
    pub bend: f32,
    pub friction: f32,
}

impl Default for Fabric {
    /// Perkiraan awal jersey katun.
    fn default() -> Self {
        Self {
            thickness_mm: 0.6,
            weight_gsm: 180.0,
            stretch: 0.8,
            shear: 0.5,
            bend: 0.1,
            friction: 0.4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// mm/s².
    pub gravity: Vec3,
    pub particle_distance_mm: f32,
    pub substeps: u32,
    pub iterations: u32,
    pub collision_margin_mm: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gravity: [0.0, -9810.0, 0.0],
            particle_distance_mm: 20.0,
            substeps: 4,
            iterations: 10,
            collision_margin_mm: 3.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Distance {
    pub i: u32,
    pub j: u32,
    /// Panjang istirahat dari pola 2D (mm).
    pub rest: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cloth {
    pub positions: Vec<Vec3>,
    pub inverse_mass: Vec<f32>,
    pub triangles: Vec<[u32; 3]>,
    pub stretch: Vec<Distance>,
    /// Pasangan titik berseberangan pada dua segitiga bertetangga.
    pub bend: Vec<Distance>,
    /// Pasangan partikel yang harus bertemu (panjang istirahat nol).
    pub seams: Vec<Distance>,
}

/// `meshes` dan `placements` sejajar dengan `Template::pieces`.
pub fn build(
    t: &Template,
    assembly: &Assembly,
    meshes: &[PanelMesh],
    placements: &[Placement],
    fabric: &Fabric,
    settings: &Settings,
) -> Cloth {
    let mut out = Cloth::default();
    let mut offsets = Vec::with_capacity(meshes.len());
    for (mesh, placement) in meshes.iter().zip(placements) {
        let base = out.positions.len() as u32;
        offsets.push(base);
        out.positions
            .extend(mesh.points.iter().map(|&p| placement.point(p)));
        let mut mass = vec![0.0_f32; mesh.points.len()];
        let mut opposite: HashMap<(u32, u32), u32> = HashMap::new();
        for &triangle in &mesh.triangles {
            let [a, b, c] = triangle.map(|i| mesh.points[i as usize]);
            let area_m2 =
                (((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0e6) as f32;
            for k in 0..3 {
                let (i, j, other) = (triangle[k], triangle[(k + 1) % 3], triangle[(k + 2) % 3]);
                mass[i as usize] += area_m2 * fabric.weight_gsm / 1000.0 / 3.0;
                let rest = |x: u32, y: u32| Distance {
                    i: base + x,
                    j: base + y,
                    rest: mesh.points[x as usize].distance(mesh.points[y as usize]) as f32,
                };
                match opposite.remove(&(i.min(j), i.max(j))) {
                    Some(far) => out.bend.push(rest(far, other)),
                    None => {
                        opposite.insert((i.min(j), i.max(j)), other);
                        out.stretch.push(rest(i, j));
                    }
                }
            }
            out.triangles.push(triangle.map(|i| base + i));
        }
        out.inverse_mass
            .extend(mass.iter().map(|&m| if m > 0.0 { 1.0 / m } else { 0.0 }));
    }
    let nearest = |piece: usize, p: Point| -> Option<u32> {
        let mesh = meshes.get(piece)?;
        mesh.boundary
            .iter()
            .min_by(|&&a, &&b| {
                mesh.points[a as usize]
                    .distance(p)
                    .total_cmp(&mesh.points[b as usize].distance(p))
            })
            .map(|&i| offsets[piece] + i)
    };
    for seam in t.seams.iter().filter(|s| assembly.seams.contains(&s.id)) {
        let longest = sewing::side_length(t, &seam.a)
            .into_iter()
            .chain(sewing::side_length(t, &seam.b))
            .fold(0.0_f64, f64::max);
        let count = (longest / f64::from(settings.particle_distance_mm.max(1.0))).ceil() as usize;
        for link in sewing::matched(t, seam, count + 1) {
            if let (Some(i), Some(j)) =
                (nearest(link.a_piece, link.a), nearest(link.b_piece, link.b))
            {
                out.seams.push(Distance { i, j, rest: 0.0 });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{arrange::arrange, tess};
    use garment_pattern::{assembly::assemble, basic_tee_m, sewing::EdgeRef};

    #[test]
    fn constraints_come_from_the_pattern_and_the_seams() {
        let mut t = basic_tee_m();
        let edge = |p: &str, e: &str| EdgeRef {
            piece: p.into(),
            edge: e.into(),
        };
        sewing::add(
            &mut t,
            edge("front", "sisi_kanan"),
            edge("back", "sisi_kiri"),
        )
        .unwrap();
        let assembly = assemble(&t);
        let meshes: Vec<_> = t
            .pieces
            .iter()
            .map(|p| tess::triangulate(&p.polygon(), 40.0).unwrap())
            .collect();
        let cloth = build(
            &t,
            &assembly,
            &meshes,
            &arrange(&t, &assembly),
            &Fabric::default(),
            &Settings::default(),
        );
        assert_eq!(cloth.positions.len(), cloth.inverse_mass.len());
        assert!(!cloth.bend.is_empty() && cloth.stretch.len() > cloth.triangles.len());
        assert!(cloth.seams.len() > 5);
        assert!(cloth.inverse_mass.iter().all(|&m| m > 0.0));
        // Massa total sama dengan luas kain × gramasi.
        let mass: f32 = cloth.inverse_mass.iter().map(|m| 1.0 / m).sum();
        let area: f64 = t.pieces.iter().map(|p| p.area()).sum();
        let expected = (area / 1.0e6) as f32 * 0.18;
        assert!(
            (mass - expected).abs() < expected * 0.01,
            "{mass} {expected}"
        );
    }
}
