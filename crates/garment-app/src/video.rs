//! Video MP4 (H.264): pakaian dirender per bingkai di thread UI, dienkode di thread lain.
use crate::{model::ModelView, studio::Studio, view3d::View3d, widgets};
use anyhow::Context as _;
use eframe::egui;
use garment_core::studio::StudioData;
use garment_mesh::camera::Camera;
use image::{imageops, RgbImage, RgbaImage};
use openh264::{
    encoder::{
        BitRate, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, RateControlMode,
        VuiConfig,
    },
    formats::{RgbSliceU8, YUVBuffer},
    OpenH264API,
};
use rfd::FileDialog;
use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

const FPS: u32 = 30;
/// Satuan waktu track: 1000 per bingkai.
const TICK: u32 = 1000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    Turntable,
    Swing,
    Zoom,
    Float,
}

impl Motion {
    const ALL: [Self; 4] = [Self::Turntable, Self::Swing, Self::Zoom, Self::Float];

    fn label(self) -> &'static str {
        match self {
            Self::Turntable => "Turntable 360°",
            Self::Swing => "Ayun kiri–kanan",
            Self::Zoom => "Zoom detail",
            Self::Float => "Melayang berputar",
        }
    }

    /// Kamera pada waktu `t` (0..1). `t = 1` sama dengan `t = 0`, jadi video bisa diulang.
    fn camera(self, base: Camera, height: f32, t: f32) -> Camera {
        let mut camera = base;
        let wave = (TAU * t).sin();
        match self {
            Self::Turntable => camera.yaw = TAU * t,
            Self::Swing => camera.yaw = 0.8 * wave,
            Self::Zoom => {
                let near = (1.0 - (TAU * t).cos()) / 2.0;
                camera.yaw = 0.35 * wave;
                camera.distance = base.distance * (1.0 - 0.5 * near);
                camera.target[1] = base.target[1] + 0.18 * height * near;
            }
            Self::Float => {
                camera.yaw = TAU * t;
                camera.target[1] = base.target[1] + 0.02 * height * (2.0 * TAU * t).sin();
            }
        }
        camera
    }
}

const SIZES: [([u32; 2], &str); 3] = [
    ([1080, 1920], "Vertikal 1080×1920"),
    ([1080, 1080], "Persegi 1080×1080"),
    ([1920, 1080], "Lanskap 1920×1080"),
];

/// Latar video, terpisah dari latar ekspor gambar; disimpan di folder Export.
struct Background {
    color: [u8; 3],
    picture: Option<Arc<RgbaImage>>,
    folder: PathBuf,
}

impl Background {
    const PICTURE: &str = "latar-video";
    const COLOR: &str = "latar-video.txt";
    /// Sisi terpanjang gambar latar yang dipegang di memori.
    const LIMIT: u32 = 3840;

    fn open(folder: PathBuf) -> Self {
        let color = std::fs::read_to_string(folder.join(Self::COLOR))
            .ok()
            .and_then(|text| {
                let mut parts = text.split_whitespace().map(|v| v.parse().ok());
                Some([parts.next()??, parts.next()??, parts.next()??])
            })
            .unwrap_or([232, 234, 238]);
        let picture = read_picture(&folder.join(Self::PICTURE)).ok().map(Arc::new);
        Self {
            color,
            picture,
            folder,
        }
    }

    fn backdrop(&self) -> Backdrop {
        self.picture
            .clone()
            .map_or(Backdrop::Color(self.color), Backdrop::Picture)
    }

    fn set_picture(&mut self, path: &Path) -> anyhow::Result<()> {
        let image = read_picture(path)?;
        std::fs::create_dir_all(&self.folder)?;
        std::fs::copy(path, self.folder.join(Self::PICTURE))?;
        self.picture = Some(Arc::new(image));
        Ok(())
    }

    fn remove_picture(&mut self) {
        self.picture = None;
        let _ = std::fs::remove_file(self.folder.join(Self::PICTURE));
    }

