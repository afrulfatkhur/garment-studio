//! Geometri 2D dalam milimeter. x ke kanan, y ke bawah.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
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
