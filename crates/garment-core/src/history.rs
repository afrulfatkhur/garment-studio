//! Urungkan/ulangi untuk project 3D. Yang dicatat hanya isi desain (warna, kain, desain,
//! stiker, pemetaan); kamera, pose, dan versi template tidak ikut.
use crate::studio::{Artwork, Mapping, Material, Sticker, StudioData};

const LIMIT: usize = 100;

#[derive(Clone, PartialEq)]
struct Snapshot {
    color: [u8; 3],
    material: Material,
    mapping: Mapping,
    artwork: Option<Artwork>,
    stickers: Vec<Sticker>,
}

impl Snapshot {
    fn of(data: &StudioData) -> Self {
        Self {
            color: data.color,
            material: data.material.clone(),
            mapping: data.mapping,
            artwork: data.artwork.clone(),
            stickers: data.stickers.clone(),
        }
    }

    fn apply(self, data: &mut StudioData) {
        data.color = self.color;
        data.material = self.material;
        data.mapping = self.mapping;
        data.artwork = self.artwork;
        data.stickers = self.stickers;
        data.update_schema();
    }
}

#[derive(Default)]
pub struct History {
    last: Option<Snapshot>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    /// Catat keadaan sekarang. Panggil setelah satu tindakan selesai (bukan di tengah seretan).
    pub fn observe(&mut self, data: &StudioData) {
        let now = Snapshot::of(data);
        match self.last.replace(now) {
            Some(before) if Some(&before) != self.last.as_ref() => {
                self.undo.push(before);
                self.undo.drain(..self.undo.len().saturating_sub(LIMIT));
                self.redo.clear();
            }
            _ => {}
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// `back`: urungkan; selain itu ulangi. `false` bila tidak ada yang bisa dilakukan.
    pub fn step(&mut self, data: &mut StudioData, back: bool) -> bool {
        self.observe(data);
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(target) = from.pop() else {
            return false;
        };
        to.push(Snapshot::of(data));
        self.last = Some(target.clone());
        target.apply(data);
        true
    }
}
