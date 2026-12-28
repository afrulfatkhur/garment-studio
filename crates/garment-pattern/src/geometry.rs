//! Geometri 2D dalam milimeter. x ke kanan, y ke bawah.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn cubic_closest_t(points: [Point; 4], query: Point) -> f64 {
    const SAMPLES: usize = 32;
    let mut best = (0.0, f64::INFINITY);
    for i in 0..=SAMPLES {
        let t = i as f64 / SAMPLES as f64;
        let point = cubic(points, t);
        let distance = (point.x - query.x).powi(2) + (point.y - query.y).powi(2);
        if distance < best.1 {
            best = (t, distance);
        }
    }
    let mut lo = (best.0 - 1.0 / SAMPLES as f64).max(0.0);
    let mut hi = (best.0 + 1.0 / SAMPLES as f64).min(1.0);
    for _ in 0..24 {
        let a = lo + (hi - lo) / 3.0;
        let b = hi - (hi - lo) / 3.0;
        let pa = cubic(points, a);
        let pb = cubic(points, b);
        let da = (pa.x - query.x).powi(2) + (pa.y - query.y).powi(2);
        let db = (pb.x - query.x).powi(2) + (pb.y - query.y).powi(2);
        if da <= db {
            hi = b;
        } else {
            lo = a;
        }
    }
    (lo + hi) * 0.5
}

pub fn cubic_length(p: [Point; 4], tolerance: f64) -> f64 {
    fn recurse(points: [Point; 4], tolerance: f64, depth: u8) -> f64 {
        let chord = points[0].distance(points[3]);
        let polygon = points[0].distance(points[1])
            + points[1].distance(points[2])
            + points[2].distance(points[3]);
        if depth == 0 || polygon - chord <= tolerance {
            return (polygon + chord) * 0.5;
        }
        let a = points[0].lerp(points[1], 0.5);
        let b = points[1].lerp(points[2], 0.5);
        let c = points[2].lerp(points[3], 0.5);
        let d = a.lerp(b, 0.5);
        let e = b.lerp(c, 0.5);
        let mid = d.lerp(e, 0.5);
        recurse([points[0], a, d, mid], tolerance * 0.5, depth - 1)
            + recurse([mid, e, c, points[3]], tolerance * 0.5, depth - 1)
    }
    recurse(p, tolerance.max(1e-6), 20)
}

pub fn cubic_bounds(p: [Point; 4]) -> (Point, Point) {
    fn coordinate(p: [f64; 4], result: &mut Vec<f64>) {
        let a = -p[0] + 3.0 * p[1] - 3.0 * p[2] + p[3];
        let b = 2.0 * (p[0] - 2.0 * p[1] + p[2]);
        let c = p[1] - p[0];
        if a.abs() < 1e-12 {
            if b.abs() >= 1e-12 {
                let t = -c / b;
                if 0.0 < t && t < 1.0 {
                    result.push(t);
                }
            }
        } else {
            let discriminant = b * b - 4.0 * a * c;
            if discriminant >= 0.0 {
                let root = discriminant.sqrt();
                for t in [(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)] {
                    if 0.0 < t && t < 1.0 {
                        result.push(t);
                    }
                }
            }
        }
    }
    let mut parameters = vec![0.0, 1.0];
    coordinate([p[0].x, p[1].x, p[2].x, p[3].x], &mut parameters);
    coordinate([p[0].y, p[1].y, p[2].y, p[3].y], &mut parameters);
    let points: Vec<_> = parameters.into_iter().map(|t| cubic(p, t)).collect();
    bounds(&points)
}

pub const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

impl Point {
    pub fn distance(self, o: Point) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }
    pub fn lerp(self, o: Point, t: f64) -> Point {
        pt(self.x + (o.x - self.x) * t, self.y + (o.y - self.y) * t)
    }
}

/// Titik pada kurva Bezier kubik.
pub fn cubic(p: [Point; 4], t: f64) -> Point {
    let [a, b, c, d] = p;
    let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
    ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
}

pub fn length(line: &[Point]) -> f64 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Luas bertanda (rumus shoelace). Positif berarti searah jarum jam di layar.
pub fn signed_area(poly: &[Point]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0
}

/// (min, max). Nol bila kosong.
pub fn bounds(points: &[Point]) -> (Point, Point) {
    let first = points.first().copied().unwrap_or_default();
    points.iter().fold((first, first), |(lo, hi), p| {
        (
            pt(lo.x.min(p.x), lo.y.min(p.y)),
            pt(hi.x.max(p.x), hi.y.max(p.y)),
        )
    })
}

