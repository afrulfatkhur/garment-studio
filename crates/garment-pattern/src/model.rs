use crate::geometry::{self, cubic, pt, Point};
use serde::{Deserialize, Serialize};

/// Titik awal sebuah sisi. Sisi berakhir di titik berikutnya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub point: Point,
    /// Dua titik kontrol bila sisi melengkung.
    pub curve: Option<[Point; 2]>,
    /// Nama stabil sisi ini, dipakai oleh jahitan nanti.
    pub edge: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notch {
    pub edge: String,
    /// Posisi sepanjang sisi, 0..1 (parameter kurva).
    pub t: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: PieceCategory,
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    /// Garis jahit. Garis potong = outline + seam_allowance.
    pub outline: Vec<Vertex>,
    pub seam_allowance: f64,
    #[serde(default)]
    pub notches: Vec<Notch>,
    #[serde(default)]
    pub internal_lines: Vec<Vec<Point>>,
    pub grainline: Option<[Point; 2]>,
    #[serde(default)]
    pub material: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PieceCategory {
    FrontPanel,
    BackPanel,
    LeftSleeve,
    RightSleeve,
    Collar,
    Cuff,
    Pocket,
    SidePanel,
    #[default]
    Other,
}

impl PieceCategory {
    pub const ALL: [Self; 9] = [
        Self::FrontPanel,
        Self::BackPanel,
        Self::LeftSleeve,
        Self::RightSleeve,
        Self::Collar,
        Self::Cuff,
        Self::Pocket,
        Self::SidePanel,
        Self::Other,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::FrontPanel => "Front Panel",
            Self::BackPanel => "Back Panel",
            Self::LeftSleeve => "Left Sleeve",
            Self::RightSleeve => "Right Sleeve",
            Self::Collar => "Collar",
            Self::Cuff => "Cuff",
            Self::Pocket => "Pocket",
            Self::SidePanel => "Side Panel",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub category: String,
    pub size: String,
    pub version: u32,
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub pdf_imports: Vec<PdfImportRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PdfImportRecord {
    pub source_file: String,
    pub page: u32,
    pub scale_factor: f64,
    pub unit: String,
    #[serde(default)]
    pub measured_distance_mm: Option<f64>,
    #[serde(default)]
    pub actual_distance: Option<f64>,
    #[serde(default)]
    pub points_mm: Option<[Point; 2]>,
}

const CURVE_STEPS: usize = 16;

fn default_visible() -> bool {
    true
}

impl Piece {
    pub fn area(&self) -> f64 {
        geometry::signed_area(&self.polygon()).abs()
    }

    pub fn perimeter(&self) -> f64 {
        (0..self.outline.len())
            .map(|i| geometry::length(&self.edge_line(i)))
            .sum()
    }

    pub fn control_points(&self, i: usize) -> [Point; 4] {
        let v = &self.outline[i];
        let end = self.outline[(i + 1) % self.outline.len()].point;
        let [c1, c2] = v
            .curve
            .unwrap_or([v.point.lerp(end, 1.0 / 3.0), v.point.lerp(end, 2.0 / 3.0)]);
        [v.point, c1, c2, end]
    }

    /// Sisi ke-i sebagai garis patah, termasuk kedua ujung.
    pub fn edge_line(&self, i: usize) -> Vec<Point> {
        if self.outline[i].curve.is_none() {
            let end = self.outline[(i + 1) % self.outline.len()].point;
            return vec![self.outline[i].point, end];
        }
        let p = self.control_points(i);
        (0..=CURVE_STEPS)
            .map(|k| cubic(p, k as f64 / CURVE_STEPS as f64))
            .collect()
    }

    /// Outline tertutup tanpa titik ganda.
    pub fn polygon(&self) -> Vec<Point> {
        (0..self.outline.len())
            .flat_map(|i| {
                let mut line = self.edge_line(i);
                line.pop();
                line
            })
            .collect()
    }

    pub fn edge_length(&self, name: &str) -> Option<f64> {
        let i = self.outline.iter().position(|v| v.edge == name)?;
        Some(self.edge_length_at(i))
    }

    pub fn edge_length_at(&self, i: usize) -> f64 {
        if self.outline[i].curve.is_some() {
            geometry::cubic_length(self.control_points(i), 0.01)
        } else {
            self.outline[i]
                .point
                .distance(self.outline[(i + 1) % self.outline.len()].point)
        }
    }

    pub fn notch_point(&self, notch: &Notch) -> Option<Point> {
        let i = self.outline.iter().position(|v| v.edge == notch.edge)?;
        Some(cubic(self.control_points(i), notch.t))
    }

    pub fn bounds(&self) -> (Point, Point) {
        if self.outline.is_empty() {
            return (Point::default(), Point::default());
        }
        let mut points = Vec::with_capacity(self.outline.len() * 4);
        for i in 0..self.outline.len() {
            if self.outline[i].curve.is_some() {
                let (lo, hi) = geometry::cubic_bounds(self.control_points(i));
                points.extend([lo, hi]);
            } else {
                points.push(self.outline[i].point);
                points.push(self.outline[(i + 1) % self.outline.len()].point);
            }
        }
        geometry::bounds(&points)
    }

    /// Koordinat teksur 0..1 relatif terhadap kotak batas, proporsi dipertahankan.
    pub fn uv(&self, p: Point) -> (f64, f64) {
        let (lo, hi) = self.bounds();
        let size = (hi.x - lo.x).max(hi.y - lo.y).max(1e-9);
        ((p.x - lo.x) / size, (p.y - lo.y) / size)
    }

    /// Sisipkan titik di tengah sisi ke-i tanpa mengubah bentuk.
    pub fn split_edge(&mut self, i: usize) {
        self.split_edge_at(i, 0.5);
    }

    /// Sisipkan titik pada parameter kurva dan pecah kurva tanpa mengubah bentuk.
    pub fn split_edge_at(&mut self, i: usize, t: f64) -> Option<usize> {
        if i >= self.outline.len() || !t.is_finite() || !(0.0 < t && t < 1.0) {
            return None;
        }
        let p = self.control_points(i);
        let curved = self.outline[i].curve.is_some();
        let (a, b, c) = (p[0].lerp(p[1], t), p[1].lerp(p[2], t), p[2].lerp(p[3], t));
        let (d, e) = (a.lerp(b, t), b.lerp(c, t));
        let mid = d.lerp(e, t);
        let mut n = 2;
        let name = loop {
            let candidate = format!("{}_{n}", self.outline[i].edge);
            if self.outline.iter().all(|v| v.edge != candidate) {
                break candidate;
            }
            n += 1;
        };
        let old = self.outline[i].edge.clone();
        for notch in self.notches.iter_mut().filter(|x| x.edge == old) {
            if notch.t > t {
                notch.edge = name.clone();
                notch.t = (notch.t - t) / (1.0 - t);
            } else {
                notch.t /= t;
            }
        }
        self.outline[i].curve = curved.then_some([a, d]);
        self.outline.insert(
            i + 1,
            Vertex {
                point: mid,
                curve: curved.then_some([e, c]),
                edge: name,
            },
        );
        Some(i + 1)
    }

    /// Scales every geometric element into the requested bounding box.
    /// Bounds are normalized and clamped so the piece never gets a zero size.
    pub fn scale_to_bounds(&mut self, requested_lo: Point, requested_hi: Point) {
        let (lo, hi) = self.bounds();
        let target_lo = pt(
            requested_lo.x.min(requested_hi.x),
            requested_lo.y.min(requested_hi.y),
        );
        let target_hi = pt(
            requested_lo.x.max(requested_hi.x),
            requested_lo.y.max(requested_hi.y),
        );
        let source_w = (hi.x - lo.x).max(1e-9);
        let source_h = (hi.y - lo.y).max(1e-9);
        let target_w = (target_hi.x - target_lo.x).max(1.0);
        let target_h = (target_hi.y - target_lo.y).max(1.0);
        let sx = target_w / source_w;
        let sy = target_h / source_h;
        self.transform_points(|p| {
            pt(
                target_lo.x + (p.x - lo.x) * sx,
                target_lo.y + (p.y - lo.y) * sy,
            )
        });
    }

    /// Hapus titik ke-i. Sisi sebelumnya menjadi lurus.
    pub fn remove_vertex(&mut self, i: usize) {
        if self.outline.len() <= 3 || i >= self.outline.len() {
            return;
        }
        let n = self.outline.len();
        let gone = self.outline.remove(i).edge;
        let prev = (i + n - 1) % n;
        let prev = if prev > i { prev - 1 } else { prev };
        self.outline[prev].curve = None;
        let kept = self.outline[prev].edge.clone();
        self.notches.retain(|x| x.edge != gone && x.edge != kept);
    }

    pub fn translate(&mut self, by: Point) {
        let shift = |p: &mut Point| {
            p.x += by.x;
            p.y += by.y;
        };
        for vertex in &mut self.outline {
            shift(&mut vertex.point);
            if let Some(curve) = &mut vertex.curve {
                shift(&mut curve[0]);
                shift(&mut curve[1]);
            }
        }
        for line in &mut self.internal_lines {
            for point in line {
                shift(point);
            }
        }
        if let Some(grainline) = &mut self.grainline {
            shift(&mut grainline[0]);
            shift(&mut grainline[1]);
        }
    }

    pub fn mirror_horizontal(&mut self) {
        let (lo, hi) = self.bounds();
        let axis = (lo.x + hi.x) / 2.0;
        self.transform_points(|p| pt(2.0 * axis - p.x, p.y));
    }

    pub fn mirror_vertical(&mut self) {
        let (lo, hi) = self.bounds();
        let axis = (lo.y + hi.y) / 2.0;
        self.transform_points(|p| pt(p.x, 2.0 * axis - p.y));
    }

    pub fn rotate_clockwise(&mut self) {
        let (lo, hi) = self.bounds();
        let center = pt((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
        self.transform_points(|p| pt(center.x - (p.y - center.y), center.y + (p.x - center.x)));
    }

    pub fn transform_points(&mut self, transform: impl Fn(Point) -> Point) {
        let map = |p: &mut Point| *p = transform(*p);
        for vertex in &mut self.outline {
            map(&mut vertex.point);
            if let Some(curve) = &mut vertex.curve {
                map(&mut curve[0]);
                map(&mut curve[1]);
            }
        }
        for line in &mut self.internal_lines {
            for point in line {
                map(point);
            }
        }
        if let Some(grainline) = &mut self.grainline {
            map(&mut grainline[0]);
            map(&mut grainline[1]);
        }
    }

    pub fn rectangle(id: String, name: &str, w: f64, h: f64) -> Self {
        let corner = |x, y, edge: &str| Vertex {
            point: pt(x, y),
            curve: None,
            edge: edge.into(),
        };
        Self {
            id,
            name: name.into(),
            category: PieceCategory::Other,
            visible: true,
            locked: false,
            outline: vec![
                corner(0.0, 0.0, "atas"),
                corner(w, 0.0, "kanan"),
                corner(w, h, "bawah"),
                corner(0.0, h, "kiri"),
            ],
            seam_allowance: 10.0,
            notches: Vec::new(),
            internal_lines: Vec::new(),
            grainline: None,
            material: String::new(),
        }
    }
}
