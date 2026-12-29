//! Perakitan di thread terpisah. Hanya permintaan terbaru yang dihitung dan dipakai.
use crate::garment::{self, Garment};
use garment_pattern::Template;
use std::{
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
            Self::High => 14.0,
            Self::Medium => 28.0,
            Self::Low => 55.0,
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

/// Hanya bagian template yang menentukan bentuk; artwork dan warna tidak disalin.
fn shape(t: &Template) -> Template {
    Template {
        id: t.id.clone(),
        name: String::new(),
        category: String::new(),
        size: t.size.clone(),
        version: t.version,
        pieces: t.pieces.clone(),
        pdf_imports: Vec::new(),
        seams: t.seams.clone(),
        artwork_assets: Vec::new(),
        artworks: Vec::new(),
        panel_styles: Vec::new(),
    }
}

struct Job {
    number: u64,
    shape: Template,
    lod: Lod,
}

pub struct GarmentService {
    jobs: Sender<Job>,
    results: Receiver<(u64, Template, Garment)>,
    wanted: Option<(Template, Lod)>,
    number: u64,
    done: u64,
    current: Option<(Template, Arc<Garment>)>,
    /// Bertambah setiap rakitan baru tiba, dipakai renderer sebagai dirty flag.
    pub revision: u64,
}

impl GarmentService {
    /// `wake` dipanggil dari thread pekerja setiap satu rakitan selesai.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (out, results) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(mut job) = job_rx.recv() {
                // Permintaan yang sudah usang dilewati sebelum dihitung.
                while let Ok(newer) = job_rx.try_recv() {
                    job = newer;
                }
                let garment = garment::build(&job.shape, job.lod.spacing());
                if out.send((job.number, job.shape, garment)).is_err() {
                    return;
                }
                wake();
            }
        });
        Self {
            jobs,
            results,
            wanted: None,
            number: 0,
            done: 0,
            current: None,
            revision: 0,
        }
    }

    /// Minta rakitan baru bila outline, jahitan, peran, atau detail berubah.
    pub fn request(&mut self, t: &Template, lod: Lod) {
        let same = self.wanted.as_ref().is_some_and(|(w, l)| {
            *l == lod && w.id == t.id && w.pieces == t.pieces && w.seams == t.seams
        });
        if same {
            return;
        }
        self.number += 1;
        self.wanted = Some((shape(t), lod));
        let _ = self.jobs.send(Job {
            number: self.number,
            shape: shape(t),
            lod,
        });
    }

    pub fn poll(&mut self) {
        while let Ok((number, shape, garment)) = self.results.try_recv() {
            // Hasil lama untuk garmen yang sama masih lebih baik daripada layar kosong.
            if self.wanted.as_ref().is_some_and(|(w, _)| w.id == shape.id) {
                self.done = number;
                self.current = Some((shape, Arc::new(garment)));
                self.revision += 1;
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.done != self.number
    }

    /// Rakitan terbaru beserta bentuk pola yang dipakai membuatnya.
    pub fn get(&self, id: &str) -> Option<(&Template, &Arc<Garment>)> {
        self.current
            .as_ref()
            .filter(|(t, _)| t.id == id)
            .map(|(t, g)| (t, g))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use garment_pattern::basic_tee_m;
    use std::time::{Duration, Instant};

    fn settle(service: &mut GarmentService) {
        let start = Instant::now();
        while service.busy() {
            service.poll();
            assert!(start.elapsed() < Duration::from_secs(120), "pekerja macet");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn only_shape_changes_rebuild_and_the_latest_result_wins() {
        let mut t = basic_tee_m();
        let mut s = GarmentService::new(|| {});
        s.request(&t, Lod::Low);
        settle(&mut s);
        assert_eq!(s.revision, 1);
        t.name = "Nama lain".into();
        s.request(&t, Lod::Low);
        assert!(!s.busy(), "warna atau nama tidak membangun ulang");
        t.pieces.pop();
        s.request(&t, Lod::Low);
        settle(&mut s);
        assert_eq!(s.get(&t.id).unwrap().1.panels.len(), 4);
        assert!(s.get("lain").is_none());
    }

    #[test]
    fn lod_follows_zoom() {
        assert_eq!(Lod::for_zoom(2.0), Lod::High);
        assert_eq!(Lod::for_zoom(0.7), Lod::Medium);
        assert_eq!(Lod::for_zoom(0.1), Lod::Low);
        assert!(Lod::High.spacing() < Lod::Low.spacing());
    }
}
