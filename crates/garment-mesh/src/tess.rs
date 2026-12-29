//! Triangulasi panel dengan jarak partikel tertentu. Dasarnya `geometry::triangulate`,
//! lalu sisi panjang dibelah dan diagonal diperbaiki (Delaunay) tanpa menggeser outline.
//! Semua segitiga berputar positif pada koordinat pola (x ke kanan, y ke bawah).
//! Outline yang tidak bisa ditutup dengan benar dilaporkan sebagai [`MeshError`], tidak
//! ditambal diam-diam. Lubang di dalam panel belum didukung model pola (satu outline saja).
use garment_pattern::{geometry, Point};
use std::collections::{HashMap, HashSet};

const MAX_VERTICES: usize = 60_000;
/// Titik bertetangga yang lebih dekat dari ini (mm) dianggap satu titik.
const MERGE: f64 = 1e-3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshError {
    TooFewPoints,
    NotFinite,
    NoArea,
    SelfIntersects,
    /// Triangulasi tidak menutup outline dengan utuh.
    Incomplete,
}

impl MeshError {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TooFewPoints => "titik outline kurang dari tiga",
            Self::NotFinite => "koordinat tidak valid",
            Self::NoArea => "luas outline nol",
            Self::SelfIntersects => "outline memotong atau menyentuh dirinya",
            Self::Incomplete => "outline tidak bisa ditriangulasi utuh",
        }
    }
}

/// Buang titik ganda, lalu pastikan outline adalah poligon sederhana yang punya luas.
fn clean(polygon: &[Point]) -> Result<Vec<Point>, MeshError> {
    if polygon.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(MeshError::NotFinite);
    }
    let mut out: Vec<Point> = Vec::with_capacity(polygon.len());
    for &p in polygon {
        if out.last().is_none_or(|q| q.distance(p) > MERGE) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].distance(out[out.len() - 1]) <= MERGE {
        out.pop();
    }
    if out.len() < 3 {
        Err(MeshError::TooFewPoints)
    } else if geometry::self_intersects(&out) {
        Err(MeshError::SelfIntersects)
    } else if geometry::signed_area(&out).abs() < 1e-3 {
        Err(MeshError::NoArea)
    } else {
        Ok(out)
    }
}

