//! Viewport 3D. Garmen dirakit di thread latar (`garment_mesh::garment`); di sini hanya diberi
//! ketebalan, diunggah per panel yang berubah, dan digambar ke tekstur sendiri (depth + MSAA)
//! lewat device eframe. Ini rakitan kaku, BUKAN simulasi kain.
use crate::stickers::Editor;
use crate::{model::ModelView, texture, theme};
use eframe::{
    egui::{self, Color32},
    egui_wgpu::RenderState,
    wgpu,
};
use garment_core::studio::{CameraState, SavedView};
use garment_core::studio::{Sticker, MAX_STICKERS};
use garment_mesh::{
    camera::{self, Camera, Vec3, View},
    cloth::Fabric,
    garment::Garment,
    pose,
    service::{GarmentService, Lod},
    solid::{self, SurfaceMesh},
};
use garment_mesh::{panels, stitch};
use garment_pattern::{
    assembly::{assemble, Assembly, Role},
    Template,
};
use std::collections::{HashMap, HashSet};

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Kamera, cahaya, material, dan empat warna benang.
/// Sebelum warna sisi dalam: matriks, cahaya, mata, panel, dan benang.
const FIXED_FLOATS: usize = 24 + 4 * panels::MAX_PANELS + 4 * stitch::MAX_GROUPS;
const UNIFORM_FLOATS: usize = FIXED_FLOATS + 4 + 8 * MAX_STICKERS;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const SAMPLES: u32 = 4;
/// Float per titik: posisi, normal, warna, UV desain, koordinat pola (mm).
const STRIDE: usize = 13;
/// UV untuk permukaan tanpa desain. Jauh di luar 0..1 karena UV di tepi segitiga bisa
/// terekstrapolasi sedikit di bawah nol saat MSAA.
const PLAIN: [f32; 2] = [-10.0, -10.0];

pub(crate) const SHADER: &str = "
struct Frame { view: mat4x4<f32>, light: vec4<f32>, eye: vec4<f32> }
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var design: texture_2d<f32>;
@group(1) @binding(1) var design_sampler: sampler;
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) mm: vec2<f32>,
    @location(4) world: vec3<f32>,
}
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
              @location(2) color: vec3<f32>, @location(3) uv: vec2<f32>,
              @location(4) mm: vec2<f32>) -> Out {
    var p = position;
    // Benang dan tepi (normal nol) digeser sedikit ke arah mata agar tidak tertimbun kain.
    if dot(normal, normal) < 0.25 {
        p += normalize(frame.eye.xyz - p) * (5.0 + frame.light.w);
    }
    return Out(frame.view * vec4<f32>(p, 1.0), normal, color, uv, mm, position);
}
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let sampled = textureSample(design, design_sampler, in.uv).rgb;
    let weave_width = max(fwidth(in.mm.x), fwidth(in.mm.y));
    var color = in.color;
    if in.uv.x > -5.0 {
        color *= sampled;
    }
    if dot(in.normal, in.normal) < 0.25 {
        return vec4<f32>(color, 1.0);
    }
    let view = normalize(frame.eye.xyz - in.world);
    var n = normalize(in.normal);
    if dot(n, view) < 0.0 {
        n = -n;
    }
    // Cahaya lembut: langit dari atas, lampu utama dekat mata, pengisi dari samping.
    let sky = mix(0.50, 0.64, n.y * 0.5 + 0.5);
    let key = max(dot(n, frame.light.xyz), 0.0);
    var shade = sky + 0.40 * key * key + 0.04 * max(n.x, 0.0);
    // Anyaman jersey: hanya tampak saat cukup dekat agar tidak berkerlip.
    let knit = sin(in.mm.x * 2.6) * sin(in.mm.y * 2.6);
    shade *= 1.0 + 0.045 * knit * clamp(1.0 - weave_width * 0.9, 0.0, 1.0);
    let sheen = pow(1.0 - max(dot(n, view), 0.0), 3.0) * 0.05;
    return vec4<f32>(color * min(shade, 1.02) + vec3<f32>(sheen), 1.0);
}
";

/// Disimpan sekali saat aplikasi dibuat.
pub fn install(ctx: &egui::Context, state: RenderState) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("gpu"), state));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Pattern,
    Split,
    Model,
}

/// Tombol pilih tampilan di toolbar.
pub fn mode_switch(ui: &mut egui::Ui, mode: &mut Mode) {
    for (value, label) in [
        (Mode::Pattern, "2D"),
        (Mode::Split, "2D + 3D"),
        (Mode::Model, "3D"),
    ] {
        ui.selectable_value(mode, value, label);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Auto,
    High,
    Medium,
    Low,
}

impl Quality {
    const ALL: [Self; 4] = [Self::Auto, Self::High, Self::Medium, Self::Low];
    fn label(self) -> &'static str {
        match self {
            Self::Auto => "Otomatis",
            Self::High => "Tinggi",
            Self::Medium => "Sedang",
            Self::Low => "Rendah",
        }
    }
}

struct Buffer {
    data: wgpu::Buffer,
    count: u32,
}

struct Design {
    stamp: String,
    bind: wgpu::BindGroup,
    /// Warna rata-rata desain, dipakai untuk sisi dalam kain.
    average: Color32,
}

struct Panel {
    stamp: String,
    textured: bool,
    vertices: Buffer,
    indices: Buffer,
}

struct Target {
    size: [u32; 2],
    multisample: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
    /// Disimpan untuk mengambil gambar kecil project.
    resolve_texture: wgpu::Texture,
    id: egui::TextureId,
}