    fn store_color(&self) -> std::io::Result<()> {
        let [r, g, b] = self.color;
        std::fs::create_dir_all(&self.folder)?;
        std::fs::write(self.folder.join(Self::COLOR), format!("{r} {g} {b}"))
    }
}

fn read_picture(path: &Path) -> anyhow::Result<RgbaImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let image = reader.decode()?;
    let limit = Background::LIMIT;
    Ok(if image.width().max(image.height()) > limit {
        image
            .resize(limit, limit, imageops::FilterType::Triangle)
            .into_rgba8()
    } else {
        image.into_rgba8()
    })
}

pub enum Backdrop {
    Color([u8; 3]),
    Picture(Arc<RgbaImage>),
}

impl Backdrop {
    /// Latar seukuran video; gambar dipotong tengah agar memenuhi bingkai.
    fn canvas(&self, [w, h]: [u32; 2]) -> RgbImage {
        match self {
            Self::Color(color) => RgbImage::from_pixel(w, h, image::Rgb(*color)),
            Self::Picture(image) => {
                let (iw, ih) = image.dimensions();
                let scale = (w as f32 / iw as f32).max(h as f32 / ih as f32);
                let size = |v: u32, min: u32| ((v as f32 * scale).ceil() as u32).max(min);
                let (sw, sh) = (size(iw, w), size(ih, h));
                let big = imageops::resize(&**image, sw, sh, imageops::FilterType::Triangle);
                let cut = imageops::crop_imm(&big, (sw - w) / 2, (sh - h) / 2, w, h).to_image();
                image::DynamicImage::ImageRgba8(cut).into_rgb8()
            }
        }
    }
}

fn over(background: &RgbImage, frame: &RgbaImage) -> RgbImage {
    let mut out = background.clone();
    for (to, from) in out.pixels_mut().zip(frame.pixels()) {
        let alpha = u32::from(from.0[3]);
        for (channel, value) in to.0.iter_mut().zip(from.0) {
            let mixed = u32::from(value) * alpha + u32::from(*channel) * (255 - alpha);
            *channel = ((mixed + 127) / 255) as u8;
        }
    }
    out
}

