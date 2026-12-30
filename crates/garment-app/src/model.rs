//! Model pakaian jadi (FBX) yang ditempeli satu gambar desain sesuai layout UV-nya.
//! Yang tersimpan adalah data project; `ModelView` hanya cerminannya di memori dan GPU.
use crate::{view3d, viewer};
use eframe::{egui, egui_wgpu::RenderState, wgpu};
use garment_core::studio::{Artwork, Material};
use garment_mesh::variant::Fit;
use garment_mesh::{
    cache, fbx,
    guide::{self, Guide},
    inspect::{self, Report},
    region, stitch,
};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Instant,
};

const MAX_SIDE: u32 = 4096;
/// Sisi terbesar tekstur yang dipakai untuk tampilan 2D.
const PREVIEW_SIDE: u32 = 2048;
pub const MAX_FILE_BYTES: u64 = 400 << 20;

/// Peta kain milik template.
#[derive(Clone, Default)]
pub struct Maps {
    pub normal: Option<PathBuf>,
    pub roughness: Option<PathBuf>,
}

/// Kekuatan tonjolan saat gambar abu-abu diubah menjadi peta normal.
const HEIGHT_DEPTH: f32 = 4.0;

const SHADER: &str = "
struct Frame {
    view: mat4x4<f32>, light: vec4<f32>, eye: vec4<f32>,
    // (ukuran motif, depan, belakang, lengan)
    normal_place: vec4<f32>, rough_place: vec4<f32>,
    // x: kekuatan peta roughness
    extra: vec4<f32>,
    // Warna benang linear per kelompok; w = 1 bila dipakai.
    stitch: array<vec4<f32>, 4>,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var design: texture_2d<f32>;
@group(1) @binding(1) var design_sampler: sampler;
@group(2) @binding(0) var bump: texture_2d<f32>;
@group(2) @binding(1) var bump_sampler: sampler;
@group(3) @binding(0) var rough: texture_2d<f32>;
@group(3) @binding(1) var rough_sampler: sampler;
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) region: u32,
}
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
              @location(2) uv: vec2<f32>, @location(3) tag: u32) -> Out {
    return Out(frame.view * vec4<f32>(position, 1.0), normal, uv, position, tag);
}
fn enabled(place: vec4<f32>, region: u32) -> f32 {
    if region == 0u { return place.y; }
    if region == 1u { return place.z; }
    return place.w;
}
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    var color = textureSample(design, design_sampler, in.uv).rgb;
    let region = in.region & 255u;
    let group = in.region >> 8u;
    var thread = false;
    if group > 0u {
        let chosen = frame.stitch[group - 1u];
        if chosen.w > 0.5 {
            color = chosen.rgb;
            thread = true;
        }
    }
    let normal_uv = in.uv / frame.normal_place.x;
    let sampled = textureSample(bump, bump_sampler, normal_uv).xyz * 2.0 - 1.0;
    let strength = frame.light.w * enabled(frame.normal_place, region);
    // Benang berwarna sendiri tidak memakai peta kain.
    let tangent_normal = select(
        vec3<f32>(sampled.xy * strength, sampled.z), vec3<f32>(0.0, 0.0, 1.0), thread);
    let mapped = textureSample(rough, rough_sampler, in.uv / frame.rough_place.x).r;
    let roughness = mix(
        frame.eye.w, mapped, frame.extra.x * enabled(frame.rough_place, region));
    let view = normalize(frame.eye.xyz - in.world);
    var n = normalize(in.normal);
    if dot(n, view) < 0.0 {
        n = -n;
    }
    // Bingkai tangen dari turunan layar, agar tidak perlu atribut tangen.
    let dp1 = dpdx(in.world);
    let dp2 = dpdy(in.world);
    let du1 = dpdx(in.uv);
    let du2 = dpdy(in.uv);
    let dp2p = cross(dp2, n);
    let dp1p = cross(n, dp1);
    let turn = sign(dot(cross(dp1, dp2), n));
    let t = (dp2p * du1.x + dp1p * du2.x) * turn;
    let b = (dp2p * du1.y + dp1p * du2.y) * turn;
    let size = max(dot(t, t), dot(b, b));
    if size > 0.0 {
        let k = inverseSqrt(size);
        // v tekstur ke bawah, sedangkan peta normal memakai +Y ke atas.
        n = normalize(t * k * tangent_normal.x - b * k * tangent_normal.y + n * tangent_normal.z);
    }
    // Studio: cahaya langit, lampu utama kiri atas, pengisi kanan, pantulan kain halus.
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), view));
    let up = cross(view, right);
    let key_dir = normalize(view - right * 0.8 + up * 0.7);
    let fill_dir = normalize(view + right * 1.2);
    let sky = mix(0.30, 0.52, n.y * 0.5 + 0.5);
    let key = max(dot(n, key_dir), 0.0);
    let fill = max(dot(n, fill_dir), 0.0);
    let shade = sky + 0.46 * key + 0.16 * fill * fill;
    let half = normalize(key_dir + view);
    // Kekasaran 0.5 sama dengan tampilan bawaan.
    let sharp = pow(8.0, 0.5 - roughness);
    let gloss = pow(max(dot(n, half), 0.0), 14.0 * sharp) * 0.022 * sharp;
    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0) * 0.03;
    return vec4<f32>(color * shade + vec3<f32>(gloss + rim), 1.0);
}
";

