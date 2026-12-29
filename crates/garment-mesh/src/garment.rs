//! Perakitan garmen kaku dari data jahitan. Deterministik dan statis: tidak ada gravitasi,
//! waktu, maupun tumbukan.
//!
//! 1. Titik jahit disisipkan ke outline kedua sisi pada fraksi panjang yang sama, sehingga
//!    mesh kedua panel punya titik yang persis berpasangan.
//! 2. Panel badan ditata lebih dulu; panel lain digeser dan diputar (kaku) agar titik
//!    jahitnya mendekati pasangannya.
//! 3. Titik berpasangan dilas menjadi satu, lalu posisi dirapikan agar panjang sisi segitiga
//!    kembali ke ukuran pola.
//!
//! Sisi pola yang tergambar selalu menghadap ke luar (tidak ada panel yang dicerminkan).
//! Jahitan yang hanya bisa disambung dengan membalik panel ditolak dan dilaporkan.
use crate::{
    arrange::{arrange, Placement},
    camera::{add, cross, dot, normalize, scale, sub, Vec3},
    cloth::Distance,
    tess::{self, MeshError, PanelMesh},
};
use garment_pattern::{
    assembly::{assemble, Assembly, Role},
    geometry,
    sewing::{self, SeamPair, Segment},
    Point, Template,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Jarak titik (mm) untuk penyelesaian bentuk; mesh yang lebih halus mengikuti hasil ini.
const COARSE: f64 = 28.0;
const COARSE_ITERATIONS: usize = 400;
const FINE_ITERATIONS: usize = 40;
const BEND: f32 = 0.08;
const SMOOTHING: usize = 10;
const TANGENTIAL: usize = 30;
/// Kekakuan saat memendek relatif terhadap saat meregang.
const COMPRESSION: f32 = 0.35;
/// Tarikan lemah ke penataan awal agar badan depan dan belakang tidak saling menembus.
const ANCHOR: f32 = 0.002;
/// Titik outline yang lebih dekat dari ini (mm) dianggap satu titik.
const SNAP: f64 = 0.05;
/// Titik kurva sedekat ini (mm) dengan titik jahit tidak ditambahkan lagi.
const MERGE_SEAM: f64 = 1.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub mesh: PanelMesh,
    /// Posisi permukaan tengah, sejajar dengan `mesh.points`.
    pub positions: Vec<Vec3>,
    /// Normal ke luar; sama pada titik yang dilas sehingga kedua panel menyambung.
    pub normals: Vec<Vec3>,
    /// Sisi tepi (pasangan indeks titik, kecil dulu) yang tersambung jahitan.
    pub sewn: HashSet<(u32, u32)>,
    /// Simpul las tiap titik; titik berpasangan pada jahitan berbagi nomor yang sama.
    pub nodes: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeamLine {
    pub seam: u32,
    /// (indeks komponen, indeks titik mesh), urut sepanjang sisi A.
    pub a: Vec<(usize, u32)>,
    /// Pasangan tiap titik `a`; posisinya sama persis.
    pub b: Vec<(usize, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Garment {
    /// Sejajar dengan `Template::pieces`.
    pub panels: Vec<Result<Panel, MeshError>>,
    pub seams: Vec<SeamLine>,
    /// Jahitan yang tidak dipakai, dengan alasannya.
    pub rejected: Vec<(u32, String)>,
    /// Jahitan yang dipakai tetapi perlu diperiksa.
    pub warnings: Vec<(u32, String)>,
    /// Selisih total panjang sisi segitiga terhadap pola, sebagai fraksi panjang total.
    pub strain: f32,
}

/// Titik mesh: (indeks komponen, indeks titik).
type Vertex = (usize, u32);
/// Dua titik mesh yang dilas.
type Link = (Vertex, Vertex);
/// Titik jahit yang diminta: (komponen A, nomor titik A, komponen B, nomor titik B).
type Wanted = (usize, usize, usize, usize);

/// Titik yang harus ada pada outline: (komponen, sisi, jarak sepanjang sisi).
#[derive(Debug, Clone, Copy)]
struct Stop {
    piece: usize,
    edge: usize,
    at: f64,
}

/// Fraksi sisi gabungan menjadi letak pada outline.
fn locate(t: &Template, side: &[Segment], fraction: f64) -> Option<Stop> {
    let mut left = sewing::side_length(t, side)? * fraction.clamp(0.0, 1.0);
    for (i, segment) in side.iter().enumerate() {
        let length = segment.length(t)?;
        if left <= length + 1e-9 || i + 1 == side.len() {
            let (piece, edge) = segment.locate(t)?;
            let full = geometry::length(&t.pieces[piece].edge_line(edge));
            let local = (left / length.max(1e-9)).clamp(0.0, 1.0);
            let at = (segment.start + (segment.end - segment.start) * local) * full;
            return Some(Stop { piece, edge, at });
        }
        left -= length;
    }
    None
}

/// Fraksi sisi tempat outline punya titik sendiri (sudut, titik kurva, batas ruas).
fn breaks(t: &Template, side: &[Segment]) -> Vec<f64> {
    let Some(total) = sewing::side_length(t, side) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut before = 0.0;
    for segment in side {
        let (Some((p, e)), Some(length)) = (segment.locate(t), segment.length(t)) else {
            return Vec::new();
        };
        let line = t.pieces[p].edge_line(e);
        let full = geometry::length(&line);
        let mut walked = 0.0;
        for w in line.windows(2) {
            walked += w[0].distance(w[1]);
            let f = walked / full.max(1e-9);
            let local = (f - segment.start) / (segment.end - segment.start);
            if local > 0.0 && local < 1.0 {
                out.push((before + local * length) / total);
            }
        }
        before += length;
        out.push(before / total);
    }
    out
}

/// Fraksi (pada sisi A) yang dipakai bersama oleh kedua sisi.
fn fractions(t: &Template, pair: &SeamPair, spacing: f64) -> Vec<f64> {
    let (Some(a), Some(b)) = (
        sewing::side_length(t, &pair.a),
        sewing::side_length(t, &pair.b),
    ) else {
        return Vec::new();
    };
    let longest = a.max(b);
    let count = (longest / spacing).ceil().max(1.0) as usize;
    let mut all: Vec<f64> = (0..=count).map(|i| i as f64 / count as f64).collect();
    let near = |f: f64, list: &[f64]| list.iter().any(|g| (f - g).abs() * longest < 1.0);
    for f in breaks(t, &pair.a)
        .into_iter()
        .chain(
            breaks(t, &pair.b)
                .into_iter()
                .map(|g| if pair.reversed { 1.0 - g } else { g }),
        )
    {
        if !near(f, &all) {
            all.push(f);
        }
    }
    all.sort_by(f64::total_cmp);
    all
}

/// Outline komponen dengan titik jahit disisipkan; `index[k]` = titik untuk `stops[k]`.
fn outline(
    t: &Template,
    piece: usize,
    stops: &[(usize, Stop)],
) -> (Vec<Point>, HashMap<usize, u32>) {
    let p = &t.pieces[piece];
    let mut points: Vec<Point> = Vec::new();
    let mut index = HashMap::new();
    for edge in 0..p.outline.len() {
        let line = p.edge_line(edge);
        // (jarak, titik, pemakai)
        let mut marks: Vec<(f64, Point, Option<usize>)> = Vec::new();
        let total = geometry::length(&line).max(1e-9);
        let here: Vec<&(usize, Stop)> = stops.iter().filter(|(_, s)| s.edge == edge).collect();
        let mut walked = 0.0;
        for (i, &q) in line.iter().enumerate() {
            if i > 0 {
                walked += line[i - 1].distance(q);
            }
            // Titik kurva yang berimpit dengan titik jahit diganti titik jahit itu, agar tidak
            // ada titik tepi tanpa pasangan.
            let inner = i > 0 && i + 1 < line.len();
            if !(inner && here.iter().any(|(_, s)| (s.at - walked).abs() < MERGE_SEAM)) {
                marks.push((walked, q, None));
            }
        }
        for &&(k, stop) in &here {
            marks.push((
                stop.at,
                sewing::point_along(&line, stop.at / total),
                Some(k),
            ));
        }
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, q, user) in marks {
            if points.last().is_none_or(|last| last.distance(q) > SNAP) {
                points.push(q);
            }
            if let Some(k) = user {
                index.insert(k, (points.len() - 1) as u32);
            }
        }
    }
    // Titik akhir sisi terakhir sama dengan titik pertama.
    if points.len() > 1 && points[0].distance(points[points.len() - 1]) <= SNAP {
        let last = (points.len() - 1) as u32;
        points.pop();
        for v in index.values_mut() {
            if *v == last {
                *v = 0;
            }
        }
    }
    (points, index)
}

/// Sisi tergambar menghadap luar berarti kedua sisi jahitan harus dilalui berlawanan arah.
fn faces_agree(t: &Template, pair: &SeamPair) -> bool {
    pair.reversed == sewing::auto_reversed(t, &pair.a, &pair.b)
}

/// Rotasi dan translasi kaku terbaik (metode kuaternion Horn) dari `from` ke `to`.
fn rigid(from: &[Vec3], to: &[Vec3]) -> impl Fn(Vec3) -> Vec3 {
    let mean = |v: &[Vec3]| {
        scale(
            v.iter().fold([0.0; 3], |s, &p| add(s, p)),
            1.0 / v.len() as f32,
        )
    };
    let (cf, ct) = (mean(from), mean(to));
    let mut s = [[0.0_f64; 3]; 3];
    for (&f, &t) in from.iter().zip(to) {
        let (f, t) = (sub(f, cf), sub(t, ct));
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += f64::from(f[i]) * f64::from(t[j]);
            }
        }
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = s;
    let n = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ];
    // Iterasi pangkat dengan geseran agar nilai eigen terbesar yang menang.
    let shift: f64 = n.iter().flatten().map(|v| v.abs()).sum::<f64>() + 1.0;
    let mut q = [1.0_f64, 0.01, 0.02, 0.03];
    for _ in 0..500 {
        let mut next = [0.0; 4];
        for i in 0..4 {
            next[i] = shift * q[i] + (0..4).map(|j| n[i][j] * q[j]).sum::<f64>();
        }
        let length = next.iter().map(|v| v * v).sum::<f64>().sqrt();
        q = next.map(|v| v / length);
    }
    let [w, x, y, z] = q.map(|v| v as f32);
    let rotate = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
        ],
        [
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
        ],
        [
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    move |p| {
        let d = sub(p, cf);
        add(
            ct,
            [dot(rotate[0], d), dot(rotate[1], d), dot(rotate[2], d)],
        )
    }
}