/// Setiap sisi outline dipakai tepat satu segitiga, tanpa segitiga terbalik, luasnya sama.
fn covers(points: &[Point], triangles: &[[u32; 3]]) -> bool {
    let n = points.len() as u32;
    let mut uses: HashMap<Edge, u32> = HashMap::new();
    let mut area = 0.0;
    for &t in triangles {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let twice = cross(a, b, c);
        if twice <= 0.0 {
            return false;
        }
        area += twice / 2.0;
        for e in edges(t) {
            *uses.entry(e).or_default() += 1;
        }
    }
    let exact = geometry::signed_area(points).abs();
    (0..n).all(|i| uses.get(&key(i, (i + 1) % n)) == Some(&1))
        && (area - exact).abs() <= exact * 1e-6
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelMesh {
    /// Koordinat komponen (mm).
    pub points: Vec<Point>,
    pub triangles: Vec<[u32; 3]>,
    /// Indeks titik yang berada di tepi panel.
    pub boundary: Vec<u32>,
}

type Edge = (u32, u32);

fn key(a: u32, b: u32) -> Edge {
    (a.min(b), a.max(b))
}

fn edges(t: [u32; 3]) -> [Edge; 3] {
    [key(t[0], t[1]), key(t[1], t[2]), key(t[2], t[0])]
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// `d` di dalam lingkaran luar segitiga abc (abc berputar positif).
fn in_circle(a: Point, b: Point, c: Point, d: Point) -> bool {
    let row = |p: Point| {
        let (x, y) = (p.x - d.x, p.y - d.y);
        (x, y, x * x + y * y)
    };
    let (a, b, c) = (row(a), row(b), row(c));
    a.0 * (b.1 * c.2 - b.2 * c.1) - a.1 * (b.0 * c.2 - b.2 * c.0) + a.2 * (b.0 * c.1 - b.1 * c.0)
        > 1e-6
}

fn flip(points: &[Point], triangles: &mut [[u32; 3]]) {
    for _ in 0..12 {
        let mut owner: HashMap<Edge, Vec<usize>> = HashMap::new();
        for (i, &t) in triangles.iter().enumerate() {
            for e in edges(t) {
                owner.entry(e).or_default().push(i);
            }
        }
        let mut shared: Vec<(Edge, usize, usize)> = owner
            .into_iter()
            .filter(|(_, v)| v.len() == 2)
            .map(|(e, v)| (e, v[0], v[1]))
            .collect();
        // Urutan tetap agar hasil bisa diulang.
        shared.sort_unstable();
        let mut touched = HashSet::new();
        for ((u, v), i, j) in shared {
            if touched.contains(&i) || touched.contains(&j) {
                continue;
            }
            let t = triangles[i];
            let Some(k) = (0..3).find(|&k| key(t[k], t[(k + 1) % 3]) == (u, v)) else {
                continue;
            };
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let Some(d) = triangles[j].into_iter().find(|&x| x != u && x != v) else {
                continue;
            };
            let p = |i: u32| points[i as usize];
            let convex = cross(p(a), p(d), p(c)) > 1e-6 && cross(p(d), p(b), p(c)) > 1e-6;
            if convex && in_circle(p(a), p(b), p(c), p(d)) {
                triangles[i] = [a, d, c];
                triangles[j] = [d, b, c];
                touched.extend([i, j]);
            }
        }
        if touched.is_empty() {
            break;
        }
    }
}

/// `polygon` adalah outline tertutup; `spacing` panjang sisi segitiga maksimum (mm).
pub fn triangulate(polygon: &[Point], spacing: f64) -> Result<PanelMesh, MeshError> {
    let spacing = spacing.max(2.0);
    let mut points = clean(polygon)?;
    let mut triangles: Vec<[u32; 3]> = geometry::triangulate(&points)
        .into_iter()
        .map(|t| t.map(|i| i as u32))
        .collect();
    if !covers(&points, &triangles) {
        return Err(MeshError::Incomplete);
    }
    let n = points.len() as u32;
    let mut outline: HashSet<Edge> = (0..n).map(|i| key(i, (i + 1) % n)).collect();
    let mut boundary: Vec<u32> = (0..n).collect();
    for _ in 0..24 {
        flip(&points, &mut triangles);
        if points.len() >= MAX_VERTICES {
            break;
        }
        let mut long: Vec<Edge> = triangles
            .iter()
            .flat_map(|&t| edges(t))
            .filter(|&(a, b)| points[a as usize].distance(points[b as usize]) > spacing)
            .collect();
        long.sort_unstable();
        long.dedup();
        if long.is_empty() {
            break;
        }
        let mut mid = HashMap::new();
        for (a, b) in long {
            let m = points.len() as u32;
            points.push(points[a as usize].lerp(points[b as usize], 0.5));
            mid.insert((a, b), m);
            if outline.remove(&(a, b)) {
                outline.insert(key(a, m));
                outline.insert(key(m, b));
                boundary.push(m);
            }
        }
        let mut next = Vec::with_capacity(triangles.len() * 2);
        for t in triangles {
            let m = edges(t).map(|e| mid.get(&e).copied());
            // Putar agar pola pembelahan selalu dimulai dari sisi yang sama.
            let marked = m.iter().filter(|x| x.is_some()).count();
            let start = match marked {
                1 => m.iter().position(Option::is_some),
                2 => m.iter().position(Option::is_none).map(|k| (k + 1) % 3),
                _ => Some(0),
            }
            .unwrap_or(0);
            let [a, b, c] = [t[start], t[(start + 1) % 3], t[(start + 2) % 3]];
            let [ab, bc, ca] = [m[start], m[(start + 1) % 3], m[(start + 2) % 3]];
            match (ab, bc, ca) {
                (Some(ab), Some(bc), Some(ca)) => {
                    next.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
                }
                (Some(ab), Some(bc), None) => {
                    next.extend([[ab, b, bc], [a, ab, bc], [a, bc, c]]);
                }
                (Some(ab), None, None) => next.extend([[a, ab, c], [ab, b, c]]),
                _ => next.push(t),
            }
        }
        triangles = next;
    }
    flip(&points, &mut triangles);
    Ok(PanelMesh {
        points,
        triangles,
        boundary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::{basic_tee_m, geometry::pt};

    fn area(mesh: &PanelMesh) -> f64 {
        mesh.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.points[i as usize]);
                cross(a, b, c).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn mesh_keeps_the_exact_outline_and_has_no_cracks() {
        for piece in &basic_tee_m().pieces {
            let polygon = piece.polygon();
            let mesh = triangulate(&polygon, 25.0).unwrap();
            let exact = geometry::signed_area(&polygon).abs();
            assert!((area(&mesh) - exact).abs() < exact * 1e-6, "{}", piece.name);
            let mut uses: HashMap<Edge, usize> = HashMap::new();
            for &t in &mesh.triangles {
                for e in edges(t) {
                    *uses.entry(e).or_default() += 1;
                }
                let [a, b, c] = t.map(|i| mesh.points[i as usize]);
                for (x, y) in [(a, b), (b, c), (c, a)] {
                    assert!(x.distance(y) <= 25.0 + 1e-6);
                }
            }
            let open: f64 = uses
                .iter()
                .filter(|(_, &n)| n == 1)
                .map(|((a, b), _)| mesh.points[*a as usize].distance(mesh.points[*b as usize]))
                .sum();
            let perimeter: f64 = (0..polygon.len())
                .map(|i| polygon[i].distance(polygon[(i + 1) % polygon.len()]))
                .sum();
            assert!((open - perimeter).abs() < 1e-6, "{}: ada celah", piece.name);
            assert!(uses.values().all(|&n| n <= 2));
        }
    }

    #[test]
    fn finer_spacing_gives_more_vertices() {
        let polygon = basic_tee_m().pieces[0].polygon();
        let coarse = triangulate(&polygon, 70.0).unwrap();
        let fine = triangulate(&polygon, 12.0).unwrap();
        assert!(fine.points.len() > coarse.points.len() * 8);
    }

    /// Bentuk cekung: bintang bergerigi, huruf U, dan sisi lurus dengan titik segaris.
    #[test]
    fn concave_and_collinear_outlines_are_covered_without_flipped_triangles() {
        let star: Vec<Point> = (0..40)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / 40.0;
                let r = if i % 2 == 0 { 300.0 } else { 90.0 };
                pt(r * angle.cos(), r * angle.sin())
            })
            .collect();
        let u: Vec<Point> = [
            (0, 0),
            (100, 0),
            (100, 300),
            (200, 300),
            (200, 0),
            (300, 0),
            (300, 400),
            (0, 400),
        ]
        .map(|(x, y)| pt(x as f64, y as f64))
        .to_vec();
        let square: Vec<Point> = (0..10)
            .map(|i| pt(i as f64 * 30.0, 0.0))
            .chain((0..10).map(|i| pt(300.0, i as f64 * 30.0)))
            .chain((0..10).map(|i| pt(300.0 - i as f64 * 30.0, 300.0)))
            .chain((0..10).map(|i| pt(0.0, 300.0 - i as f64 * 30.0)))
            .collect();
        for shape in [star, u, square] {
            let reversed: Vec<Point> = shape.iter().rev().copied().collect();
            for polygon in [shape, reversed] {
                let mesh = triangulate(&polygon, 40.0).unwrap();
                let exact = geometry::signed_area(&polygon).abs();
                assert!((area(&mesh) - exact).abs() < exact * 1e-6);
                for t in &mesh.triangles {
                    let [a, b, c] = t.map(|i| mesh.points[i as usize]);
                    assert!(cross(a, b, c) > 0.0, "segitiga terbalik atau gepeng");
                }
            }
        }
    }

    #[test]
    fn broken_outlines_are_reported_and_duplicates_merged() {
        let bow = [
            pt(0.0, 0.0),
            pt(100.0, 100.0),
            pt(100.0, 0.0),
            pt(0.0, 100.0),
        ];
        assert_eq!(triangulate(&bow, 20.0), Err(MeshError::SelfIntersects));
        let line = [pt(0.0, 0.0), pt(100.0, 0.0)];
        assert_eq!(triangulate(&line, 20.0), Err(MeshError::TooFewPoints));
        let nan = [pt(0.0, 0.0), pt(f64::NAN, 0.0), pt(0.0, 100.0)];
        assert_eq!(triangulate(&nan, 20.0), Err(MeshError::NotFinite));
        let doubled = [
            pt(0.0, 0.0),
            pt(100.0, 0.0),
            pt(100.0, 0.0),
            pt(0.0, 100.0),
            pt(0.0, 0.0),
        ];
        assert_eq!(triangulate(&doubled, 500.0).unwrap().points.len(), 3);
    }

    #[test]
    fn editor_shapes_with_curves_mesh_at_every_detail_level() {
        use garment_pattern::shapes;
        let mut piece = basic_tee_m().pieces[0].clone();
        let (lo, hi) = (pt(0.0, 0.0), pt(400.0, 250.0));
        for outline in [
            shapes::rectangle(lo, hi),
            shapes::rounded_rectangle(lo, hi, 60.0),
            shapes::ellipse(lo, hi),
        ] {
            piece.outline = outline;
            for spacing in [12.0, 28.0, 70.0] {
                let mesh = triangulate(&piece.polygon(), spacing).unwrap();
                let exact = geometry::signed_area(&piece.polygon()).abs();
                assert!((area(&mesh) - exact).abs() < exact * 1e-6);
            }
        }
    }
}
