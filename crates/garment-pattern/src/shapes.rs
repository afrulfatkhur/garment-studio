//! Pembuatan bentuk dan transformasi. Murni geometri (mm), tanpa UI.
use crate::{geometry::pt, validate, Piece, Point, Template, Vertex};

/// Konstanta pendekatan seperempat lingkaran dengan Bezier kubik.
const KAPPA: f64 = 0.552_284_749_8;

fn outline(parts: Vec<(Point, Option<[Point; 2]>)>) -> Vec<Vertex> {
    parts
        .into_iter()
        .enumerate()
        .map(|(i, (point, curve))| Vertex {
            point,
            curve,
            handle_mode: crate::HandleMode::Corner,
            edge: format!("sisi{}", i + 1),
        })
        .collect()
}

/// Kotak dari dua titik seretan. `proportional` = persegi (Shift), `centered` = dari tengah (Ctrl).
pub fn drag_box(start: Point, end: Point, proportional: bool, centered: bool) -> (Point, Point) {
    let (mut dx, mut dy) = (end.x - start.x, end.y - start.y);
    if proportional {
        let side = dx.abs().max(dy.abs());
        dx = side.copysign(dx);
        dy = side.copysign(dy);
    }
    let a = if centered {
        pt(start.x - dx, start.y - dy)
    } else {
        start
    };
    let b = pt(start.x + dx, start.y + dy);
    (
        pt(a.x.min(b.x), a.y.min(b.y)),
        pt(a.x.max(b.x), a.y.max(b.y)),
    )
}

/// Kunci sudut garis ke kelipatan `step` derajat tanpa mengubah panjangnya.
pub fn snap_angle(from: Point, to: Point, step: f64) -> Point {
    let step = step.to_radians();
    let angle = ((to.y - from.y).atan2(to.x - from.x) / step).round() * step;
    let length = from.distance(to);
    pt(from.x + angle.cos() * length, from.y + angle.sin() * length)
}

pub fn polygon(points: &[Point]) -> Vec<Vertex> {
    outline(points.iter().map(|&p| (p, None)).collect())
}

pub fn rectangle(lo: Point, hi: Point) -> Vec<Vertex> {
    polygon(&[lo, pt(hi.x, lo.y), hi, pt(lo.x, hi.y)])
}

pub fn rounded_rectangle(lo: Point, hi: Point, radius: f64) -> Vec<Vertex> {
    let r = radius.min((hi.x - lo.x) / 2.0).min((hi.y - lo.y) / 2.0);
    if r < 1.0 {
        return rectangle(lo, hi);
    }
    let k = r * KAPPA;
    let p = |x, y| (pt(x, y), None);
    let c = |x, y, a: Point, b: Point| (pt(x, y), Some([a, b]));
    let mut parts = vec![
        p(lo.x + r, lo.y),
        c(
            hi.x - r,
            lo.y,
            pt(hi.x - r + k, lo.y),
            pt(hi.x, lo.y + r - k),
        ),
        p(hi.x, lo.y + r),
        c(
            hi.x,
            hi.y - r,
            pt(hi.x, hi.y - r + k),
            pt(hi.x - r + k, hi.y),
        ),
        p(hi.x - r, hi.y),
        c(
            lo.x + r,
            hi.y,
            pt(lo.x + r - k, hi.y),
            pt(lo.x, hi.y - r + k),
        ),
        p(lo.x, hi.y - r),
        c(
            lo.x,
            lo.y + r,
            pt(lo.x, lo.y + r - k),
            pt(lo.x + r - k, lo.y),
        ),
    ];
    // Radius penuh membuat sisi lurus berpanjang nol; buang.
    let mut i = 0;
    while i < parts.len() {
        let next = parts[(i + 1) % parts.len()].0;
        if parts[i].1.is_none() && parts[i].0.distance(next) < 1.0 {
            parts.remove(i);
        } else {
            i += 1;
        }
    }
    outline(parts)
}

