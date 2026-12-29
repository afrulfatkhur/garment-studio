//! Pose tampilan di atas rakitan: lengan diputar pada pivot bahu dan kerah direbahkan sedikit.
//! Deterministik dan murah, sehingga sudut bisa diubah tanpa merakit ulang.
//!
//! - Topologi, titik pola, dan UV tidak disentuh; hanya posisi dan normal yang berubah.
//! - Titik jahit kerung tidak bergerak, jadi badan dan lengan tetap menyatu.
//! - Titik yang dilas berbagi satu simpul, sehingga tidak mungkin terbuka oleh pose.
use crate::{
    camera::{add, dot, normalize, scale, sub, Vec3},
    garment::{node_normals, Garment},
};
use garment_pattern::assembly::Role;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
};

/// Sudut lengan: derajat di bawah garis horizontal (0 = T-pose).
pub const MIN_ANGLE: f32 = 0.0;
pub const MAX_ANGLE: f32 = 80.0;
pub const RELAXED: f32 = 70.0;
pub const PRESETS: [(&str, f32); 4] = [
    ("T-pose", 0.0),
    ("Sedikit turun", 25.0),
    ("Setengah", 45.0),
    ("Rileks", RELAXED),
];

/// Bagian panjang lengan (dari kerung) tempat putaran berangsur penuh.
const BLEND: f32 = 0.6;
/// Jarak minimum lengan dari permukaan badan (mm).
const GAP: f32 = 3.0;
const BIN: f32 = 14.0;
/// Kemiringan kerah ke arah leher.
const COLLAR_LEAN: f32 = 0.75;

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn centroid(position: &[Vec3], nodes: impl IntoIterator<Item = usize>) -> Vec3 {
    let mut sum = [0.0; 3];
    let mut count = 0.0_f32;
    for n in nodes {
        sum = add(sum, position[n]);
        count += 1.0;
    }
    scale(sum, 1.0 / count.max(1.0))
}

/// Jarak sepanjang permukaan dari `from`.
fn distances(position: &[Vec3], edges: &[Vec<usize>], from: &BTreeSet<usize>) -> Vec<f32> {
    let mut best = vec![f32::INFINITY; position.len()];
    // Jarak disimpan dalam 1/100 mm agar bisa diurutkan.
    let mut queue = BinaryHeap::new();
    for &n in from {
        best[n] = 0.0;
        queue.push(Reverse((0_u64, n)));
    }
    while let Some(Reverse((key, i))) = queue.pop() {
        if key > (best[i] * 100.0) as u64 {
            continue;
        }
        for &j in &edges[i] {
            let d = sub(position[j], position[i]);
            let through = best[i] + dot(d, d).sqrt();
            if through < best[j] {
                best[j] = through;
                queue.push(Reverse(((through * 100.0) as u64, j)));
            }
        }
    }
    best
}

/// Penampang badan per ketinggian: setengah lebar dan setengah tebal.
struct Body {
    bins: BTreeMap<i32, (f32, f32)>,
}

impl Body {
    fn new(position: &[Vec3], nodes: &BTreeSet<usize>) -> Self {
        let mut bins: BTreeMap<i32, (f32, f32)> = BTreeMap::new();
        for &n in nodes {
            let p = position[n];
            let bin = bins
                .entry((p[1] / BIN).floor() as i32)
                .or_insert((0.0, 0.0));
            bin.0 = bin.0.max(p[0].abs());
            bin.1 = bin.1.max(p[2].abs());
        }
        Self { bins }
    }

    /// Batas terluar badan (|x|) pada ketinggian dan kedalaman ini.
    fn limit(&self, y: f32, z: f32) -> Option<f32> {
        let key = (y / BIN).floor() as i32;
        let (a, b) = self
            .bins
            .range(key - 1..=key + 1)
            .fold((0.0_f32, 0.0_f32), |m, (_, &(a, b))| {
                (m.0.max(a), m.1.max(b))
            });
        (z.abs() < b).then(|| a * (1.0 - (z / b).powi(2)).sqrt())
    }
}