/// Geser dan putar panel yang bukan badan agar mendekati pasangan jahitnya.
fn align(
    assembly: &Assembly,
    meshes: &[Option<PanelMesh>],
    start: &mut [Vec<Vec3>],
    links: &[Link],
) {
    let n = meshes.len();
    let mut placed: Vec<bool> = (0..n)
        .map(|i| matches!(assembly.panels[i].role, Role::Front | Role::Back))
        .collect();
    let sewn: BTreeSet<usize> = links.iter().flat_map(|l| [l.0 .0, l.1 .0]).collect();
    loop {
        let touching = |i: usize| {
            links
                .iter()
                .filter_map(|&(a, b)| match (a.0 == i, b.0 == i) {
                    (true, false) if placed[b.0] => Some((a, b)),
                    (false, true) if placed[a.0] => Some((b, a)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let next = (0..n)
            .filter(|i| !placed[*i] && sewn.contains(i))
            .map(|i| (i, touching(i)))
            .max_by_key(|(i, l)| (l.len(), n - i));
        let Some((i, pairs)) = next else { break };
        if pairs.len() >= 3 {
            let from: Vec<Vec3> = pairs
                .iter()
                .map(|(own, _)| start[own.0][own.1 as usize])
                .collect();
            let to: Vec<Vec3> = pairs
                .iter()
                .map(|(_, other)| start[other.0][other.1 as usize])
                .collect();
            let movement = rigid(&from, &to);
            for p in &mut start[i] {
                *p = movement(*p);
            }
        }
        placed[i] = true;
    }
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

struct Solved {
    garment: Garment,
    /// Posisi per komponen, untuk memulai mesh yang lebih halus.
    positions: Vec<Vec<Vec3>>,
    meshes: Vec<Option<PanelMesh>>,
}

/// Posisi titik 2D pada solusi kasar (interpolasi barisentrik segitiga terdekat).
fn interpolate(mesh: &PanelMesh, positions: &[Vec3], p: Point) -> Vec3 {
    let mut best = (f64::INFINITY, [0.0, 0.0, 0.0], [0u32; 3]);
    for &t in &mesh.triangles {
        let [a, b, c] = t.map(|i| mesh.points[i as usize]);
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        let u = ((b.x - p.x) * (c.y - p.y) - (b.y - p.y) * (c.x - p.x)) / area;
        let v = ((c.x - p.x) * (a.y - p.y) - (c.y - p.y) * (a.x - p.x)) / area;
        let w = 1.0 - u - v;
        let outside = (-u).max(-v).max(-w);
        if outside < best.0 {
            best = (outside, [u, v, w], t);
            if outside <= 1e-9 {
                break;
            }
        }
    }
    (0..3).fold([0.0; 3], |sum, k| {
        add(sum, scale(positions[best.2[k] as usize], best.1[k] as f32))
    })
}

fn solve(
    t: &Template,
    assembly: &Assembly,
    placements: &[Placement],
    spacing: f64,
    seed: Option<&Solved>,
) -> Solved {
    let n = t.pieces.len();
    let mut garment = Garment::default();
    let mut stops: Vec<Vec<(usize, Stop)>> = vec![Vec::new(); n];
    let mut wanted: Vec<(u32, Vec<Wanted>)> = Vec::new();
    let mut next_stop = 0;
    for seam in t.seams.iter().filter(|s| s.enabled) {
        let issues = sewing::issues(t, seam);
        if let Some(issue) = issues.iter().find(|i| i.is_fatal()) {
            garment.rejected.push((seam.id, issue.describe()));
            continue;
        }
        if !faces_agree(t, seam) {
            garment.rejected.push((
                seam.id,
                "Arah terbalik: panel akan terpelintir. Balik arah jahitan".into(),
            ));
            continue;
        }
        for issue in issues {
            garment.warnings.push((seam.id, issue.describe()));
        }
        let mut list = Vec::new();
        for f in fractions(t, seam, spacing) {
            let g = if seam.reversed { 1.0 - f } else { f };
            let (Some(a), Some(b)) = (locate(t, &seam.a, f), locate(t, &seam.b, g)) else {
                continue;
            };
            stops[a.piece].push((next_stop, a));
            stops[b.piece].push((next_stop + 1, b));
            list.push((a.piece, next_stop, b.piece, next_stop + 1));
            next_stop += 2;
        }
        wanted.push((seam.id, list));
    }

    let mut indices = Vec::with_capacity(n);
    let mut meshes = Vec::with_capacity(n);
    let mut failed = Vec::with_capacity(n);
    for (i, stops) in stops.iter().enumerate() {
        let (polygon, index) = outline(t, i, stops);
        // Sedikit kelonggaran agar ruas jahit tidak dibelah lagi di satu sisi saja.
        match tess::triangulate(&polygon, spacing * 1.05) {
            Ok(mesh) if mesh.points.starts_with(&polygon) => {
                meshes.push(Some(mesh));
                failed.push(None);
            }
            other => {
                meshes.push(None);
                failed.push(Some(other.err().unwrap_or(MeshError::Incomplete)));
            }
        }
        indices.push(index);
    }

    for (seam, list) in wanted {
        let mut line = SeamLine {
            seam,
            a: Vec::new(),
            b: Vec::new(),
        };
        for (pa, ka, pb, kb) in list {
            if meshes[pa].is_some() && meshes[pb].is_some() {
                line.a.push((pa, indices[pa][&ka]));
                line.b.push((pb, indices[pb][&kb]));
            }
        }
        if line.a.is_empty() {
            garment.rejected.push((
                seam,
                "Salah satu komponen tidak bisa dibuat menjadi mesh".into(),
            ));
        } else {
            garment.seams.push(line);
        }
    }
    let links: Vec<Link> = garment
        .seams
        .iter()
        .flat_map(|s| s.a.iter().copied().zip(s.b.iter().copied()))
        .collect();

    let mut start: Vec<Vec<Vec3>> = meshes
        .iter()
        .enumerate()
        .map(|(i, mesh)| {
            let Some(mesh) = mesh else { return Vec::new() };
            let coarse = seed.and_then(|s| Some((s.meshes[i].as_ref()?, &s.positions[i])));
            mesh.points
                .iter()
                .map(|&p| match coarse {
                    Some((m, at)) => interpolate(m, at, p),
                    None => placements[i].point(p),
                })
                .collect()
        })
        .collect();
    if seed.is_none() {
        align(assembly, &meshes, &mut start, &links);
    }

    // Las titik berpasangan menjadi satu simpul.
    let mut base = Vec::with_capacity(n);
    let mut total = 0;
    for p in &start {
        base.push(total);
        total += p.len();
    }
    let mut parent: Vec<usize> = (0..total).collect();
    for &(a, b) in &links {
        let x = find(&mut parent, base[a.0] + a.1 as usize);
        let y = find(&mut parent, base[b.0] + b.1 as usize);
        parent[x.max(y)] = x.min(y);
    }
    let node: Vec<usize> = (0..total).map(|i| find(&mut parent, i)).collect();
    let mut position = vec![[0.0_f32; 3]; total];
    let mut members = vec![0.0_f32; total];
    for (i, p) in start.iter().flatten().enumerate() {
        position[node[i]] = add(position[node[i]], *p);
        members[node[i]] += 1.0;
    }
    for (p, &m) in position.iter_mut().zip(&members) {
        if m > 0.0 {
            *p = scale(*p, 1.0 / m);
        }
    }

    let mut stretch: BTreeMap<(usize, usize), f32> = BTreeMap::new();
    let mut bend = Vec::new();
    for (i, mesh) in meshes.iter().enumerate() {
        let Some(mesh) = mesh else { continue };
        let id = |v: u32| node[base[i] + v as usize];
        let mut opposite: HashMap<(u32, u32), u32> = HashMap::new();
        for &tri in &mesh.triangles {
            for k in 0..3 {
                let (a, b, other) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                match opposite.remove(&(a.min(b), a.max(b))) {
                    Some(far) => {
                        let rest =
                            dot_length(sub(start[i][far as usize], start[i][other as usize]));
                        bend.push(Distance {
                            i: id(far) as u32,
                            j: id(other) as u32,
                            rest,
                        });
                    }
                    None => {
                        opposite.insert((a.min(b), a.max(b)), other);
                        let rest = mesh.points[a as usize].distance(mesh.points[b as usize]) as f32;
                        let key = (id(a).min(id(b)), id(a).max(id(b)));
                        if key.0 != key.1 {
                            // Sisi yang dilas memakai rata-rata panjang kedua panel (ease).
                            stretch
                                .entry(key)
                                .and_modify(|r| *r = (*r + rest) / 2.0)
                                .or_insert(rest);
                        }
                    }
                }
            }
        }
    }
    // Segitiga pola berputar positif dengan y ke bawah; dari luar urutannya a, c, b.
    let faces: Vec<[usize; 3]> = meshes
        .iter()
        .enumerate()
        .filter_map(|(i, m)| Some((i, m.as_ref()?)))
        .flat_map(|(i, m)| {
            m.triangles
                .iter()
                .map(|&[a, b, c]| [a, c, b].map(|v| node[base[i] + v as usize]))
                .collect::<Vec<_>>()
        })
        .collect();
    let anchor = position.clone();
    let iterations = if seed.is_some() {
        FINE_ITERATIONS
    } else {
        COARSE_ITERATIONS
    };
    let pull = |position: &mut [Vec3], i: usize, j: usize, rest: f32, stiffness: f32| {
        let d = sub(position[j], position[i]);
        let length = dot_length(d);
        if length > 1e-6 {
            let stiffness = if length < rest {
                stiffness * COMPRESSION
            } else {
                stiffness
            };
            let step = scale(d, stiffness * 0.5 * (length - rest) / length);
            position[i] = add(position[i], step);
            position[j] = sub(position[j], step);
        }
    };
    if !links.is_empty() {
        let neighbours = neighbours(total, &faces);
        for step in 0..iterations {
            for c in &bend {
                pull(&mut position, c.i as usize, c.j as usize, c.rest, BEND);
            }
            for (&(i, j), &rest) in &stretch {
                pull(&mut position, i, j, rest, 1.0);
            }
            for (p, a) in position.iter_mut().zip(&anchor) {
                *p = add(*p, scale(sub(*a, *p), ANCHOR));
            }
            if step % 4 == 3 {
                smooth(&mut position, &neighbours, 1);
            }
        }
        smooth(&mut position, &neighbours, SMOOTHING);
        // Kembalikan jarak antar titik hanya sepanjang permukaan, tanpa memunculkan kerutan.
        for _ in 0..TANGENTIAL {
            let normals = node_normals(&position, &faces);
            let mut moved = position.clone();
            for (&(i, j), &rest) in &stretch {
                pull(&mut moved, i, j, rest, 0.5);
            }
            for ((p, q), n) in position.iter_mut().zip(moved).zip(normals) {
                let step = sub(q, *p);
                *p = add(*p, sub(step, scale(n, dot(step, n))));
            }
        }
    }
    let (mut off, mut rests) = (0.0_f32, 0.0_f32);
    for (&(i, j), &rest) in &stretch {
        off += (dot_length(sub(position[j], position[i])) - rest).abs();
        rests += rest;
    }
    garment.strain = off / rests.max(1.0);

    let normal = node_normals(&position, &faces);
    let joined: HashSet<usize> = links
        .iter()
        .map(|&(a, _)| node[base[a.0] + a.1 as usize])
        .collect();
    let mut positions = Vec::with_capacity(n);
    for (i, mesh) in meshes.iter().enumerate() {
        let Some(mesh) = mesh else {
            garment
                .panels
                .push(Err(failed[i].unwrap_or(MeshError::Incomplete)));
            positions.push(Vec::new());
            continue;
        };
        let ids: Vec<usize> = (0..mesh.points.len()).map(|v| node[base[i] + v]).collect();
        let at: Vec<Vec3> = ids.iter().map(|&v| position[v]).collect();
        let mut uses: HashMap<(u32, u32), u32> = HashMap::new();
        for &[a, b, c] in &mesh.triangles {
            for (x, y) in [(a, b), (b, c), (c, a)] {
                *uses.entry((x.min(y), x.max(y))).or_default() += 1;
            }
        }
        let sewn = uses
            .into_iter()
            .filter(|&((a, b), count)| {
                count == 1 && joined.contains(&ids[a as usize]) && joined.contains(&ids[b as usize])
            })
            .map(|(edge, _)| edge)
            .collect();
        positions.push(at.clone());
        garment.panels.push(Ok(Panel {
            mesh: mesh.clone(),
            positions: at,
            normals: ids.iter().map(|&v| normal[v]).collect(),
            sewn,
            nodes: ids.clone(),
        }));
    }
    Solved {
        garment,
        positions,
        meshes,
    }
}

/// Normal per simpul dari segitiga yang arahnya ke luar.
pub(crate) fn node_normals(position: &[Vec3], faces: &[[usize; 3]]) -> Vec<Vec3> {
    let mut normal = vec![[0.0_f32; 3]; position.len()];
    for &ids in faces {
        let [p, q, r] = ids.map(|v| position[v]);
        let face = cross(sub(q, p), sub(r, p));
        for v in ids {
            normal[v] = add(normal[v], face);
        }
    }
    normal.into_iter().map(normalize).collect()
}

/// Tetangga untuk penghalusan. Titik tepi terbuka hanya mengikuti tetangga sepanjang tepi,
/// agar kelim, lubang leher, dan ujung lengan tidak menyusut.
fn neighbours(count: usize, faces: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut uses: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for &[a, b, c] in faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            if i != j {
                *uses.entry((i.min(j), i.max(j))).or_default() += 1;
            }
        }
    }
    let mut all = vec![Vec::new(); count];
    let mut rim = vec![Vec::new(); count];
    for (&(i, j), &n) in &uses {
        all[i].push(j);
        all[j].push(i);
        if n == 1 {
            rim[i].push(j);
            rim[j].push(i);
        }
    }
    all.into_iter()
        .zip(rim)
        .map(|(all, rim)| if rim.is_empty() { all } else { rim })
        .collect()
}

/// Penghalusan Taubin: membuang kerutan frekuensi tinggi tanpa menyusutkan bentuk.
fn smooth(position: &mut [Vec3], neighbours: &[Vec<usize>], passes: usize) {
    for _ in 0..passes {
        for factor in [0.5_f32, -0.53] {
            let before = position.to_vec();
            for (p, around) in position.iter_mut().zip(neighbours) {
                if around.is_empty() {
                    continue;
                }
                let sum = around.iter().fold([0.0; 3], |s, &j| add(s, before[j]));
                let toward = sub(scale(sum, 1.0 / around.len() as f32), *p);
                *p = add(*p, scale(toward, factor));
            }
        }
    }
}

fn dot_length(v: Vec3) -> f32 {
    dot(v, v).sqrt()
}

/// Rakit seluruh komponen. `spacing` adalah panjang sisi segitiga maksimum (mm).
pub fn build(t: &Template, spacing: f64) -> Garment {
    let assembly = assemble(t);
    let placements = arrange(t, &assembly);
    let spacing = spacing.max(8.0);
    let coarse = solve(t, &assembly, &placements, spacing.max(COARSE), None);
    if spacing >= COARSE {
        coarse.garment
    } else {
        solve(t, &assembly, &placements, spacing, Some(&coarse)).garment
    }
}
