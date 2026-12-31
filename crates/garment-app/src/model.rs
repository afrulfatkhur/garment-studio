//! Model pakaian jadi (FBX) yang ditempeli satu gambar desain sesuai layout UV-nya.
//! Yang tersimpan adalah data project; `ModelView` hanya cerminannya di memori dan GPU.
use crate::{stickers, view3d, viewer};
use eframe::{egui, egui_wgpu::RenderState, wgpu};
use garment_core::{
    fabrics::{Fabric, Fabrics},
    studio::{Artwork, FabricLayer, Material, Sticker, MAX_STICKERS},
};
use garment_mesh::variant::Fit;
use garment_mesh::{
    cache, fbx,
    guide::{self, Guide},
    import, inner,
    inspect::{self, Report},
    panels, stitch,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Instant,
};

const MAX_SIDE: u32 = 4096;
/// Sisi terbesar tekstur yang dipakai untuk tampilan 2D.
const PREVIEW_SIDE: u32 = 2048;
pub const MAX_FILE_BYTES: u64 = 400 << 20;

/// Peta milik model itu sendiri (jahitan dan lipatan yang dipanggang pada layout UV).
#[derive(Clone, Default)]
pub struct Maps {
    /// Peta pilihan admin; bila kosong, peta normal tertanam model yang dipakai.
    pub normal: Option<PathBuf>,
    /// Set UV model yang dipakai desain.
    pub uv_set: u32,
}

/// Kain dari library beserta lokasi filenya.
#[derive(Clone)]
pub struct FabricFiles {
    pub fabric: Fabric,
    pub normal: Option<PathBuf>,
    pub roughness: Option<PathBuf>,
}

pub type Catalog = Arc<HashMap<String, FabricFiles>>;

pub fn catalog(library: &Fabrics) -> anyhow::Result<Catalog> {
    let files = library.all()?.into_iter().map(|fabric| {
        let (normal, roughness) = library.files(&fabric);
        let entry = FabricFiles {
            fabric,
            normal,
            roughness,
        };
        (entry.fabric.id.clone(), entry)
    });
    Ok(Arc::new(files.collect()))
}

/// Sisi tiap lapisan kain di GPU.
const FABRIC_SIDE: u32 = 1024;
const MAX_FABRICS: usize = panels::MAX_PANELS;

/// Mipmap satu kain: R,G arah normal; B kekasaran.
type Weave = Arc<Vec<image::RgbaImage>>;

/// Kekuatan tonjolan saat gambar abu-abu diubah menjadi peta normal.
const HEIGHT_DEPTH: f32 = 4.0;