struct Mesh {
    faces: Vec<[usize; 3]>,
    edges: Vec<Vec<usize>>,
    /// Simpul pada tepi terbuka.
    rim: BTreeSet<usize>,
}

/// Graf simpul dari panel terpilih.
fn mesh(garment: &Garment, count: usize, keep: impl Fn(usize) -> bool) -> Mesh {
    let mut faces = Vec::new();
    let mut uses: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for (i, panel) in garment.panels.iter().enumerate() {
        let Ok(panel) = panel else { continue };
        if !keep(i) {
            continue;
        }
        for &[a, b, c] in &panel.mesh.triangles {
            // Dari luar urutannya a, c, b (lihat `solid`).
            let ids = [a, c, b].map(|v| panel.nodes[v as usize]);
            faces.push(ids);
            for k in 0..3 {
                let (i, j) = (ids[k], ids[(k + 1) % 3]);
                if i != j {
                    *uses.entry((i.min(j), i.max(j))).or_default() += 1;
                }
            }
        }
    }
    let mut edges = vec![Vec::new(); count];
    let mut rim = BTreeSet::new();
    for (&(i, j), &n) in &uses {
        edges[i].push(j);
        edges[j].push(i);
        if n == 1 {
            rim.extend([i, j]);
        }
    }
    Mesh { faces, edges, rim }
}

fn members(garment: &Garment, keep: impl Fn(usize) -> bool) -> BTreeSet<usize> {
    garment
        .panels
        .iter()
        .enumerate()
        .filter(|(i, _)| keep(*i))
        .filter_map(|(_, p)| p.as_ref().ok())
        .flat_map(|p| p.nodes.iter().copied())
        .collect()
}

/// Turunkan satu lengan (beserta mansetnya) ke sudut `angle`.
fn lower_arm(
    garment: &Garment,
    roles: &[Role],
    arm: [Role; 2],
    position: &mut [Vec3],
    body: &Body,
    angle: f32,
) {
    let in_arm = |i: usize| roles.get(i).is_some_and(|r| arm.contains(r));
    let own = members(garment, in_arm);
    let others = members(garment, |i| !in_arm(i));
    let armhole: BTreeSet<usize> = own.intersection(&others).copied().collect();
    if armhole.len() < 3 {
        return;
    }
    let graph = mesh(garment, position.len(), in_arm);
    let mut tip: BTreeSet<usize> = graph.rim.difference(&armhole).copied().collect();
    if tip.is_empty() {
        return;
    }
    let from_body = distances(position, &graph.edges, &armhole);
    let from_tip = distances(position, &graph.edges, &tip);
    tip.retain(|&n| from_body[n].is_finite());
    let centre = centroid(position, armhole.iter().copied());
    let end = centroid(position, tip.iter().copied());
    let side = if centre[0] >= 0.0 { 1.0 } else { -1.0 };
    let top = armhole
        .iter()
        .map(|&n| position[n][1])
        .fold(f32::MIN, f32::max);
    let pivot = [centre[0], centre[1] + (top - centre[1]) * 0.6, centre[2]];
    let current = (centre[1] - end[1]).atan2(side * (end[0] - centre[0]));
    // Putaran berpusat di pivot sedangkan sudut diukur dari pusat kerung: cari putaran
    // yang menempatkan ujung lengan pada sudut yang diminta.
    let mut turn = angle.to_radians() - current;
    let (eu, ev) = (side * (end[0] - pivot[0]), end[1] - pivot[1]);
    let (cu, cv) = (side * (centre[0] - pivot[0]), centre[1] - pivot[1]);
    for _ in 0..8 {
        let phi = (-ev).atan2(eu) + turn;
        let radius = eu.hypot(ev);
        let now = (cv + radius * phi.sin()).atan2(radius * phi.cos() - cu);
        turn += angle.to_radians() - now;
    }
    let along: Vec<f32> = (0..position.len())
        .map(|n| {
            let total = from_body[n] + from_tip[n];
            if total.is_finite() && total > 0.0 {
                from_body[n] / total
            } else {
                0.0
            }
        })
        .collect();

    let rest = position.to_vec();
    for &n in own.difference(&armhole) {
        let weight = smoothstep(along[n] / BLEND);
        let p = position[n];
        let (u, v) = (side * (p[0] - pivot[0]), p[1] - pivot[1]);
        let radius = u.hypot(v);
        let phi = (-v).atan2(u) + weight * turn;
        position[n] = [
            pivot[0] + side * radius * phi.cos(),
            pivot[1] - radius * phi.sin(),
            p[2],
        ];
    }
    let push = |position: &mut [Vec3]| {
        for &n in own.difference(&armhole) {
            let p = position[n];
            let Some(limit) = body.limit(p[1], p[2]) else {
                continue;
            };
            let out = limit + GAP;
            if side * p[0] < out {
                let k = smoothstep(along[n] / 0.3);
                position[n][0] += (side * out - p[0]) * k;
            }
        }
    };
    push(position);
    // Ratakan lipatan tajam di daerah peralihan. Yang diratakan pergeserannya, bukan posisinya,
    // sehingga jarak antar titik yang berdekatan tidak ikut berubah.
    for _ in 0..8 {
        let moved: Vec<Vec3> = position
            .iter()
            .zip(&rest)
            .map(|(&p, &r)| sub(p, r))
            .collect();
        for &n in own.difference(&armhole) {
            if along[n] >= BLEND || graph.edges[n].is_empty() {
                continue;
            }
            let mean = centroid(&moved, graph.edges[n].iter().copied());
            position[n] = add(rest[n], add(moved[n], scale(sub(mean, moved[n]), 0.5)));
        }
        push(position);
    }
}