pub fn contains(poly: &[Point], p: Point) -> bool {
    let n = poly.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

fn cross(o: Point, a: Point, b: Point) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn on_segment(a: Point, b: Point, p: Point) -> bool {
    p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
}

fn segments_touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    if d1 * d2 < 0.0 && d3 * d4 < 0.0 {
        return true;
    }
    (d1 == 0.0 && on_segment(c, d, a))
        || (d2 == 0.0 && on_segment(c, d, b))
        || (d3 == 0.0 && on_segment(a, b, c))
        || (d4 == 0.0 && on_segment(a, b, d))
}

/// Apakah sisi poligon yang tidak bertetangga saling menyentuh.
pub fn self_intersects(poly: &[Point]) -> bool {
    let n = poly.len();
    (0..n).any(|i| {
        (i + 2..n)
            .filter(|&j| !(i == 0 && j == n - 1))
            .any(|j| segments_touch(poly[i], poly[(i + 1) % n], poly[j], poly[(j + 1) % n]))
    })
}

/// Triangulasi ear clipping untuk poligon sederhana (boleh cekung).
pub fn triangulate(poly: &[Point]) -> Vec<[usize; 3]> {
    let mut index: Vec<usize> = (0..poly.len()).collect();
    if signed_area(poly) < 0.0 {
        index.reverse();
    }
    let mut out = Vec::new();
    while index.len() > 3 {
        let n = index.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [index[(i + n - 1) % n], index[i], index[(i + 1) % n]];
            let (pa, pb, pc) = (poly[a], poly[b], poly[c]);
            cross(pa, pb, pc) > 0.0
                && index.iter().all(|&k| {
                    let p = poly[k];
                    [a, b, c].contains(&k)
                        || cross(pa, pb, p) < 0.0
                        || cross(pb, pc, p) < 0.0
                        || cross(pc, pa, p) < 0.0
                })
        });
        // Tanpa ear (titik segaris): buang satu titik agar tetap selesai.
        let i = ear.unwrap_or(0);
        if ear.is_some() {
            out.push([index[(i + n - 1) % n], index[i], index[(i + 1) % n]]);
        }
        index.remove(i);
    }
    if index.len() == 3 {
        out.push([index[0], index[1], index[2]]);
    }
    out
}

/// Garis sejajar di luar poligon (untuk kampuh). Sudut tajam dibatasi.
pub fn offset(poly: &[Point], distance: f64) -> Vec<Point> {
    let n = poly.len();
    let sign = if signed_area(poly) >= 0.0 { 1.0 } else { -1.0 };
    let normal = |a: Point, b: Point| {
        let len = a.distance(b).max(1e-9);
        pt(sign * (b.y - a.y) / len, -sign * (b.x - a.x) / len)
    };
    (0..n)
        .map(|i| {
            let (prev, p, next) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let (a, b) = (normal(prev, p), normal(p, next));
            let k = distance / (1.0 + a.x * b.x + a.y * b.y).max(0.35);
            pt(p.x + (a.x + b.x) * k, p.y + (a.y + b.y) * k)
        })
        .collect()
}

/// Garis potong dengan lebar berbeda per segmen; `distances[i]` milik segmen i → i+1.
pub fn offset_segments(poly: &[Point], distances: &[f64]) -> Vec<Point> {
    let n = poly.len();
    if n < 3 || distances.len() != n {
        return poly.to_vec();
    }
    let sign = if signed_area(poly) >= 0.0 { 1.0 } else { -1.0 };
    // Segmen yang sudah digeser keluar.
    let moved: Vec<(Point, Point)> = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let len = a.distance(b).max(1e-9);
            let k = sign * distances[i] / len;
            let (dx, dy) = ((b.y - a.y) * k, -(b.x - a.x) * k);
            (pt(a.x + dx, a.y + dy), pt(b.x + dx, b.y + dy))
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let ((a, b), (c, d)) = (moved[prev], moved[i]);
        let (r, s) = (pt(b.x - a.x, b.y - a.y), pt(d.x - c.x, d.y - c.y));
        let denom = r.x * s.y - r.y * s.x;
        let limit = 4.0 * distances[prev].max(distances[i]) + 1e-6;
        let meet = (denom.abs() > 1e-9).then(|| {
            let t = ((c.x - a.x) * s.y - (c.y - a.y) * s.x) / denom;
            pt(a.x + r.x * t, a.y + r.y * t)
        });
        match meet {
            Some(m) if m.distance(poly[i]) <= limit => out.push(m),
            // Sejajar atau sudut terlalu lancip: potong rata (bevel).
            _ => {
                out.push(b);
                if b.distance(c) > 1e-6 {
                    out.push(c);
                }
            }
        }
    }
    out
}