/// Potong NAL berawalan 00 00 01 / 00 00 00 01.
fn nal_units(stream: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= stream.len() {
        if stream[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    (0..starts.len())
        .map(|n| {
            let mut end = starts.get(n + 1).map_or(stream.len(), |next| next - 3);
            while end > starts[n] && stream[end - 1] == 0 {
                end -= 1;
            }
            &stream[starts[n]..end]
        })
        .filter(|nal| !nal.is_empty())
        .collect()
}

/// Tulis `count` bingkai menjadi MP4. Bingkai kurang dari itu berarti dibatalkan;
/// file tujuan baru muncul setelah videonya lengkap.
pub fn encode(
    path: &Path,
    [w, h]: [u32; 2],
    backdrop: &Backdrop,
    frames: impl IntoIterator<Item = RgbaImage>,
    count: u32,
) -> anyhow::Result<()> {
    anyhow::ensure!(w % 2 == 0 && h % 2 == 0, "Ukuran video harus genap");
    let partial = path.with_extension("part");
    let result = (|| -> anyhow::Result<()> {
        let config = EncoderConfig::new()
            .bitrate(BitRate::from_bps(w * h * 5))
            .max_frame_rate(FrameRate::from_hz(FPS as f32))
            .rate_control_mode(RateControlMode::Quality)
            .skip_frames(false)
            .intra_frame_period(IntraFramePeriod::from_num_frames(FPS))
            .vui(VuiConfig::bt601());
        let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)?;
        let background = backdrop.canvas([w, h]);
        let out = std::io::BufWriter::new(std::fs::File::create(&partial)?);
        let brand = |name: &str| name.parse::<mp4::FourCC>().map_err(anyhow::Error::from);
        let mut writer = mp4::Mp4Writer::write_start(
            out,
            &mp4::Mp4Config {
                major_brand: brand("isom")?,
                minor_version: 512,
                compatible_brands: vec![
                    brand("isom")?,
                    brand("iso2")?,
                    brand("avc1")?,
                    brand("mp41")?,
                ],
                timescale: FPS * TICK,
            },
        )?;
        let mut written = 0;
        for frame in frames.into_iter().take(count as usize) {
            anyhow::ensure!(frame.dimensions() == (w, h), "Ukuran bingkai tidak sesuai");
            let rgb = over(&background, &frame);
            let source = RgbSliceU8::new(rgb.as_raw(), (w as usize, h as usize));
            let bits = encoder.encode(&YUVBuffer::from_rgb8_source(source))?;
            let sync = matches!(bits.frame_type(), FrameType::IDR | FrameType::I);
            let stream = bits.to_vec();
            let (mut sps, mut pps, mut data) = (None, None, Vec::new());
            for nal in nal_units(&stream) {
                match nal[0] & 0x1f {
                    7 => sps = Some(nal.to_vec()),
                    8 => pps = Some(nal.to_vec()),
                    _ => {
                        data.extend_from_slice(&u32::try_from(nal.len())?.to_be_bytes());
                        data.extend_from_slice(nal);
                    }
                }
            }
            if written == 0 {
                writer.add_track(&mp4::TrackConfig {
                    track_type: mp4::TrackType::Video,
                    timescale: FPS * TICK,
                    language: "und".into(),
                    media_conf: mp4::MediaConfig::AvcConfig(mp4::AvcConfig {
                        width: u16::try_from(w)?,
                        height: u16::try_from(h)?,
                        seq_param_set: sps.context("Enkoder tidak memberi SPS")?,
                        pic_param_set: pps.context("Enkoder tidak memberi PPS")?,
                    }),
                })?;
            }
            writer.write_sample(
                1,
                &mp4::Mp4Sample {
                    start_time: u64::from(written) * u64::from(TICK),
                    duration: TICK,
                    rendering_offset: 0,
                    is_sync: sync,
                    bytes: data.into(),
                },
            )?;
            written += 1;
        }
        anyhow::ensure!(written == count, "Video dibatalkan");
        writer.write_end()?;
        writer.into_writer().into_inner()?.sync_all()?;
        std::fs::rename(&partial, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

struct Job {
    data: StudioData,
    motion: Motion,
    size: [u32; 2],
    count: u32,
    rendered: u32,
    /// Bingkai yang menunggu enkoder.
    waiting: Option<RgbaImage>,
    send: Option<mpsc::SyncSender<RgbaImage>>,
    done: mpsc::Receiver<Result<String, String>>,
    started: Instant,
    loaded: bool,
}

/// Pratinjau berjalan di layar dengan ukuran sepertiga; tidak menulis file.
struct Preview {
    data: StudioData,
    started: Option<Instant>,
    /// Latar yang sudah disiapkan: (ukuran, gambar, warna) dan hasilnya.
    background: Option<([u32; 2], usize, [u8; 3], RgbImage)>,
    texture: Option<egui::TextureHandle>,
}

/// Kamera animasi `motion` pada waktu `t` untuk bingkai berukuran `size`.
fn frame_camera(motion: Motion, size: [u32; 2], t: f32) -> impl FnOnce(&ModelView) -> Camera {
    move |model: &ModelView| {
        let mut base = Camera {
            pitch: 0.05,
            ..Camera::default()
        };
        let mut height = 700.0;
        if let Some((lo, hi)) = model.bounds() {
            base.fit_turning(lo, hi, size[0] as f32 / size[1] as f32);
            height = hi[1] - lo[1];
        }
        motion.camera(base, height, t)
    }
}

pub struct Video {
    background: Background,
    preview: Option<Preview>,
    model: ModelView,
    view: View3d,
    motion: Motion,
    size: usize,
    seconds: u32,
    project: usize,
    job: Option<Job>,
    pub message: String,
}

impl Video {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            background: Background::open(folder),
            preview: None,
            model: ModelView::default(),
            view: View3d::default(),
            motion: Motion::Turntable,
            size: 0,
            seconds: 8,
            project: 0,
            job: None,
            message: String::new(),
        }
    }

    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    fn stop_preview(&mut self) {
        self.preview = None;
        if self.job.is_none() {
            self.model.clear();
        }
    }

    /// Isi tengah layar selama pratinjau.
    pub fn stage(&mut self, ui: &mut egui::Ui, studio: &Studio) {
        let Some(preview) = &mut self.preview else {
            return;
        };
        let size = SIZES[self.size].0;
        if preview.started.is_none() && self.model.empty() && !self.model.loading() {
            match studio.source(&preview.data) {
                Ok(source) => self.model.load(
                    ui.ctx(),
                    source.model,
                    source.maps,
                    Some(source.cache),
                    source.fit,
                ),
                Err(e) => {
                    self.message = format!("{e:#}");
                    self.preview = None;
                    return;
                }
            }
        }
        self.model.set_color(preview.data.color);
        self.model.set_catalog(studio.catalog());
        self.model.set_material(preview.data.material.clone());
        self.model.set_artwork(preview.data.artwork.as_ref());
        self.model.set_stickers(&preview.data.stickers);
        let length = f64::from(self.seconds);
        let elapsed = preview.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        let t = (elapsed % length / length) as f32;
        let camera = frame_camera(self.motion, size, t);
        let small = size.map(|v| v / 3);
        match self
            .view
            .render_frame(ui.ctx(), &mut self.model, small, camera)
        {
            None => {
                ui.centered_and_justified(|ui| ui.spinner());
            }
            Some(Err(e)) => {
                self.message = e;
                self.stop_preview();
                return;
            }
            Some(Ok(frame)) => {
                preview.started.get_or_insert_with(Instant::now);
                let actual = [frame.width(), frame.height()];
                let picture = self
                    .background
                    .picture
                    .as_ref()
                    .map_or(0, |p| Arc::as_ptr(p) as usize);
                let key = (actual, picture, self.background.color);
                let stale = preview
                    .background
                    .as_ref()
                    .is_none_or(|b| (b.0, b.1, b.2) != key);
                if stale {
                    let canvas = self.background.backdrop().canvas(actual);
                    preview.background = Some((key.0, key.1, key.2, canvas));
                }
                if let Some((.., canvas)) = &preview.background {
                    let shown = over(canvas, &frame);
                    let pixels =
                        egui::ColorImage::from_rgb(actual.map(|v| v as usize), shown.as_raw());
                    match &mut preview.texture {
                        Some(texture) => texture.set(pixels, Default::default()),
                        None => {
                            preview.texture = Some(ui.ctx().load_texture(
                                "pratinjau-video",
                                pixels,
                                Default::default(),
                            ));
                        }
                    }
                }
            }
        }
        if let Some(texture) = &preview.texture {
            let area = ui.available_rect_before_wrap().shrink(16.0);
            let actual = texture.size_vec2();
            let scale = (area.width() / actual.x).min(area.height() / actual.y);
            let rect = egui::Rect::from_center_size(area.center(), actual * scale);
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), rect, uv, egui::Color32::WHITE);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(15));
    }

    fn background_controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Latar video");
        ui.horizontal(|ui| {
            let color = ui.color_edit_button_srgb(&mut self.background.color);
            if color.changed() {
                if let Err(e) = self.background.store_color() {
                    self.message = format!("Warna latar tidak tersimpan: {e}");
                }
            }
            if ui.button("Gambar latar…").clicked() {
                let file = FileDialog::new()
                    .add_filter("Gambar", &["png", "jpg", "jpeg"])
                    .pick_file();
                if let Some(path) = file {
                    if let Err(e) = self.background.set_picture(&path) {
                        self.message = format!("Latar tidak bisa dibuka: {e:#}");
                    }
                }
            }
            if self.background.picture.is_some() && ui.button("Lepas").clicked() {
                self.background.remove_picture();
            }
        });
    }
    /// Kerjakan satu bingkai per pembaruan layar.
    pub fn work(&mut self, ctx: &egui::Context, studio: &Studio) {
        let Some(job) = &mut self.job else {
            return;
        };
        if let Ok(result) = job.done.try_recv() {
            self.message = result.unwrap_or_else(|e| e);
            self.job = None;
            self.model.clear();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        if !job.loaded {
            match studio.source(&job.data) {
                Ok(source) => {
                    self.model.load(
                        ctx,
                        source.model,
                        source.maps,
                        Some(source.cache),
                        source.fit,
                    );
                    job.loaded = true;
                }
                Err(e) => {
                    self.message = format!("{e:#}");
                    self.job = None;
                    return;
                }
            }
        }
        self.model.set_color(job.data.color);
        self.model.set_catalog(studio.catalog());
        self.model.set_material(job.data.material.clone());
        self.model.set_artwork(job.data.artwork.as_ref());
        self.model.set_stickers(&job.data.stickers);
        let Some(send) = &job.send else {
            return;
        };
        if let Some(frame) = job.waiting.take() {
            match send.try_send(frame) {
                Ok(()) => job.rendered += 1,
                Err(mpsc::TrySendError::Full(frame)) => job.waiting = Some(frame),
                // Enkoder berhenti; pesannya dibaca dari `done` pada giliran berikutnya.
                Err(mpsc::TrySendError::Disconnected(_)) => job.send = None,
            }
            ctx.request_repaint();
            return;
        }
        if job.rendered >= job.count {
            job.send = None;
            return;
        }
        let (motion, [w, h]) = (job.motion, job.size);
        let t = job.rendered as f32 / job.count as f32;
        let camera = frame_camera(motion, [w, h], t);
        match self
            .view
            .render_frame(ctx, &mut self.model, job.size, camera)
        {
            None if job.rendered == 0 && job.started.elapsed() > Duration::from_secs(180) => {
                self.message = "Model terlalu lama disiapkan, video dibatalkan".into();
                self.job = None;
            }
            None => {}
            Some(Ok(frame)) => {
                job.waiting = Some(frame);
                ctx.request_repaint();
            }
            Some(Err(e)) => {
                self.message = e;
                self.job = None;
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, data: StudioData, path: PathBuf, backdrop: Backdrop) {
        let size = SIZES[self.size].0;
        let count = self.seconds * FPS;
        let (send, frames) = mpsc::sync_channel(2);
        let (report, done) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = encode(&path, size, &backdrop, frames, count)
                .map(|()| format!("Video tersimpan: {}", path.display()))
                .map_err(|e| format!("Gagal membuat video: {e:#}"));
            if let Err(e) = &result {
                log::error!("{e}");
            }
            let _ = report.send(result);
            ctx.request_repaint();
        });
        self.message.clear();
        self.preview = None;
        self.model.clear();
        self.job = Some(Job {
            data,
            motion: self.motion,
            size,
            count,
            rendered: 0,
            waiting: None,
            send: Some(send),
            done,
            started: Instant::now(),
            loaded: false,
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, open: &[(String, &StudioData)]) {
        if let Some(job) = &self.job {
            let done = job.rendered as f32 / job.count as f32;
            let text = format!("Bingkai {} dari {}", job.rendered, job.count);
            ui.add(egui::ProgressBar::new(done).text(text));
            if ui.button("Batalkan video").clicked() {
                // Saluran ditutup sebelum lengkap: enkoder membuang file sementaranya.
                self.job = None;
                self.model.clear();
                self.message = "Video dibatalkan".into();
            }
            return;
        }
        if open.is_empty() {
            widgets::muted(ui, "Buka project 3D di tab untuk dibuatkan video.");
        } else {
            self.project = self.project.min(open.len() - 1);
            let project = egui::ComboBox::from_label("Project").show_index(
                ui,
                &mut self.project,
                open.len(),
                |i| open[i].0.clone(),
            );
            if project.changed() {
                self.stop_preview();
            }
            egui::ComboBox::from_label("Animasi")
                .selected_text(self.motion.label())
                .show_ui(ui, |ui| {
                    for motion in Motion::ALL {
                        ui.selectable_value(&mut self.motion, motion, motion.label());
                    }
                });
            egui::ComboBox::from_label("Ukuran")
                .show_index(ui, &mut self.size, SIZES.len(), |i| SIZES[i].1);
            ui.add(egui::Slider::new(&mut self.seconds, 4..=20).text("Durasi (detik)"));
            self.background_controls(ui);
            widgets::muted(ui, "30 fps · tanpa catatan dan bayangan.");
            if self.preview.is_some() {
                if ui.button("■ Tutup pratinjau").clicked() {
                    self.stop_preview();
                }
            } else if ui.button("▶ Pratinjau").clicked() {
                self.message.clear();
                self.preview = Some(Preview {
                    data: open[self.project].1.clone(),
                    started: None,
                    background: None,
                    texture: None,
                });
            }
            if ui.button("Simpan video MP4…").clicked() {
                let path = FileDialog::new()
                    .add_filter("MP4", &["mp4"])
                    .set_file_name("turntable.mp4")
                    .save_file();
                if let Some(mut path) = path {
                    if !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
                    {
                        path.as_mut_os_string().push(".mp4");
                    }
                    let data = open[self.project].1.clone();
                    let backdrop = self.background.backdrop();
                    self.start(ui.ctx(), data, path, backdrop);
                }
            }
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_motion_loops_and_turntable_turns_once() {
        let base = Camera::default();
        for motion in Motion::ALL {
            let (a, b) = (
                motion.camera(base, 700.0, 0.0),
                motion.camera(base, 700.0, 1.0),
            );
            let turn = (b.yaw - a.yaw).rem_euclid(TAU);
            assert!(turn.min(TAU - turn) < 1e-4, "{motion:?}");
            assert!((a.distance - b.distance).abs() < 0.1, "{motion:?}");
            assert!((a.target[1] - b.target[1]).abs() < 0.1, "{motion:?}");
        }
        let quarter = Motion::Turntable.camera(base, 700.0, 0.25);
        assert!((quarter.yaw - TAU / 4.0).abs() < 1e-5);
        assert!(Motion::Zoom.camera(base, 700.0, 0.5).distance < base.distance * 0.6);
    }

    #[test]
    fn writes_a_readable_mp4_and_leaves_nothing_when_cancelled() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("uji.mp4");
        let size = [1080, 1920];
        let backdrop = Backdrop::Color([200, 30, 30]);
        let frames = |n: u32| {
            (0..n).map(|i| {
                RgbaImage::from_fn(1080, 1920, |x, _| {
                    image::Rgba([0, 120, 0, if x < 40 * i + 40 { 255 } else { 0 }])
                })
            })
        };
        encode(&path, size, &backdrop, frames(3), 3).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let length = file.metadata().unwrap().len();
        let mut video = mp4::Mp4Reader::read_header(file, length).unwrap();
        let track = &video.tracks()[&1];
        assert_eq!((track.width(), track.height()), (1080, 1920));
        assert_eq!(video.sample_count(1).unwrap(), 3);
        assert!(video.read_sample(1, 1).unwrap().unwrap().is_sync);

        let cancelled = folder.path().join("batal.mp4");
        assert!(encode(&cancelled, size, &backdrop, frames(2), 3).is_err());
        assert!(!cancelled.exists() && !cancelled.with_extension("part").exists());
    }
}