const SHADER: &str = "
struct Frame {
    view: mat4x4<f32>, light: vec4<f32>, eye: vec4<f32>,
    // Per panel: (lapisan kain atau -1, ukuran motif, ketebalan, kilap)
    panels: array<vec4<f32>, 8>,
    // Warna benang linear per kelompok; w = 1 bila dipakai.
    stitch: array<vec4<f32>, 4>,
    // Warna sisi dalam; w = jumlah stiker.
    inner: vec4<f32>,
    // Stiker: (cx, cy, lebar, tinggi) dan (cos, sin, jenis atau -1, bendera).
    place: array<vec4<f32>, 8>,
    style: array<vec4<f32>, 8>,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var design: texture_2d<f32>;
@group(1) @binding(1) var design_sampler: sampler;
@group(2) @binding(0) var bump: texture_2d<f32>;
@group(2) @binding(1) var bump_sampler: sampler;
@group(3) @binding(0) var weaves: texture_2d_array<f32>;
@group(3) @binding(1) var weave_sampler: sampler;
@group(3) @binding(2) var art: texture_2d_array<f32>;
@group(3) @binding(3) var art_sampler: sampler;
struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) tag: u32,
    // 1 terbuka penuh, 0 tertutup (bayangan celah).
    @location(4) open: f32,
}
@vertex fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
              @location(2) uv: vec2<f32>, @location(3) tag: u32) -> Out {
    let open = 1.0 - f32(tag >> 24u) / 255.0;
    return Out(frame.view * vec4<f32>(position, 1.0), normal, uv, position, tag, open);
}
fn noise(p: vec2<f32>) -> f32 {
    return fract(sin(dot(floor(p), vec2<f32>(12.9898, 78.233))) * 43758.5453);
}
// Derau halus untuk butiran permukaan sablon.
fn soft(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(noise(cell), noise(cell + vec2<f32>(1.0, 0.0)), s.x),
        mix(noise(cell + vec2<f32>(0.0, 1.0)), noise(cell + vec2<f32>(1.0, 1.0)), s.x),
        s.y);
}
@fragment fn fs(in: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var color = textureSample(design, design_sampler, in.uv).rgb;
    let panel_id = in.tag & 255u;
    let group = (in.tag >> 8u) & 255u;
    // Lapisan dalam kain tebal, atau sisi belakang kain satu lapis.
    let inside = ((in.tag >> 16u) & 1u) == 1u || !front;
    var thread = false;
    if group > 0u {
        let chosen = frame.stitch[group - 1u];
        if chosen.w > 0.5 {
            color = chosen.rgb;
            thread = true;
        }
    }
    // Bit 17: kerah dan bisban, sisi dalamnya tetap mengikuti desain.
    if inside && !thread && ((in.tag >> 17u) & 1u) == 0u {
        color = frame.inner.rgb;
    }
    var panel = vec4<f32>(-1.0, 1.0, 0.0, 0.0);
    if panel_id < 8u {
        panel = frame.panels[panel_id];
    }
    let sampled = textureSample(bump, bump_sampler, in.uv).xyz * 2.0 - 1.0;
    let weave = textureSample(weaves, weave_sampler, in.uv / panel.y, i32(max(panel.x, 0.0)));
    let cloth = f32(panel.x >= 0.0 && !thread);
    // Benang berwarna sendiri tidak memakai peta apa pun.
    var fabric = (weave.xy * 2.0 - 1.0) * panel.z * cloth;
    var bevel = vec2<f32>(0.0);
    var roughness = mix(frame.eye.w, weave.z, panel.w * cloth);
    var glow = vec3<f32>(0.0);
    let view = normalize(frame.eye.xyz - in.world);
    var n = normalize(in.normal);
    if dot(n, view) < 0.0 {
        n = -n;
    }
    let across = dpdx(in.uv);
    let down = dpdy(in.uv);
    let facing = max(dot(n, view), 0.0);
    for (var i = 0u; i < 8u; i++) {
        let place = frame.place[i];
        let style = frame.style[i];
        let flags = u32(max(style.w, 0.0));
        if thread || style.z < 0.0 || ((flags & 1u) == 1u) != inside {
            continue;
        }
        let turn_back = mat2x2<f32>(style.x, -style.y, style.y, style.x);
        let mirror = select(1.0, -1.0, (flags & 2u) == 2u);
        let scale = vec2<f32>(mirror, 1.0) / place.zw;
        let local = turn_back * (in.uv - place.xy) * scale + 0.5;
        if any(local < vec2<f32>(0.0)) || any(local > vec2<f32>(1.0)) {
            continue;
        }
        let count = u32(frame.inner.w);
        if i >= count {
            continue;
        }
        let image = textureSampleGrad(
            art, art_sampler, local, i32(i),
            turn_back * across * scale, turn_back * down * scale);
        let cover = image.a;
        // Lereng tepi dari alfa yang dikaburkan.
        let e = vec2<f32>(0.006, 0.006 * place.z / place.w);
        let high = i32(count + i);
        let dx = textureSampleLevel(art, art_sampler, local + vec2<f32>(e.x, 0.0), high, 0.0).a
            - textureSampleLevel(art, art_sampler, local - vec2<f32>(e.x, 0.0), high, 0.0).a;
        let dy = textureSampleLevel(art, art_sampler, local + vec2<f32>(0.0, e.y), high, 0.0).a
            - textureSampleLevel(art, art_sampler, local - vec2<f32>(0.0, e.y), high, 0.0).a;
        let slope = transpose(turn_back) * vec2<f32>(dx * mirror, dy);
        let kind = u32(style.z);
        let grain = noise(in.uv * 1800.0);
        // Butiran memudar bila lebih kecil dari piksel, agar tidak berkedip.
        let speck = in.uv * 700.0;
        let near = clamp(1.5 - 700.0 * max(length(across), length(down)), 0.0, 1.0);
        let pebble = vec2<f32>(
            soft(speck + vec2<f32>(0.35, 0.0)) - soft(speck - vec2<f32>(0.35, 0.0)),
            soft(speck + vec2<f32>(0.0, 0.35)) - soft(speck - vec2<f32>(0.0, 0.35))) * near;
        let light = dot(image.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        var rugged = vec2<f32>(0.0);
        var ink = image.rgb;
        var depth = 0.5;
        var keep = 0.0;
        var rough = 0.35;
        if kind == 0u {
            // DTF: film tipis, mengikuti rajutan, berbutir seperti serbuk lem.
            depth = 0.5;
            keep = 0.7;
            rough = 0.45;
            rugged = pebble * 0.3;
            ink = ink * (0.93 + 0.14 * grain * near);
        } else if kind == 1u {
            // Polyflex: vinil rata dan halus.
            depth = 1.1;
            rough = 0.18;
            glow += vec3<f32>(pow(facing, 12.0) * 0.05 * cover);
        } else if kind == 2u {
            // 3D rubber: tebal dengan tepi membulat.
            depth = 3.5;
            rough = 0.4;
            ink = ink * (0.9 + 0.1 * smoothstep(0.55, 0.95, textureSampleLevel(
                art, art_sampler, local, high, 0.0).a));
        } else if kind == 3u {
            // Hologram: pelangi yang bergeser mengikuti sudut pandang.
            let phase = facing * 9.0 + (local.x + local.y) * 4.0 + grain * 0.5;
            let rainbow = 0.55 + 0.45 * cos(
                6.2831853 * (phase * 0.25 + vec3<f32>(0.0, 0.33, 0.67)));
            // Terang gelap gambar tetap terbaca di bawah pelanginya.
            ink = mix(
                rainbow * 0.45, mix(rainbow, vec3<f32>(1.0), 0.75),
                smoothstep(0.2, 0.7, light));
            glow += rainbow * cover * 0.12 * (1.0 + step(0.93, grain) * 3.0);
            rough = 0.05;
        } else {
            // Reflektif: perak yang menyala bila disorot dari arah pandang.
            let tone = 0.2 + 0.8 * light;
            ink = vec3<f32>(0.62, 0.64, 0.66) * tone * (0.8 + 0.4 * grain);
            glow += vec3<f32>(pow(facing, 5.0) * 0.4 * tone * cover);
            rough = 0.15;
        }
        color = mix(color, ink, cover);
        roughness = mix(roughness, rough, cover);
        fabric = fabric * (1.0 - cover * (1.0 - keep));
        bevel = bevel * (1.0 - cover) + vec2<f32>(-slope.x, slope.y) * depth + rugged * cover;
    }
    let detail = sampled.xy * frame.light.w + fabric + bevel;
    let tangent_normal = select(
        vec3<f32>(detail, sampled.z), vec3<f32>(0.0, 0.0, 1.0), thread);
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
    // Lipatan dan celah menerima lebih sedikit cahaya.
    let shade = (sky + 0.46 * key + 0.16 * fill * fill) * mix(0.55, 1.0, in.open);
    let half = normalize(key_dir + view);
    // Kekasaran 0.5 sama dengan tampilan bawaan.
    let sharp = pow(8.0, 0.5 - roughness);
    let gloss = pow(max(dot(n, half), 0.0), 14.0 * sharp) * 0.022 * sharp;
    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0) * 0.03;
    return vec4<f32>(color * shade + vec3<f32>(gloss + rim) + glow, 1.0);
}
";

