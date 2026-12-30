//! Data project Studio 3D: rujukan template berversi, gambar desain asli, dan tampilan.
//! FBX tidak pernah disalin ke project.

use crate::templates::Category;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Skema 2 dipakai hanya bila project memilih pose, agar aplikasi lama menolak membukanya
/// daripada diam-diam membuang pilihan pose saat menyimpan.
/// Skema 3 dipakai bila ada stiker, dengan alasan yang sama.
pub const STUDIO_SCHEMA: u32 = 3;
const POSE_SCHEMA: u32 = 2;
pub const MAX_STICKERS: usize = 8;
pub const MAX_STICKER_BYTES: usize = 20 << 20;
/// Lebar stiker sebagai bagian dari sisi layout UV.
pub const STICKER_WIDTH: std::ops::RangeInclusive<f32> = 0.005..=1.0;
pub const MAX_ARTWORK: usize = 200 << 20;
pub(crate) const MAX_PREVIEW: usize = 2 << 20;
/// Sisi gambar terbesar yang diterima.
pub const MAX_ARTWORK_SIDE: u32 = 20_000;
pub const ARTWORK_FORMATS: [&str; 5] = ["png", "jpg", "jpeg", "pdf", "svg"];

/// Cara gambar desain dipetakan ke model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mapping {
    /// Satu gambar mengikuti layout UV model: utuh, tidak diregangkan, di tengah bila tidak persegi.
    #[default]
    UvLayoutContain,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Material {
    /// Kekuatan peta normal milik model (jahitan dan lipatan); 0 mematikan, 1 sesuai aslinya.
    pub normal_strength: f32,
    /// 0 mengilap, 1 kusam.
    pub roughness: f32,
    /// Kain untuk semua panel; `None` tanpa motif kain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fabric: Option<FabricLayer>,
    /// Panel yang tidak mengikuti `fabric`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<PanelFabric>,
    /// Warna benang untuk kelompok jahitan tertentu. Kelompok yang tidak disebut mengikuti kain.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stitches: Vec<StitchColor>,
    /// Warna sisi dalam pakaian; `None` putih.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner: Option<[u8; 3]>,
}

const BOTH_SLEEVES: &str = "Lengan";
const SLEEVES: [&str; 2] = ["Lengan kiri", "Lengan kanan"];

/// Bahan stiker; menentukan tekstur dan kilapnya.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StickerKind {
    #[default]
    Dtf,
    Polyflex,
    Rubber3d,
    Hologram,
    Reflective,
}

impl StickerKind {
    pub const ALL: [Self; 5] = [
        Self::Dtf,
        Self::Polyflex,
        Self::Rubber3d,
        Self::Hologram,
        Self::Reflective,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dtf => "DTF",
            Self::Polyflex => "Polyflex",
            Self::Rubber3d => "3D rubber",
            Self::Hologram => "Hologram",
            Self::Reflective => "Reflektif",
        }
    }
}

/// Satu sablon di atas layout UV.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sticker {
    pub kind: StickerKind,
    /// Gambar asli, disimpan byte demi byte.
    pub image: Artwork,
    /// Titik tengah pada layout UV (0..1, v ke bawah).
    pub center: [f32; 2],
    pub width: f32,
    /// Derajat, searah jarum jam.
    #[serde(default)]
    pub angle: f32,
    /// Ditempel di sisi dalam pakaian, mis. label ukuran di tengkuk.
    #[serde(default)]
    pub inside: bool,
    /// Dicerminkan mendatar.
    #[serde(default)]
    pub flip: bool,
}

impl Sticker {
    /// Tinggi sebagai bagian dari sisi layout UV, mengikuti rasio gambar.
    pub fn height(&self) -> f32 {
        self.width * self.image.height as f32 / self.image.width.max(1) as f32
    }

    fn validate(&self) -> Result<()> {
        self.image.validate()?;
        if self.image.bytes.len() > MAX_STICKER_BYTES {
            bail!("Gambar stiker terlalu besar (maksimum 20 MB)");
        }
        let place = self.center.iter().all(|v| (0.0..=1.0).contains(v))
            && STICKER_WIDTH.contains(&self.width)
            && self.angle.is_finite();
        if !place {
            bail!("Posisi stiker di project tidak valid");
        }
        Ok(())
    }
}

/// Satu kain dari library beserta pengaturannya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FabricLayer {
    /// Id kain di library.
    pub fabric: String,
    /// Ukuran motif; 1 berarti satu gambar menutup seluruh layout UV.
    pub scale: f32,
    /// Ketebalan tonjolan.
    pub strength: f32,
    /// Seberapa kuat peta roughness kain dipakai.
    pub gloss: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelFabric {
    pub panel: String,
    /// `None`: panel ini sengaja tanpa kain.
    pub layer: Option<FabricLayer>,
}