struct Gpu {
    state: RenderState,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    frame_layout: wgpu::BindGroupLayout,
    target: Option<Target>,
    panels: HashMap<String, Panel>,
    threads: Option<Buffer>,
    sampler: wgpu::Sampler,
    texture_layout: wgpu::BindGroupLayout,
    /// Tekstur 1×1 untuk benang dan panel tanpa desain.
    blank: wgpu::BindGroup,
    textures: HashMap<String, Design>,
}

/// Ketebalan tampilan panel (mm); hanya untuk pratinjau, tidak disimpan di project.
struct Thickness(f32);

impl Default for Thickness {
    fn default() -> Self {
        Self(Fabric::default().thickness_mm)
    }
}

/// Sisi dalam dan dinding tepi digelapkan agar ketebalan terbaca. Dengan `design`, sisi luar
/// dan dinding tepi memakai tekstur komponen; sisi dalam memakai `color`.
fn vertex_data(surface: &SurfaceMesh, color: [f32; 3], design: bool, size: [f32; 2]) -> Vec<f32> {
    let mut data = Vec::with_capacity(surface.positions.len() * STRIDE);
    for (i, (p, n)) in surface.positions.iter().zip(&surface.normals).enumerate() {
        let inner = surface.inner.contains(&i);
        let k = if surface.outer.contains(&i) {
            1.0
        } else if inner {
            0.55
        } else {
            0.8
        };
        let textured = design && !inner;
        let tint = if textured { [1.0; 3] } else { color };
        let uv = surface.uvs[i];
        data.extend(*p);
        data.extend(*n);
        data.extend(camera::scale(tint, k));
        data.extend(if textured { uv } else { PLAIN });
        data.extend([uv[0] * size[0], uv[1] * size[1]]);
    }
    data
}

/// Kotak batas seluruh permukaan garmen.
fn bounds(garment: &Garment) -> (Vec3, Vec3) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for panel in garment.panels.iter().flatten() {
        for q in &panel.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
    }
    if lo[0] > hi[0] {
        return ([-100.0; 3], [100.0; 3]);
    }
    (lo, hi)
}

struct Arm(f32);

impl Default for Arm {
    fn default() -> Self {
        Self(pose::RELAXED)
    }
}

#[derive(Default)]
pub struct View3d {
    camera: Camera,
    quality: Quality,
    fast: bool,
    thickness: Thickness,
    show_threads: bool,
    /// Tampilkan warna peran panel alih-alih desain.
    role_colors: bool,
    arm: Arm,
    images: texture::Images,
    /// Seret kiri menggeser alih-alih memutar (alat Geser).
    pub pan_tool: bool,
    /// Kamera sudah diubah pengguna, sehingga perlu disimpan.
    touched: bool,
    last_view: Option<SavedView>,
    /// Kamera tersimpan yang menunggu model selesai dimuat.
    restore: Option<CameraState>,
    /// Zoom (0 = paskan) dan geser tampilan 2D.
    flat_zoom: f32,
    flat_pan: egui::Vec2,
    /// Rakitan dalam pose lengan terpilih, untuk revisi tertentu.
    posed: Option<(u64, f32, Garment)>,
    service: Option<GarmentService>,
    gpu: Option<Gpu>,
    /// Peran panel untuk rakitan pada revisi tertentu.
    assembly: Option<(u64, Assembly)>,
    fit: bool,
    fitted_for: Option<(String, u32)>,
    /// Keadaan terakhir yang digambar; sama berarti tekstur lama dipakai lagi.
    drawn: String,
}

impl Drop for View3d {
    fn drop(&mut self) {
        if let Some(gpu) = &self.gpu {
            if let Some(target) = &gpu.target {
                gpu.state.renderer.write().free_texture(&target.id);
            }
        }
    }
}

/// Tepi hasil MSAA di atas latar tembus tersimpan sudah dikali alfa (dalam ruang linear).
fn unpremultiply(image: &mut image::RgbaImage) {
    for pixel in image.pixels_mut() {
        let a = pixel.0[3];
        if a == 0 || a == 255 {
            continue;
        }
        let k = 255.0 / f32::from(a);
        for channel in &mut pixel.0[..3] {
            let linear = egui::ecolor::linear_f32_from_gamma_u8(*channel);
            *channel = egui::ecolor::gamma_u8_from_linear_f32((linear * k).min(1.0));
        }
    }
}

/// Potong ke kotak yang berisi piksel tidak tembus.
fn crop(image: &image::RgbaImage) -> Option<image::RgbaImage> {
    let mut lo = [u32::MAX; 2];
    let mut hi = [0; 2];
    for (x, y, p) in image.enumerate_pixels() {
        if p.0[3] > 8 {
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x), hi[1].max(y)];
        }
    }
    (lo[0] <= hi[0]).then(|| {
        image::imageops::crop_imm(image, lo[0], lo[1], hi[0] - lo[0] + 1, hi[1] - lo[1] + 1)
            .to_image()
    })
}

fn saved_view(view: View) -> Option<SavedView> {
    match view {
        View::Front => Some(SavedView::Front),
        View::Back => Some(SavedView::Back),
        View::Side => Some(SavedView::Left),
        View::OtherSide => Some(SavedView::Right),
        // Tampak serong tidak disimpan sebagai sudut baku; posisi kameranya tetap tersimpan.
        View::Top | View::FrontLeft | View::FrontRight | View::BackLeft | View::BackRight => None,
    }
}