struct Loaded {
    model: fbx::Model,
    report: Report,
    /// Mipmap peta normal; dibuang setelah diunggah ke GPU.
    bump: Vec<image::RgbaImage>,
    rough: Vec<image::RgbaImage>,
    /// Bagian pakaian tiap titik; lihat `garment_mesh::region`.
    regions: Vec<u8>,
    stitches: stitch::Stitches,
    has_normal: bool,
    has_roughness: bool,
    /// Peta normal dibuat dari gambar abu-abu.
    converted: bool,
    bounds: ([f32; 3], [f32; 3]),
    from_cache: bool,
    millis: u128,
    guide: Guide,
}

/// Isi tekstur desain: gambar (lewat hash) dan warna dasar.
type TextureKey = (Option<String>, [u8; 3]);

struct Textured {
    key: TextureKey,
    decoded: Option<(String, Arc<image::RgbaImage>)>,
    levels: Vec<image::RgbaImage>,
    error: Option<String>,
}

struct Mesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    pipeline: wgpu::RenderPipeline,
    bump: wgpu::BindGroup,
    rough: wgpu::BindGroup,
}

#[derive(Default)]
pub struct ModelView {
    loading: Option<mpsc::Receiver<Result<Loaded, String>>>,
    /// Waktu mulai memuat, sampai frame pertama tergambar.
    started: Option<Instant>,
    loaded: Option<Loaded>,
    artwork: Option<Artwork>,
    /// Piksel gambar terakhir, agar ganti warna tidak men-decode ulang.
    decoded: Option<(String, Arc<image::RgbaImage>)>,
    color: Option<[u8; 3]>,
    material: Material,
    mesh: Option<Mesh>,
    pipeline: Option<wgpu::RenderPipeline>,
    texture: Option<wgpu::BindGroup>,
    preview: Option<egui::TextureHandle>,
    built: Option<TextureKey>,
    building: Option<mpsc::Receiver<Textured>>,
    message: Option<String>,
    /// Berubah setiap isi tampilan berubah.
    pub revision: u64,
    /// Kamera perlu dipaskan ke model baru.
    pub refit: bool,
    /// Model yang sedang dimuat adalah pose lain dari pakaian yang sama.
    swapping: bool,
}

