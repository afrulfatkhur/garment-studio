#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Titik masuk: folder data, logging, satu instance, lalu jendela.
mod admin;
mod app;
mod canvas;
mod compose;
mod design;
mod draw;
mod export;
mod fabrics;
mod gate;
mod icons;
mod logging;
mod model;
mod poses;
mod projects;
mod shell;
mod status_bar;
mod stickers;
mod studio;
mod templates;
mod texture;
mod theme;
mod toolbar;
mod transform;
mod uvexport;
mod video;
mod view3d;
mod viewer;
mod welcome;
mod widgets;

use anyhow::{Context as _, Result};
use eframe::egui;

/// Jendela pemberitahuan untuk keadaan ketika aplikasi utama tidak bisa dibuka.
struct Notice(String);

impl eframe::App for Notice {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label(&self.0);
            if ui.button("Tutup").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

type Build = Box<dyn FnOnce(&egui::Context) -> Result<Box<dyn eframe::App>>>;

fn notice(size: [f32; 2], text: String) -> Result<()> {
    window(size, Box::new(move |_| Ok(Box::new(Notice(text)))))
}

fn window(size: [f32; 2], build: Build) -> Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([1120.0, 720.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(widgets::LOGO).map_err(anyhow::Error::from)?,
            ),
        ..Default::default()
    };
    eframe::run_native(
        "Garment Studio",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            if let Some(state) = cc.wgpu_render_state.clone() {
                view3d::install(&cc.egui_ctx, state);
            }
            Ok(build(&cc.egui_ctx)?)
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

fn run() -> Result<()> {
    let dirs = directories::ProjectDirs::from("", "", "GarmentStudio")
        .context("Folder data aplikasi tidak ditemukan")?;
    let data = dirs.data_dir();
    std::fs::create_dir_all(data).context("Folder data aplikasi tidak bisa dibuat")?;
    let Some(_instance) = garment_core::try_lock(&data.join("instance.lock"))? else {
        let text = "Garment Studio sudah terbuka. Gunakan jendela yang sedang berjalan.";
        return notice([460.0, 120.0], text.into());
    };
    logging::init(data)?;
    log::info!("Mulai, versi {}", env!("CARGO_PKG_VERSION"));
    let data = data.to_path_buf();
    // Satu aplikasi untuk keduanya: selalu mulai sebagai pengguna. `--admin` hanya langsung
    // memunculkan dialog kata sandi.
    let admin = std::env::args().any(|a| a == "--admin");
    let result = window(
        [1440.0, 900.0],
        Box::new(move |ctx| Ok(Box::new(app::App::new(&data, ctx.clone(), admin)?))),
    );
    if let Err(e) = &result {
        log::error!("{e:#}");
    }
    result
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        let text = format!("Garment Studio tidak bisa dibuka.\n{e:#}");
        let _ = notice([560.0, 200.0], text);
        std::process::exit(1);
    }
}
