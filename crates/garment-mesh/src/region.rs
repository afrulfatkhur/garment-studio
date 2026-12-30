//! Bagian pakaian tiap titik (depan, belakang, lengan), untuk membatasi peta kain.
//!
//! Ditentukan dari letak pulau mesh, bukan dari nama panel: model harus menghadap +Z dengan
//! lengan di kiri-kanan. Model dipusatkan oleh `fbx::parse`.

use crate::fbx::Model;

pub const FRONT: u8 = 0;
pub const BACK: u8 = 1;
pub const SLEEVE: u8 = 2;

fn root(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        parent[i as usize] = parent[parent[i as usize] as usize];
        i = parent[i as usize];
    }
    i
}

/// Satu nilai per titik model.
pub fn regions(model: &Model) -> Vec<u8> {
    let count = model.positions.len();
    let mut parent: Vec<u32> = (0..count as u32).collect();
    for tri in model.indices.as_chunks::<3>().0 {
        for &other in &tri[1..] {
            let (a, b) = (root(&mut parent, tri[0]), root(&mut parent, other));
            parent[a as usize] = b;
        }
    }
    let empty = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut islands = vec![empty; count];
    let (mut low, mut high) = empty;
    for (i, p) in model.positions.iter().enumerate() {
        let island = &mut islands[root(&mut parent, i as u32) as usize];
        for k in 0..3 {
            island.0[k] = island.0[k].min(p[k]);
            island.1[k] = island.1[k].max(p[k]);
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let half = ((high[0] - low[0]) * 0.5).max(f32::EPSILON);
    let height = (high[1] - low[1]).max(f32::EPSILON);
    let middle = [(low[0] + high[0]) * 0.5, (low[2] + high[2]) * 0.5];
    (0..count as u32)
        .map(|i| {
            let (lo, hi) = islands[root(&mut parent, i) as usize];
            let (x0, x1) = (lo[0] - middle[0], hi[0] - middle[0]);
            // Jarak titik pulau yang paling dekat ke garis tengah; 0 bila melintasinya.
            let inner = if x0 > 0.0 { x0 } else { (-x1).max(0.0) };
            // Jahitan samping sama jauhnya, tetapi menjangkau sampai keliman bawah.
            let raised = lo[1] > (low[1] + high[1]) * 0.5 - height * 0.05;
            if inner > half * 0.45 && (raised || inner > half * 0.70) {
                SLEEVE
            } else if (lo[2] + hi[2]) * 0.5 >= middle[1] {
                FRONT
            } else {
                BACK
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Segitiga kecil terpisah di sekitar `(x, y, z)`.
    fn island(model: &mut Model, [x, y, z]: [f32; 3]) {
        let first = model.positions.len() as u32;
        model
            .positions
            .extend([[x - 5.0, y, z], [x + 5.0, y, z], [x, y + 10.0, z]]);
        model.indices.extend([first, first + 1, first + 2]);
    }

    #[test]
    fn panels_are_told_apart_by_where_they_are() {
        let mut model = Model::default();
        for at in [
            [0.0, 0.0, 80.0],
            [0.0, 0.0, -80.0],
            [250.0, 100.0, -30.0],
            [-250.0, 100.0, 30.0],
            // Jahitan samping: jauh dari tengah, tetapi rendah.
            [165.0, -340.0, -10.0],
            [0.0, 340.0, 0.0],
        ] {
            island(&mut model, at);
        }
        let found: Vec<u8> = regions(&model).chunks(3).map(|t| t[0]).collect();
        assert_eq!(found, [FRONT, BACK, SLEEVE, SLEEVE, BACK, FRONT]);
    }
}