struct Loaded {
    model: fbx::Model,
    report: Report,
    /// Mipmap peta normal; dibuang setelah diunggah ke GPU.
    bump: Vec<image::RgbaImage>,
    /// Panel tiap titik; lihat `garment_mesh::panels`.
    panels: panels::Panels,
    stitches: stitch::Stitches,
    /// Titik di lapisan sisi dalam.
    inner: Vec<bool>,
    /// Keterbukaan tiap titik; lihat `garment_mesh::occlusion`.
    occlusion: Vec<u8>,
    /// Hanya ada bila FBX dibaca langsung, bukan dari cache.
    facts: Option<fbx::Facts>,
    has_normal: bool,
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
}

/// Kain yang sudah ada di GPU; urutan `ids` adalah urutan lapisan.
struct Weaves {
    ids: Vec<String>,
    /// Kain yang punya peta roughness.
    glossy: Vec<bool>,
    view: wgpu::TextureView,
}

/// Gambar stiker di GPU; `keys` adalah hash gambar sesuai urutan lapisan.
struct Stuck {
    keys: Vec<String>,
    view: wgpu::TextureView,
    previews: HashMap<String, egui::TextureHandle>,
}

struct StickJob {
    keys: Vec<String>,
    layers: Vec<Option<stickers::Layer>>,
    error: Option<String>,
}

