//! Ujicoba "Model 3D": pakaian jadi (FBX) dari komputer pengguna, ditempeli satu gambar desain
//! yang mengikuti layout UV model. Pilihan di sini belum disimpan di project.
use crate::{texture, view3d, viewer};
use eframe::{
    egui::{self, Color32},
    egui_wgpu::RenderState,
    wgpu,
};
use garment_mesh::fbx;
use rfd::FileDialog;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

const MAX_SIDE: u32 = 4096;
const GUIDE_SIDE: u32 = 4096;
const MAX_FILE_BYTES: u64 = 400 << 20;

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
    let tangent_normal = textureSample(bump, bump_sampler, in.uv).xyz * 2.0 - 1.0;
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
    let gloss = pow(max(dot(n, half), 0.0), 14.0) * 0.022;
    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0) * 0.03;
    return vec4<f32>(color * shade + vec3<f32>(gloss + rim), 1.0);
}
";

struct Loaded {
    model: fbx::Model,
    name: String,
    normal: Option<image::RgbaImage>,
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
    loaded: Option<Loaded>,
    /// Gambar desain asli beserta nama file.
    design: Option<(image::RgbaImage, String)>,
    color: Option<Color32>,
    mesh: Option<Mesh>,
    texture: Option<wgpu::BindGroup>,
    message: Option<String>,
    /// Berubah setiap isi tampilan berubah.
    pub revision: u64,
    /// Kamera perlu dipaskan ke model baru.
    pub refit: bool,
}

/// Peta normal yang diekspor di folder yang sama dengan model: nama model + "normal".
fn normal_map_beside(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let name = name.to_lowercase();
            name.starts_with(&stem)
                && name.contains("_normal")
                && (name.ends_with(".png") || name.ends_with(".jpg"))
        })
}