/// Peta yang diekspor di folder yang sama dengan model: nama model + akhiran, mis. `_normal`.
pub fn map_beside(path: &Path, suffix: &str) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let name = name.to_lowercase();
            name.starts_with(&stem)
                && name.contains(suffix)
                && (name.ends_with(".png") || name.ends_with(".jpg"))
        })
}

/// Peta normal asli kebiruan; gambar lain dianggap peta tinggi.
fn is_normal_map(image: &image::RgbaImage) -> bool {
    let mut sum = [0u64; 3];
    let mut count = 0u64;
    let step = (image.width() * image.height() / 4096).max(1) as usize;
    for p in image.pixels().step_by(step) {
        for (total, value) in sum.iter_mut().zip(p.0) {
            *total += u64::from(value);
        }
        count += 1;
    }
    let [r, g, b] = sum.map(|v| v / count.max(1));
    b > 180 && r.abs_diff(128) < 50 && g.abs_diff(128) < 50
}

/// Terang dianggap menonjol. Tepi gambar menyambung ke sisi seberang agar bisa diulang.
fn normal_from_height(image: &image::RgbaImage) -> image::RgbaImage {
    let gray = image::imageops::grayscale(image);
    let (w, h) = gray.dimensions();
    let at = |x: u32, y: u32| f32::from(gray.get_pixel(x % w, y % h).0[0]) / 255.0;
    image::RgbaImage::from_fn(w, h, |x, y| {
        let dx = at(x + 1, y) - at(x + w - 1, y);
        let dy = at(x, y + 1) - at(x, y + h - 1);
        // v gambar ke bawah, +Y peta normal ke atas.
        let n = [-dx * HEIGHT_DEPTH, dy * HEIGHT_DEPTH, 1.0];
        let length = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
        let byte = |v: f32| ((v / length * 0.5 + 0.5) * 255.0).round() as u8;
        image::Rgba([byte(n[0]), byte(n[1]), byte(n[2]), 255])
    })
}

fn open_map(path: &Path, label: &str) -> Result<image::RgbaImage, String> {
    let image = image::open(path).map_err(|e| format!("{label} tidak bisa dibuka: {e}"))?;
    Ok(shrink(image.to_rgba8()))
}

fn load(path: PathBuf, maps: Maps, cached: Option<PathBuf>, fit: Fit) -> Result<Loaded, String> {
    let start = Instant::now();
    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE_BYTES {
        return Err("File model terlalu besar (maksimum 400 MB)".into());
    }
    let stamp = cache::Stamp::of(&path).map_err(|e| e.to_string())?;
    let hit = cached.as_deref().and_then(|c| cache::load(c, stamp));
    let from_cache = hit.is_some();
    let (mut model, report) = match hit {
        Some(found) => found,
        None => {
            let data = std::fs::read(&path).map_err(|e| e.to_string())?;
            let model = fbx::parse(&data)?;
            drop(data);
            let report = inspect::inspect(&model);
            if let Some(c) = &cached {
                // Cache hanya pelengkap; kegagalannya tidak menggagalkan pemuatan.
                if let Err(e) = cache::store(c, stamp, &model, &report) {
                    log::warn!("Cache mesh tidak bisa ditulis: {e}");
                }
            }
            (model, report)
        }
    };
    // Cache menyimpan hasil parser; penempatan pose diterapkan sesudahnya.
    fit.apply(&mut model);
    let mesh_millis = start.elapsed().as_millis();
    let has_normal = maps.normal.is_some();
    let mut converted = false;
    let bump = match &maps.normal {
        Some(p) => {
            let image = open_map(p, "Peta normal")?;
            if is_normal_map(&image) {
                image
            } else {
                converted = true;
                normal_from_height(&image)
            }
        }
        None => image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 255, 255])),
    };
    let bump = box_mipmaps(bump);
    let has_roughness = maps.roughness.is_some();
    let rough = match &maps.roughness {
        Some(p) => {
            let gray = image::imageops::grayscale(&open_map(p, "Peta roughness")?);
            image::DynamicImage::ImageLuma8(gray).into_rgba8()
        }
        None => image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 255])),
    };
    let rough = box_mipmaps(rough);
    let regions = region::regions(&model);
    let stitches = stitch::detect(&model);
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in &model.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let guide = guide::guide(&model);
    let millis = start.elapsed().as_millis();
    log::info!(
        "Model dimuat: mesh {mesh_millis} ms ({}), total {millis} ms, {} titik, {} segitiga",
        if from_cache { "cache" } else { "FBX" },
        model.positions.len(),
        model.indices.len() / 3
    );
    Ok(Loaded {
        model,
        report,
        bump,
        rough,
        regions,
        stitches,
        has_normal,
        has_roughness,
        converted,
        bounds: (lo, hi),
        from_cache,
        millis,
        guide,
    })
}