struct WeaveJob {
    ids: Vec<String>,
    layers: Vec<(Weave, bool)>,
    error: Option<String>,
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
    catalog: Catalog,
    weaves: Option<Weaves>,
    weaving: Option<mpsc::Receiver<WeaveJob>>,
    /// Kain yang sudah dibaca, agar mengganti pilihan tidak membaca ulang file.
    woven: HashMap<String, (Weave, bool)>,
    stickers: Vec<Sticker>,
    stuck: Option<Stuck>,
    sticking: Option<mpsc::Receiver<StickJob>>,
    /// Kain dan stiker dalam satu bind group; dibuat ulang bila salah satunya berubah.
    extra: Option<wgpu::BindGroup>,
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
    let (mut model, mut report, facts) = match hit {
        Some(found) => found,
        None => {
            let data = std::fs::read(&path).map_err(|e| e.to_string())?;
            let (model, facts) = import::parse_with_facts(&data)?;
            drop(data);
            let report = inspect::inspect(&model);
            if let Some(c) = &cached {
                // Cache hanya pelengkap; kegagalannya tidak menggagalkan pemuatan.
                if let Err(e) = cache::store(c, stamp, &model, &report, &facts) {
                    log::warn!("Cache mesh tidak bisa ditulis: {e}");
                }
            }
            (model, report, facts)
        }
    };
    // Cache menyimpan hasil parser; pilihan set UV dan penempatan pose diterapkan sesudahnya.
    let uv_set = maps.uv_set as usize;
    model.use_uv_set(uv_set)?;
    if uv_set > 0 {
        report = inspect::inspect(&model);
    }
    fit.apply(&mut model);
    let mesh_millis = start.elapsed().as_millis();
    let mut converted = false;
    let mut found = match &maps.normal {
        Some(p) => {
            let image = open_map(p, "Peta normal")?;
            Some(if is_normal_map(&image) {
                image
            } else {
                converted = true;
                normal_from_height(&image)
            })
        }
        None => None,
    };
    if found.is_none() {
        if let Some(texture) = model.embedded_normal(uv_set) {
            match image::load_from_memory(&texture.bytes) {
                Ok(image) => {
                    let image = shrink(image.to_rgba8());
                    if is_normal_map(&image) {
                        found = Some(image);
                    } else {
                        report.warnings.push(format!(
                            "Tekstur “{}” bukan peta normal yang wajar; tidak dipakai",
                            texture.name
                        ));
                    }
                }
                Err(e) => report
                    .warnings
                    .push(format!("Peta normal tertanam gagal dibaca: {e}")),
            }
        }
    }
    let has_normal = found.is_some();
    let bump = found
        .unwrap_or_else(|| image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 255, 255])));
    let bump = box_mipmaps(bump);
    let stitches = stitch::detect(&model);
    let panels = panels::panels(&model, &stitches);
    let inner = inner::inner(&model, &stitches);
    let shadow_start = std::time::Instant::now();
    let shadow_file = cached.as_deref().map(|c| c.with_extension("shadow"));
    let shadow = cache::occlusion(shadow_file.as_deref(), &model);
    if let Some(e) = &shadow.write_error {
        log::warn!("Cache bayangan tidak bisa ditulis: {e}");
    }
    log::info!(
        "Bayangan celah {}: {} ms",
        if shadow.from_cache {
            "dari cache"
        } else {
            "dihitung"
        },
        shadow_start.elapsed().as_millis()
    );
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
        if from_cache { "cache" } else { "file" },
        model.positions.len(),
        model.indices.len() / 3
    );
    Ok(Loaded {
        model,
        report,
        bump,
        panels,
        stitches,
        inner,
        occlusion: shadow.values,
        facts: Some(facts),
        has_normal,
        converted,
        bounds: (lo, hi),
        from_cache,
        millis,
        guide,
    })
}

