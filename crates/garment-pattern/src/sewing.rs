//! Hubungan jahit antar ruas sisi. Hanya menyimpan rujukan; geometri tetap milik pola.
//!
//! Satu jahitan punya dua sisi (A dan B). Tiap sisi adalah daftar ruas berurutan, dan tiap
//! ruas adalah seluruh atau sebagian satu sisi komponen. Komponen dirujuk lewat ID dan sisi
//! lewat namanya, bukan indeks.
use crate::{geometry, Piece, Point, Template};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Satu sisi utuh komponen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeRef {
    pub piece: String,
    pub edge: String,
}

/// Ruas pada satu sisi. `start` dan `end` adalah fraksi panjang sisi (0..1);
/// `start > end` berarti ruas dilalui berlawanan arah outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub piece: String,
    pub edge: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub end: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}

/// Sisi jahitan: ruas-ruas berurutan.
pub type Side = Vec<Segment>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeamPair {
    pub id: u32,
    #[serde(serialize_with = "write_side", deserialize_with = "read_side")]
    pub a: Side,
    #[serde(serialize_with = "write_side", deserialize_with = "read_side")]
    pub b: Side,
    /// `true`: awal sisi A bertemu akhir sisi B.
    pub reversed: bool,
    /// Kelonggaran yang disengaja: panjang A dikurangi panjang B (mm).
    #[serde(default)]
    pub ease_mm: f64,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Panjang saat dipasangkan atau diterima, untuk mendeteksi perubahan pola.
    pub lengths_mm: [f64; 2],
}

/// Sisi utuh ditulis seperti format lama (satu objek) agar file tetap terbaca versi sebelumnya.
fn write_side<S: Serializer>(side: &Side, s: S) -> Result<S::Ok, S::Error> {
    match side.as_slice() {
        [only] if only.is_whole() => only.serialize(s),
        _ => side.serialize(s),
    }
}

fn read_side<'de, D: Deserializer<'de>>(d: D) -> Result<Side, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Many(Vec<Segment>),
        One(Segment),
    }
    Ok(match Stored::deserialize(d)? {
        Stored::Many(list) => list,
        Stored::One(one) => vec![one],
    })
}

