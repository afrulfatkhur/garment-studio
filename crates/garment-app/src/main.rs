#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Titik masuk: folder data, logging, satu instance, lalu jendela.
mod admin;
mod app;
mod canvas;
mod logging;
mod templates;
mod viewer;

use anyhow::{Context as _, Result};
use eframe::egui::{self, Color32};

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
            .with_min_inner_size([1120.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Garment Studio",
        options,
        Box::new(|cc| {
            let mut v = egui::Visuals::light();
            v.override_text_color = Some(Color32::from_rgb(45, 48, 54));
            v.selection.bg_fill = Color32::from_rgb(211, 228, 247);
            v.panel_fill = Color32::from_rgb(250, 251, 253);
            v.window_fill = Color32::from_rgb(255, 255, 255);
            v.extreme_bg_color = Color32::from_rgb(242, 245, 249);
            v.faint_bg_color = Color32::from_rgb(247, 249, 252);
            v.widgets.noninteractive.bg_fill = Color32::from_rgb(247, 249, 252);
            v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(65, 76, 90);
            v.widgets.inactive.bg_fill = Color32::from_rgb(238, 242, 247);
            v.widgets.hovered.bg_fill = Color32::from_rgb(225, 235, 247);
            v.widgets.active.bg_fill = Color32::from_rgb(207, 225, 245);
            cc.egui_ctx.set_visuals(v);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = egui::vec2(9.0, 9.0);
                s.spacing.button_padding = egui::vec2(12.0, 7.0);
                s.spacing.window_margin = egui::Margin::same(14);
            });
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
    // Memisahkan Pattern Designer dari pengguna biasa; ini bukan pengamanan.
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