impl FabricLayer {
    pub fn is_valid(&self) -> bool {
        self.fabric.len() <= 64
            && MAP_SCALE.contains(&self.scale)
            && (0.0..=MAX_NORMAL_STRENGTH).contains(&self.strength)
            && (0.0..=1.0).contains(&self.gloss)
    }
}

/// Warna benang satu material atau mesh jahitan, dikenali dari namanya.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StitchColor {
    pub name: String,
    pub color: [u8; 3],
}

const MAX_STITCHES: usize = 16;
const MAX_PANELS: usize = 32;

pub const MAP_SCALE: std::ops::RangeInclusive<f32> = 0.01..=4.0;
pub const MAX_NORMAL_STRENGTH: f32 = 3.0;

impl Material {
    pub fn is_valid(&self) -> bool {
        (0.0..=MAX_NORMAL_STRENGTH).contains(&self.normal_strength)
            && (0.0..=1.0).contains(&self.roughness)
            && self.panels.len() <= MAX_PANELS
            && self
                .panels
                .iter()
                .filter_map(|p| p.layer.as_ref())
                .chain(&self.fabric)
                .all(FabricLayer::is_valid)
            && self.panels.iter().all(|p| p.panel.len() <= 256)
            && self.stitches.len() <= MAX_STITCHES
            && self.stitches.iter().all(|s| s.name.len() <= 256)
    }

    /// Kain yang berlaku pada sebuah panel.
    pub fn layer_for(&self, panel: &str) -> Option<&FabricLayer> {
        match self.panel(panel) {
            Some(own) => own.layer.as_ref(),
            None => self.fabric.as_ref(),
        }
    }

    pub fn panel(&self, panel: &str) -> Option<&PanelFabric> {
        let find = |name: &str| self.panels.iter().find(|p| p.panel == name);
        // Project lama menyimpan satu entri "Lengan" untuk kedua lengan.
        find(panel).or_else(|| {
            SLEEVES
                .contains(&panel)
                .then(|| find(BOTH_SLEEVES))
                .flatten()
        })
    }

    /// Ubah entri lama "Lengan" menjadi dua entri sebelum salah satu lengan diubah.
    fn split_sleeves(&mut self, panel: &str) {
        if !SLEEVES.contains(&panel) {
            return;
        }
        let Some(at) = self.panels.iter().position(|p| p.panel == BOTH_SLEEVES) else {
            return;
        };
        let both = self.panels.remove(at);
        for side in SLEEVES {
            if !self.panels.iter().any(|p| p.panel == side) {
                self.panels.push(PanelFabric {
                    panel: side.to_owned(),
                    layer: both.layer.clone(),
                });
            }
        }
    }

    /// `None`: ikut kain semua panel. `Some(None)`: tanpa kain.
    pub fn set_panel(&mut self, panel: &str, layer: Option<Option<FabricLayer>>) {
        self.split_sleeves(panel);
        self.panels.retain(|p| p.panel != panel);
        if let Some(layer) = layer {
            self.panels.push(PanelFabric {
                panel: panel.to_owned(),
                layer,
            });
        }
    }

    /// Ganti pengaturan kain panel tanpa mengubah urutan daftar.
    pub fn set_panel_layer(&mut self, panel: &str, layer: FabricLayer) {
        if self.panel(panel).and_then(|p| p.layer.as_ref()) == Some(&layer) {
            return;
        }
        self.split_sleeves(panel);
        if let Some(own) = self.panels.iter_mut().find(|p| p.panel == panel) {
            own.layer = Some(layer);
        }
    }