fn load(path: PathBuf) -> Result<Loaded, String> {
    let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE_BYTES {
        return Err("File model terlalu besar (maksimum 400 MB)".into());
    }
    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
    let model = fbx::parse(&data)?;
    let normal = normal_map_beside(&path)
        .and_then(|p| image::open(p).ok())
        .map(|i| shrink(i.to_rgba8()));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("model")
        .to_owned();
    Ok(Loaded {
        model,
        name,
        normal,
    })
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
pub fn guide(outline: &[[[f32; 2]; 2]], side: u32) -> image::RgbaImage {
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
    fn base(&self) -> Color32 {
        self.color.unwrap_or(Color32::from_rgb(235, 235, 235))
    }

    fn changed(&mut self) {
        self.texture = None;
        self.revision += 1;
    }

    /// Kotak batas model, jika sudah dimuat.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let model = &self.loaded.as_ref()?.model;
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &model.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let busy = self.loading.is_some();
            if ui
                .add_enabled(!busy, egui::Button::new("Impor model (FBX)…"))
                .clicked()
            {
                if let Some(path) = FileDialog::new()
                    .add_filter("FBX biner", &["fbx"])
                    .pick_file()
                {
                    let (send, receive) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = send.send(load(path));
                        ctx.request_repaint();
                    });
                    self.loading = Some(receive);
                    self.message = None;
                }
            }
            if ui
                .add_enabled(self.loaded.is_some(), egui::Button::new("Impor desain…"))
                .on_hover_text("Satu gambar persegi yang mengikuti panduan UV model")
                .clicked()
            {
                self.pick_design();
            }
            if ui
                .add_enabled(self.design.is_some(), egui::Button::new("Lepas desain"))
                .clicked()
            {
                self.design = None;
                self.message = None;
                self.changed();
            }
            ui.label("Warna dasar");
            let mut color = self.base();
            if ui.color_edit_button_srgba(&mut color).changed() {
                self.color = Some(color);
                self.changed();
            }
            if ui
                .add_enabled(
                    self.loaded.is_some(),
                    egui::Button::new("Simpan panduan UV…"),
                )
                .on_hover_text("Garis pola model, untuk alas desain di CorelDRAW")
                .clicked()
            {
                self.save_guide();
            }
        });
    }

    fn pick_design(&mut self) {
        let Some(path) = FileDialog::new()
            .add_filter("Gambar", &["png", "jpg", "jpeg", "pdf", "svg"])
            .pick_file()
        else {
            return;
        };
        let decoded = viewer::decode_image(&path)
            .and_then(|(_, _, _, png)| Ok(shrink(image::load_from_memory(&png)?.to_rgba8())));
        match decoded {
            Ok(image) => {
                let (w, h) = image.dimensions();
                self.message = (w.abs_diff(h) > w.max(h) / 100).then(|| {
                    format!(
                        "Gambar {w}×{h} tidak persegi, ditaruh di tengah. \
                         Ekspor seukuran panduan UV agar posisinya pas."
                    )
                });
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("desain");
                self.design = Some((image, name.to_owned()));
                self.changed();
            }
            Err(error) => self.message = Some(format!("Desain tidak bisa dibuka: {error}")),
        }
    }

    fn save_guide(&mut self) {
        let Some(loaded) = &self.loaded else { return };
        let Some(path) = FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name("panduan-uv.png")
            .save_file()
        else {
            return;
        };
        self.message = Some(match guide(&loaded.model.outline, GUIDE_SIDE).save(&path) {
            Ok(()) => format!("Panduan UV disimpan: {}", path.display()),
            Err(error) => format!("Panduan tidak bisa disimpan: {error}"),
        });
    }

    fn poll(&mut self) {
        let Some(receive) = &self.loading else { return };
        match receive.try_recv() {
            Ok(Ok(loaded)) => {
                self.loaded = Some(loaded);
                self.mesh = None;
                self.refit = true;
                self.message = None;
                self.changed();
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
        state: &RenderState,
        frame: &wgpu::BindGroupLayout,
        texture_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> bool {
        self.poll();
        let Some(loaded) = &self.loaded else {
            return false;
        };
        if self.mesh.is_none() {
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
            let flat = image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 255, 255]));
            let levels = texture::mipmaps(loaded.normal.clone().unwrap_or(flat));
            let format = wgpu::TextureFormat::Rgba8Unorm;
            self.mesh = Some(Mesh {
                vertices: buffer(state, &vertices, wgpu::BufferUsages::VERTEX),
                indices: buffer(state, &indices, wgpu::BufferUsages::INDEX),
                count: model.indices.len() as u32,
                pipeline: pipeline(state, frame, texture_layout),
                bump: view3d::upload(state, texture_layout, sampler, &levels, format),
            });
        }
        if self.texture.is_none() {
            let [r, g, b, _] = self.base().to_array();
            let image = compose(self.design.as_ref().map(|d| &d.0), [r, g, b]);
            let levels = texture::mipmaps(image);
            let format = view3d::COLOR_FORMAT;
            self.texture = Some(view3d::upload(
                state,
                texture_layout,
                sampler,
                &levels,
                format,
            ));
        }
        true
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
        }
        if let Some(loaded) = &self.loaded {
            let design = self.design.as_ref().map_or("tanpa desain", |d| &d.1);
            let bump = if loaded.normal.is_some() {
                ""
            } else {
                " · peta normal tidak ditemukan"
            };
            notes.push(format!("{} · {design}{bump}", loaded.name));
            notes.push("Ujicoba: model dan desain ini belum disimpan di project".into());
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
        let out = guide(&[[[0.0, 0.25], [1.0, 0.25]]], 101);
        assert_eq!(out.get_pixel(50, 25).0, [20, 20, 20, 255]);
        assert_eq!(out.get_pixel(50, 75).0, [255; 4]);
    }

    #[test]
    fn finds_normal_map_beside_model() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["kaos.fbx", "lain_normal_1001.png", "kaos_normal_1001.png"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let found = normal_map_beside(&dir.path().join("kaos.fbx")).unwrap();
        assert_eq!(found, dir.path().join("kaos_normal_1001.png"));
    }
}
