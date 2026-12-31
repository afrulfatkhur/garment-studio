//! Mesh panel, cache, pekerja latar belakang, penataan 3D, dan data kain.
//! Tidak bergantung pada UI maupun GPU. Pola sumber hanya dibaca, tidak pernah diubah.
pub mod arrange;
pub mod cache;
pub mod camera;
pub mod cloth;
pub mod fbx;
pub mod garment;
pub mod glb;
pub mod guide;
pub mod import;
pub mod inner;
pub mod inspect;
pub mod model;
pub mod occlusion;
pub mod panels;
pub mod pose;
pub mod region;
pub mod rig;
pub mod service;
pub mod solid;
pub mod stitch;
pub mod tess;
mod transform;
pub mod variant;