    pub fn stitch(&self, name: &str) -> Option<[u8; 3]> {
        self.stitches
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.color)
    }

    /// `None` mengembalikan kelompok itu ke warna bawaan (mengikuti kain).
    pub fn set_stitch(&mut self, name: &str, color: Option<[u8; 3]>) {
        let at = self.stitches.iter().position(|s| s.name == name);
        match (at, color) {
            (Some(i), Some(color)) => self.stitches[i].color = color,
            (Some(i), None) => {
                self.stitches.remove(i);
            }
            (None, Some(color)) => self.stitches.push(StitchColor {
                name: name.to_owned(),
                color,
            }),
            (None, None) => {}
        }
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            normal_strength: 1.0,
            roughness: 0.5,
            fabric: None,
            panels: Vec::new(),
            stitches: Vec::new(),
            inner: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SavedView {
    Front,
    Back,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraState {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// Titik yang dilihat; berubah saat digeser.
    pub target: [f32; 3],
    /// Sudut pandang baku yang terakhir dipilih, bila kamera belum diputar lagi.
    #[serde(default)]
    pub view: Option<SavedView>,
}

/// Gambar desain asli, disimpan byte demi byte.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Artwork {
    pub file_name: String,
    /// Ekstensi huruf kecil: png, jpg, jpeg, pdf, atau svg.
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    /// Disimpan sebagai entri terpisah. `Arc` agar salinan untuk autosave murah.
    #[serde(skip)]
    pub bytes: Arc<Vec<u8>>,
}

impl Artwork {
    pub fn new(file_name: &str, format: &str, width: u32, height: u32, bytes: Vec<u8>) -> Self {
        Self {
            file_name: file_name.to_owned(),
            format: format.to_ascii_lowercase(),
            width,
            height,
            sha256: hash(&bytes),
            bytes: Arc::new(bytes),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !ARTWORK_FORMATS.contains(&self.format.as_str()) {
            bail!("Format gambar desain tidak didukung");
        }
        if self.bytes.is_empty() || self.bytes.len() > MAX_ARTWORK {
            bail!("Ukuran file gambar desain tidak wajar (maksimum 200 MB)");
        }
        let side = 1..=MAX_ARTWORK_SIDE;
        if !side.contains(&self.width) || !side.contains(&self.height) {
            bail!("Dimensi gambar desain tidak wajar");
        }
        if self.file_name.len() > 512 {
            bail!("Nama file gambar terlalu panjang");
        }
        Ok(())
    }
}

/// Isi gambar diwakili hash-nya, agar perbandingan tiap frame tidak membaca puluhan MB.
impl PartialEq for Artwork {
    fn eq(&self, other: &Self) -> bool {
        self.sha256 == other.sha256
            && self.file_name == other.file_name
            && self.format == other.format
    }
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Gambar kecil (PNG) untuk daftar project. Bukan isi kerja, jadi tidak membuat project "berubah".
#[derive(Clone, Debug, Default)]
pub struct Preview(pub Arc<Vec<u8>>);

impl PartialEq for Preview {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PoseKind {
    Variant,
}

/// Pose yang dipakai project. Model tetap dibaca dari versi template yang tercatat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseRef {
    pub id: String,
    /// Disimpan agar pose yang hilang tetap bisa disebutkan.
    pub name: String,
    pub kind: PoseKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudioData {
    pub schema: u32,
    pub template_id: String,
    pub template_version: u32,
    /// Disimpan agar template yang hilang tetap bisa disebutkan.
    pub template_name: String,
    pub category: Category,
    pub color: [u8; 3],
    #[serde(default)]
    pub material: Material,
    #[serde(default)]
    pub mapping: Mapping,
    #[serde(default)]
    pub camera: Option<CameraState>,
    #[serde(default)]
    pub artwork: Option<Artwork>,
    /// `None` berarti pose bawaan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<PoseRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stickers: Vec<Sticker>,
    #[serde(skip)]
    pub preview: Preview,
}

impl StudioData {
    pub fn new(
        template_id: &str,
        template_version: u32,
        template_name: &str,
        category: Category,
        color: [u8; 3],
    ) -> Self {
        Self {
            schema: 1,
            template_id: template_id.to_owned(),
            template_version,
            template_name: template_name.to_owned(),
            category,
            color,
            material: Material::default(),
            mapping: Mapping::default(),
            camera: None,
            artwork: None,
            pose: None,
            stickers: Vec::new(),
            preview: Preview::default(),
        }
    }

    pub fn set_pose(&mut self, pose: Option<PoseRef>) {
        self.pose = pose;
        self.update_schema();
    }

    /// Panggil setelah pose atau daftar stiker berubah.
    pub fn update_schema(&mut self) {
        self.schema = if !self.stickers.is_empty() {
            STUDIO_SCHEMA
        } else if self.pose.is_some() {
            POSE_SCHEMA
        } else {
            1
        };
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(pose) = &self.pose {
            let safe = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if pose.id.is_empty() || !pose.id.chars().all(safe) || pose.name.len() > 160 {
                bail!("Pose di project tidak valid");
            }
        }
        if self.stickers.len() > MAX_STICKERS {
            bail!("Stiker terlalu banyak (maksimum {MAX_STICKERS})");
        }
        for sticker in &self.stickers {
            sticker.validate()?;
        }
        if self.schema > STUDIO_SCHEMA {
            bail!("Project dibuat dengan versi aplikasi yang lebih baru");
        }
        // ID dipakai sebagai nama folder Library.
        if uuid::Uuid::parse_str(&self.template_id).is_err() {
            bail!("ID template di project tidak valid");
        }
        if self.template_version == 0 || self.template_name.len() > 512 {
            bail!("Rujukan template di project tidak valid");
        }
        if !self.material.is_valid() {
            bail!("Pengaturan material di project tidak valid");
        }
        if let Some(c) = self.camera {
            let finite = [c.yaw, c.pitch, c.distance]
                .iter()
                .chain(&c.target)
                .all(|v| v.is_finite());
            if !finite || c.distance <= 0.0 {
                bail!("Data kamera di project tidak valid");
            }
        }
        if let Some(artwork) = &self.artwork {
            artwork.validate()?;
        }
        Ok(())
    }
}