/// Gabungkan peta normal dan roughness satu kain menjadi satu lapisan.
fn weave(files: &FabricFiles) -> Result<(Weave, bool), String> {
    let side = FABRIC_SIDE;
    let fit = |image: image::RgbaImage| {
        image::imageops::resize(&image, side, side, image::imageops::FilterType::Triangle)
    };
    let name = &files.fabric.name;
    let normal = match &files.normal {
        Some(p) => {
            let image = fit(open_map(p, name)?);
            Some(if is_normal_map(&image) {
                image
            } else {
                normal_from_height(&image)
            })
        }
        None => None,
    };
    let rough = match &files.roughness {
        Some(p) => Some(image::imageops::grayscale(&fit(open_map(p, name)?))),
        None => None,
    };
    let layer = image::RgbaImage::from_fn(side, side, |x, y| {
        let [r, g] = normal.as_ref().map_or([128, 128], |n| {
            let p = n.get_pixel(x, y).0;
            [p[0], p[1]]
        });
        let b = rough.as_ref().map_or(128, |m| m.get_pixel(x, y).0[0]);
        image::Rgba([r, g, b, 255])
    });
    Ok((Arc::new(box_mipmaps(layer)), rough.is_some()))
}

/// Semua kain dalam satu tekstur berlapis; tanpa kain diisi satu lapisan datar.
fn upload_weaves(state: &RenderState, layers: &[(Weave, bool)]) -> wgpu::TextureView {
    let flat = image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 255]));
    let fallback = [(Arc::new(vec![flat]), false)];
    let layers = if layers.is_empty() {
        &fallback[..]
    } else {
        layers
    };
    let levels = layers[0].0.len();
    let size = wgpu::Extent3d {
        width: layers[0].0[0].width(),
        height: layers[0].0[0].height(),
        depth_or_array_layers: layers.len() as u32,
    };
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kain"),
        size,
        mip_level_count: levels as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (layer, (images, _)) in layers.iter().enumerate() {
        for (level, image) in images.iter().enumerate().take(levels) {
            let (w, h) = image.dimensions();
            state.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                image.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

fn bind_extra(
    state: &RenderState,
    layout: &wgpu::BindGroupLayout,
    weaves: &wgpu::TextureView,
    art: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let repeat = repeat_sampler(state);
    let clamp = state.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("stiker"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    });
    let view = |binding, view| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    };
    let sampler = |binding, sampler| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::Sampler(sampler),
    };
    state.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("kain dan stiker"),
        layout,
        entries: &[
            view(0, weaves),
            sampler(1, &repeat),
            view(2, art),
            sampler(3, &clamp),
        ],
    })
}

