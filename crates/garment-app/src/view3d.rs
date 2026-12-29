//! Viewport 3D. Mesh panel dihitung di thread latar; di sini hanya ditempatkan, diunggah per
//! panel yang berubah, dan digambar ke tekstur sendiri (depth + MSAA) lewat device eframe.
//! Ini pratinjau penataan panel, BUKAN simulasi kain.
use crate::theme;
use eframe::{
    egui::{self, Color32},
    egui_wgpu::RenderState,
    wgpu,
};
use garment_mesh::{
    arrange::{arrange, Placement},
    camera::{self, Camera, Vec3, View},
    cloth::Fabric,
    service::{geometry_hash, Lod, MeshService},
    solid::{self, SurfaceMesh},
};
use garment_pattern::{
    assembly::{assemble, Assembly, Role},
    sewing, Template,
};
use std::{collections::HashMap, collections::HashSet, sync::Arc};

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// Float per titik: posisi, normal, warna.
const STRIDE: usize = 9;

const SHADER: &str = "
struct Frame { view: mat4x4<f32>, light: vec4<f32>, eye: vec4<f32> }
@group(0) @binding(0) var<uniform> frame: Frame;
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
}
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
              @location(2) color: vec3<f32>) -> Out {
    var p = position;
    // Benang dan tepi (normal nol) digeser sedikit ke arah mata agar tidak tertimbun kain.
    if dot(normal, normal) < 0.25 {
        p += normalize(frame.eye.xyz - p) * (5.0 + frame.light.w);
    }
    return Out(frame.view * vec4<f32>(p, 1.0), normal, color);
}
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    var shade = 1.0;
    if dot(in.normal, in.normal) > 0.25 {
        shade = 0.38 + 0.62 * abs(dot(normalize(in.normal), frame.light.xyz));
    }
    return vec4<f32>(in.color * shade, 1.0);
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

struct Panel {
    stamp: String,
    vertices: Buffer,
    indices: Buffer,
}

struct Target {
    size: [u32; 2],
    multisample: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::TextureView,
    id: egui::TextureId,
}

struct Gpu {
    state: RenderState,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    target: Option<Target>,
    panels: HashMap<String, Panel>,
    threads: Option<Buffer>,
}

/// Ketebalan tampilan panel (mm); hanya untuk pratinjau, tidak disimpan di project.
struct Thickness(f32);

impl Default for Thickness {
    fn default() -> Self {
        Self(Fabric::default().thickness_mm)
    }
}

/// Sisi dalam dan dinding tepi digelapkan agar ketebalan terbaca.
fn vertex_data(surface: &SurfaceMesh, color: [f32; 3]) -> Vec<f32> {
    let mut data = Vec::with_capacity(surface.positions.len() * STRIDE);
    for (i, (p, n)) in surface.positions.iter().zip(&surface.normals).enumerate() {
        let k = if surface.outer.contains(&i) {
            1.0
        } else if surface.inner.contains(&i) {
            0.55
        } else {
            0.75
        };
        data.extend(*p);
        data.extend(*n);
        data.extend(camera::scale(color, k));
    }
    data
}

struct Scene {
    template: Template,
    assembly: Assembly,
    placements: Vec<Placement>,
    /// Bagian pola yang memengaruhi benang: outline, jahitan, visibilitas.
    key: String,
}