/// Kerah dicondongkan ke arah leher agar terbaca sebagai rib, bukan tabung tegak.
fn lean_collar(garment: &Garment, roles: &[Role], position: &mut [Vec3]) {
    let is_collar = |i: usize| roles.get(i) == Some(&Role::Collar);
    let own = members(garment, is_collar);
    let others = members(garment, |i| !is_collar(i));
    let seam: BTreeSet<usize> = own.intersection(&others).copied().collect();
    if seam.len() < 3 {
        return;
    }
    let graph = mesh(garment, position.len(), is_collar);
    let from_seam = distances(position, &graph.edges, &seam);
    let centre = centroid(position, seam.iter().copied());
    for &n in own.difference(&seam) {
        let d = from_seam[n];
        if !d.is_finite() {
            continue;
        }
        let p = position[n];
        let inward = [centre[0] - p[0], 0.0, centre[2] - p[2]];
        let reach = dot(inward, inward).sqrt();
        let step = (d * COLLAR_LEAN.sin()).min(reach * 0.5);
        let inward = normalize(inward);
        position[n] = add(
            p,
            [
                inward[0] * step,
                -d * (1.0 - COLLAR_LEAN.cos()),
                inward[2] * step,
            ],
        );
    }
}

/// Lipatan halus hanya pada arah cahaya (normal); posisi dan desain tidak bergeser.
fn folds(position: &[Vec3], normal: &mut [Vec3], torso: &BTreeSet<usize>) {
    let (lo, hi) = torso.iter().fold((f32::MAX, f32::MIN), |m, &n| {
        (m.0.min(position[n][1]), m.1.max(position[n][1]))
    });
    let height = (hi - lo).max(1.0);
    let half = torso
        .iter()
        .map(|&n| position[n][0].abs())
        .fold(1.0_f32, f32::max);
    for &n in torso {
        let p = position[n];
        let up = (p[1] - lo) / height;
        let side = p[0].abs() / half;
        // Tarikan miring dari ketiak dan kerutan mendatar di pinggang.
        let armpit = (-((up - 0.62) / 0.12).powi(2)).exp() * smoothstep((side - 0.45) / 0.4);
        let waist = (-((up - 0.24) / 0.14).powi(2)).exp() * smoothstep((side - 0.2) / 0.6);
        let slope = armpit * 0.16 * ((p[1] + side * 90.0) / 17.0).sin()
            + waist * 0.10 * ((p[1] + p[0] * 0.25) / 21.0).sin();
        let flat = sub([0.0, 1.0, 0.0], scale(normal[n], normal[n][1]));
        normal[n] = normalize(add(normal[n], scale(normalize(flat), slope)));
    }
}