/// `true` bila ada jahitan yang tidak bisa dinyatakan dengan format lama.
pub fn needs_segments(t: &Template) -> bool {
    t.seams
        .iter()
        .flat_map(|s| [&s.a, &s.b])
        .any(|side| !matches!(side.as_slice(), [only] if only.is_whole()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Issue {
    /// Komponen atau sisi sudah tidak ada.
    Missing,
    /// Ruas kosong, di luar sisi, atau lebih pendek dari 1 mm.
    Degenerate,
    /// Sisi A dan B (atau dua ruas dalam satu sisi) memakai bagian yang sama.
    SelfOverlap,
    /// Selisih setelah ease melebihi toleransi (mm).
    Mismatch(f64),
    /// Panjang salah satu sisi berubah sejak dipasangkan.
    Changed,
    /// Sebagian ruas juga dipakai jahitan lain.
    Overlap(u32),
    /// Sama persis dengan jahitan lain.
    Duplicate(u32),
    /// Ruas pada komponen yang sama tidak tersambung berurutan (`true` = sisi B).
    Discontinuous(bool),
    /// Notch lebih cocok bila arah dibalik.
    Direction,
}

impl Issue {
    /// Masalah yang membuat jahitan tidak bisa dipakai untuk perakitan.
    pub fn is_fatal(self) -> bool {
        matches!(self, Self::Missing | Self::Degenerate | Self::SelfOverlap)
    }

    pub fn describe(self) -> String {
        match self {
            Self::Missing => "Sisi atau komponen sudah tidak ada".into(),
            Self::Degenerate => "Ada ruas kosong atau lebih pendek dari 1 mm".into(),
            Self::SelfOverlap => "Jahitan memakai bagian sisi yang sama dua kali".into(),
            Self::Mismatch(mm) => {
                format!(
                    "Selisih {:+.1} cm di luar toleransi (setelah ease)",
                    mm / 10.0
                )
            }
            Self::Changed => "Pola berubah sejak dipasangkan".into(),
            Self::Overlap(id) => format!("Ruas bertumpang tindih dengan jahitan #{id}"),
            Self::Duplicate(id) => format!("Sama dengan jahitan #{id}"),
            Self::Discontinuous(b) => format!(
                "Ruas sisi {} tidak tersambung berurutan",
                if b { "B" } else { "A" }
            ),
            Self::Direction => "Arah mungkin terbalik (posisi notch tidak cocok)".into(),
        }
    }
}

/// Bagian garis patah antara dua fraksi panjang; dibalik bila `from > to`.
pub fn sub_line(line: &[Point], from: f64, to: f64) -> Vec<Point> {
    let total = geometry::length(line);
    let (lo, hi) = (from.min(to).clamp(0.0, 1.0), from.max(to).clamp(0.0, 1.0));
    let mut out = vec![point_along(line, lo)];
    let mut walked = 0.0;
    for w in line.windows(2) {
        walked += w[0].distance(w[1]);
        let f = walked / total.max(1e-9);
        if f > lo + 1e-9 && f < hi - 1e-9 {
            out.push(w[1]);
        }
    }
    out.push(point_along(line, hi));
    if from > to {
        out.reverse();
    }
    out
}

/// Fraksi panjang titik garis yang paling dekat dengan `p`, beserta jaraknya.
pub fn project(line: &[Point], p: Point) -> (f64, f64) {
    let total = geometry::length(line).max(1e-9);
    let mut walked = 0.0;
    let mut best = (0.0, f64::INFINITY);
    for w in line.windows(2) {
        let d = w[0].distance(w[1]);
        let t = if d > 0.0 {
            (((p.x - w[0].x) * (w[1].x - w[0].x) + (p.y - w[0].y) * (w[1].y - w[0].y)) / (d * d))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance = w[0].lerp(w[1], t).distance(p);
        if distance < best.1 {
            best = ((walked + d * t) / total, distance);
        }
        walked += d;
    }
    best
}

impl EdgeRef {
    pub fn line(&self, t: &Template) -> Option<Vec<Point>> {
        Segment::from(self.clone()).line(t)
    }

    pub fn length(&self, t: &Template) -> Option<f64> {
        self.line(t).map(|l| geometry::length(&l))
    }
}

impl From<EdgeRef> for Segment {
    fn from(e: EdgeRef) -> Self {
        Self {
            piece: e.piece,
            edge: e.edge,
            start: 0.0,
            end: 1.0,
        }
    }
}

impl Segment {
    pub fn whole(piece: &str, edge: &str) -> Self {
        Self {
            piece: piece.into(),
            edge: edge.into(),
            start: 0.0,
            end: 1.0,
        }
    }

    pub fn part(piece: &str, edge: &str, start: f64, end: f64) -> Self {
        Self {
            start,
            end,
            ..Self::whole(piece, edge)
        }
    }

    pub fn is_whole(&self) -> bool {
        self.start == 0.0 && self.end == 1.0
    }

    /// (indeks komponen, indeks sisi).
    pub fn locate(&self, t: &Template) -> Option<(usize, usize)> {
        let p = t.pieces.iter().position(|p| p.id == self.piece)?;
        let e = t.pieces[p]
            .outline
            .iter()
            .position(|v| v.edge == self.edge)?;
        Some((p, e))
    }

    /// Titik ruas (koordinat komponen) dari awal ke akhir, mengikuti kurva asli.
    pub fn line(&self, t: &Template) -> Option<Vec<Point>> {
        let (p, e) = self.locate(t)?;
        let line = t.pieces[p].edge_line(e);
        Some(if self.is_whole() {
            line
        } else {
            sub_line(&line, self.start, self.end)
        })
    }

    pub fn length(&self, t: &Template) -> Option<f64> {
        self.line(t).map(|l| geometry::length(&l))
    }

    fn range(&self) -> (f64, f64) {
        (self.start.min(self.end), self.start.max(self.end))
    }

    /// Panjang bagian yang sama (mm) antara dua ruas.
    pub fn overlap_mm(&self, other: &Segment, t: &Template) -> f64 {
        if self.piece != other.piece || self.edge != other.edge {
            return 0.0;
        }
        let (a, b) = (self.range(), other.range());
        let shared = (a.1.min(b.1) - a.0.max(b.0)).max(0.0);
        let full = Segment::whole(&self.piece, &self.edge).length(t);
        full.map_or(0.0, |mm| mm * shared)
    }
}

/// Panjang total sisi; `None` bila kosong atau ada ruas yang hilang.
pub fn side_length(t: &Template, side: &[Segment]) -> Option<f64> {
    if side.is_empty() {
        return None;
    }
    side.iter()
        .try_fold(0.0, |sum, s| s.length(t).map(|l| sum + l))
}

/// Jalur sepanjang outline satu komponen dari (sisi, fraksi) ke (sisi, fraksi), boleh
/// melewati beberapa sisi. Dipilih arah yang lebih pendek; `longer` memilih arah sebaliknya.
pub fn path_between(
    t: &Template,
    piece: usize,
    from: (usize, f64),
    to: (usize, f64),
    longer: bool,
) -> Side {
    let Some(p) = t.pieces.get(piece) else {
        return Vec::new();
    };
    let n = p.outline.len();
    if from.0 >= n || to.0 >= n {
        return Vec::new();
    }
    let segment = |e: usize, a: f64, b: f64| Segment::part(&p.id, &p.outline[e].edge, a, b);
    let walk = |forward: bool| {
        let (entry, exit) = if forward { (0.0, 1.0) } else { (1.0, 0.0) };
        let ahead = if forward {
            to.1 >= from.1
        } else {
            to.1 <= from.1
        };
        if from.0 == to.0 && ahead {
            return vec![segment(from.0, from.1, to.1)];
        }
        let mut side = vec![segment(from.0, from.1, exit)];
        let step = if forward { 1 } else { n - 1 };
        let mut e = (from.0 + step) % n;
        while e != to.0 {
            side.push(segment(e, entry, exit));
            e = (e + step) % n;
        }
        side.push(segment(to.0, entry, to.1));
        side.retain(|s| s.length(t).is_some_and(|l| l >= 1.0));
        side
    };
    let (a, b) = (walk(true), walk(false));
    let length = |side: &Side| side_length(t, side).unwrap_or(f64::INFINITY);
    let (short, long) = if length(&a) <= length(&b) {
        (a, b)
    } else {
        (b, a)
    };
    if longer {
        long
    } else {
        short
    }
}

/// Potong ujung sisi sampai panjangnya `target` mm. Hanya rentang jahitan yang berubah.
pub fn trim_to(t: &Template, side: &mut Side, target: f64) {
    let mut left = target.max(1.0);
    let mut keep = Vec::new();
    for mut s in side.drain(..) {
        let Some(length) = s.length(t) else {
            keep.push(s);
            continue;
        };
        if left < 1.0 {
            break;
        }
        if length > left {
            s.end = s.start + (s.end - s.start) * left / length;
        }
        left -= length;
        keep.push(s);
    }
    *side = keep;
}

/// Titik pada fraksi panjang sisi gabungan: (indeks komponen, titik).
pub fn side_point(t: &Template, side: &[Segment], fraction: f64) -> Option<(usize, Point)> {
    let mut left = side_length(t, side)? * fraction.clamp(0.0, 1.0);
    for (i, segment) in side.iter().enumerate() {
        let line = segment.line(t)?;
        let length = geometry::length(&line);
        if left <= length || i + 1 == side.len() {
            let (piece, _) = segment.locate(t)?;
            return Some((piece, point_along(&line, left / length.max(1e-9))));
        }
        left -= length;
    }
    None
}

/// Toleransi selisih: 3 mm atau 1% sisi terpanjang.
pub fn tolerance(a: f64, b: f64) -> f64 {
    (a.max(b) * 0.01).max(3.0)
}

/// Fraksi posisi notch di sepanjang sisi gabungan.
fn notch_fractions(t: &Template, side: &[Segment]) -> Vec<f64> {
    let Some(total) = side_length(t, side) else {
        return Vec::new();
    };
    let mut before = 0.0;
    let mut out = Vec::new();
    for segment in side {
        let (Some((p, e)), Some(length)) = (segment.locate(t), segment.length(t)) else {
            return Vec::new();
        };
        let piece = &t.pieces[p];
        let full = piece.edge_line(e);
        let (lo, hi) = segment.range();
        for notch in piece.notches.iter().filter(|n| n.edge == segment.edge) {
            let Some(at) = piece.notch_point(notch) else {
                continue;
            };
            let f = project(&full, at).0;
            // Notch di ujung ruas tidak membedakan arah.
            if f > lo + 0.01 && f < hi - 0.01 {
                let local = (f - segment.start) / (segment.end - segment.start);
                out.push((before + local * length) / total.max(1e-9));
            }
        }
        before += length;
    }
    out.sort_by(f64::total_cmp);
    out
}

fn direction_suspect(t: &Template, pair: &SeamPair) -> bool {
    let (a, b) = (notch_fractions(t, &pair.a), notch_fractions(t, &pair.b));
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let error = |reversed: bool| {
        let mut other: Vec<f64> = b
            .iter()
            .map(|&f| if reversed { 1.0 - f } else { f })
            .collect();
        other.sort_by(f64::total_cmp);
        a.iter().zip(other).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.len() as f64
    };
    let (now, flipped) = (error(pair.reversed), error(!pair.reversed));
    now > 0.1 && flipped < now / 2.0
}

fn discontinuous(t: &Template, side: &[Segment]) -> bool {
    side.windows(2).any(|w| {
        w[0].piece == w[1].piece
            && match (w[0].line(t), w[1].line(t)) {
                (Some(a), Some(b)) => a
                    .last()
                    .zip(b.first())
                    .is_some_and(|(x, y)| x.distance(*y) > 1.0),
                _ => false,
            }
    })
}

fn same_side(x: &[Segment], y: &[Segment]) -> bool {
    let key = |s: &Segment| {
        let (lo, hi) = s.range();
        (
            s.piece.clone(),
            s.edge.clone(),
            (lo * 1000.0).round() as i64,
            (hi * 1000.0).round() as i64,
        )
    };
    let mut x: Vec<_> = x.iter().map(key).collect();
    let mut y: Vec<_> = y.iter().map(key).collect();
    x.sort();
    y.sort();
    x == y
}

pub fn issues(t: &Template, pair: &SeamPair) -> Vec<Issue> {
    let (Some(a), Some(b)) = (side_length(t, &pair.a), side_length(t, &pair.b)) else {
        return vec![Issue::Missing];
    };
    let mut out = Vec::new();
    let all: Vec<&Segment> = pair.a.iter().chain(&pair.b).collect();
    if all.iter().any(|s| {
        !(0.0..=1.0).contains(&s.start)
            || !(0.0..=1.0).contains(&s.end)
            || s.length(t).is_none_or(|l| l < 1.0)
    }) {
        out.push(Issue::Degenerate);
    }
    if (0..all.len()).any(|i| all[i + 1..].iter().any(|o| all[i].overlap_mm(o, t) > 1.0)) {
        out.push(Issue::SelfOverlap);
    }
    let off = a - b - pair.ease_mm;
    if off.abs() > tolerance(a, b) {
        out.push(Issue::Mismatch(off));
    }
    if (a - pair.lengths_mm[0]).abs() > 0.5 || (b - pair.lengths_mm[1]).abs() > 0.5 {
        out.push(Issue::Changed);
    }
    for other in t.seams.iter().filter(|o| o.id != pair.id && o.enabled) {
        if !pair.enabled {
            break;
        }
        let duplicate = (same_side(&pair.a, &other.a) && same_side(&pair.b, &other.b))
            || (same_side(&pair.a, &other.b) && same_side(&pair.b, &other.a));
        if duplicate {
            out.push(Issue::Duplicate(other.id));
        } else if all.iter().any(|s| {
            other
                .a
                .iter()
                .chain(&other.b)
                .any(|o| s.overlap_mm(o, t) > 1.0)
        }) {
            out.push(Issue::Overlap(other.id));
        }
    }
    for (side, is_b) in [(&pair.a, false), (&pair.b, true)] {
        if discontinuous(t, side) {
            out.push(Issue::Discontinuous(is_b));
        }
    }
    if direction_suspect(t, pair) {
        out.push(Issue::Direction);
    }
    out
}

/// Urutkan ruas pada komponen yang sama agar tersambung. Ruas lain tetap di urutannya.
pub fn chain(t: &Template, side: &mut Side) {
    let ends = |s: &Segment| s.line(t).map(|l| (l[0], l[l.len() - 1]));
    for i in 1..side.len() {
        let Some((_, tail)) = ends(&side[i - 1]) else {
            continue;
        };
        let next = (i..side.len()).find(|&j| {
            side[j].piece == side[i - 1].piece
                && ends(&side[j]).is_some_and(|(head, _)| head.distance(tail) <= 1.0)
        });
        if let Some(j) = next {
            side.swap(i, j);
        }
    }
    // Ruas yang diklik lebih dulu bisa berada di ekor; putar sampai rantai tersambung.
    for _ in 0..side.len() {
        if !discontinuous(t, side) {
            break;
        }
        side.rotate_left(1);
    }
}

/// Arah awal untuk jahitan yang dipilih per sisi utuh: komponen dengan putaran outline
/// yang sama bertemu berlawanan arah; komponen yang dicerminkan bertemu searah.
pub fn auto_reversed(t: &Template, a: &[Segment], b: &[Segment]) -> bool {
    let winding = |side: &[Segment]| {
        let segment = side.first()?;
        let (p, _) = segment.locate(t)?;
        let clockwise = geometry::signed_area(&t.pieces[p].polygon()) >= 0.0;
        Some(clockwise ^ (segment.start > segment.end))
    };
    match (winding(a), winding(b)) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// Tambah jahitan. Satu sisi boleh ikut beberapa jahitan; tumpang tindih dilaporkan
/// oleh [`issues`], bukan ditolak.
pub fn add_sides(t: &mut Template, a: Side, b: Side, reversed: bool) -> Result<u32, String> {
    let (Some(la), Some(lb)) = (side_length(t, &a), side_length(t, &b)) else {
        return Err("Sisi tidak ditemukan".into());
    };
    if a.iter()
        .chain(&b)
        .any(|s| s.length(t).is_none_or(|l| l < 1.0))
    {
        return Err("Ruas terlalu pendek (minimal 1 mm)".into());
    }
    let id = t.seams.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let pair = SeamPair {
        id,
        a,
        b,
        reversed,
        ease_mm: 0.0,
        enabled: true,
        lengths_mm: [la, lb],
    };
    for issue in issues(t, &pair) {
        match issue {
            Issue::SelfOverlap => {
                return Err("Sisi A dan B tidak boleh memakai bagian yang sama".into())
            }
            Issue::Duplicate(other) => return Err(format!("Sama dengan jahitan #{other}")),
            _ => {}
        }
    }
    t.seams.push(pair);
    Ok(id)
}

/// Pasang dua sisi utuh dengan arah otomatis.
pub fn add(t: &mut Template, a: EdgeRef, b: EdgeRef) -> Result<u32, String> {
    let (a, b) = (vec![Segment::from(a)], vec![Segment::from(b)]);
    let reversed = auto_reversed(t, &a, &b);
    add_sides(t, a, b, reversed)
}

/// Titik pada jarak `fraction` (0..1) sepanjang garis patah.
pub fn point_along(line: &[Point], fraction: f64) -> Point {
    let mut left = geometry::length(line) * fraction.clamp(0.0, 1.0);
    for w in line.windows(2) {
        let d = w[0].distance(w[1]);
        if left <= d && d > 0.0 {
            return w[0].lerp(w[1], left / d);
        }
        left -= d;
    }
    line.last().copied().unwrap_or(geometry::pt(0.0, 0.0))
}

/// Dua titik yang bertemu, masing-masing dalam koordinat komponennya.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub a_piece: usize,
    pub a: Point,
    pub b_piece: usize,
    pub b: Point,
}

/// `count` pasangan titik yang bertemu; ease tersebar merata menurut panjang.
pub fn matched(t: &Template, pair: &SeamPair, count: usize) -> Vec<Link> {
    let count = count.max(2);
    (0..count)
        .filter_map(|i| {
            // Sedikit ke dalam agar titik batas antar ruas tidak jatuh ke ruas yang salah.
            let f = (i as f64 / (count - 1) as f64).clamp(1e-6, 1.0 - 1e-6);
            let g = if pair.reversed { 1.0 - f } else { f };
            let (a_piece, a) = side_point(t, &pair.a, f)?;
            let (b_piece, b) = side_point(t, &pair.b, g)?;
            Some(Link {
                a_piece,
                a,
                b_piece,
                b,
            })
        })
        .collect()
}

/// Komponen tanpa jahitan aktif yang bisa dipakai.
pub fn unsewn(t: &Template) -> Vec<&Piece> {
    t.pieces
        .iter()
        .filter(|p| {
            !t.seams
                .iter()
                .filter(|s| s.enabled && !issues(t, s).iter().any(|i| i.is_fatal()))
                .any(|s| s.a.iter().chain(&s.b).any(|x| x.piece == p.id))
        })
        .collect()
}

/// Jahitan pertama yang memakai titik pada sisi tersebut.
pub fn at(t: &Template, piece: &str, edge: &str, fraction: f64) -> Option<u32> {
    t.seams
        .iter()
        .find(|s| {
            s.a.iter().chain(&s.b).any(|x| {
                let (lo, hi) = x.range();
                x.piece == piece && x.edge == edge && fraction >= lo - 1e-6 && fraction <= hi + 1e-6
            })
        })
        .map(|s| s.id)
}

/// Pindahkan rujukan setelah sisi `old` dibelah: bagian 0..`at` tetap bernama `old`,
/// sisanya menjadi `new`. Panjang jahitan tidak berubah.
fn remap_split(t: &mut Template, piece: &str, old: &str, new: &str, at: f64) {
    for pair in &mut t.seams {
        for side in [&mut pair.a, &mut pair.b] {
            let mut out = Vec::with_capacity(side.len());
            for s in side.drain(..) {
                if s.piece != piece || s.edge != old {
                    out.push(s);
                    continue;
                }
                let first = |f: f64| (f / at).clamp(0.0, 1.0);
                let second = |f: f64| ((f - at) / (1.0 - at)).clamp(0.0, 1.0);
                let (lo, hi) = s.range();
                if hi <= at + 1e-6 {
                    out.push(Segment::part(piece, old, first(s.start), first(s.end)));
                } else if lo >= at - 1e-6 {
                    out.push(Segment::part(piece, new, second(s.start), second(s.end)));
                } else {
                    let head = Segment::part(piece, old, first(s.start), first(at));
                    let tail = Segment::part(piece, new, second(at), second(s.end));
                    if s.start < s.end {
                        out.extend([head, tail]);
                    } else {
                        out.extend([
                            Segment::part(piece, new, second(s.start), second(at)),
                            Segment::part(piece, old, first(at), first(s.end)),
                        ]);
                    }
                }
            }
            *side = out;
        }
    }
}

impl Template {
    /// Belah sisi tanpa mengubah bentuk; jahitan ikut dipindahkan ke bagian yang benar.
    pub fn split_edge_at(&mut self, piece: usize, edge: usize, t: f64) -> Option<usize> {
        let p = self.pieces.get_mut(piece)?;
        let old = p.outline.get(edge)?.edge.clone();
        let inserted = p.split_edge_at(edge, t)?;
        let mut new = p.outline[inserted].edge.clone();
        let id = p.id.clone();
        // Nama baru tidak boleh sama dengan rujukan jahitan lama yang sudah hilang.
        let referenced = |name: &str| {
            self.seams
                .iter()
                .flat_map(|s| s.a.iter().chain(&s.b))
                .any(|x| x.piece == id && x.edge == name)
        };
        if referenced(&new) {
            let mut n = 2;
            let fresh = loop {
                let candidate = format!("{old}_{n}");
                if !referenced(&candidate) && p.outline.iter().all(|v| v.edge != candidate) {
                    break candidate;
                }
                n += 1;
            };
            for notch in p.notches.iter_mut().filter(|x| x.edge == new) {
                notch.edge = fresh.clone();
            }
            if let Some(width) = p.allowances.remove(&new) {
                p.allowances.insert(fresh.clone(), width);
            }
            p.outline[inserted].edge = fresh.clone();
            new = fresh;
        }
        let head = geometry::length(&p.edge_line(edge));
        let tail = geometry::length(&p.edge_line(inserted));
        let at = head / (head + tail).max(1e-9);
        remap_split(self, &id, &old, &new, at);
        Some(inserted)
    }

    /// ID komponen yang belum dipakai komponen maupun jahitan lama, agar jahitan milik
    /// komponen yang dihapus tidak menempel ke komponen baru.
    pub fn free_piece_number(&self) -> usize {
        (1..)
            .find(|n| {
                let id = format!("piece-{n}");
                self.pieces.iter().all(|p| p.id != id)
                    && self
                        .seams
                        .iter()
                        .all(|s| s.a.iter().chain(&s.b).all(|x| x.piece != id))
            })
            .unwrap_or(1)
    }
}