fn linear(color: Color32) -> [f32; 3] {
    let c = egui::Rgba::from(color);
    [c.r(), c.g(), c.b()]
}

fn role_color(role: Role) -> Color32 {
    let (r, g, b) = match role {
        Role::Front => (116, 160, 214),
        Role::Back => (98, 136, 186),
        Role::LeftSleeve | Role::RightSleeve => (146, 184, 168),
        Role::Collar => (206, 160, 112),
        Role::LeftCuff | Role::RightCuff => (196, 142, 122),
        Role::Other => (164, 164, 172),
    };
    Color32::from_rgb(r, g, b)
}

fn bytes<T: Copy>(values: &[T], one: impl Fn(T) -> [u8; 4]) -> Vec<u8> {
    values.iter().flat_map(|&v| one(v)).collect()
}

/// Pita silang tipis sepanjang garis; terlihat dari sudut mana pun.
fn ribbon(out: &mut Vec<f32>, line: &[Vec3], width: f32, color: [f32; 3]) {
    for w in line.windows(2) {
        let along = camera::normalize(camera::sub(w[1], w[0]));
        let helper = if along[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = camera::normalize(camera::cross(along, helper));
        for side in [u, camera::cross(along, u)] {
            let half = camera::scale(side, width / 2.0);
            let corners = [
                camera::add(w[0], half),
                camera::sub(w[0], half),
                camera::sub(w[1], half),
                camera::add(w[1], half),
            ];
            for i in [0, 1, 2, 0, 2, 3] {
                out.extend(corners[i]);
                out.extend([0.0; 3]);
                out.extend(color);
                out.extend(PLAIN);
                out.extend([0.0; 2]);
            }
        }
    }
}

/// Tepi panel yang terbuka dan garis jahit.
fn threads(garment: &Garment, shown: &[bool], selected_seam: Option<u32>, seams: bool) -> Vec<f32> {
    let mut out = Vec::new();
    let edge = linear(Color32::from_rgb(56, 66, 84));
    for (panel, _) in garment.panels.iter().zip(shown).filter(|(_, &v)| v) {
        let Ok(panel) = panel else { continue };
        let mut uses: HashMap<(u32, u32), u32> = HashMap::new();
        for &[a, b, c] in &panel.mesh.triangles {
            for (x, y) in [(a, b), (b, c), (c, a)] {
                *uses.entry((x.min(y), x.max(y))).or_default() += 1;
            }
        }
        let mut open: Vec<_> = uses
            .into_iter()
            .filter(|(e, count)| *count == 1 && !panel.sewn.contains(e))
            .map(|(e, _)| e)
            .collect();
        open.sort_unstable();
        for (a, b) in open {
            let line = [a, b].map(|v| panel.positions[v as usize]);
            ribbon(&mut out, &line, if seams { 2.0 } else { 1.2 }, edge);
        }
    }
    if !seams {
        return out;
    }
    for seam in &garment.seams {
        let chosen = selected_seam == Some(seam.seam);
        let color = linear(theme::seam_color(seam.seam));
        let width = if chosen { 7.0 } else { 2.5 };
        let line: Vec<Vec3> = seam
            .a
            .iter()
            .filter(|(piece, _)| shown.get(*piece) == Some(&true))
            .filter_map(|&(piece, v)| {
                Some(garment.panels[piece].as_ref().ok()?.positions[v as usize])
            })
            .collect();
        ribbon(&mut out, &line, width, color);
    }
    out
}

/// Unggah tekstur beserta mipmap-nya.
pub fn upload(
    state: &RenderState,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    levels: &[image::RgbaImage],
    format: wgpu::TextureFormat,
) -> wgpu::BindGroup {
    let extent = |image: &image::RgbaImage| wgpu::Extent3d {
        width: image.width(),
        height: image.height(),
        depth_or_array_layers: 1,
    };
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("design"),
        size: extent(&levels[0]),
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (mip_level, image) in levels.iter().enumerate() {
        state.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip_level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            image.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width() * 4),
                rows_per_image: None,
            },
            extent(image),
        );
    }
    let view = texture.create_view(&Default::default());
    state.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("design"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

impl Gpu {
    fn new(state: RenderState) -> Self {
        let device = &state.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("garment3d"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: (UNIFORM_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("design"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("design"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let white = image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        let blank = upload(&state, &texture_layout, &sampler, &[white], COLOR_FORMAT);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout, &texture_layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2, 4 => Float32x2
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("garment3d"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: (STRIDE * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(COLOR_FORMAT.into())],
            }),
            multiview: None,
            cache: None,
        });
        Self {
            state,
            pipeline,
            uniform,
            bind,
            frame_layout: layout,
            target: None,
            panels: HashMap::new(),
            threads: None,
            sampler,
            texture_layout,
            blank,
            textures: HashMap::new(),
        }
    }

    fn buffer(&self, data: &[u8], usage: wgpu::BufferUsages, count: usize) -> Buffer {
        let buffer = self.state.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (data.len().max(4)) as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !data.is_empty() {
            self.state.queue.write_buffer(&buffer, 0, data);
        }
        Buffer {
            data: buffer,
            count: count as u32,
        }
    }

    /// Salin hasil render terakhir dari GPU.
    fn read(&self) -> Option<image::RgbaImage> {
        let target = self.target.as_ref()?;
        let [w, h] = target.size;
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.state.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("snapshot"),
            size: u64::from(row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .state
            .device
            .create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.resolve_texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            target.resolve_texture.size(),
        );
        self.state.queue.submit([encoder.finish()]);
        let (send, receive) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result.is_ok());
            });
        self.state.device.poll(wgpu::Maintain::Wait);
        if !receive.recv().unwrap_or(false) {
            return None;
        }
        let data = buffer.slice(..).get_mapped_range();
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for line in data.chunks(row as usize) {
            pixels.extend_from_slice(&line[..(w * 4) as usize]);
        }
        image::RgbaImage::from_raw(w, h, pixels)
    }

    fn resize(&mut self, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let device = &self.state.device;
        let texture = |samples, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let view = |t: wgpu::Texture| t.create_view(&Default::default());
        let multisample = view(texture(SAMPLES, COLOR_FORMAT, attachment));
        let depth = view(texture(SAMPLES, DEPTH_FORMAT, attachment));
        let resolve_texture = texture(
            1,
            COLOR_FORMAT,
            attachment | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let resolve = resolve_texture.create_view(&Default::default());
        let mut renderer = self.state.renderer.write();
        let id = match &self.target {
            Some(old) => {
                renderer.update_egui_texture_from_wgpu_texture(
                    device,
                    &resolve,
                    wgpu::FilterMode::Linear,
                    old.id,
                );
                old.id
            }
            None => renderer.register_native_texture(device, &resolve, wgpu::FilterMode::Linear),
        };
        drop(renderer);
        self.target = Some(Target {
            size,
            multisample,
            depth,
            resolve,
            resolve_texture,
            id,
        });
    }

    fn render(
        &self,
        camera: &Camera,
        background: Color32,
        thickness: f32,
        model: Option<&ModelView>,
    ) {
        // Latar tembus dipakai untuk ekspor gambar.
        let alpha = f64::from(background.a()) / 255.0;
        let Some(target) = &self.target else { return };
        let aspect = target.size[0] as f32 / target.size[1] as f32;
        let eye = camera.eye();
        let view = camera::normalize(camera::sub(eye, camera.target));
        let light = camera::normalize(camera::add(view, [0.25, 0.45, 0.0]));
        let mut uniform: Vec<f32> = camera.view_projection(aspect).concat();
        uniform.extend([
            light[0],
            light[1],
            light[2],
            thickness / 2.0,
            eye[0],
            eye[1],
            eye[2],
            0.0,
        ]);
        // Shader model jadi memakai dua slot cadangan untuk material.
        if let Some(model) = model {
            let material = model.material();
            uniform[19] = material.normal_strength;
            uniform[23] = material.roughness;
            uniform.extend(model.panel_uniform().into_iter().flatten());
            for group in model.stitches() {
                match material.stitch(&group.name) {
                    Some([r, g, b]) => {
                        let [r, g, b] = linear(egui::Color32::from_rgb(r, g, b));
                        uniform.extend([r, g, b, 1.0]);
                    }
                    None => uniform.extend([0.0; 4]),
                }
            }
            uniform.resize(FIXED_FLOATS, 0.0);
            let [r, g, b] = material.inner.unwrap_or([255; 3]);
            let [r, g, b] = linear(egui::Color32::from_rgb(r, g, b));
            uniform.extend([r, g, b, model.sticker_layers() as f32]);
            uniform.extend(model.sticker_uniform().into_iter().flatten());
        }
        // Buffer selalu ditulis utuh agar sisa model sebelumnya tidak terbawa.
        uniform.resize(UNIFORM_FLOATS, 0.0);
        self.state
            .queue
            .write_buffer(&self.uniform, 0, &bytes(&uniform, f32::to_le_bytes));
        let clear = linear(background).map(f64::from);
        let mut encoder = self
            .state
            .device
            .create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("garment3d"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.multisample,
                    resolve_target: Some(&target.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0],
                            g: clear[1],
                            b: clear[2],
                            a: alpha,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            if let Some(model) = model {
                model.draw(&mut pass, &self.bind);
            }
            for (id, panel) in self.panels.iter().filter(|_| model.is_none()) {
                let design = self.textures.get(id).filter(|_| panel.textured);
                pass.set_bind_group(1, design.map_or(&self.blank, |d| &d.bind), &[]);
                pass.set_vertex_buffer(0, panel.vertices.data.slice(..));
                pass.set_index_buffer(panel.indices.data.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..panel.indices.count, 0, 0..1);
            }
            let lines = self.threads.as_ref().filter(|b| b.count > 0);
            if let Some(lines) = lines.filter(|_| model.is_none()) {
                pass.set_bind_group(1, &self.blank, &[]);
                pass.set_vertex_buffer(0, lines.data.slice(..));
                pass.draw(0..lines.count, 0..1);
            }
        }
        self.state.queue.submit([encoder.finish()]);
    }
}