impl Scene {
    fn new(template: &Template) -> Self {
        let assembly = assemble(template);
        let placements = arrange(template, &assembly);
        let pieces: Vec<_> = template
            .pieces
            .iter()
            .map(|p| (geometry_hash(p), p.visible))
            .collect();
        Self {
            key: format!("{pieces:?}{:?}{placements:?}", template.seams),
            template: template.clone(),
            assembly,
            placements,
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for (piece, placement) in self.template.pieces.iter().zip(&self.placements) {
            for p in piece.polygon() {
                let q = placement.point(p);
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
}

#[derive(Default)]
pub struct View3d {
    camera: Camera,
    quality: Quality,
    fast: bool,
    thickness: Thickness,
    hide_threads: bool,
    service: Option<MeshService>,
    gpu: Option<Gpu>,
    scene: Option<Scene>,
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
            }
        }
    }
}

/// Tepi panel dan benang jahit.
fn threads(
    scene: &Scene,
    hidden: &HashSet<usize>,
    selected_seam: Option<u32>,
    seams: bool,
) -> Vec<f32> {
    let mut out = Vec::new();
    let t = &scene.template;
    let place = |i: usize, p| scene.placements[i].point(p);
    // Garis lurus pada pola ikut melengkung di 3D, jadi dibagi pendek-pendek.
    let fine = |i: usize, line: &[garment_pattern::Point]| -> Vec<Vec3> {
        let mut points = Vec::new();
        for w in line.windows(2) {
            let steps = (w[0].distance(w[1]) / 20.0).ceil().max(1.0) as usize;
            points.extend((0..steps).map(|k| place(i, w[0].lerp(w[1], k as f64 / steps as f64))));
        }
        points.extend(line.last().map(|&p| place(i, p)));
        points
    };
    let edge = linear(Color32::from_rgb(56, 66, 84));
    for (i, piece) in t.pieces.iter().enumerate() {
        if hidden.contains(&i) || !piece.visible {
            continue;
        }
        for e in 0..piece.outline.len() {
            ribbon(&mut out, &fine(i, &piece.edge_line(e)), 2.0, edge);
        }
    }
    if !seams {
        return out;
    }
    for seam in t
        .seams
        .iter()
        .filter(|s| scene.assembly.seams.contains(&s.id))
    {
        let chosen = selected_seam == Some(seam.id);
        let color = linear(theme::seam_color(seam.id));
        let width = if chosen { 7.0 } else { 3.5 };
        for segment in seam.a.iter().chain(&seam.b) {
            let (Some((i, _)), Some(line)) = (segment.locate(t), segment.line(t)) else {
                continue;
            };
            if !hidden.contains(&i) {
                ribbon(&mut out, &fine(i, &line), width, color);
            }
        }
        let length = sewing::side_length(t, &seam.a).unwrap_or(0.0);
        let count = ((length / 45.0).ceil() as usize + 1).clamp(3, 24);
        for link in sewing::matched(t, seam, count) {
            if hidden.contains(&link.a_piece) || hidden.contains(&link.b_piece) {
                continue;
            }
            ribbon(
                &mut out,
                &[place(link.a_piece, link.a), place(link.b_piece, link.b)],
                if chosen { 3.0 } else { 1.5 },
                color,
            );
        }
    }
    out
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
            size: 96,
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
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
            target: None,
            panels: HashMap::new(),
            threads: None,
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

    fn resize(&mut self, size: [u32; 2]) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let device = &self.state.device;
        let texture = |samples, format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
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
                .create_view(&Default::default())
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let multisample = texture(SAMPLES, COLOR_FORMAT, attachment);
        let depth = texture(SAMPLES, DEPTH_FORMAT, attachment);
        let resolve = texture(
            1,
            COLOR_FORMAT,
            attachment | wgpu::TextureUsages::TEXTURE_BINDING,
        );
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
            id,
        });
    }

    fn render(&self, camera: &Camera, background: Color32, thickness: f32) {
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
                            a: 1.0,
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
            for panel in self.panels.values() {
                pass.set_vertex_buffer(0, panel.vertices.data.slice(..));
                pass.set_index_buffer(panel.indices.data.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..panel.indices.count, 0, 0..1);
            }
            if let Some(lines) = self.threads.as_ref().filter(|b| b.count > 0) {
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
    }

    pub fn view(&mut self, view: View) {
        self.camera.view(view);
        self.fit = true;
    }

    pub fn reset(&mut self) {
        self.camera = Camera::default();
        self.fit = true;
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
            let mut show = !self.hide_threads;
            if ui.checkbox(&mut show, "Benang jahit").changed() {
                self.hide_threads = !show;
            }
        });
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
        if self.gpu.is_none() {
            let state: Option<RenderState> = ui.ctx().data(|d| d.get_temp(egui::Id::new("gpu")));
            let Some(state) = state else {
                ui.label("Tampilan 3D memerlukan GPU yang didukung wgpu.");
                return;
            };
            self.gpu = Some(Gpu::new(state));
        }
        let ctx = ui.ctx().clone();
        let service = self
            .service
            .get_or_insert_with(|| MeshService::new(move || ctx.request_repaint()));
        if self.scene.as_ref().is_none_or(|s| s.template != *template) {
            self.scene = Some(Scene::new(template));
        }
        let Some(scene) = &self.scene else { return };

        let available = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
        let aspect = rect.width() / rect.height();
        let identity = (template.id.clone(), template.version);
        if self.fit || self.fitted_for.as_ref() != Some(&identity) {
            let (lo, hi) = scene.bounds();
            self.camera.fit(lo, hi, aspect);
            self.fit = false;
            self.fitted_for = Some(identity);
        }
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged() && ui.input(|i| i.modifiers.shift))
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
            ui.ctx().request_repaint();
        }

        let ppp = ui.ctx().pixels_per_point();
        let lod = match (self.fast, self.quality) {
            (true, _) | (false, Quality::Low) => Lod::Low,
            (false, Quality::High) => Lod::High,
            (false, Quality::Medium) => Lod::Medium,
            (false, Quality::Auto) => Lod::for_zoom(self.camera.pixels_per_mm(rect.height() * ppp)),
        };
        service.poll();
        service.request(&template.pieces, lod);
        let busy = service.busy();

        let Some(gpu) = &mut self.gpu else { return };
        let mut changed = false;
        let mut alive = HashSet::new();
        let mut failed = Vec::new();
        for (i, piece) in template.pieces.iter().enumerate() {
            if hidden.contains(&i) || !piece.visible {
                continue;
            }
            let Some(mesh) = service.get(&piece.id, lod) else {
                if let Some(error) = service.error(&piece.id, lod) {
                    failed.push(format!("{}: {}", piece.name, error.label()));
                }
                continue;
            };
            let placement = scene.placements[i];
            let mut color = role_color(scene.assembly.panels[i].role);
            if selected_piece == Some(i) {
                // Sedikit lebih terang agar warna peran tetap terbaca.
                color = color.lerp_to_gamma(Color32::WHITE, 0.22);
            }
            alive.insert(piece.id.clone());
            // Hanya panel yang mesh, penempatan, atau warnanya berubah yang diunggah ulang.
            let thickness = self.thickness.0;
            let stamp = format!("{:p}{placement:?}{color:?}{thickness}", Arc::as_ptr(mesh));
            if gpu.panels.get(&piece.id).is_some_and(|p| p.stamp == stamp) {
                continue;
            }
            let surface = solid::build(mesh, &placement, piece.bounds(), thickness);
            let data = vertex_data(&surface, linear(color));
            let panel = Panel {
                stamp,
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
            gpu.panels.insert(piece.id.clone(), panel);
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
        let mut hidden_list: Vec<_> = hidden.iter().collect();
        hidden_list.sort();
        let lines_key = format!(
            "{}{}{:?}{:?}{}",
            service.revision, scene.key, hidden_list, selected_seam, self.hide_threads
        );
        let key = format!("{lines_key}{:?}{dark}{size:?}", self.camera);
        if gpu.threads.is_none() || !self.drawn.starts_with(&lines_key) {
            let data = threads(scene, hidden, selected_seam, !self.hide_threads);
            gpu.threads = Some(gpu.buffer(
                &bytes(&data, f32::to_le_bytes),
                wgpu::BufferUsages::VERTEX,
                data.len() / STRIDE,
            ));
        }
        gpu.resize(size);
        // Tanpa perubahan, tekstur lama dipakai lagi dan GPU tidak bekerja.
        if changed || self.drawn != key {
            gpu.render(&self.camera, theme::of(dark).canvas, self.thickness.0);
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
        let colors = theme::palette(ui);
        let loose: Vec<&str> = scene
            .assembly
            .unconnected()
            .into_iter()
            .map(|i| template.pieces[i].name.as_str())
            .collect();
        let mut note = vec!["Pratinjau penataan panel · belum ada simulasi kain".to_owned()];
        if !loose.is_empty() {
            note.push(format!("Belum tersambung: {}", loose.join(", ")));
        }
        if !failed.is_empty() {
            note.push(format!("Tidak bisa dibuat 3D — {}", failed.join("; ")));
        }
        if busy > 0 {
            note.push(format!("Menghitung mesh ({busy} panel)…"));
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