/// Salinan garmen dalam pose tampilan. `roles` sejajar dengan komponen pola.
pub fn apply(garment: &Garment, roles: &[Role], arm_angle_deg: f32) -> Garment {
    let mut out = garment.clone();
    let count = garment
        .panels
        .iter()
        .filter_map(|p| p.as_ref().ok())
        .flat_map(|p| p.nodes.iter())
        .max()
        .map_or(0, |&n| n + 1);
    let mut position = vec![[0.0; 3]; count];
    for panel in garment.panels.iter().filter_map(|p| p.as_ref().ok()) {
        for (&n, &p) in panel.nodes.iter().zip(&panel.positions) {
            position[n] = p;
        }
    }
    let torso = members(garment, |i| {
        matches!(roles.get(i), Some(Role::Front | Role::Back))
    });
    let body = Body::new(&position, &torso);
    let angle = if arm_angle_deg.is_finite() {
        arm_angle_deg.clamp(MIN_ANGLE, MAX_ANGLE)
    } else {
        RELAXED
    };
    for arm in [
        [Role::LeftSleeve, Role::LeftCuff],
        [Role::RightSleeve, Role::RightCuff],
    ] {
        lower_arm(garment, roles, arm, &mut position, &body, angle);
    }
    lean_collar(garment, roles, &mut position);

    let all = mesh(garment, count, |_| true);
    let mut normal = node_normals(&position, &all.faces);
    // Normal dihaluskan untuk bayangan saja agar permukaan tidak terlihat bersegi.
    for _ in 0..3 {
        let before = normal.clone();
        for (n, around) in all.edges.iter().enumerate() {
            let sum = around.iter().fold(before[n], |s, &j| add(s, before[j]));
            if dot(sum, sum) > 1e-6 {
                normal[n] = normalize(sum);
            }
        }
    }
    folds(&position, &mut normal, &torso);
    for panel in out.panels.iter_mut().filter_map(|p| p.as_mut().ok()) {
        for (v, &n) in panel.nodes.iter().enumerate() {
            panel.positions[v] = position[n];
            panel.normals[v] = normal[n];
        }
    }
    out
}

/// Sudut lengan sebenarnya (derajat di bawah horizontal), dari pusat kerung ke ujung lengan.
pub fn arm_angle(garment: &Garment, roles: &[Role], sleeve: Role) -> Option<f32> {
    let own = members(garment, |i| roles.get(i) == Some(&sleeve));
    let others = members(garment, |i| roles.get(i) != Some(&sleeve));
    let armhole: BTreeSet<usize> = own.intersection(&others).copied().collect();
    let count = garment
        .panels
        .iter()
        .filter_map(|p| p.as_ref().ok())
        .flat_map(|p| p.nodes.iter())
        .max()?
        + 1;
    let mut position = vec![[0.0; 3]; count];
    for panel in garment.panels.iter().filter_map(|p| p.as_ref().ok()) {
        for (&n, &p) in panel.nodes.iter().zip(&panel.positions) {
            position[n] = p;
        }
    }
    let graph = mesh(garment, count, |i| roles.get(i) == Some(&sleeve));
    let tip: Vec<usize> = graph.rim.difference(&armhole).copied().collect();
    if armhole.is_empty() || tip.is_empty() {
        return None;
    }
    let centre = centroid(&position, armhole.iter().copied());
    let end = centroid(&position, tip);
    let d = sub(end, centre);
    Some((-d[1]).atan2(d[0].abs()).to_degrees())
}
