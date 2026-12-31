//! Pintu masuk impor model: format dikenali dari isi file, bukan dari namanya.

use crate::{
    fbx::{self, Facts},
    glb,
    model::Model,
    rig,
};

/// Ekstensi yang diterima dialog pilih file.
pub const EXTENSIONS: [&str; 2] = ["fbx", "glb"];

pub fn parse_with_facts(data: &[u8]) -> Result<(Model, Facts), String> {
    if data.starts_with(glb::MAGIC) {
        glb::parse_with_facts(data)
    } else if data.first() == Some(&b'{') {
        Err("File .gltf terpisah belum didukung. Ekspor sebagai .glb (satu file).".into())
    } else {
        fbx::parse_with_facts(data)
    }
}

pub fn parse(data: &[u8]) -> Result<Model, String> {
    Ok(parse_with_facts(data)?.0)
}

/// Jumlah tulang; `None` bila model tidak punya skinning.
pub fn bone_count(data: &[u8]) -> Result<Option<usize>, String> {
    if data.starts_with(glb::MAGIC) {
        glb::bone_count(data)
    } else {
        Ok(rig::read(data)?.map(|r| r.bones.len()))
    }
}