/// Mipmap dengan rata-rata 2×2; jauh lebih cepat daripada resize umum.
fn box_mipmaps(top: image::RgbaImage) -> Vec<image::RgbaImage> {
    let mut levels = vec![top];
    loop {
        let last = &levels[levels.len() - 1];
        let (w, h) = last.dimensions();
        if w == 1 && h == 1 {
            return levels;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let source = last.as_raw();
        let mut out = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh {
            let rows = [2 * y, (2 * y + 1).min(h - 1)].map(|r| r as usize * w as usize * 4);
            for x in 0..nw {
                let columns = [2 * x, (2 * x + 1).min(w - 1)].map(|c| c as usize * 4);
                for channel in 0..4 {
                    let sum: u32 = rows
                        .iter()
                        .flat_map(|r| columns.iter().map(move |c| r + c + channel))
                        .map(|i| u32::from(source[i]))
                        .sum();
                    out.push(((sum + 2) / 4) as u8);
                }
            }
        }
        match image::RgbaImage::from_raw(nw, nh, out) {
            Some(next) => levels.push(next),
            None => return levels,
        }
    }
}

/// Decode (bila perlu), susun tekstur, dan buat mipmap; dijalankan di thread latar.
fn texture_job(
    artwork: Option<Artwork>,
    decoded: Option<(String, Arc<image::RgbaImage>)>,
    color: [u8; 3],
) -> Textured {
    let start = Instant::now();
    let key = (artwork.as_ref().map(|a| a.sha256.clone()), color);
    let mut error = None;
    let decoded = artwork.and_then(|art| {
        if let Some(found) = decoded.filter(|d| d.0 == art.sha256) {
            return Some(found);
        }
        match viewer::decode_rgba(&art.bytes, &art.format) {
            Ok(image) => Some((art.sha256, Arc::new(shrink(image)))),
            Err(e) => {
                error = Some(format!("Desain tidak bisa dibuka: {e}"));
                None
            }
        }
    });
    let levels = box_mipmaps(compose(decoded.as_ref().map(|d| d.1.as_ref()), color));
    log::info!(
        "Tekstur desain disiapkan: {} ms",
        start.elapsed().as_millis()
    );
    Textured {
        key,
        decoded,
        levels,
        error,
    }
}

fn shrink(image: image::RgbaImage) -> image::RgbaImage {
    let side = image.width().max(image.height());
    if side <= MAX_SIDE {
        return image;
    }
    let scale = |v: u32| (u64::from(v) * u64::from(MAX_SIDE) / u64::from(side)).max(1) as u32;
    let (w, h) = (scale(image.width()), scale(image.height()));
    image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle)
}