impl View3d {
    pub fn fit(&mut self) {
        self.fit = true;
        self.touched = true;
    }

    pub fn view(&mut self, view: View) {
        self.camera.view(view);
        self.fit = true;
        self.touched = true;
        self.last_view = saved_view(view);
    }

    pub fn reset(&mut self) {
        self.camera = Camera::default();
        self.fit = true;
        self.touched = true;
        self.last_view = None;
    }

    /// Kamera untuk disimpan; `None` selama pengguna belum mengubah tampilan bawaan.
    pub fn camera_state(&self) -> Option<CameraState> {
        if self.restore.is_some() {
            return self.restore;
        }
        self.touched.then_some(CameraState {
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            distance: self.camera.distance,
            target: self.camera.target,
            view: self.last_view,
        })
    }

    /// Pakai kamera tersimpan begitu model selesai dimuat; `None` berarti tampak depan.
    pub fn open_camera(&mut self, saved: Option<CameraState>) {
        self.restore = saved;
        self.touched = saved.is_some();
        self.last_view = saved.and_then(|c| c.view);
        if saved.is_none() {
            self.camera = Camera::default();
        }
        self.fit = false;
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (view, label) in [
                (View::Front, "Depan"),
                (View::Back, "Belakang"),
                (View::Side, "Samping"),
                (View::Top, "Atas"),
            ] {
                if ui.button(label).clicked() {
                    self.view(view);
                }
            }
            if ui.button("Atur ulang").clicked() {
                self.reset();
            }
            if ui.button("Paskan").clicked() {
                self.fit = true;
            }
            ui.separator();
            ui.checkbox(&mut self.fast, "Pratinjau cepat");
            ui.add_enabled_ui(!self.fast, |ui| {
                egui::ComboBox::from_id_salt("quality")
                    .selected_text(format!("Kualitas: {}", self.quality.label()))
                    .show_ui(ui, |ui| {
                        for q in Quality::ALL {
                            ui.selectable_value(&mut self.quality, q, q.label());
                        }
                    });
            });
            ui.add(
                egui::DragValue::new(&mut self.thickness.0)
                    .range(0.0..=10.0)
                    .speed(0.1)
                    .prefix("Tebal ")
                    .suffix(" mm"),
            )
            .on_hover_text("Ketebalan panel pada pratinjau 3D");
            ui.checkbox(&mut self.show_threads, "Benang jahit");
            let mut design = !self.role_colors;
            if ui
                .checkbox(&mut design, "Desain")
                .on_hover_text("Matikan untuk melihat warna tiap komponen")
                .changed()
            {
                self.role_colors = !design;
            }
        });
        ui.horizontal(|ui| {
            let preset = pose::PRESETS
                .iter()
                .find(|(_, a)| *a == self.arm.0)
                .map_or("Manual", |(name, _)| name);
            egui::ComboBox::from_id_salt("arm-pose")
                .selected_text(format!("Lengan: {preset}"))
                .show_ui(ui, |ui| {
                    for (name, angle) in pose::PRESETS {
                        ui.selectable_value(&mut self.arm.0, angle, name);
                    }
                });
            ui.add(
                egui::Slider::new(&mut self.arm.0, pose::MIN_ANGLE..=pose::MAX_ANGLE)
                    .step_by(1.0)
                    .suffix("°"),
            )
            .on_hover_text("Sudut lengan: 0° lurus ke samping, makin besar makin turun");
        });
    }

    /// Putar, geser, dan perbesar kamera dengan tetikus.
    fn interact(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let before = self.camera;
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged() && ui.input(|i| i.modifiers.shift))
            || (response.dragged() && self.pan_tool)
        {
            self.camera.pan(delta.x, delta.y, rect.height());
        } else if response.dragged_by(egui::PointerButton::Primary) {
            self.camera.orbit(delta.x, delta.y);
        }
        if response.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.raw_scroll_delta.y, i.zoom_delta()));
            if scroll != 0.0 || pinch != 1.0 {
                self.camera.zoom((scroll * 0.002).exp() * pinch);
            }
        }
        if response.double_clicked() {
            self.fit = true;
            self.touched = true;
            ui.ctx().request_repaint();
        }
        if self.camera != before {
            self.touched = true;
            if (self.camera.yaw, self.camera.pitch) != (before.yaw, before.pitch) {
                self.last_view = None;
            }
        }
    }

    /// Siapkan GPU pada pemakaian pertama.
    fn ready(&mut self, ui: &mut egui::Ui) -> bool {
        if self.gpu.is_none() {
            let state: Option<RenderState> = ui.ctx().data(|d| d.get_temp(egui::Id::new("gpu")));
            let Some(state) = state else {
                ui.label("Tampilan 3D memerlukan GPU yang didukung wgpu.");
                return false;
            };
            self.gpu = Some(Gpu::new(state));
        }
        true
    }

    pub fn zoom(&mut self, factor: f32) {
        self.camera.zoom(factor);
        self.touched = true;
    }

    /// Apakah gambar di layar berasal dari isi model revisi ini.
    pub fn shows(&self, revision: u64) -> bool {
        self.drawn.starts_with(&format!("model{revision}Camera"))
    }

    /// Gambar kecil (PNG) dari tampilan 3D terakhir, tanpa merender ulang.
    pub fn snapshot(&self, width: u32) -> Option<Vec<u8>> {
        if self.drawn.is_empty() {
            return None;
        }
        let image = self.gpu.as_ref()?.read()?;
        let (w, h) = image.dimensions();
        let height = (u64::from(h) * u64::from(width) / u64::from(w.max(1))).max(1) as u32;
        let small = image::imageops::thumbnail(&image, width, height);
        let mut png = std::io::Cursor::new(Vec::new());
        small.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(png.into_inner())
    }

    /// Render satu tampak dengan latar tembus, dipotong pas pada pakaiannya.
    /// `None` selama model atau teksturnya belum siap.
    pub fn render_image(
        &mut self,
        ctx: &egui::Context,
        model: &mut ModelView,
        view: View,
        side: u32,
    ) -> Option<Result<image::RgbaImage, String>> {
        let camera = |model: &ModelView| {
            let mut camera = Camera::default();
            camera.view(view);
            if let Some((lo, hi)) = model.bounds() {
                camera.fit(lo, hi, 1.0);
            }
            camera
        };
        let image = self.render_frame(ctx, model, [side, side], camera)?;
        Some(image.and_then(|i| crop(&i).ok_or_else(|| "Hasil render kosong".into())))
    }

    /// Render satu bingkai berukuran `size` dengan latar tembus. `camera` dipanggil setelah
    /// model siap, sehingga boleh memakai batasnya.
    pub fn render_frame(
        &mut self,
        ctx: &egui::Context,
        model: &mut ModelView,
        size: [u32; 2],
        camera: impl FnOnce(&ModelView) -> Camera,
    ) -> Option<Result<image::RgbaImage, String>> {
        if self.gpu.is_none() {
            let state: Option<RenderState> = ctx.data(|d| d.get_temp(egui::Id::new("gpu")));
            let Some(state) = state else {
                return Some(Err("GPU tidak tersedia".into()));
            };
            self.gpu = Some(Gpu::new(state));
        }
        let gpu = self.gpu.as_mut()?;
        let ready = model.prepare(
            ctx,
            &gpu.state,
            &gpu.frame_layout,
            &gpu.texture_layout,
            &gpu.sampler,
        );
        if !ready || !model.settled() || model.loading() {
            if !model.loading() && model.empty() {
                return Some(Err(model
                    .message()
                    .unwrap_or("Model tidak bisa dimuat")
                    .to_owned()));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return None;
        }
        let limit = gpu.state.device.limits().max_texture_dimension_2d.min(4096);
        let size = size.map(|side| side.clamp(256, limit));
        let camera = camera(model);
        gpu.resize(size);
        gpu.render(&camera, Color32::TRANSPARENT, 0.0, Some(model));
        // Tampilan layar harus digambar ulang setelah target dipakai untuk ekspor.
        self.drawn.clear();
        let Some(mut image) = gpu.read() else {
            return Some(Err("Hasil render tidak bisa dibaca dari GPU".into()));
        };
        unpremultiply(&mut image);
        Some(Ok(image))
    }

    /// Tampilan 2D: tekstur desain menurut layout UV, dengan garis tepi polanya.
    pub fn flat(
        &mut self,
        ui: &mut egui::Ui,
        model: &mut ModelView,
        stickers: Option<(&mut Vec<Sticker>, &mut Editor)>,
    ) {
        if !self.ready(ui) {
            return;
        }
        let available = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        let muted = Color32::from_rgb(120, 124, 132);
        if let Some(gpu) = &mut self.gpu {
            model.prepare(
                ui.ctx(),
                &gpu.state,
                &gpu.frame_layout,
                &gpu.texture_layout,
                &gpu.sampler,
            );
        }
        if response.double_clicked() {
            (self.flat_zoom, self.flat_pan) = (0.0, egui::Vec2::ZERO);
        }
        let zoom = if self.flat_zoom > 0.0 {
            self.flat_zoom
        } else {
            1.0
        };
        let mut zoom_now = zoom;
        if let Some(pointer) = response.hover_pos() {
            let factor = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta.y * 0.0015).exp());
            if factor != 1.0 {
                zoom_now = (zoom * factor).clamp(0.3, 20.0);
                // Titik di bawah kursor tetap di tempatnya.
                let from = pointer - rect.center() - self.flat_pan;
                self.flat_pan -= from * (zoom_now / zoom - 1.0);
                self.flat_zoom = zoom_now;
            }
        }
        let side = rect.width().min(rect.height()) * 0.94 * zoom_now;
        let square =
            egui::Rect::from_center_size(rect.center() + self.flat_pan, egui::vec2(side, side));
        let painter = ui.painter_at(rect);
        let full = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        if let Some(texture) = model.preview() {
            painter.image(texture.id(), square, full, Color32::WHITE);
        }
        if let Some(guide) = model.guide() {
            let at = |p: &[f32; 2]| square.min + egui::vec2(p[0], p[1]) * side;
            for path in &guide.paths {
                let points: Vec<_> = path.iter().map(at).collect();
                painter.add(egui::Shape::line(
                    points.clone(),
                    egui::Stroke::new(2.5_f32, Color32::from_white_alpha(170)),
                ));
                painter.add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.0_f32, Color32::from_rgb(30, 30, 30)),
                ));
            }
        }
        let busy = stickers
            .is_some_and(|(list, editor)| editor.canvas(ui, &response, square, rect, model, list));
        if !busy {
            self.flat_pan += response.drag_delta();
        }
        if model.empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Belum ada model yang dibuka",
                egui::FontId::proportional(13.0),
                muted,
            );
        }
        let mut notes = model.notes();
        notes.push("Seret: geser · gulir: perbesar · klik dua kali: paskan".into());
        for (i, text) in notes.iter().enumerate() {
            painter.text(
                rect.left_bottom() + egui::vec2(10.0, -10.0 - 16.0 * (notes.len() - 1 - i) as f32),
                egui::Align2::LEFT_BOTTOM,
                text,
                egui::FontId::proportional(12.0),
                muted,
            );
        }
    }

    pub fn studio(&mut self, ui: &mut egui::Ui, model: &mut ModelView) {
        if !self.ready(ui) {
            return;
        }
        let available = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        self.interact(ui, &response, rect);
        // Latar studio terang, sama untuk kedua tema, seperti foto mockup.
        let background = Color32::from_rgb(224, 225, 228);
        let muted = Color32::from_rgb(78, 82, 90);
        let ppp = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * ppp).round().clamp(1.0, 4096.0) as u32,
            (rect.height() * ppp).round().clamp(1.0, 4096.0) as u32,
        ];
        let Some(gpu) = &mut self.gpu else { return };
        let ready = model.prepare(
            ui.ctx(),
            &gpu.state,
            &gpu.frame_layout,
            &gpu.texture_layout,
            &gpu.sampler,
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, background);
        if ready {
            if model.refit {
                if let Some(c) = self.restore.take() {
                    (self.camera.yaw, self.camera.pitch) = (c.yaw, c.pitch);
                    (self.camera.distance, self.camera.target) = (c.distance, c.target);
                    self.fit = false;
                    model.refit = false;
                }
            }
            if self.fit || model.refit {
                if let Some((lo, hi)) = model.bounds() {
                    if model.refit {
                        self.camera.view(View::Front);
                    }
                    self.camera.fit(lo, hi, rect.width() / rect.height());
                    self.fit = false;
                    model.refit = false;
                }
            }
            gpu.resize(size);
            let key = format!("model{}{:?}{size:?}", model.revision, self.camera);
            if self.drawn != key {
                gpu.render(&self.camera, background, 0.0, Some(model));
                self.drawn = key;
                model.rendered();
            }
            if let Some(target) = &gpu.target {
                painter.image(
                    target.id,
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
        if model.empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Belum ada model yang dibuka",
                egui::FontId::proportional(13.0),
                muted,
            );
        }
        let notes = model.notes();
        for (i, text) in notes.iter().enumerate() {
            painter.text(
                rect.left_bottom() + egui::vec2(10.0, -10.0 - 16.0 * (notes.len() - 1 - i) as f32),
                egui::Align2::LEFT_BOTTOM,
                text,
                egui::FontId::proportional(12.0),
                muted,
            );
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        template: &Template,
        hidden: &HashSet<usize>,
        selected_piece: Option<usize>,
        selected_seam: Option<u32>,
    ) {
        self.toolbar(ui);
        if !self.ready(ui) {
            return;
        }
        let ctx = ui.ctx().clone();
        let available = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        self.interact(ui, &response, rect);
        let aspect = rect.width() / rect.height();
        let service = self
            .service
            .get_or_insert_with(|| GarmentService::new(move || ctx.request_repaint()));
        let ppp = ui.ctx().pixels_per_point();
        let lod = match (self.fast, self.quality) {
            (true, _) | (false, Quality::Low) => Lod::Low,
            (false, Quality::High) => Lod::High,
            (false, Quality::Medium) => Lod::Medium,
            (false, Quality::Auto) => Lod::for_zoom(self.camera.pixels_per_mm(rect.height() * ppp)),
        };
        service.poll();
        service.request(template, lod);
        let busy = service.busy();
        let colors = theme::palette(ui);
        let Some((shape, garment)) = service.get(&template.id) else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Merakit garmen…",
                egui::FontId::proportional(13.0),
                colors.muted,
            );
            return;
        };
        let revision = service.revision;
        if self.assembly.as_ref().is_none_or(|(r, _)| *r != revision) {
            self.assembly = Some((revision, assemble(shape)));
        }
        let Some((_, assembly)) = &self.assembly else {
            return;
        };
        let angle = self.arm.0;
        if !matches!(&self.posed, Some((r, a, _)) if *r == revision && *a == angle) {
            let roles: Vec<Role> = assembly.panels.iter().map(|p| p.role).collect();
            self.posed = Some((revision, angle, pose::apply(garment, &roles, angle)));
        }
        let Some((_, _, garment)) = &self.posed else {
            return;
        };
        let identity = (template.id.clone(), template.version);
        if self.fit || self.fitted_for.as_ref() != Some(&identity) {
            let (lo, hi) = bounds(garment);
            self.camera.fit(lo, hi, aspect);
            self.fit = false;
            self.fitted_for = Some(identity);
        }

        // Rakitan bisa sedikit tertinggal dari pola yang sedang diedit: cocokkan lewat ID.
        let index_of = |id: &str| template.pieces.iter().position(|p| p.id == id);
        let shown: Vec<bool> = shape
            .pieces
            .iter()
            .map(|p| {
                index_of(&p.id).is_some_and(|i| !hidden.contains(&i) && template.pieces[i].visible)
            })
            .collect();

        let Some(gpu) = &mut self.gpu else { return };
        let thickness = self.thickness.0;
        let mut changed = false;
        let mut alive = HashSet::new();
        let mut failed = Vec::new();
        for (i, piece) in shape.pieces.iter().enumerate() {
            if !shown[i] {
                continue;
            }
            let panel = match &garment.panels[i] {
                Ok(panel) => panel,
                Err(error) => {
                    failed.push(format!("{}: {}", piece.name, error.label()));
                    continue;
                }
            };
            let role = assembly.panels[i].role;
            let current = index_of(&piece.id).map(|k| &template.pieces[k]);
            let design = !self.role_colors;
            let color = if design {
                linear(Color32::from_rgb(
                    texture::FABRIC[0],
                    texture::FABRIC[1],
                    texture::FABRIC[2],
                ))
            } else {
                let mut c = role_color(role);
                if selected_piece.is_some() && selected_piece == index_of(&piece.id) {
                    // Sedikit lebih terang agar warna peran tetap terbaca.
                    c = c.lerp_to_gamma(Color32::WHITE, 0.22);
                }
                linear(c)
            };
            alive.insert(piece.id.clone());
            if let Some(current) = current.filter(|_| design) {
                // Saat tombol tetikus ditahan (mengubah desain), pakai tekstur ringan dulu.
                let side = if ui.input(|i| i.pointer.any_down()) {
                    512
                } else {
                    texture::MAX_SIDE
                };
                let stamp = texture::stamp(template, current);
                let fresh = gpu.textures.get(&piece.id).is_some_and(|old| {
                    old.stamp
                        .strip_prefix(&stamp)
                        .and_then(|size| size.parse::<u32>().ok())
                        .is_some_and(|size| size >= side)
                });
                if !fresh {
                    let image =
                        texture::compose(template, current, &mut self.images, side, &mut failed);
                    let levels = texture::mipmaps(image);
                    let bind = upload(
                        &gpu.state,
                        &gpu.texture_layout,
                        &gpu.sampler,
                        &levels,
                        COLOR_FORMAT,
                    );
                    // Tingkat mipmap terakhir (1×1) adalah rata-rata seluruh desain.
                    let [r, g, b, _] = levels[levels.len() - 1].get_pixel(0, 0).0;
                    let design = Design {
                        stamp: format!("{stamp}{side}"),
                        bind,
                        average: Color32::from_rgb(r, g, b),
                    };
                    gpu.textures.insert(piece.id.clone(), design);
                    changed = true;
                }
            }
            let color = match gpu.textures.get(&piece.id) {
                Some(d) if design => linear(d.average),
                _ => color,
            };
            // Kerah dibuat lebih tebal agar terbaca sebagai rib.
            let depth = if role == Role::Collar {
                thickness * 3.0
            } else {
                thickness
            };
            // Hanya panel yang rakitan, pose, warna, atau ketebalannya berubah yang diunggah ulang.
            let stamp = format!("{revision}{angle}{design}{color:?}{depth}");
            if gpu.panels.get(&piece.id).is_some_and(|p| p.stamp == stamp) {
                continue;
            }
            let surface = solid::build(panel, piece.bounds(), depth);
            let (lo, hi) = piece.bounds();
            let size = [(hi.x - lo.x) as f32, (hi.y - lo.y) as f32];
            let data = vertex_data(&surface, color, design, size);
            let buffers = Panel {
                stamp,
                textured: design,
                vertices: gpu.buffer(
                    &bytes(&data, f32::to_le_bytes),
                    wgpu::BufferUsages::VERTEX,
                    surface.positions.len(),
                ),
                indices: gpu.buffer(
                    &bytes(&surface.indices, u32::to_le_bytes),
                    wgpu::BufferUsages::INDEX,
                    surface.indices.len(),
                ),
            };
            gpu.panels.insert(piece.id.clone(), buffers);
            changed = true;
        }
        let before = gpu.panels.len();
        gpu.panels.retain(|id, _| alive.contains(id));
        changed |= before != gpu.panels.len();

        let dark = ui.visuals().dark_mode;
        let size = [
            (rect.width() * ppp).round().clamp(1.0, 4096.0) as u32,
            (rect.height() * ppp).round().clamp(1.0, 4096.0) as u32,
        ];
        let lines_key = format!(
            "{revision}{angle}{shown:?}{:?}{}",
            selected_seam, self.show_threads
        );
        let key = format!("{lines_key}{:?}{dark}{size:?}", self.camera);
        if gpu.threads.is_none() || !self.drawn.starts_with(&lines_key) {
            let data = threads(garment, &shown, selected_seam, self.show_threads);
            gpu.threads = Some(gpu.buffer(
                &bytes(&data, f32::to_le_bytes),
                wgpu::BufferUsages::VERTEX,
                data.len() / STRIDE,
            ));
        }
        gpu.resize(size);
        // Tanpa perubahan, tekstur lama dipakai lagi dan GPU tidak bekerja.
        if changed || self.drawn != key {
            gpu.render(&self.camera, theme::of(dark).canvas, self.thickness.0, None);
            self.drawn = key;
        }
        let Some(target) = &gpu.target else { return };
        let painter = ui.painter_at(rect);
        painter.image(
            target.id,
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let loose: Vec<&str> = assembly
            .unconnected()
            .into_iter()
            .map(|i| shape.pieces[i].name.as_str())
            .collect();
        let mut note = vec!["Rakitan kaku dari data jahitan · tanpa simulasi kain".to_owned()];
        if garment.seams.is_empty() {
            note.push("Belum ada jahitan yang bisa dipakai: panel hanya ditata".to_owned());
        }
        if !loose.is_empty() {
            note.push(format!("Belum tersambung: {}", loose.join(", ")));
        }
        for (id, reason) in garment.rejected.iter().take(3) {
            note.push(format!("Jahitan #{id} tidak dipakai — {reason}"));
        }
        for (id, reason) in garment.warnings.iter().take(2) {
            note.push(format!("Periksa jahitan #{id} — {reason}"));
        }
        let more =
            garment.rejected.len().saturating_sub(3) + garment.warnings.len().saturating_sub(2);
        if more > 0 {
            note.push(format!("… dan {more} catatan jahitan lain"));
        }
        if !failed.is_empty() {
            note.push(format!("Tidak bisa ditampilkan — {}", failed.join("; ")));
        }
        if busy {
            note.push("Merakit ulang…".to_owned());
        }
        for (i, text) in note.iter().enumerate() {
            painter.text(
                rect.left_bottom() + egui::vec2(10.0, -10.0 - 16.0 * (note.len() - 1 - i) as f32),
                egui::Align2::LEFT_BOTTOM,
                text,
                egui::FontId::proportional(12.0),
                colors.muted,
            );
        }
    }
}
