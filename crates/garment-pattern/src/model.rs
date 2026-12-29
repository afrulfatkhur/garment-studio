use crate::{
    geometry::{self, cubic, pt, Point},
    sewing::SeamPair,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Titik awal sebuah sisi. Sisi berakhir di titik berikutnya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub point: Point,
    /// Dua titik kontrol bila sisi melengkung.
    pub curve: Option<[Point; 2]>,
    #[serde(default)]
    pub handle_mode: HandleMode,
    /// Nama stabil sisi ini, dipakai oleh jahitan nanti.
    pub edge: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HandleMode {
    #[default]
    Corner,
    Smooth,
    Symmetric,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    CubicTo {
        control1: Point,
        control2: Point,
        end: Point,
    },
    ClosePath,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct NativePath {
    pub commands: Vec<PathCommand>,
}

impl NativePath {
    pub fn from_open_vertices(vertices: &[Vertex]) -> Option<Self> {
        let first = vertices.first()?;
        let mut commands = vec![PathCommand::MoveTo(first.point)];
        for i in 0..vertices.len().saturating_sub(1) {
            let start = &vertices[i];
            let end = vertices[i + 1].point;
            if let Some([control1, control2]) = start.curve {
                commands.push(PathCommand::CubicTo {
                    control1,
                    control2,
                    end,
                });
            } else {
                commands.push(PathCommand::LineTo(end));
            }
        }
        Some(Self { commands })
    }

    pub fn is_closed(&self) -> bool {
        matches!(self.commands.last(), Some(PathCommand::ClosePath))
    }

    pub fn tessellate(&self, steps: usize) -> Vec<Point> {
        let mut points = Vec::new();
        let (mut current, mut start) = (None, None);
        let steps = steps.max(1);
        for command in &self.commands {
            match command {
                PathCommand::MoveTo(point) => {
                    current = Some(*point);
                    start = Some(*point);
                    points.push(*point);
                }
                PathCommand::LineTo(end) => {
                    if current.is_some() {
                        points.push(*end);
                        current = Some(*end);
                    }
                }
                PathCommand::CubicTo {
                    control1,
                    control2,
                    end,
                } => {
                    if let Some(from) = current {
                        for step in 1..=steps {
                            points.push(cubic(
                                [from, *control1, *control2, *end],
                                step as f64 / steps as f64,
                            ));
                        }
                        current = Some(*end);
                    }
                }
                PathCommand::ClosePath => {
                    if let Some(first) = start {
                        if current.is_some_and(|point| point != first) {
                            points.push(first);
                        }
                        current = Some(first);
                    }
                }
            }
        }
        points
    }

    pub fn transform_points(&mut self, transform: impl Fn(Point) -> Point) {
        for command in &mut self.commands {
            match command {
                PathCommand::MoveTo(point) | PathCommand::LineTo(point) => {
                    *point = transform(*point)
                }
                PathCommand::CubicTo {
                    control1,
                    control2,
                    end,
                } => {
                    *control1 = transform(*control1);
                    *control2 = transform(*control2);
                    *end = transform(*end);
                }
                PathCommand::ClosePath => {}
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notch {
    pub edge: String,
    /// Posisi sepanjang sisi, 0..1 (parameter kurva).
    pub t: f64,
    #[serde(default)]
    pub kind: NotchKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NotchKind {
    #[default]
    Single,
    Double,
    Special,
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
    #[serde(default)]
    pub internal_paths: Vec<NativePath>,
    pub grainline: Option<[Point; 2]>,
    #[serde(default)]
    pub material: String,
    /// Kampuh khusus per nama sisi (mm); sisi lain memakai `seam_allowance`.
    #[serde(default)]
    pub allowances: BTreeMap<String, f64>,
    /// Jumlah potong.
    #[serde(default = "one")]
    pub quantity: u32,
    /// Nomor identifikasi komponen.
    #[serde(default)]
    pub code: String,
}

fn one() -> u32 {
    1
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
    #[serde(default)]
    pub seams: Vec<SeamPair>,
    #[serde(default)]
    pub artwork_assets: Vec<ArtworkAsset>,
    #[serde(default)]
    pub artworks: Vec<ArtworkInstance>,
    #[serde(default)]
    pub panel_styles: Vec<PanelStyle>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtworkAsset {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub width_px: u32,
    pub height_px: u32,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtworkInstance {
    pub id: String,
    pub asset_id: String,
    pub piece_id: String,
    pub x_mm: f64,
    pub y_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub rotation_deg: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    pub locked: bool,
    pub hidden: bool,
    pub opacity: f64,
    pub layer: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelGradient {
    pub start_rgba: [u8; 4],
    pub end_rgba: [u8; 4],
    pub angle_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelStyle {
    pub piece_id: String,
    pub base_rgba: [u8; 4],
    pub gradient: Option<PanelGradient>,
    pub background_asset_id: Option<String>,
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
    pub fn move_anchor(&mut self, i: usize, to: Point) -> bool {
        if i >= self.outline.len() {
            return false;
        }
        let n = self.outline.len();
        let from = self.outline[i].point;
        let shift = |point: &mut Point| {
            point.x += to.x - from.x;
            point.y += to.y - from.y;
        };
        if let Some(curve) = &mut self.outline[i].curve {
            shift(&mut curve[0]);
        }
        if let Some(curve) = &mut self.outline[(i + n - 1) % n].curve {
            shift(&mut curve[1]);
        }
        self.outline[i].point = to;
        true
    }

    pub fn set_handle_mode(&mut self, i: usize, mode: HandleMode) -> bool {
        if i >= self.outline.len() {
            return false;
        }
        self.outline[i].handle_mode = mode;
        if mode == HandleMode::Corner || self.outline.len() < 2 {
            return true;
        }
        let previous = (i + self.outline.len() - 1) % self.outline.len();
        let anchor = self.outline[i].point;
        let Some(incoming) = self.outline[previous].curve.map(|curve| curve[1]) else {
            return true;
        };
        let Some(outgoing) = self.outline[i].curve.map(|curve| curve[0]) else {
            return true;
        };
        let incoming_length = incoming.distance(anchor);
        let outgoing_length = outgoing.distance(anchor);
        let direction = if outgoing_length > 1e-9 {
            pt(
                (outgoing.x - anchor.x) / outgoing_length,
                (outgoing.y - anchor.y) / outgoing_length,
            )
        } else if incoming_length > 1e-9 {
            pt(
                (anchor.x - incoming.x) / incoming_length,
                (anchor.y - incoming.y) / incoming_length,
            )
        } else {
            return true;
        };
        let incoming_length = if mode == HandleMode::Symmetric {
            outgoing_length
        } else {
            incoming_length
        };
        self.outline[previous].curve.as_mut().unwrap()[1] = pt(
            anchor.x - direction.x * incoming_length,
            anchor.y - direction.y * incoming_length,
        );
        true
    }

    pub fn move_control(&mut self, i: usize, control: usize, to: Point) -> bool {
        if i >= self.outline.len() || control > 1 {
            return false;
        }
        let Some(curve) = self.outline[i].curve.as_mut() else {
            return false;
        };
        curve[control] = to;
        let anchor_index = if control == 0 {
            i
        } else {
            (i + 1) % self.outline.len()
        };
        let mode = self.outline[anchor_index].handle_mode;
        if mode == HandleMode::Corner || self.outline.len() < 2 {
            return true;
        }
        let anchor = self.outline[anchor_index].point;
        let (opposite_index, opposite_control, active) = if control == 0 {
            (
                (anchor_index + self.outline.len() - 1) % self.outline.len(),
                1,
                to,
            )
        } else {
            (anchor_index, 0, to)
        };
        let Some(opposite_curve) = self.outline[opposite_index].curve.as_mut() else {
            return true;
        };
        let old_length = opposite_curve[opposite_control].distance(anchor);
        let active_length = active.distance(anchor);
        if active_length <= 1e-9 {
            return true;
        }
        let length = if mode == HandleMode::Symmetric {
            active_length
        } else {
            old_length
        };
        opposite_curve[opposite_control] = pt(
            anchor.x - (active.x - anchor.x) / active_length * length,
            anchor.y - (active.y - anchor.y) / active_length * length,
        );
        true
    }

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

    /// Lebar kampuh sisi ke-i (mm).
    pub fn allowance(&self, i: usize) -> f64 {
        self.outline
            .get(i)
            .and_then(|v| self.allowances.get(&v.edge))
            .copied()
            .unwrap_or(self.seam_allowance)
    }

    /// Garis potong. Outline (garis jahit) tidak diubah.
    pub fn cut_line(&self) -> Vec<Point> {
        let widths: Vec<f64> = (0..self.outline.len())
            .flat_map(|i| vec![self.allowance(i); self.edge_line(i).len() - 1])
            .collect();
        geometry::offset_segments(&self.polygon(), &widths)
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
        if let Some(width) = self.allowances.get(&old).copied() {
            self.allowances.insert(name.clone(), width);
        }
        self.outline[i].curve = curved.then_some([a, d]);
        self.outline.insert(
            i + 1,
            Vertex {
                point: mid,
                curve: curved.then_some([e, c]),
                handle_mode: HandleMode::Corner,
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
        self.allowances.remove(&gone);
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
        for path in &mut self.internal_paths {
            path.transform_points(|p| pt(p.x + by.x, p.y + by.y));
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
        for path in &mut self.internal_paths {
            path.transform_points(&transform);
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
            handle_mode: HandleMode::Corner,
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
            internal_paths: Vec::new(),
            grainline: None,
            material: String::new(),
            allowances: BTreeMap::new(),
            quantity: 1,
            code: String::new(),
        }
    }
}