/// Tekstur persegi: warna dasar, lalu desain utuh tanpa diregangkan (di tengah jika tidak persegi).
pub fn compose(design: Option<&image::RgbaImage>, base: [u8; 3]) -> image::RgbaImage {
    let base = image::Rgba([base[0], base[1], base[2], 255]);
    let Some(design) = design else {
        return image::RgbaImage::from_pixel(4, 4, base);
    };
    let side = design.width().max(design.height()).clamp(1024, MAX_SIDE);
    let k = f64::from(side) / f64::from(design.width().max(design.height()));
    let w = ((f64::from(design.width()) * k).round() as u32).clamp(1, side);
    let h = ((f64::from(design.height()) * k).round() as u32).clamp(1, side);
    let mut out = image::RgbaImage::from_pixel(side, side, base);
    let scaled = if (w, h) == design.dimensions() {
        design.clone()
    } else {
        image::imageops::resize(design, w, h, image::imageops::FilterType::CatmullRom)
    };
    let (x, y) = (i64::from((side - w) / 2), i64::from((side - h) / 2));
    image::imageops::overlay(&mut out, &scaled, x, y);
    out
}

/// Gambar panduan: garis tepi pulau UV di atas putih, seukuran tekstur.
pub fn guide_image(outline: &[[[f32; 2]; 2]], side: u32) -> image::RgbaImage {
    let mut out = image::RgbaImage::from_pixel(side, side, image::Rgba([255; 4]));
    let ink = image::Rgba([20, 20, 20, 255]);
    let max = (side - 1) as f32;
    for [a, b] in outline {
        let (a, b) = (a.map(|v| v * max), b.map(|v| v * max));
        let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0);
        for i in 0..=steps as u32 {
            let t = i as f32 / steps;
            let x = a[0] + (b[0] - a[0]) * t;
            let y = a[1] + (b[1] - a[1]) * t;
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                let (x, y) = ((x + dx).round(), (y + dy).round());
                if x >= 0.0 && y >= 0.0 && x <= max && y <= max {
                    out.put_pixel(x as u32, y as u32, ink);
                }
            }
        }
    }
    out
}

impl ModelView {
    fn base(&self) -> [u8; 3] {
        self.color.unwrap_or([235, 235, 235])
    }

    fn wanted(&self) -> TextureKey {
        (self.artwork.as_ref().map(|a| a.sha256.clone()), self.base())
    }