/// Peta kain berulang, jadi penyampelnya berbeda dari tekstur desain.
fn repeat_sampler(state: &RenderState) -> wgpu::Sampler {
    state.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("peta"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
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
        let catalog = std::mem::take(&mut self.catalog);
        *self = Self {
            pipeline,
            catalog,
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

    /// Laporan validasi model yang sedang dimuat.
    pub fn checklist(&self) -> Vec<inspect::Check> {
        self.loaded.as_ref().map_or_else(Vec::new, |l| {
            inspect::checklist(&l.model, &l.report, l.facts.as_ref())
        })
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

    /// Panel pakaian pada model, sesuai material FBX.
    pub fn panels(&self) -> &[String] {
        self.loaded.as_ref().map_or(&[], |l| &l.panels.names)
    }

    pub fn set_catalog(&mut self, catalog: Catalog) {
        if !Arc::ptr_eq(&self.catalog, &catalog) {
            self.catalog = catalog;
            self.revision += 1;
        }
    }

    /// Kain yang dipakai material dan ada di library, berurutan agar stabil.
    fn wanted_weaves(&self) -> Vec<String> {
        let own = self.material.panels.iter().filter_map(|p| p.layer.as_ref());
        let mut ids: Vec<String> = self
            .material
            .fabric
            .iter()
            .chain(own)
            .map(|l| l.fabric.clone())
            .filter(|id| self.catalog.contains_key(id))
            .collect();
        ids.sort();
        ids.dedup();
        ids.truncate(MAX_FABRICS);
        ids
    }

    /// Nilai shader tiap panel: (lapisan atau -1, ukuran, ketebalan, kilap).
    pub fn panel_uniform(&self) -> [[f32; 4]; panels::MAX_PANELS] {
        let mut out = [[-1.0, 1.0, 0.0, 0.0]; panels::MAX_PANELS];
        let Some(weaves) = &self.weaves else {
            return out;
        };
        for (slot, name) in out.iter_mut().zip(self.panels()) {
            let found = self
                .material
                .layer_for(name)
                .and_then(|layer: &FabricLayer| {
                    let at = weaves.ids.iter().position(|id| *id == layer.fabric)?;
                    Some((at, layer))
                });
            if let Some((at, layer)) = found {
                let gloss = if weaves.glossy[at] { layer.gloss } else { 0.0 };
                *slot = [at as f32, layer.scale, layer.strength, gloss];
            }
        }
        out
    }

    /// Siapkan kain di thread latar bila pilihannya berubah.
    fn prepare_weaves(&mut self, ctx: &egui::Context, state: &RenderState) {
        if self.mesh.is_none() {
            return;
        }
        if let Some(receive) = &self.weaving {
            match receive.try_recv() {
                Ok(job) => {
                    for (id, layer) in job.ids.iter().zip(&job.layers) {
                        self.woven.insert(id.clone(), layer.clone());
                    }
                    self.extra = None;
                    self.weaves = Some(Weaves {
                        glossy: job.layers.iter().map(|l| l.1).collect(),
                        view: upload_weaves(state, &job.layers),
                        ids: job.ids,
                    });
                    if job.error.is_some() {
                        self.message = job.error;
                    }
                    self.weaving = None;
                    self.revision += 1;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.weaving = None;
                    self.message = Some("Kain gagal diproses".into());
                }
            }
        }
        let wanted = self.wanted_weaves();
        if self.weaves.as_ref().is_some_and(|w| w.ids == wanted) {
            return;
        }
        let cached: Vec<_> = wanted
            .iter()
            .map(|id| (self.woven.get(id).cloned(), self.catalog.get(id).cloned()))
            .collect();
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut error = None;
            let layers = cached
                .into_iter()
                .map(|(done, files)| {
                    if let Some(done) = done {
                        return done;
                    }
                    let result = files.ok_or("Kain tidak ditemukan".to_owned());
                    result.and_then(|f| weave(&f)).unwrap_or_else(|e| {
                        error = Some(e);
                        let flat = image::Rgba([128, 128, 128, 255]);
                        let blank = image::RgbaImage::from_pixel(FABRIC_SIDE, FABRIC_SIDE, flat);
                        (Arc::new(box_mipmaps(blank)), false)
                    })
                })
                .collect();
            let _ = send.send(WeaveJob {
                ids: wanted,
                layers,
                error,
            });
            ctx.request_repaint();
        });
        self.weaving = Some(receive);
    }

    pub fn set_stickers(&mut self, stickers: &[Sticker]) {
        if self.stickers != stickers {
            self.stickers = stickers.to_vec();
            self.revision += 1;
        }
    }

    pub fn sticker_uniform(&self) -> [[f32; 4]; 2 * MAX_STICKERS] {
        stickers::uniform(&self.stickers)
    }

    /// Jumlah lapisan stiker yang sudah di GPU.
    pub fn sticker_layers(&self) -> usize {
        self.stuck.as_ref().map_or(0, |s| s.keys.len())
    }

    pub fn sticker_preview(&self, sha256: &str) -> Option<&egui::TextureHandle> {
        self.stuck.as_ref()?.previews.get(sha256)
    }

    fn wanted_stickers(&self) -> Vec<String> {
        self.stickers
            .iter()
            .take(MAX_STICKERS)
            .map(|s| s.image.sha256.clone())
            .collect()
    }

    /// Baca gambar stiker di thread latar bila daftarnya berubah.
    fn prepare_stickers(&mut self, ctx: &egui::Context, state: &RenderState) {
        if let Some(receive) = &self.sticking {
            match receive.try_recv() {
                Ok(job) => {
                    let previews = job
                        .keys
                        .iter()
                        .zip(&job.layers)
                        .filter_map(|(key, layer)| {
                            let image = layer.as_ref()?.preview.clone();
                            let texture = ctx.load_texture(key, image, Default::default());
                            Some((key.clone(), texture))
                        })
                        .collect();
                    self.extra = None;
                    self.stuck = Some(Stuck {
                        view: stickers::upload(state, &job.layers, box_mipmaps),
                        keys: job.keys,
                        previews,
                    });
                    if job.error.is_some() {
                        self.message = job.error;
                    }
                    self.sticking = None;
                    self.revision += 1;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.sticking = None;
                    self.message = Some("Stiker gagal diproses".into());
                }
            }
        }
        let keys = self.wanted_stickers();
        if self.stuck.as_ref().is_some_and(|s| s.keys == keys) {
            return;
        }
        let stickers = self.stickers.clone();
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut error = None;
            let layers = stickers
                .iter()
                .take(MAX_STICKERS)
                .map(|s| {
                    stickers::layer(s, box_mipmaps)
                        .map_err(|e| error = Some(e))
                        .ok()
                })
                .collect();
            let _ = send.send(StickJob {
                keys,
                layers,
                error,
            });
            ctx.request_repaint();
        });
        self.sticking = Some(receive);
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
                self.weaves = None;
                self.weaving = None;
                self.extra = None;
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
        if self.loading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        let wanted = self.wanted();
        let Some(loaded) = &mut self.loaded else {
            return false;
        };
        if self.mesh.is_none() && !loaded.bump.is_empty() {
            let repeat = repeat_sampler(state);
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
                // Byte bawah: panel; byte berikutnya: kelompok jahitan.
                // Bit 16: lapisan sisi dalam. Bit 17: sisi dalamnya ikut desain.
                let printed = loaded
                    .panels
                    .names
                    .get(usize::from(loaded.panels.vertex[i]))
                    .is_some_and(|n| panels::printed_inside(n));
                let tag = u32::from(loaded.panels.vertex[i])
                    | u32::from(loaded.stitches.vertex[i]) << 8
                    | u32::from(loaded.inner[i]) << 16
                    | u32::from(printed) << 17
                    | u32::from(255 - loaded.occlusion[i]) << 24;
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
        self.prepare_weaves(ctx, state);
        self.prepare_stickers(ctx, state);
        if let (None, Some(mesh), Some(weaves), Some(stuck)) =
            (&self.extra, &self.mesh, &self.weaves, &self.stuck)
        {
            let layout = mesh.pipeline.get_bind_group_layout(3);
            self.extra = Some(bind_extra(state, &layout, &weaves.view, &stuck.view));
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
        self.mesh.is_some() && self.texture.is_some() && self.extra.is_some()
    }

    /// Tekstur yang tampil sudah sesuai pilihan terakhir.
    pub fn settled(&self) -> bool {
        self.built.as_ref() == Some(&self.wanted())
            && self
                .weaves
                .as_ref()
                .is_none_or(|w| w.ids == self.wanted_weaves())
            && self
                .stuck
                .as_ref()
                .is_some_and(|s| s.keys == self.wanted_stickers())
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        let (Some(mesh), Some(design), Some(extra)) = (&self.mesh, &self.texture, &self.extra)
        else {
            return;
        };
        pass.set_pipeline(&mesh.pipeline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, design, &[]);
        pass.set_bind_group(2, &mesh.bump, &[]);
        pass.set_bind_group(3, extra, &[]);
        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.count, 0, 0..1);
    }

    /// Catatan untuk ditampilkan di atas viewport.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.loading.is_some() {
            let seconds = self.started.map_or(0, |s| s.elapsed().as_secs());
            notes.push(format!("Memuat model… {seconds} dtk"));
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
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let array = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let extra = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("kain dan stiker"),
        entries: &[
            entry(0, array),
            entry(1, filtering),
            entry(2, array),
            entry(3, filtering),
        ],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[frame, texture, texture, &extra],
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