pub fn ellipse(lo: Point, hi: Point) -> Vec<Vertex> {
    let c = pt((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
    let (kx, ky) = ((hi.x - lo.x) / 2.0 * KAPPA, (hi.y - lo.y) / 2.0 * KAPPA);
    let (top, right) = (pt(c.x, lo.y), pt(hi.x, c.y));
    let (bottom, left) = (pt(c.x, hi.y), pt(lo.x, c.y));
    outline(vec![
        (
            top,
            Some([pt(top.x + kx, top.y), pt(right.x, right.y - ky)]),
        ),
        (
            right,
            Some([pt(right.x, right.y + ky), pt(bottom.x + kx, bottom.y)]),
        ),
        (
            bottom,
            Some([pt(bottom.x - kx, bottom.y), pt(left.x, left.y + ky)]),
        ),
        (left, Some([pt(left.x, left.y - ky), pt(top.x - kx, top.y)])),
    ])
}

/// Titik jangkar Pen; `handle` = pegangan keluar. Pegangan masuk adalah cerminannya.
#[derive(Debug, Clone, Copy)]
pub struct Anchor {
    pub point: Point,
    pub handle: Point,
}

/// Jalur Pen tertutup.
pub fn pen(anchors: &[Anchor]) -> Vec<Vertex> {
    outline(
        anchors
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let b = anchors[(i + 1) % anchors.len()];
                let c1 = a.handle;
                let c2 = pt(2.0 * b.point.x - b.handle.x, 2.0 * b.point.y - b.handle.y);
                let straight = c1.distance(a.point) < 0.5 && c2.distance(b.point) < 0.5;
                (a.point, (!straight).then_some([c1, c2]))
            })
            .collect(),
    )
}

/// Ramer–Douglas–Peucker: buang titik yang menyimpang kurang dari `tolerance`.
pub fn simplify(points: &[Point], tolerance: f64) -> Vec<Point> {
    let Some((&first, &last)) = points.first().zip(points.last()) else {
        return Vec::new();
    };
    if points.len() < 3 {
        return points.to_vec();
    }
    let distance = |p: Point| {
        let (dx, dy) = (last.x - first.x, last.y - first.y);
        let length = dx.hypot(dy);
        if length < 1e-9 {
            first.distance(p)
        } else {
            ((p.x - first.x) * dy - (p.y - first.y) * dx).abs() / length
        }
    };
    let (index, far) = (1..points.len() - 1)
        .map(|i| (i, distance(points[i])))
        .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    if far <= tolerance {
        return vec![first, last];
    }
    let mut head = simplify(&points[..=index], tolerance);
    head.pop();
    head.extend(simplify(&points[index..], tolerance));
    head
}

/// Galat validasi bila `piece` berdiri sendiri di dalam `template`.
pub fn check(template: &Template, piece: &Piece) -> Vec<String> {
    let mut alone = template.clone();
    alone.pieces = vec![piece.clone()];
    validate(&alone)
}

/// Skala terhadap `pivot`. Kampuh tidak ikut diskalakan karena merupakan lebar jahit.
pub fn scale(piece: &mut Piece, pivot: Point, sx: f64, sy: f64) {
    piece.transform_points(|p| {
        pt(
            pivot.x + (p.x - pivot.x) * sx,
            pivot.y + (p.y - pivot.y) * sy,
        )
    });
}

/// Putar searah jarum jam di layar (y ke bawah).
pub fn rotate(piece: &mut Piece, pivot: Point, degrees: f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    piece.transform_points(|p| {
        let (x, y) = (p.x - pivot.x, p.y - pivot.y);
        pt(pivot.x + x * cos - y * sin, pivot.y + x * sin + y * cos)
    });
}

/// `horizontal` = cermin kiri/kanan.
pub fn flip(piece: &mut Piece, pivot: Point, horizontal: bool) {
    let (sx, sy) = if horizontal { (-1.0, 1.0) } else { (1.0, -1.0) };
    scale(piece, pivot, sx, sy);
}