    /// Kotak batas model, jika sudah dimuat.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        Some(self.loaded.as_ref()?.bounds)
    }

    /// Muat model di thread latar; hasilnya diambil lewat `poll`.
    /// `cached` adalah lokasi cache mesh untuk file ini; `fit` menempatkan pose variant.
    pub fn load(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        maps: Maps,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        self.clear();
        self.start(ctx, path, maps, cached, fit);
    }

    /// Ganti pose: model lama tetap tampil sampai yang baru siap. Desain, warna, material, dan
    /// kamera dipertahankan.
    pub fn swap(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        maps: Maps,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        self.swapping = self.loaded.is_some();
        self.message = None;
        self.start(ctx, path, maps, cached, fit);
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        maps: Maps,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(load(path, maps, cached, fit));
            ctx.request_repaint();
        });
        self.loading = Some(receive);
        self.started = Some(Instant::now());
    }

    /// Dipakai ulang oleh project lain: pesan dihapus dan kamera dipaskan lagi.
    pub fn reuse(&mut self) {
        self.message = None;
        self.refit = true;
        self.revision += 1;
    }

    /// Lepaskan model dan tekstur; pipeline dipakai lagi.
    /// `revision` terus naik agar gambar lama di layar tidak dianggap masih berlaku.
    pub fn clear(&mut self) {
        let pipeline = self.pipeline.take();
        *self = Self {
            pipeline,
            revision: self.revision + 1,
            ..Self::default()
        };
    }

    /// Catat jeda dari permintaan muat sampai gambar pertama.
    pub fn rendered(&mut self) {
        if let Some(start) = self.started.take() {
            log::info!(
                "Frame pertama: {} ms setelah dibuka",
                start.elapsed().as_millis()
            );
        }
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn report(&self) -> Option<&Report> {
        Some(&self.loaded.as_ref()?.report)
    }

    pub fn model(&self) -> Option<&fbx::Model> {
        Some(&self.loaded.as_ref()?.model)
    }

    /// Lama pemuatan model dalam milidetik, dan apakah mesh dari cache.
    pub fn load_time(&self) -> Option<(u128, bool)> {
        self.loaded.as_ref().map(|l| (l.millis, l.from_cache))
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn material(&self) -> &Material {
        &self.material
    }

    /// Kelompok jahitan yang dikenali pada model.
    pub fn stitches(&self) -> &[stitch::Group] {
        self.loaded.as_ref().map_or(&[], |l| &l.stitches.groups)
    }

    pub fn has_normal(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| l.has_normal)
    }

    pub fn has_roughness(&self) -> bool {
        self.loaded.as_ref().is_some_and(|l| l.has_roughness)
    }

    pub fn set_material(&mut self, material: Material) {
        if self.material != material {
            self.material = material;
            self.revision += 1;
        }
    }

    pub fn set_color(&mut self, color: [u8; 3]) {
        self.color = Some(color);
    }

    pub fn set_artwork(&mut self, artwork: Option<&Artwork>) {
        if self.artwork.as_ref() != artwork {
            self.artwork = artwork.cloned();
            self.message = None;
        }
    }

    /// Garis tepi layout UV.
    pub fn guide(&self) -> Option<&Guide> {
        Some(&self.loaded.as_ref()?.guide)
    }

    /// Tekstur desain untuk tampilan 2D.
    pub fn preview(&self) -> Option<&egui::TextureHandle> {
        self.preview.as_ref()
    }

    pub fn poll(&mut self) {
        let Some(receive) = &self.loading else { return };
        match receive.try_recv() {
            Ok(Ok(loaded)) => {
                self.loaded = Some(loaded);
                // Mesh GPU dibuat ulang dari model baru.
                self.mesh = None;
                self.refit = !std::mem::take(&mut self.swapping);
                self.revision += 1;
            }
            Ok(Err(error)) => self.message = Some(format!("Model tidak bisa dibuka: {error}")),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.message = Some("Model gagal dimuat".into());
            }
        }
        self.loading = None;
    }

    /// Siapkan buffer dan tekstur GPU. `false` jika belum ada yang bisa digambar.
    pub fn prepare(
        &mut self,
        ctx: &egui::Context,
        state: &RenderState,
        frame: &wgpu::BindGroupLayout,
        texture_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> bool {
        self.poll();
        let wanted = self.wanted();
        let Some(loaded) = &mut self.loaded else {
            return false;
        };
        if self.mesh.is_none() && !loaded.bump.is_empty() {
            // Peta kain berulang, jadi penyampelnya berbeda dari tekstur desain.
            let repeat = state.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("peta"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::FilterMode::Linear,
                anisotropy_clamp: 8,
                ..Default::default()
            });
            let start = Instant::now();
            let model = &loaded.model;
            let mut vertices = Vec::with_capacity(model.positions.len() * 36);
            for i in 0..model.positions.len() {
                let values = model.positions[i]
                    .iter()
                    .chain(&model.normals[i])
                    .chain(&model.uvs[i]);
                for v in values {
                    vertices.extend(v.to_le_bytes());
                }
                // Byte bawah: bagian pakaian; byte berikutnya: kelompok jahitan.
                let tag = u32::from(loaded.regions[i]) | u32::from(loaded.stitches.vertex[i]) << 8;
                vertices.extend(tag.to_le_bytes());
            }
            let indices: Vec<u8> = model.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
            let limit = state.device.limits().max_buffer_size;
            if vertices.len().max(indices.len()) as u64 > limit {
                self.message = Some("Model terlalu besar untuk GPU ini".into());
                return false;
            }
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let bump = std::mem::take(&mut loaded.bump);
            let rough = std::mem::take(&mut loaded.rough);
            let pipeline = self
                .pipeline
                .get_or_insert_with(|| pipeline(state, frame, texture_layout))
                .clone();
            self.mesh = Some(Mesh {
                vertices: buffer(state, &vertices, wgpu::BufferUsages::VERTEX),
                indices: buffer(state, &indices, wgpu::BufferUsages::INDEX),
                count: model.indices.len() as u32,
                pipeline,
                bump: view3d::upload(state, texture_layout, &repeat, &bump, format),
                rough: view3d::upload(state, texture_layout, &repeat, &rough, format),
            });
            log::info!(
                "Unggah mesh dan peta normal: {} ms, perkiraan {} MB di GPU",
                start.elapsed().as_millis(),
                (vertices.len() + indices.len() + bump.iter().map(|l| l.len()).sum::<usize>())
                    >> 20
            );
        }
        if let Some(receive) = &self.building {
            match receive.try_recv() {
                Ok(done) => {
                    let start = Instant::now();
                    self.texture = Some(view3d::upload(
                        state,
                        texture_layout,
                        sampler,
                        &done.levels,
                        view3d::COLOR_FORMAT,
                    ));
                    log::info!("Unggah tekstur desain: {} ms", start.elapsed().as_millis());
                    if let Some(level) = done
                        .levels
                        .iter()
                        .find(|l| l.width() <= PREVIEW_SIDE && l.height() <= PREVIEW_SIDE)
                    {
                        let size = [level.width() as usize, level.height() as usize];
                        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, level.as_raw());
                        self.preview = Some(ctx.load_texture("uv", pixels, Default::default()));
                    }
                    self.decoded = done.decoded;
                    self.built = Some(done.key);
                    if done.error.is_some() {
                        self.message = done.error;
                    }
                    self.building = None;
                    self.revision += 1;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.building = None;
                    self.built = Some(wanted.clone());
                    self.message = Some("Desain gagal diproses".into());
                }
            }
        }
        // Satu pekerjaan sekaligus: menyeret pemilih warna tidak menumpuk thread.
        if self.building.is_none() && self.built.as_ref() != Some(&wanted) {
            let (send, receive) = mpsc::channel();
            let (artwork, decoded) = (self.artwork.clone(), self.decoded.clone());
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = send.send(texture_job(artwork, decoded, wanted.1));
                ctx.request_repaint();
            });
            self.building = Some(receive);
        }
        self.mesh.is_some() && self.texture.is_some()
    }

    /// Tekstur yang tampil sudah sesuai pilihan terakhir.
    pub fn settled(&self) -> bool {
        self.built.as_ref() == Some(&self.wanted())
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        let (Some(mesh), Some(design)) = (&self.mesh, &self.texture) else {
            return;
        };
        pass.set_pipeline(&mesh.pipeline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, design, &[]);
        pass.set_bind_group(2, &mesh.bump, &[]);
        pass.set_bind_group(3, &mesh.rough, &[]);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.count, 0, 0..1);
    }

    /// Catatan untuk ditampilkan di atas viewport.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.loading.is_some() {
            notes.push("Memuat model…".into());
        } else if self.building.is_some() {
            notes.push("Menyiapkan tekstur…".into());
        }
        if self.loaded.as_ref().is_some_and(|l| !l.has_normal) {
            notes.push("Tanpa peta normal".into());
        }
        if self.loaded.as_ref().is_some_and(|l| l.converted) {
            notes.push("Peta normal dibuat dari gambar abu-abu".into());
        }
        notes.extend(self.message.clone());
        notes
    }

    pub fn empty(&self) -> bool {
        self.loaded.is_none()
    }
}

