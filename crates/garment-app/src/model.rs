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

const SHADER: &str = "
struct Frame { view: mat4x4<f32>, light: vec4<f32>, eye: vec4<f32> }
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var design: texture_2d<f32>;
@group(1) @binding(1) var design_sampler: sampler;
@group(2) @binding(0) var bump: texture_2d<f32>;
@group(2) @binding(1) var bump_sampler: sampler;
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec3<f32>,
}
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
              @location(2) uv: vec2<f32>) -> Out {
    return Out(frame.view * vec4<f32>(position, 1.0), normal, uv, position);
}
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let color = textureSample(design, design_sampler, in.uv).rgb;
    let sampled = textureSample(bump, bump_sampler, in.uv).xyz * 2.0 - 1.0;
    let tangent_normal = vec3<f32>(sampled.xy * frame.light.w, sampled.z);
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
    let sharp = pow(8.0, 0.5 - frame.eye.w);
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
    has_normal: bool,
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

fn load(
    path: PathBuf,
    normal: Option<PathBuf>,
    cached: Option<PathBuf>,
    fit: Fit,
) -> Result<Loaded, String> {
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
    let has_normal = normal.is_some();
    let bump = match normal {
        Some(p) => shrink(
            image::open(&p)
                .map_err(|e| format!("Peta normal tidak bisa dibuka: {e}"))?
                .to_rgba8(),
        ),
        None => image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 255, 255])),
    };
    let bump = box_mipmaps(bump);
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
        has_normal,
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
        normal: Option<PathBuf>,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        self.clear();
        self.start(ctx, path, normal, cached, fit);
    }

    /// Ganti pose: model lama tetap tampil sampai yang baru siap. Desain, warna, material, dan
    /// kamera dipertahankan.
    pub fn swap(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        normal: Option<PathBuf>,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        self.swapping = self.loaded.is_some();
        self.message = None;
        self.start(ctx, path, normal, cached, fit);
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        normal: Option<PathBuf>,
        cached: Option<PathBuf>,
        fit: Fit,
    ) {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(load(path, normal, cached, fit));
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

    pub fn material(&self) -> Material {
        self.material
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
            let start = Instant::now();
            let model = &loaded.model;
            let mut vertices = Vec::with_capacity(model.positions.len() * 32);
            for i in 0..model.positions.len() {
                let values = model.positions[i]
                    .iter()
                    .chain(&model.normals[i])
                    .chain(&model.uvs[i]);
                for v in values {
                    vertices.extend(v.to_le_bytes());
                }
            }
            let indices: Vec<u8> = model.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
            let limit = state.device.limits().max_buffer_size;
            if vertices.len().max(indices.len()) as u64 > limit {
                self.message = Some("Model terlalu besar untuk GPU ini".into());
                return false;
            }
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let bump = std::mem::take(&mut loaded.bump);
            let pipeline = self
                .pipeline
                .get_or_insert_with(|| pipeline(state, frame, texture_layout))
                .clone();
            self.mesh = Some(Mesh {
                vertices: buffer(state, &vertices, wgpu::BufferUsages::VERTEX),
                indices: buffer(state, &indices, wgpu::BufferUsages::INDEX),
                count: model.indices.len() as u32,
                pipeline,
                bump: view3d::upload(state, texture_layout, sampler, &bump, format),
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
        bind_group_layouts: &[frame, texture, texture],
        push_constant_ranges: &[],
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("model"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 32,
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
        });
        let before = view.revision;
        view.clear();
        assert!(view.revision > before && view.empty() && !view.loading());
        assert_eq!(view.material(), Material::default());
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
    fn finds_normal_map_beside_model() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["kaos.fbx", "lain_normal_1001.png", "kaos_normal_1001.png"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let found = map_beside(&dir.path().join("kaos.fbx"), "_normal").unwrap();
        assert_eq!(found, dir.path().join("kaos_normal_1001.png"));
    }
}
