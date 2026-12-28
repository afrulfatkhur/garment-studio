//! PDF metadata and vector-path import. PDF coordinates are converted to mm.
use crate::{geometry::pt, HandleMode, NativePath, Piece, PieceCategory, Point, Template, Vertex};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::{content::Content, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MM_PER_POINT: f64 = 25.4 / 72.0;
const DUPLICATE_EPS_MM: f64 = 0.01;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageInfo {
    pub number: u32,
    pub width_mm: f64,
    pub height_mm: f64,
}

fn normalize_path(path: Vec<Vertex>, closed: bool) -> Option<Vec<Vertex>> {
    let mut normalized: Vec<Vertex> = Vec::with_capacity(path.len());
    for vertex in path {
        if let Some(previous) = normalized.last_mut() {
            if previous.point.distance(vertex.point) <= DUPLICATE_EPS_MM && previous.curve.is_none()
            {
                previous.curve = vertex.curve;
                continue;
            }
        }
        normalized.push(vertex);
    }
    if closed
        && normalized.len() > 1
        && normalized
            .first()
            .zip(normalized.last())
            .is_some_and(|(first, last)| {
                first.point.distance(last.point) <= DUPLICATE_EPS_MM && last.curve.is_none()
            })
    {
        normalized.pop();
    }
    (normalized.len() >= if closed { 3 } else { 2 }).then_some(normalized)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PdfInfo {
    pub file_name: String,
    pub pages: Vec<PageInfo>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedPage {
    pub pieces: Vec<Piece>,
    pub open_paths: Vec<NativePath>,
    pub unsupported_operators: Vec<String>,
    pub page_width_mm: f64,
    pub page_height_mm: f64,
}

impl ImportedPage {
    pub fn assign_open_paths(&mut self) {
        let open_paths = std::mem::take(&mut self.open_paths);
        for path in open_paths {
            let points = path.tessellate(24);
            let target = self
                .pieces
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    let score = |piece: &Piece| {
                        let polygon = piece.polygon();
                        let inside = points
                            .iter()
                            .filter(|&&point| crate::geometry::contains(&polygon, point))
                            .count();
                        let (lo, hi) = piece.bounds();
                        let distance = points
                            .iter()
                            .map(|point| {
                                let dx = (lo.x - point.x).max(0.0).max(point.x - hi.x);
                                let dy = (lo.y - point.y).max(0.0).max(point.y - hi.y);
                                dx.hypot(dy)
                            })
                            .fold(f64::INFINITY, f64::min);
                        (inside, distance)
                    };
                    let (a_inside, a_distance) = score(a);
                    let (b_inside, b_distance) = score(b);
                    b_inside
                        .cmp(&a_inside)
                        .then_with(|| a_distance.total_cmp(&b_distance))
                })
                .map(|(index, _)| index);
            if let Some(index) = target {
                self.pieces[index].internal_paths.push(path);
            } else {
                self.open_paths.push(path);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationUnit {
    Mm,
    Cm,
    Inch,
}

impl CalibrationUnit {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::Inch => "inch",
        }
    }

    const fn to_mm(self, value: f64) -> f64 {
        value
            * match self {
                Self::Mm => 1.0,
                Self::Cm => 10.0,
                Self::Inch => 25.4,
            }
    }
}

pub fn calibration_scale(
    measured_pdf_distance_mm: f64,
    actual_distance: f64,
    unit: CalibrationUnit,
) -> Result<f64> {
    if !measured_pdf_distance_mm.is_finite() || measured_pdf_distance_mm <= 0.0 {
        bail!("Jarak PDF harus lebih besar dari nol");
    }
    if !actual_distance.is_finite() || actual_distance <= 0.0 {
        bail!("Jarak sebenarnya harus lebih besar dari nol");
    }
    let scale = unit.to_mm(actual_distance) / measured_pdf_distance_mm;
    if !scale.is_finite() || scale <= 0.0 {
        bail!("Faktor kalibrasi tidak valid");
    }
    Ok(scale)
}

#[derive(Clone, Copy)]
struct Matrix {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Default for Matrix {
    fn default() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }
}

impl Matrix {
    fn multiply(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    fn point(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }
}

fn number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(f64::from(*value)),
        _ => None,
    }
}

fn numbers(objects: &[Object], count: usize) -> Option<Vec<f64>> {
    (objects.len() >= count).then(|| {
        objects[..count]
            .iter()
            .map(number)
            .collect::<Option<Vec<_>>>()
    })?
}

fn object_array<'a>(doc: &'a Document, object: &'a Object) -> Result<&'a Vec<Object>> {
    match object {
        Object::Array(array) => Ok(array),
        Object::Reference(id) => doc
            .get_object(*id)
            .context("PDF reference tidak dapat dibaca")?
            .as_array()
            .map_err(|_| anyhow!("PDF array tidak valid")),
        _ => bail!("PDF array tidak valid"),
    }
}

fn page_size(doc: &Document, id: ObjectId) -> Result<(f64, f64)> {
    let page = doc
        .get_object(id)
        .with_context(|| format!("Halaman PDF {id:?} tidak dapat dibaca"))?
        .as_dict()
        .map_err(|_| anyhow!("Objek halaman PDF tidak valid"))?;
    let media_box = page
        .get(b"MediaBox")
        .or_else(|_| page.get(b"CropBox"))
        .context("PDF tidak memiliki ukuran halaman")?;
    let values = numbers(object_array(doc, media_box)?, 4)
        .ok_or_else(|| anyhow!("MediaBox PDF tidak valid"))?;
    let width = (values[2] - values[0]).abs();
    let height = (values[3] - values[1]).abs();
    if width <= 0.0 || height <= 0.0 {
        bail!("Ukuran halaman PDF tidak valid");
    }
    Ok((width, height))
}

pub fn inspect(path: &Path) -> Result<PdfInfo> {
    let doc = Document::load(path)
        .with_context(|| format!("PDF tidak dapat dibuka: {}", path.display()))?;
    let pages = doc
        .get_pages()
        .into_iter()
        .map(|(number, id)| {
            let (width, height) = page_size(&doc, id)?;
            Ok(PageInfo {
                number,
                width_mm: width * MM_PER_POINT,
                height_mm: height * MM_PER_POINT,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if pages.is_empty() {
        bail!("PDF tidak memiliki halaman");
    }
    Ok(PdfInfo {
        file_name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("pattern.pdf")
            .to_owned(),
        pages,
    })
}

fn transform_point(matrix: Matrix, page_height: f64, point: (f64, f64), scale: f64) -> Point {
    let (x, y) = matrix.point(point.0, point.1);
    pt(
        x * MM_PER_POINT * scale,
        (page_height - y) * MM_PER_POINT * scale,
    )
}

fn make_piece(index: usize, path: Vec<Vertex>) -> Option<Piece> {
    if path.len() < 3 {
        return None;
    }
    let outline = path
        .into_iter()
        .enumerate()
        .map(|(i, mut vertex)| {
            vertex.edge = format!("pdf-sisi-{}", i + 1);
            vertex
        })
        .collect();
    Some(Piece {
        id: format!("pdf-piece-{}", index + 1),
        name: format!("PDF component {}", index + 1),
        category: PieceCategory::Other,
        visible: true,
        locked: false,
        outline,
        seam_allowance: 0.0,
        notches: Vec::new(),
        internal_lines: Vec::new(),
        internal_paths: Vec::new(),
        grainline: None,
        material: String::new(),
        allowances: Default::default(),
        quantity: 1,
        code: String::new(),
    })
}

fn push_path(paths: &mut Vec<(Vec<Vertex>, bool)>, current: &mut Vec<Vertex>, closed: bool) {
    if !current.is_empty() {
        paths.push((std::mem::take(current), closed));
    }
}

fn parse_operations(
    operations: Vec<lopdf::content::Operation>,
    page_height: f64,
    scale: f64,
) -> (Vec<(Vec<Vertex>, bool)>, Vec<String>) {
    let mut matrix = Matrix::default();
    let mut stack = Vec::new();
    let mut current: Vec<Vertex> = Vec::new();
    let mut paths: Vec<(Vec<Vertex>, bool)> = Vec::new();
    let mut unsupported = Vec::new();
    for operation in operations {
        let name = operation.operator.as_str();
        match name {
            "q" => stack.push(matrix),
            "Q" => {
                if let Some(saved) = stack.pop() {
                    matrix = saved;
                }
            }
            "cm" => {
                if let Some(values) = numbers(&operation.operands, 6) {
                    matrix = matrix.multiply(Matrix {
                        a: values[0],
                        b: values[1],
                        c: values[2],
                        d: values[3],
                        e: values[4],
                        f: values[5],
                    });
                }
            }
            "m" => {
                if let Some(values) = numbers(&operation.operands, 2) {
                    push_path(&mut paths, &mut current, false);
                    current.push(Vertex {
                        point: transform_point(matrix, page_height, (values[0], values[1]), scale),
                        curve: None,
                        handle_mode: HandleMode::Corner,
                        edge: String::new(),
                    });
                }
            }
            "l" => {
                if let Some(values) = numbers(&operation.operands, 2) {
                    current.push(Vertex {
                        point: transform_point(matrix, page_height, (values[0], values[1]), scale),
                        curve: None,
                        handle_mode: HandleMode::Corner,
                        edge: String::new(),
                    });
                }
            }
            "c" | "v" | "y" => {
                let expected = if name == "c" { 6 } else { 4 };
                if let Some(values) = numbers(&operation.operands, expected) {
                    if let Some(start) = current.last_mut() {
                        let (c1, c2, endpoint) = match name {
                            "v" => {
                                let current_point = start.point;
                                (
                                    current_point,
                                    transform_point(
                                        matrix,
                                        page_height,
                                        (values[0], values[1]),
                                        scale,
                                    ),
                                    transform_point(
                                        matrix,
                                        page_height,
                                        (values[2], values[3]),
                                        scale,
                                    ),
                                )
                            }
                            "y" => {
                                let endpoint = transform_point(
                                    matrix,
                                    page_height,
                                    (values[2], values[3]),
                                    scale,
                                );
                                (
                                    transform_point(
                                        matrix,
                                        page_height,
                                        (values[0], values[1]),
                                        scale,
                                    ),
                                    endpoint,
                                    endpoint,
                                )
                            }
                            _ => (
                                transform_point(matrix, page_height, (values[0], values[1]), scale),
                                transform_point(matrix, page_height, (values[2], values[3]), scale),
                                transform_point(matrix, page_height, (values[4], values[5]), scale),
                            ),
                        };
                        start.curve = Some([c1, c2]);
                        current.push(Vertex {
                            point: endpoint,
                            curve: None,
                            handle_mode: HandleMode::Corner,
                            edge: String::new(),
                        });
                    }
                }
            }
            "re" => {
                if let Some(values) = numbers(&operation.operands, 4) {
                    push_path(&mut paths, &mut current, false);
                    let (x, y, width, height) = (values[0], values[1], values[2], values[3]);
                    let points = [
                        (x, y),
                        (x + width, y),
                        (x + width, y + height),
                        (x, y + height),
                    ];
                    let rectangle = points
                        .into_iter()
                        .map(|point| Vertex {
                            point: transform_point(matrix, page_height, point, scale),
                            curve: None,
                            handle_mode: HandleMode::Corner,
                            edge: String::new(),
                        })
                        .collect();
                    paths.push((rectangle, true));
                }
            }
            "h" => push_path(&mut paths, &mut current, true),
            "S" | "f" | "F" | "f*" | "B" | "B*" => {
                push_path(&mut paths, &mut current, name != "S");
            }
            "s" | "b" | "b*" => push_path(&mut paths, &mut current, true),
            "J" | "j" | "M" | "d" | "w" | "CS" | "cs" | "SC" | "SCN" | "sc" | "scn" | "RG"
            | "rg" | "G" | "g" | "K" | "k" | "Do" | "BT" | "ET" | "Tf" | "Td" | "Tj" | "TJ"
            | "W" | "W*" => {}
            "n" => current.clear(),
            other => unsupported.push(other.to_owned()),
        }
    }
    push_path(&mut paths, &mut current, false);
    unsupported.sort();
    unsupported.dedup();
    (paths, unsupported)
}

/// Imports closed PDF paths as editable pieces with native cubic Bezier control points.
pub fn import_page(path: &Path, page_number: u32, scale: f64) -> Result<ImportedPage> {
    if !scale.is_finite() || scale <= 0.0 {
        bail!("Skala import harus lebih besar dari nol");
    }
    let doc = Document::load(path)
        .with_context(|| format!("PDF tidak dapat dibuka: {}", path.display()))?;
    let page_id = *doc
        .get_pages()
        .get(&page_number)
        .ok_or_else(|| anyhow!("Halaman PDF {page_number} tidak ditemukan"))?;
    let (page_width, page_height) = page_size(&doc, page_id)?;
    let bytes = doc
        .get_page_content(page_id)
        .context("Isi halaman PDF tidak dapat dibaca")?;
    let content = Content::decode(&bytes).context("Operator PDF tidak dapat diuraikan")?;
    let mut result = ImportedPage {
        page_width_mm: page_width * MM_PER_POINT,
        page_height_mm: page_height * MM_PER_POINT,
        ..ImportedPage::default()
    };
    let (paths, unsupported) = parse_operations(content.operations, page_height, scale);
    result.unsupported_operators = unsupported;
    let mut next = 0;
    for (path, closed) in paths {
        let Some(path) = normalize_path(path, closed) else {
            continue;
        };
        if closed {
            if let Some(piece) = make_piece(next, path) {
                result.pieces.push(piece);
                next += 1;
            }
        } else if let Some(native) = NativePath::from_open_vertices(&path) {
            result.open_paths.push(native);
        }
    }
    Ok(result)
}

pub fn append_to_template(template: &mut Template, imported: ImportedPage) -> usize {
    let count = imported.pieces.len();
    template.pieces.extend(imported.pieces);
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PathCommand;

    #[test]
    fn matrix_composition_and_coordinate_flip_are_stable() {
        let p = transform_point(Matrix::default(), 792.0, (72.0, 72.0), 1.0);
        assert!((p.x - 25.4).abs() < 1e-9);
        assert!((p.y - 254.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_invalid_scale() {
        let path = Path::new("missing.pdf");
        assert!(import_page(path, 1, 0.0).is_err());
    }

    #[test]
    fn calibration_converts_units_and_rejects_invalid_values() {
        assert!((calibration_scale(100.0, 500.0, CalibrationUnit::Mm).unwrap() - 5.0).abs() < 1e-9);
        assert!((calibration_scale(100.0, 50.0, CalibrationUnit::Cm).unwrap() - 5.0).abs() < 1e-9);
        assert!(
            (calibration_scale(100.0, 500.0 / 25.4, CalibrationUnit::Inch).unwrap() - 5.0).abs()
                < 1e-9
        );
        assert!(calibration_scale(0.0, 1.0, CalibrationUnit::Mm).is_err());
        assert!(calibration_scale(1.0, 0.0, CalibrationUnit::Mm).is_err());
    }

    #[test]
    fn normalization_removes_only_repeated_path_anchors() {
        let vertex = |point, curve| Vertex {
            point,
            curve,
            handle_mode: HandleMode::Corner,
            edge: String::new(),
        };
        let points = vec![
            vertex(pt(0.0, 0.0), None),
            vertex(pt(100.0, 0.0), None),
            vertex(pt(100.0, 100.0), None),
            vertex(pt(0.0, 100.0), None),
            vertex(pt(0.0, 100.0), None),
            vertex(pt(0.0, 0.0), None),
        ];
        let normalized = normalize_path(points, true).unwrap();
        assert_eq!(normalized.len(), 4);
        assert_eq!(normalized.first().map(|v| v.point), Some(pt(0.0, 0.0)));
        assert_eq!(normalized.last().map(|v| v.point), Some(pt(0.0, 100.0)));

        let short = normalize_path(
            vec![vertex(pt(0.0, 0.0), None), vertex(pt(0.2, 0.0), None)],
            false,
        )
        .unwrap();
        assert_eq!(short.len(), 2);
    }

    #[test]
    fn cubic_pdf_commands_remain_native_segments_and_keep_dimensions() {
        use lopdf::content::Operation;
        let real = |value: f64| Object::Real(value as f32);
        let operations = vec![
            Operation::new("m", vec![real(0.0), real(0.0)]),
            Operation::new(
                "c",
                vec![
                    real(0.0),
                    real(100.0),
                    real(100.0),
                    real(100.0),
                    real(100.0),
                    real(0.0),
                ],
            ),
            Operation::new("l", vec![real(100.0), real(-100.0)]),
            Operation::new("l", vec![real(0.0), real(-100.0)]),
            Operation::new("h", vec![]),
        ];
        let (paths, unsupported) = parse_operations(operations, 400.0, 1.0);
        assert!(unsupported.is_empty());
        assert_eq!(paths.len(), 1);
        let (vertices, closed) = &paths[0];
        assert!(*closed);
        assert_eq!(vertices.len(), 4, "{vertices:#?}");
        assert!(vertices[0].curve.is_some());
        assert_eq!(
            vertices[1].point,
            transform_point(Matrix::default(), 400.0, (100.0, 0.0), 1.0)
        );

        let piece = make_piece(0, vertices.clone()).unwrap();
        assert_eq!(piece.outline.len(), 4);
        assert_eq!(
            piece.outline.iter().filter(|v| v.curve.is_some()).count(),
            1
        );
        let (lo, hi) = piece.bounds();
        assert!((hi.x - lo.x - 100.0 * MM_PER_POINT).abs() < 1e-5);
        assert!((hi.y - lo.y - 175.0 * MM_PER_POINT).abs() < 1e-5);
        assert!(piece.edge_length_at(0) > 100.0 * MM_PER_POINT);
    }

    #[test]
    fn pdf_v_and_y_shorthand_preserve_bezier_control_points() {
        use lopdf::content::Operation;
        let real = |value: f64| Object::Real(value as f32);
        let operations = vec![
            Operation::new("m", vec![real(0.0), real(0.0)]),
            Operation::new("v", vec![real(50.0), real(100.0), real(100.0), real(0.0)]),
            Operation::new("y", vec![real(150.0), real(-100.0), real(200.0), real(0.0)]),
            Operation::new("l", vec![real(0.0), real(-100.0)]),
            Operation::new("h", vec![]),
        ];
        let (paths, _) = parse_operations(operations, 400.0, 1.0);
        let vertices = &paths[0].0;
        assert_eq!(vertices.len(), 4, "{vertices:#?}");
        assert_eq!(vertices[0].curve.unwrap()[0], vertices[0].point);
        assert_eq!(vertices[1].curve.unwrap()[1], vertices[2].point);
    }

    #[test]
    fn open_pdf_cubic_paths_remain_native_commands() {
        use lopdf::content::Operation;
        let real = |value: f64| Object::Real(value as f32);
        let operations = vec![
            Operation::new("m", vec![real(10.0), real(20.0)]),
            Operation::new(
                "c",
                vec![
                    real(20.0),
                    real(30.0),
                    real(40.0),
                    real(30.0),
                    real(50.0),
                    real(20.0),
                ],
            ),
            Operation::new("l", vec![real(70.0), real(10.0)]),
            Operation::new("S", vec![]),
        ];
        let (paths, unsupported) = parse_operations(operations, 400.0, 1.5);
        assert!(unsupported.is_empty());
        let (vertices, closed) = &paths[0];
        assert!(!closed);
        let native = NativePath::from_open_vertices(vertices).unwrap();
        assert_eq!(native.commands.len(), 3);
        let [PathCommand::MoveTo(start), PathCommand::CubicTo {
            control1,
            control2,
            end,
        }, PathCommand::LineTo(last)] = native.commands.as_slice()
        else {
            panic!("expected MoveTo, CubicTo, LineTo");
        };
        assert_eq!(
            *start,
            transform_point(Matrix::default(), 400.0, (10.0, 20.0), 1.5)
        );
        assert_eq!(
            *control1,
            transform_point(Matrix::default(), 400.0, (20.0, 30.0), 1.5)
        );
        assert_eq!(
            *control2,
            transform_point(Matrix::default(), 400.0, (40.0, 30.0), 1.5)
        );
        assert_eq!(
            *end,
            transform_point(Matrix::default(), 400.0, (50.0, 20.0), 1.5)
        );
        assert_eq!(
            *last,
            transform_point(Matrix::default(), 400.0, (70.0, 10.0), 1.5)
        );
    }

    #[test]
    fn open_pdf_paths_are_attached_to_the_matching_piece() {
        let mut second = Piece::rectangle("piece-2".into(), "Sleeve", 100.0, 100.0);
        second.translate(pt(200.0, 0.0));
        let mut page = ImportedPage {
            pieces: vec![
                Piece::rectangle("piece-1".into(), "Front", 100.0, 100.0),
                second,
            ],
            open_paths: vec![NativePath {
                commands: vec![
                    PathCommand::MoveTo(pt(220.0, 20.0)),
                    PathCommand::CubicTo {
                        control1: pt(240.0, 10.0),
                        control2: pt(260.0, 10.0),
                        end: pt(280.0, 20.0),
                    },
                ],
            }],
            ..ImportedPage::default()
        };
        page.assign_open_paths();
        assert!(page.open_paths.is_empty());
        assert!(page.pieces[0].internal_paths.is_empty());
        assert_eq!(page.pieces[1].internal_paths.len(), 1);
        assert_eq!(
            page.pieces[1].internal_paths[0].commands[0],
            PathCommand::MoveTo(pt(220.0, 20.0))
        );
    }
}