fn buffer(state: &RenderState, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let buffer = state.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("model"),
        size: (data.len().max(4) as u64).next_multiple_of(4),
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    state.queue.write_buffer(&buffer, 0, data);
    buffer
}

fn pipeline(
    state: &RenderState,
    frame: &wgpu::BindGroupLayout,
    texture: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let device = &state.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("model"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[frame, texture, texture, texture],
        push_constant_ranges: &[],
    });
    let attributes = wgpu::vertex_attr_array![
        0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Uint32
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("model"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 36,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            }],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: view3d::DEPTH_FORMAT,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: view3d::SAMPLES,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(view3d::COLOR_FORMAT.into())],
        }),
        multiview: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_releases_the_model_and_never_reuses_a_revision() {
        let mut view = ModelView::default();
        view.set_material(Material {
            normal_strength: 1.5,
            roughness: 0.2,
            ..Material::default()
        });
        let before = view.revision;
        view.clear();
        assert!(view.revision > before && view.empty() && !view.loading());
        assert_eq!(*view.material(), Material::default());
    }

    #[test]
    fn mipmaps_average_down_to_one_pixel() {
        let mut top = image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 0, 255]));
        top.put_pixel(0, 0, image::Rgba([200, 0, 0, 255]));
        let levels = box_mipmaps(top);
        let sizes: Vec<_> = levels.iter().map(|l| l.dimensions()).collect();
        assert_eq!(sizes, [(4, 2), (2, 1), (1, 1)]);
        assert_eq!(levels[1].get_pixel(0, 0).0, [50, 0, 0, 255]);
    }

    #[test]
    fn design_is_neither_mirrored_nor_stretched() {
        let mut design = image::RgbaImage::from_pixel(200, 100, image::Rgba([0, 0, 0, 0]));
        design.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let out = compose(Some(&design), [1, 2, 3]);
        assert_eq!(out.dimensions(), (1024, 1024));
        // Di luar gambar dan di bagian transparan tampak warna dasar.
        assert_eq!(out.get_pixel(0, 0).0, [1, 2, 3, 255]);
        assert_eq!(out.get_pixel(512, 512).0, [1, 2, 3, 255]);
        // Sudut kiri atas desain tetap di kiri atas area gambar (mulai baris 256).
        assert!(out.get_pixel(1, 257).0[0] > 200);
        assert_eq!(out.get_pixel(1022, 257).0, [1, 2, 3, 255]);
    }

    #[test]
    fn guide_draws_outline_in_image_coordinates() {
        let out = guide_image(&[[[0.0, 0.25], [1.0, 0.25]]], 101);
        assert_eq!(out.get_pixel(50, 25).0, [20, 20, 20, 255]);
        assert_eq!(out.get_pixel(50, 75).0, [255; 4]);
    }

    #[test]
    fn shaders_are_valid_wgsl() {
        // Kesalahan shader baru muncul saat model dibuka; periksa di sini tanpa GPU.
        for (name, source) in [("model", SHADER), ("garment", view3d::SHADER)] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(Default::default(), naga::valid::Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }

    #[test]
    fn grayscale_images_are_turned_into_normal_maps() {
        let flat = image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]));
        assert!(is_normal_map(&flat));
        // Garis terang tegak: lereng kiri menghadap kiri, lereng kanan menghadap kanan.
        let height = image::RgbaImage::from_fn(8, 8, |x, _| {
            let v = if x == 4 { 255 } else { 40 };
            image::Rgba([v, v, v, 255])
        });
        assert!(!is_normal_map(&height));
        let normal = normal_from_height(&height);
        assert!(normal.get_pixel(3, 2).0[0] < 100);
        assert!(normal.get_pixel(5, 2).0[0] > 155);
        assert_eq!(normal.get_pixel(1, 2).0, [128, 128, 255, 255]);
    }

    #[test]
    fn finds_normal_map_beside_model() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["kaos.fbx", "lain_normal_1001.png", "kaos_normal_1001.png"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let found = map_beside(&dir.path().join("kaos.fbx"), "_normal").unwrap();
        assert_eq!(found, dir.path().join("kaos_normal_1001.png"));
    }
}
