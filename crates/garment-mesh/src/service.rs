//! Cache mesh per panel. Hanya panel yang geometrinya berubah yang dihitung ulang, di thread
//! terpisah; hasil yang sudah usang dibuang.
use crate::tess::{self, MeshError, PanelMesh};
use garment_pattern::{Piece, Point};
use std::{
    collections::{hash_map::DefaultHasher, HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lod {
    High,
    Medium,
    Low,
}

impl Lod {
    /// Panjang sisi segitiga maksimum (mm).
    pub const fn spacing(self) -> f64 {
        match self {
            Self::High => 12.0,
            Self::Medium => 28.0,
            Self::Low => 70.0,
        }
    }

    /// Tingkat detail dari ukuran tampil, dalam piksel per milimeter.
    pub fn for_zoom(pixels_per_mm: f32) -> Self {
        if pixels_per_mm > 1.3 {
            Self::High
        } else if pixels_per_mm > 0.4 {
            Self::Medium
        } else {
            Self::Low
        }
    }
}

/// Versi geometri outline; perubahan nama, warna, atau posisi panel lain tidak mengubahnya.
pub fn geometry_hash(piece: &Piece) -> u64 {
    let mut h = DefaultHasher::new();
    let mut point = |p: Point| {
        p.x.to_bits().hash(&mut h);
        p.y.to_bits().hash(&mut h);
    };
    for v in &piece.outline {
        point(v.point);
        match v.curve {
            Some([a, b]) => {
                point(a);
                point(b);
            }
            // Penanda sisi lurus.
            None => point(Point {
                x: f64::MAX,
                y: f64::MAX,
            }),
        }
    }
    h.finish()
}

type Key = (String, Lod);

pub struct Job {
    key: Key,
    hash: u64,
    polygon: Vec<Point>,
}

pub struct Built {
    key: Key,
    hash: u64,
    mesh: Result<PanelMesh, MeshError>,
}

fn build(job: Job) -> Built {
    Built {
        mesh: tess::triangulate(&job.polygon, job.key.1.spacing()),
        key: job.key,
        hash: job.hash,
    }
}

fn worker(jobs: Receiver<Job>, out: Sender<Built>, wake: impl Fn()) {
    while let Ok(first) = jobs.recv() {
        let mut queue = vec![first];
        loop {
            // Pekerjaan lama untuk panel yang sama dibatalkan sebelum dihitung.
            while let Ok(job) = jobs.try_recv() {
                queue.retain(|q| q.key != job.key);
                queue.push(job);
            }
            if queue.is_empty() {
                break;
            }
            if out.send(build(queue.remove(0))).is_err() {
                return;
            }
            wake();
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub requested: usize,
    pub accepted: usize,
    pub rejected: usize,
}

pub struct MeshService {
    cache: HashMap<Key, (u64, Result<Arc<PanelMesh>, MeshError>)>,
    wanted: HashMap<Key, u64>,
    jobs: Sender<Job>,
    results: Receiver<Built>,
    pub stats: Stats,
    /// Bertambah setiap isi cache berubah, dipakai renderer sebagai dirty flag.
    pub revision: u64,
}

impl MeshService {
    /// `wake` dipanggil dari thread pekerja setiap satu mesh selesai.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, job_rx) = mpsc::channel();
        let (out, results) = mpsc::channel();
        thread::spawn(move || worker(job_rx, out, wake));
        Self {
            cache: HashMap::new(),
            wanted: HashMap::new(),
            jobs,
            results,
            stats: Stats::default(),
            revision: 0,
        }
    }

    /// Minta mesh untuk panel yang berubah saja.
    pub fn request(&mut self, pieces: &[Piece], lod: Lod) {
        let ids: HashSet<&str> = pieces.iter().map(|p| p.id.as_str()).collect();
        self.cache.retain(|k, _| ids.contains(k.0.as_str()));
        self.wanted.retain(|k, _| ids.contains(k.0.as_str()));
        for piece in pieces {
            let key = (piece.id.clone(), lod);
            let hash = geometry_hash(piece);
            if self.cache.get(&key).is_some_and(|c| c.0 == hash) {
                // Kembali ke geometri lama (misalnya undo): hasil yang sedang dihitung usang.
                self.wanted.remove(&key);
                continue;
            }
            if self.wanted.get(&key) == Some(&hash) {
                continue;
            }
            self.wanted.insert(key.clone(), hash);
            self.stats.requested += 1;
            let _ = self.jobs.send(Job {
                key,
                hash,
                polygon: piece.polygon(),
            });
        }
    }

    fn accept(&mut self, built: Built) {
        if self.wanted.get(&built.key) != Some(&built.hash) {
            self.stats.rejected += 1;
            return;
        }
        self.wanted.remove(&built.key);
        if built.mesh.is_err() {
            // Mesh lama dari geometri sebelumnya tidak boleh tampil sebagai pengganti.
            self.cache.retain(|k, _| k.0 != built.key.0);
        }
        self.cache
            .insert(built.key, (built.hash, built.mesh.map(Arc::new)));
        self.stats.accepted += 1;
        self.revision += 1;
    }

    pub fn poll(&mut self) {
        while let Ok(built) = self.results.try_recv() {
            self.accept(built);
        }
    }

    pub fn busy(&self) -> usize {
        self.wanted.len()
    }

    /// Mesh terbaru pada LOD diminta, atau tingkat lain selama yang diminta belum selesai.
    pub fn get(&self, id: &str, lod: Lod) -> Option<&Arc<PanelMesh>> {
        [lod, Lod::Medium, Lod::Low, Lod::High]
            .into_iter()
            .find_map(|l| self.cache.get(&(id.to_owned(), l)))
            .and_then(|c| c.1.as_ref().ok())
    }

    /// Alasan panel tidak bisa dibuat menjadi mesh pada LOD ini.
    pub fn error(&self, id: &str, lod: Lod) -> Option<MeshError> {
        self.cache.get(&(id.to_owned(), lod))?.1.clone().err()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::basic_tee_m;
    use std::time::{Duration, Instant};

    fn settle(service: &mut MeshService) {
        let start = Instant::now();
        while service.busy() > 0 {
            service.poll();
            assert!(start.elapsed() < Duration::from_secs(20), "pekerja macet");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn only_dirty_panels_are_rebuilt_in_the_background() {
        let mut t = basic_tee_m();
        let mut s = MeshService::new(|| {});
        s.request(&t.pieces, Lod::Low);
        settle(&mut s);
        assert_eq!(s.stats.accepted, 5);
        s.request(&t.pieces, Lod::Low);
        assert_eq!(s.stats.requested, 5, "tidak ada yang berubah");
        t.pieces[2].outline[0].point.x -= 5.0;
        t.pieces[0].name = "Depan".into();
        s.request(&t.pieces, Lod::Low);
        assert_eq!(s.stats.requested, 6);
        settle(&mut s);
        t.pieces.pop();
        s.request(&t.pieces, Lod::Low);
        assert!(s.get("collar", Lod::Low).is_none());
    }

    #[test]
    fn stale_results_are_rejected() {
        let t = basic_tee_m();
        let mut piece = t.pieces[0].clone();
        let mut s = MeshService::new(|| {});
        let old = build(Job {
            key: (piece.id.clone(), Lod::Low),
            hash: geometry_hash(&piece),
            polygon: piece.polygon(),
        });
        piece.outline[0].point.x += 10.0;
        s.request(std::slice::from_ref(&piece), Lod::Low);
        s.accept(old);
        assert_eq!(s.stats.rejected, 1);
        settle(&mut s);
        let mesh = s.get(&piece.id, Lod::Low).unwrap();
        assert_eq!(mesh.points[0], piece.outline[0].point);
    }

    #[test]
    fn lod_follows_zoom_and_never_touches_the_source() {
        assert_eq!(Lod::for_zoom(2.0), Lod::High);
        assert_eq!(Lod::for_zoom(0.7), Lod::Medium);
        assert_eq!(Lod::for_zoom(0.1), Lod::Low);
        assert!(Lod::High.spacing() < Lod::Low.spacing());
    }

    #[test]
    fn a_broken_outline_reports_an_error_instead_of_showing_the_old_mesh() {
        let mut piece = basic_tee_m().pieces[4].clone();
        let mut s = MeshService::new(|| {});
        s.request(std::slice::from_ref(&piece), Lod::Low);
        settle(&mut s);
        assert!(s.get(&piece.id, Lod::Low).is_some());
        // Tukar dua sudut: kerah menjadi bentuk dasi kupu-kupu.
        let corner = piece.outline[0].point;
        piece.outline[0].point = piece.outline[1].point;
        piece.outline[1].point = corner;
        s.request(std::slice::from_ref(&piece), Lod::Low);
        settle(&mut s);
        assert!(s.get(&piece.id, Lod::Low).is_none());
        assert_eq!(
            s.error(&piece.id, Lod::Low),
            Some(MeshError::SelfIntersects)
        );
    }
}
