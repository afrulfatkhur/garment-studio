//! Tampilan dan interaksi. Aturan penyimpanan ada di `garment_core::Session`.
use crate::{
    admin::Admin,
    export::Export,
    fabrics::FabricScreen,
    gate::{Gate, Outcome},
    icons::Icon,
    projects,
    shell::{self, Command, TabCommand},
    status_bar,
    studio::{Canvases, Go, Studio},
    templates, theme,
    toolbar::{self, item},
    viewer::Viewer,
    welcome, widgets,
};
use anyhow::{Context as _, Result};
use eframe::egui::{self, RichText};
use garment_core::{
    duplicate_file, file_name_for, history::History, load, rename_file, studio::Preview,
    studio::StudioData, templates::Role, AdminLock, Autosaver, Pending, Recent, Recovery, Session,
};
use garment_mesh::camera::View;
use garment_pattern::{Library, Template};
use rfd::FileDialog;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const AUTOSAVE: Duration = Duration::from_secs(30);

/// Tujuan setelah project aktif ditutup.
#[derive(Clone)]
enum Next {
    Home,
    Library,
    Wizard,
    Studio,
    Import,
    Projects,
    Export,
    Fabrics,
    /// Tutup project aktif.
    Close,
    NewStudio(Box<StudioData>),
    /// Buka cadangan `.bak` dari file yang rusak.
    Backup(PathBuf),
    Templates,
    Designer,
    New,
    FromTemplate(Box<Template>),
    Open(PathBuf),
    Quit,
}

enum Ask {
    Close(Next),
    Delete,
    Discard(Box<Pending>),
    LeaveDesigner(Next),
    /// Ganti nama project pada tab aktif.
    RenameTab(String),
    Rename(PathBuf, String),
    DeleteFile(PathBuf),
    Backup(PathBuf, String),
}

/// Tab project yang tidak aktif, berikut riwayat urungkan tampilannya.
struct Parked {
    key: u64,
    session: Session,
    viewer: Viewer,
}

enum Action {
    Switch(Next),
    Tab(u64),
    CloseTab(u64),
    ImportPdf,
    Browse,
    Save,
    SaveAs,
    Duplicate,
    Ask(Ask),
    Restore(Pending),
    Ignore(Pending),
    Forget(PathBuf),
    DuplicateFile(PathBuf),
    ImportDesign,
    ExportGuide(bool),
    Undo(bool),
    TabMenu(u64, shell::TabCommand),
}

/// Buka folder yang memuat file project.
fn reveal(path: &Path) -> Result<()> {
    let mut command = if cfg!(windows) {
        let mut argument = std::ffi::OsString::from("/select,");
        argument.push(path);
        let mut c = std::process::Command::new("explorer");
        c.arg(argument);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    command.spawn().context("Folder tidak bisa dibuka")?;
    Ok(())
}

/// Tab dokumen di atas ruang kerja; dibuat setelah panel samping agar selebar kanvas.
fn document_tabs(
    ctx: &egui::Context,
    screens: &[(Screen, String, bool)],
    documents: &[shell::Document],
) -> Option<Action> {
    if screens.is_empty() && documents.is_empty() {
        return None;
    }
    let mut action = None;
    egui::TopBottomPanel::top("tabs")
        .frame(toolbar::frame(ctx).inner_margin(egui::Margin::symmetric(2, 0)))
        .show(ctx, |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tab) = shell::tabs(ui, screens, documents) {
                        action = Some(match tab {
                            shell::Tab::Document(key) => Action::Tab(key),
                            shell::Tab::NewDocument => Action::Switch(Next::Library),
                            shell::Tab::Screen(_) => Action::Switch(Next::Wizard),
                            shell::Tab::Menu(key, c) => Action::TabMenu(key, c),
                        });
                    }
                });
            });
        });
    action
}

/// Menu klik kanan pada tampilan 2D dan 3D. Menyeret dengan tombol kanan tetap menggeser.
fn canvas_menu(
    studio: &mut Studio,
    areas: Canvases,
    data: &mut StudioData,
    (undo, redo): (bool, bool),
) -> Option<Action> {
    let mut action = None;
    let loaded = studio.can_fill(Go::Studio);
    for (response, flat) in [(areas.flat, true), (areas.model, false)] {
        let Some(response) = response else { continue };
        response.context_menu(|ui| {
            // Cukup lebar agar label terpanjang dan shortcutnya tetap satu baris.
            ui.set_min_width(290.0);
            let mut entry = |ui: &mut egui::Ui, on, label: &str, keys: &str, chosen: Action| {
                if widgets::menu_item(ui, on, label, keys) {
                    action = Some(chosen);
                }
            };
            entry(ui, undo, "Urungkan", "Ctrl+Z", Action::Undo(true));
            entry(ui, redo, "Ulangi", "Ctrl+Y", Action::Undo(false));
            ui.separator();
            if flat {
                if widgets::menu_item(ui, true, "Paskan ke layar", "F") {
                    studio.fit_flat();
                }
                studio.sticker_menu(ui, data);
            } else {
                if widgets::menu_item(ui, true, "Paskan model ke layar", "F") {
                    studio.fit_model();
                }
                if widgets::menu_item(ui, true, "Atur ulang kamera", "R") {
                    studio.reset_camera();
                }
                ui.separator();
                let (main, more) = crate::studio::LOOKS.split_at(4);
                for (&(view, label), key) in main.iter().zip(1..) {
                    if widgets::menu_item(ui, true, label, &key.to_string()) {
                        studio.look(Go::Studio, view);
                    }
                }
                ui.menu_button("Sudut 3/4 dan atas", |ui| {
                    for (&(view, label), key) in more.iter().zip(main.len() + 1..) {
                        if widgets::menu_item(ui, true, label, &key.to_string()) {
                            studio.look(Go::Studio, view);
                        }
                    }
                });
            }
            ui.separator();
            let design = if data.artwork.is_some() {
                "Ganti desain…"
            } else {
                "Impor desain…"
            };
            entry(ui, loaded, design, "Ctrl+I", Action::ImportDesign);
            if data.artwork.is_some()
                && widgets::menu_item(ui, true, "Lepas desain", "Ctrl+Shift+I")
            {
                data.artwork = None;
            }
            entry(
                ui,
                loaded,
                "Ekspor panduan UV (PDF)…",
                "Ctrl+E",
                Action::ExportGuide(true),
            );
            entry(
                ui,
                true,
                "Ekspor gambar (JPEG/PNG)…",
                "Ctrl+Shift+E",
                Action::Switch(Next::Export),
            );
            ui.separator();
            entry(ui, true, "Simpan", "Ctrl+S", Action::Save);
        });
    }
    action
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Library,
    Wizard,
    Studio,
    Projects,
    Templates,
    Designer,
    Export,
    Fabrics,
}

pub struct App {
    projects_folder: PathBuf,
    rows: projects::Rows,
    library: Library,
    studio: Studio,
    export: Export,
    fabric_screen: FabricScreen,
    /// Alat Geser aktif pada kanvas 3D.
    pan_3d: bool,
    screen: Screen,
    viewer: Viewer,
    /// Template yang sedang dilihat tanpa membuat project.
    preview: Option<Template>,
    /// `Some` selama mode admin.
    admin: Option<Admin>,
    lock: AdminLock,
    /// Dialog kata sandi yang sedang terbuka.
    gate: Option<Gate>,
    recent: Recent,
    autosave: Autosaver,
    /// Recovery yang diabaikan selama jendela ini terbuka. Filenya tidak disentuh.
    ignored: HashSet<PathBuf>,
    pending: Vec<Pending>,
    /// Project pada tab aktif.
    session: Option<Session>,
    parked: Vec<Parked>,
    /// Urutan tab, termasuk yang aktif.
    order: Vec<u64>,
    active: u64,
    /// Riwayat urungkan per project 3D yang terbuka (kunci: id project).
    history: std::collections::HashMap<String, History>,
    ask: Option<Ask>,
    message: String,
    quitting: bool,
    /// Pesan galat terakhir; dipakai untuk memberi ikon galat di status bar.
    last_error: Option<String>,
    save_failed: bool,
    theme_file: PathBuf,
    settings_open: bool,
    panel_open: bool,
    /// Tab yang masih antre ditutup ("Tutup semua" / "Tutup yang lain").
    closing: Vec<u64>,
    templates: templates::Filter,
    recent_query: String,
    recent_by_name: bool,
    new_project_open: bool,
    new_project_name: String,
    new_project_error: Option<String>,
}

fn dialog(folder: &Path, name: &str) -> FileDialog {
    FileDialog::new()
        .add_filter("Garment Studio", &["gstudio"])
        .set_directory(folder)
        .set_file_name(name)
}

impl App {
    pub fn new(data: &Path, ctx: egui::Context, admin: bool) -> Result<Self> {
        let folder = data.join("recovery");
        log::info!("Folder recovery: {}", folder.display());
        let recovery = Recovery::start(&folder).context("Folder recovery tidak bisa disiapkan")?;
        let (recent, warning) = Recent::open_or_repair(&data.join("recent.db"))?;
        let pending = recovery.pending();
        for p in &pending {
            log::info!("Recovery ditemukan: {}", p.base.display());
        }
        let ctx_theme = ctx.clone();
        let autosave = Autosaver::start(recovery, AUTOSAVE, move || ctx.request_repaint())?;
        let (library, library_warning) = Library::open_or_repair(&data.join("patterns.db"))?;
        let message = [warning, library_warning]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let theme_file = data.join("theme.txt");
        let projects_folder = data.join("Projects");
        std::fs::create_dir_all(&projects_folder).context("Folder Projects tidak bisa dibuat")?;
        // Tanpa pilihan tersimpan, ruang kerja gelap.
        ctx_theme.set_theme(if theme_file.exists() {
            theme::load(&theme_file)
        } else {
            egui::ThemePreference::Dark
        });
        Ok(Self {
            theme_file,
            last_error: None,
            save_failed: false,
            settings_open: false,
            panel_open: true,
            closing: Vec::new(),
            templates: templates::Filter::default(),
            recent_query: String::new(),
            recent_by_name: false,
            new_project_open: false,
            new_project_name: String::new(),
            new_project_error: None,
            projects_folder,
            rows: projects::Rows::default(),
            library,
            studio: Studio::new(data, Role::User),
            export: Export::new(data),
            fabric_screen: FabricScreen::default(),
            pan_3d: false,
            screen: Screen::Home,
            viewer: Viewer::default(),
            preview: None,
            admin: None,
            lock: AdminLock::new(data),
            gate: admin.then(Gate::default),
            pending,
            recent,
            autosave,
            ignored: HashSet::new(),
            session: None,
            parked: Vec::new(),
            order: Vec::new(),
            active: 0,
            history: Default::default(),
            ask: None,
            message,
            quitting: false,
        })
    }

    fn report(&mut self, result: Result<()>) {
        if let Err(e) = result {
            log::error!("{e:#}");
            self.message = format!("{e:#}");
            self.last_error = Some(self.message.clone());
        }
    }

    fn new_project_modal(&mut self, ctx: &egui::Context) {
        if !self.new_project_open {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        widgets::modal(ctx, "new-project").show(ctx, |ui| {
            ui.set_width(390.0);
            widgets::title(ui, "Project baru");
            widgets::muted(
                ui,
                "Beri nama project, lalu pilih pola dari pustaka di editor.",
            );
            ui.add_space(8.0);
            let name = ui.label("Nama project");
            ui.add(
                egui::TextEdit::singleline(&mut self.new_project_name).desired_width(f32::INFINITY),
            )
            .labelled_by(name.id);
            if let Some(error) = &self.new_project_error {
                widgets::note(ui, Icon::Alert, error, theme::palette(ui).error);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                cancel = ui.button("Batal").clicked();
                create = widgets::primary(ui, Icon::New, "Buat project", true).clicked();
            });
        });
        if cancel {
            self.new_project_open = false;
            self.new_project_error = None;
        } else if create {
            let name = self.new_project_name.trim();
            if name.is_empty() {
                self.new_project_error = Some("Nama project wajib diisi.".into());
            } else {
                let mut session = Session::create();
                session.rename(name);
                self.open_tab(session);
                self.new_project_open = false;
                self.new_project_name.clear();
                self.new_project_error = None;
            }
        }
    }

    /// Peringatkan bila versi pola project tidak ada atau berbeda di library.
    /// Project tetap memakai salinannya sendiri dan tidak pernah diganti otomatis.
    fn check_pattern(&mut self) {
        let Some(project) = self.session.as_ref().map(Session::project) else {
            return;
        };
        if project.studio.is_some() {
            return;
        }
        let Some(pattern) = &project.pattern else {
            self.message = "Project ini belum memakai pola. Isinya tidak diubah.".into();
            return;
        };
        let same = self
            .library
            .get(&pattern.key())
            .is_ok_and(|e| e.is_some_and(|e| e.template == *pattern));
        if !same {
            let warning = format!(
                "Pola {} {} v{} tidak ada di library atau berbeda; project memakai salinannya sendiri.",
                pattern.name, pattern.size, pattern.version
            );
            log::warn!("{warning}");
            self.message = format!("{} {warning}", self.message).trim().into();
        }
    }

    fn refresh_pending(&mut self) {
        self.pending = self.autosave.recovery().pending();
        self.pending.retain(|p| !self.ignored.contains(&p.base));
    }

    /// Daftar terbaru hanya pelengkap: kegagalannya tidak membatalkan operasi file.
    fn remember(&mut self, path: &Path, name: &str) {
        if let Err(e) = self.recent.touch(path, name) {
            log::warn!("Daftar terbaru gagal diperbarui: {e:#}");
        }
    }

    /// `false` bila pengguna membatalkan dialog file.
    fn save(&mut self, choose: bool) -> Result<bool> {
        self.capture_preview();
        let Some(s) = &mut self.session else {
            return Ok(false);
        };
        s.validate()?;
        let target = if choose || s.path().is_none() {
            let name = file_name_for(&s.project().name);
            match dialog(&self.projects_folder, &name).save_file() {
                Some(p) => Some(p),
                None => return Ok(false),
            }
        } else {
            None
        };
        let saved = self.autosave.with(&mut self.session, |s, r| {
            s.as_mut().map(|s| s.save(target.as_deref(), r))
        });
        let Some(path) = saved.transpose()? else {
            return Ok(false);
        };
        let name = self
            .session
            .as_ref()
            .map_or_else(String::new, |s| s.project().name.clone());
        log::info!("Disimpan: {}", path.display());
        self.message = "Tersimpan".into();
        self.remember(&path, &name);
        Ok(true)
    }

    /// Gambar kecil hanya diambil saat Studio 3D tampil; selain itu yang lama dipakai.
    fn capture_preview(&mut self) {
        if self.screen != Screen::Studio {
            return;
        }
        let Some(s) = &mut self.session else { return };
        let id = s.project().id.clone();
        if let (Some(data), Some(png)) = (&mut s.project_mut().studio, self.studio.preview(&id)) {
            data.preview = Preview(Arc::new(png));
        }
    }

    fn studio_open(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.project().studio.is_some())
    }

    /// Kanvas pola tampil hanya saat tab dokumennya dibuka.
    fn pattern_open(&self) -> bool {
        self.screen == Screen::Studio && self.session.is_some() && !self.studio_open()
    }

    /// `save` yang juga mencatat kegagalan untuk indikator status.
    fn try_save(&mut self, choose: bool) -> Result<bool> {
        let result = self.save(choose);
        match &result {
            Ok(true) => self.save_failed = false,
            Ok(false) => {}
            Err(_) => self.save_failed = true,
        }
        result
    }

    fn discard(&mut self) -> Result<()> {
        self.autosave.with(&mut self.session, |s, r| {
            s.take().map_or(Ok(()), |s| s.discard(r))
        })
    }

    /// Lanjut ke tujuan. Untuk `Close` dan `Quit`, tab aktif sudah disimpan atau boleh dibuang.
    fn go(&mut self, ctx: &egui::Context, next: Next) -> Result<()> {
        self.message.clear();
        self.preview = None;
        if let Some(admin) = &mut self.admin {
            admin.discard();
        }
        match next {
            Next::Home => self.screen = Screen::Home,
            Next::Library => self.screen = Screen::Library,
            Next::Wizard => self.screen = Screen::Wizard,
            Next::Studio => {
                let key = if self.order.contains(&self.active) {
                    Some(self.active)
                } else {
                    self.order.last().copied()
                };
                if let Some(key) = key {
                    self.activate(key);
                }
                self.screen = Screen::Studio;
            }
            Next::Projects => self.screen = Screen::Projects,
            Next::Fabrics => self.screen = Screen::Fabrics,
            Next::Export => {
                // Model studio dilepas agar render ekspor tidak memakai memori ganda.
                self.studio.detach();
                self.export.restore_background(ctx);
                self.screen = Screen::Export;
            }
            Next::Import => {
                self.studio.start_import();
                self.screen = Screen::Wizard;
            }
            // Layar lama memakai kanvasnya sendiri, jadi tab aktif dilepas dulu.
            Next::Templates => {
                self.park();
                self.screen = Screen::Templates;
            }
            Next::Designer => {
                self.park();
                self.screen = Screen::Designer;
            }
            Next::Close => self.close_active()?,
            Next::Quit => {
                // Tab yang ditanyakan sudah dijawab.
                self.close_active()?;
                if self.quit()? {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Next::NewStudio(data) => {
                let name = data.template_name.clone();
                self.open_tab(Session::studio(&name, *data));
            }
            Next::Backup(path) => {
                let session = Session::open_backup(&path)?;
                self.add(session)?;
                self.message = "Cadangan dibuka. Simpan ke file baru untuk mempertahankan.".into();
            }
            Next::New => {
                self.new_project_open = true;
                self.new_project_error = None;
            }
            Next::FromTemplate(t) => self.open_tab(Session::from_template(*t)),
            Next::Open(path) => {
                if let Some(key) = self.tab_of(|s| s.path() == Some(path.as_path())) {
                    self.activate(key);
                    self.screen = Screen::Studio;
                    return Ok(());
                }
                let session = Session::open(&path)?;
                self.remember(&path, &session.project().name.clone());
                self.add(session)?;
                self.check_pattern();
            }
        }
        Ok(())
    }

    /// Tab baru untuk project dari disk. Dua tab tidak boleh berbagi ID, karena recovery
    /// disimpan per ID.
    fn add(&mut self, session: Session) -> Result<()> {
        let id = session.project().id.clone();
        if let Some(key) = self.tab_of(|s| s.project().id == id) {
            self.activate(key);
            self.screen = Screen::Studio;
            anyhow::bail!(
                "File ini salinan dari project yang sedang terbuka. Tutup tab itu dulu, \
                 atau buat salinan lewat tombol Duplikat."
            );
        }
        self.open_tab(session);
        Ok(())
    }

    fn screen_for_session(&mut self) {
        if self.session.is_some() {
            self.screen = Screen::Studio;
        }
    }

    /// Pindahkan tab aktif ke belakang.
    fn park(&mut self) {
        if let Some(session) = self.session.take() {
            self.parked.push(Parked {
                key: self.active,
                session,
                viewer: std::mem::take(&mut self.viewer),
            });
        }
        self.autosave.park(self.parked.iter().map(|p| &p.session));
    }

    fn activate(&mut self, key: u64) {
        if self.session.is_some() && self.active == key {
            return;
        }
        let Some(index) = self.parked.iter().position(|p| p.key == key) else {
            return;
        };
        self.park();
        let tab = self.parked.remove(index);
        (self.session, self.viewer, self.active) = (Some(tab.session), tab.viewer, tab.key);
        self.autosave.park(self.parked.iter().map(|p| &p.session));
        self.autosave.sync(&mut self.session);
        self.save_failed = false;
    }

    fn open_tab(&mut self, session: Session) {
        self.park();
        self.active = self.order.iter().max().map_or(1, |k| k + 1);
        self.order.push(self.active);
        self.session = Some(session);
        self.viewer = Viewer::default();
        self.screen = Screen::Studio;
        self.save_failed = false;
    }

    /// Hapus tab aktif yang sesinya sudah ditutup, lalu aktifkan tetangganya.
    fn drop_tab(&mut self) {
        let Some(index) = self.order.iter().position(|&k| k == self.active) else {
            return;
        };
        self.order.remove(index);
        self.viewer = Viewer::default();
        self.studio.detach();
        let next = self.order.get(index.saturating_sub(1)).copied();
        match next {
            Some(key) => self.activate(key),
            None => self.screen = Screen::Home,
        }
    }

    fn close_active(&mut self) -> Result<()> {
        if let Some(s) = &self.session {
            let id = s.project().id.clone();
            self.discard()?;
            self.history.remove(&id);
            self.drop_tab();
        }
        Ok(())
    }

    /// Key tab pertama yang belum disimpan.
    fn dirty_tab(&self) -> Option<u64> {
        if self.session.as_ref().is_some_and(Session::is_dirty) {
            return Some(self.active);
        }
        self.parked
            .iter()
            .find(|p| p.session.is_dirty())
            .map(|p| p.key)
    }

    /// Keluar; `false` bila masih ada tab yang harus ditanyakan dulu.
    fn quit(&mut self) -> Result<bool> {
        if let Some(key) = self.dirty_tab() {
            self.activate(key);
            self.screen = Screen::Studio;
            self.ask = Some(Ask::Close(Next::Quit));
            return Ok(false);
        }
        while self.session.is_some() {
            self.close_active()?;
        }
        Ok(true)
    }

    /// Tab yang sudah memuat file ini.
    fn tab_of(&self, matches: impl Fn(&Session) -> bool) -> Option<u64> {
        if self.session.as_ref().is_some_and(&matches) {
            return Some(self.active);
        }
        self.parked
            .iter()
            .find(|p| matches(&p.session))
            .map(|p| p.key)
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) -> Result<()> {
        match action {
            Action::Switch(next) => {
                // Validasi dulu agar file rusak langsung ditawari cadangannya.
                if let Next::Open(path) = &next {
                    if let Err(e) = load(path) {
                        if load(&path.with_extension("gstudio.bak")).is_err() {
                            return Err(e);
                        }
                        self.ask = Some(Ask::Backup(path.clone(), format!("{e:#}")));
                        return Ok(());
                    }
                }
                if self.admin.as_ref().is_some_and(Admin::is_dirty) {
                    self.ask = Some(Ask::LeaveDesigner(next));
                } else if matches!(next, Next::Close)
                    && self.session.as_ref().is_some_and(Session::is_dirty)
                {
                    self.ask = Some(Ask::Close(next));
                } else if matches!(next, Next::Quit) {
                    if self.quit()? {
                        self.quitting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    self.go(ctx, next)?;
                }
            }
            Action::Tab(key) => {
                if self.admin.as_ref().is_some_and(Admin::is_dirty) {
                    self.ask = Some(Ask::LeaveDesigner(Next::Studio));
                    return Ok(());
                }
                self.preview = None;
                self.activate(key);
                self.screen = Screen::Studio;
            }
            Action::CloseTab(key) => {
                self.act(ctx, Action::Tab(key))?;
                if self.ask.is_none() {
                    self.act(ctx, Action::Switch(Next::Close))?;
                }
            }
            Action::TabMenu(key, command) => self.tab_command(ctx, key, command)?,
            Action::ImportPdf => {
                if self.session.is_none() && self.screen == Screen::Designer {
                    if let Some(admin) = &mut self.admin {
                        admin.choose_pdf();
                    }
                }
            }
            Action::Browse => {
                if let Some(path) = dialog(&self.projects_folder, "").pick_file() {
                    self.act(ctx, Action::Switch(Next::Open(path)))?;
                }
            }
            Action::Save => {
                self.try_save(false)?;
            }
            Action::SaveAs => {
                self.try_save(true)?;
            }
            Action::Duplicate => {
                self.capture_preview();
                let Some(s) = &self.session else {
                    return Ok(());
                };
                s.validate()?;
                let suggested = file_name_for(&format!("{} (salinan)", s.project().name));
                if let Some(target) = dialog(&self.projects_folder, &suggested).save_file() {
                    let (path, copy) = s.duplicate(&target)?;
                    self.remember(&path, &copy.name);
                    self.message = "Salinan dibuat".into();
                }
            }
            Action::Ask(ask) => self.ask = Some(ask),
            Action::Restore(p) => {
                let id = p.project.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                anyhow::ensure!(
                    self.tab_of(|s| s.project().id == id).is_none(),
                    "Project ini sudah terbuka. Tutup tabnya dulu untuk memulihkan."
                );
                self.park();
                self.active = self.order.iter().max().map_or(1, |k| k + 1);
                self.autosave
                    .with(&mut self.session, |s, r| -> Result<()> {
                        *s = Some(Session::restore(r, &p)?);
                        Ok(())
                    })?;
                self.order.push(self.active);
                self.studio.detach();
                self.refresh_pending();
                self.message = if p.from_backup {
                    "Dipulihkan dari cadangan .bak. Perubahan terakhir mungkin tidak ada.".into()
                } else if p.origin.is_some()
                    && self.session.as_ref().is_some_and(|s| s.path().is_none())
                {
                    "Dipulihkan. File asal berubah atau tidak bisa diverifikasi, jadi Simpan akan meminta lokasi.".into()
                } else {
                    "Dipulihkan. Simpan untuk mempertahankan.".into()
                };
                self.screen_for_session();
                self.check_pattern();
                log::info!("Recovery dipulihkan: {}", p.base.display());
            }
            Action::Ignore(p) => {
                log::info!("Recovery diabaikan: {}", p.base.display());
                self.ignored.insert(p.base);
                self.refresh_pending();
            }
            Action::Forget(path) => self.recent.remove(&path)?,
            Action::DuplicateFile(path) => {
                let (target, copy) = duplicate_file(&path)?;
                self.remember(&target, &copy.name);
                self.message = "Salinan dibuat".into();
            }
            Action::ImportDesign => {
                if let Some(data) = self
                    .session
                    .as_mut()
                    .and_then(|s| s.project_mut().studio.as_mut())
                {
                    self.studio.pick_design(data);
                }
            }
            Action::ExportGuide(pdf) => self.studio.export_guide(pdf),
            Action::Undo(back) if self.screen == Screen::Studio && self.studio_open() => {
                let Some(project) = self.session.as_mut().map(Session::project_mut) else {
                    return Ok(());
                };
                if let Some(data) = &mut project.studio {
                    let history = self.history.entry(project.id.clone()).or_default();
                    if history.step(data, back) {
                        self.message = if back { "Diurungkan" } else { "Diulangi" }.into();
                    }
                }
            }
            Action::Undo(back) => {
                if let Some(pattern) = self
                    .session
                    .as_mut()
                    .and_then(|s| s.project_mut().pattern.as_mut())
                {
                    self.viewer.step(pattern, back);
                }
            }
        }
        Ok(())
    }

    fn tab_command(&mut self, ctx: &egui::Context, key: u64, command: TabCommand) -> Result<()> {
        match command {
            TabCommand::Close => return self.act(ctx, Action::CloseTab(key)),
            // Ditutup satu per satu agar tiap project yang berubah tetap ditanyakan.
            TabCommand::CloseOthers => {
                self.closing = self.order.iter().copied().filter(|&k| k != key).collect();
                return Ok(());
            }
            TabCommand::CloseAll => {
                self.closing = self.order.clone();
                return Ok(());
            }
            _ => {}
        }
        self.act(ctx, Action::Tab(key))?;
        if self.ask.is_some() {
            return Ok(());
        }
        match command {
            TabCommand::Save => self.act(ctx, Action::Save)?,
            TabCommand::SaveAs => self.act(ctx, Action::SaveAs)?,
            TabCommand::Duplicate => self.act(ctx, Action::Duplicate)?,
            TabCommand::Rename => {
                if let Some(s) = &self.session {
                    self.ask = Some(Ask::RenameTab(s.project().name.clone()));
                }
            }
            TabCommand::Reveal => {
                if let Some(path) = self.session.as_ref().and_then(Session::path) {
                    reveal(path)?;
                }
            }
            TabCommand::Close | TabCommand::CloseOthers | TabCommand::CloseAll => {}
        }
        Ok(())
    }

    fn close_queued(&mut self, ctx: &egui::Context) -> Result<()> {
        if self.ask.is_some() {
            return Ok(());
        }
        match self.closing.pop() {
            Some(key) if self.order.contains(&key) => {
                ctx.request_repaint();
                self.act(ctx, Action::CloseTab(key))
            }
            _ => Ok(()),
        }
    }

    /// Shortcut stiker pada tampilan 2D: salin, tempel, duplikat, hapus, batal pilih.
    fn sticker_shortcuts(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Studio || self.ask.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        let Some(data) = self
            .session
            .as_mut()
            .and_then(|s| s.project_mut().studio.as_mut())
        else {
            return;
        };
        self.studio.sticker_keys(ctx, data);
    }

    /// Shortcut butir menu klik kanan di Studio 3D.
    fn studio_shortcuts(&mut self, ctx: &egui::Context) -> Result<()> {
        use egui::{Key, Modifiers};
        let blocked = self.screen != Screen::Studio
            || !self.studio_open()
            || self.ask.is_some()
            || self.gate.is_some()
            || self.settings_open
            || self.new_project_open
            || ctx.wants_keyboard_input();
        if blocked {
            return Ok(());
        }
        let key = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        let command = Modifiers::COMMAND;
        let shift = command | Modifiers::SHIFT;
        let loaded = self.studio.can_fill(Go::Studio);
        // Shift diperiksa dulu karena `consume_key` mengabaikan shift tambahan.
        if key(shift, Key::E) {
            return self.act(ctx, Action::Switch(Next::Export));
        }
        if key(command, Key::E) && loaded {
            return self.act(ctx, Action::ExportGuide(true));
        }
        if key(shift, Key::I) {
            let data = self
                .session
                .as_mut()
                .and_then(|s| s.project_mut().studio.as_mut());
            if let Some(data) = data {
                data.artwork = None;
            }
        } else if key(command, Key::I) && loaded {
            return self.act(ctx, Action::ImportDesign);
        }
        if key(Modifiers::NONE, Key::F) {
            self.studio.fit_model();
            self.studio.fit_flat();
        }
        if key(Modifiers::NONE, Key::R) {
            self.studio.reset_camera();
        }
        let numbers = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (number, (view, _)) in numbers.into_iter().zip(crate::studio::LOOKS) {
            if key(Modifiers::NONE, number) {
                self.studio.look(Go::Studio, view);
            }
        }
        Ok(())
    }

    fn save_state(&self, ui: &mut egui::Ui) {
        let Some(session) = &self.session else { return };
        let p = theme::palette(ui);
        if let Err(e) = session.validate() {
            widgets::badge(ui, Icon::Alert, "Belum bisa disimpan", p.error)
                .on_hover_text(format!("{e:#}"));
        } else if self.save_failed {
            widgets::badge(ui, Icon::Alert, "Gagal menyimpan", p.error)
                .on_hover_text("Lihat pesan di status bar.");
        } else if session.is_dirty() {
            widgets::badge(ui, Icon::Warning, "Belum disimpan", p.warning);
            let autosave = match self.autosave.saved_seconds_ago() {
                Some(s) => format!("Autosave {s} dtk lalu"),
                None => format!("Autosave tiap {} dtk", AUTOSAVE.as_secs()),
            };
            widgets::muted(ui, autosave);
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        } else {
            widgets::badge(ui, Icon::Check, "Tersimpan", p.success);
        }
    }

    fn set_theme(&self, ctx: &egui::Context, preference: egui::ThemePreference) {
        ctx.set_theme(preference);
        ctx.request_repaint();
        theme::save(&self.theme_file, preference);
    }

    fn theme_switch(&self, ui: &mut egui::Ui) {
        let current = ui.ctx().options(|o| o.theme_preference);
        // Urutan dibalik karena diletakkan dari kanan.
        for (preference, icon, tip) in [
            (
                egui::ThemePreference::System,
                Icon::Monitor,
                "Tema: ikuti sistem",
            ),
            (egui::ThemePreference::Dark, Icon::Moon, "Tema gelap"),
            (egui::ThemePreference::Light, Icon::Sun, "Tema terang"),
        ] {
            let selected = current == preference;
            if widgets::tool_button(ui, widgets::Size::Small, icon, tip, true, selected).clicked() {
                self.set_theme(ui.ctx(), preference);
            }
        }
    }

    fn page_title(&self) -> String {
        let shown = self
            .session
            .as_ref()
            .filter(|_| self.pattern_open() || self.screen == Screen::Studio);
        match shown {
            Some(s) if s.project().name.trim().is_empty() => "(tanpa nama)".into(),
            Some(s) => s.project().name.clone(),
            None => match self.screen {
                Screen::Home => "Beranda".into(),
                Screen::Library => "Library Template".into(),
                Screen::Wizard => "Impor model".into(),
                Screen::Studio => "Studio 3D".into(),
                Screen::Projects => "Project Saya".into(),
                Screen::Templates => "Pattern Library".into(),
                Screen::Designer => "Pattern Designer".into(),
                Screen::Export => "Ekspor Gambar".into(),
                Screen::Fabrics => "Library Kain".into(),
            },
        }
    }

    fn delete_tip(&self) -> (bool, &'static str) {
        if self.session.as_ref().is_some_and(|s| s.path().is_some()) {
            (true, "Hapus project (ke Recycle Bin)")
        } else {
            (false, "Belum ada file untuk dihapus")
        }
    }

    /// Screen 3D yang memakai toolbar properti dan palet sendiri.
    fn three_d(&self) -> Option<Go> {
        if self.pattern_open() {
            return None;
        }
        match self.screen {
            Screen::Wizard => Some(Go::Wizard),
            Screen::Studio => Some(Go::Studio),
            _ => None,
        }
    }

    fn go_to(go: Go) -> Action {
        Action::Switch(match go {
            Go::Library => Next::Library,
            Go::Wizard => Next::Wizard,
            Go::Studio => Next::Studio,
        })
    }

    fn set_admin(&mut self, on: bool) {
        self.admin = on.then(Admin::default);
        self.studio
            .set_role(if on { Role::Admin } else { Role::User });
        if !on && matches!(self.screen, Screen::Designer | Screen::Fabrics) {
            self.screen = Screen::Home;
        }
        self.preview = None;
        self.fabric_screen = FabricScreen::default();
        self.message = if on {
            "Mode admin aktif".into()
        } else {
            "Kembali ke mode pengguna".into()
        };
    }

    /// Keluar mode admin ditahan selama ada kerja admin yang belum selesai.
    fn admin_busy(&self) -> bool {
        self.studio.wizard_open() || self.admin.as_ref().is_some_and(Admin::is_dirty)
    }

    fn gate(&mut self, ctx: &egui::Context) {
        let Some(gate) = &mut self.gate else {
            return;
        };
        match gate.show(ctx, &self.lock) {
            Outcome::Stay => return,
            Outcome::Cancel => {}
            Outcome::Enter => self.set_admin(true),
            Outcome::Changed => self.message = "Kata sandi admin diganti".into(),
        }
        self.gate = None;
    }

    /// (bisa urungkan, bisa ulangi) untuk kanvas yang sedang tampil.
    fn can_undo(&self) -> (bool, bool) {
        if self.pattern_open() {
            return self.viewer.can_undo();
        }
        self.session
            .as_ref()
            .filter(|_| self.screen == Screen::Studio)
            .and_then(|s| self.history.get(&s.project().id))
            .map_or((false, false), |h| (h.can_undo(), h.can_redo()))
    }

    /// Catat perubahan project 3D setelah satu tindakan selesai: tidak di tengah seretan
    /// atau saat teks sedang diketik.
    fn record_history(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input() {
            return;
        }
        let Some(project) = self.session.as_ref().map(Session::project) else {
            return;
        };
        if let Some(data) = &project.studio {
            self.history
                .entry(project.id.clone())
                .or_default()
                .observe(data);
        }
    }

    /// Ctrl+Z, Ctrl+Y, dan Ctrl+Shift+Z pada project 3D (Pattern Designer punya sendiri).
    fn undo_shortcut(&self, ctx: &egui::Context) -> Option<Action> {
        if ctx.wants_keyboard_input() || self.screen != Screen::Studio || !self.studio_open() {
            return None;
        }
        // Pengubah dibaca dari kejadian tombolnya, jadi ketukan cepat tetap terbaca.
        // Shift diperiksa dulu karena `consume_key` mengabaikan shift tambahan.
        ctx.input_mut(|i| {
            use egui::{Key, Modifiers};
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y)
            {
                Some(Action::Undo(false))
            } else if i.consume_key(Modifiers::COMMAND, Key::Z) {
                Some(Action::Undo(true))
            } else {
                None
            }
        })
    }

    fn menu(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        let open = self.session.is_some();
        let admin = self.admin.is_some();
        let studio = self.three_d() == Some(Go::Studio) && self.studio.can_fill(Go::Studio);
        let (undo, redo) = self.can_undo();
        let (can_delete, _) = self.delete_tip();
        let designer = self.session.is_none() && self.screen == Screen::Designer && admin;
        let busy = self.admin_busy();
        let (mut enter, mut leave, mut change) = (false, false, false);
        egui::TopBottomPanel::top("menu")
            .frame(toolbar::frame(ctx))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.set_min_height(22.0);
                    widgets::logo(ui, 18.0);
                    let mut entry = |ui: &mut egui::Ui, on: bool, label: &str, a: Action| {
                        let keys = match &a {
                            Action::Save => "Ctrl+S",
                            Action::SaveAs => "Ctrl+Shift+S",
                            Action::Browse => "Ctrl+O",
                            Action::Switch(Next::Library) if label.starts_with("Project") => {
                                "Ctrl+N"
                            }
                            Action::Undo(true) => "Ctrl+Z",
                            Action::Undo(false) => "Ctrl+Y",
                            Action::ImportDesign => "Ctrl+I",
                            Action::ExportGuide(true) => "Ctrl+E",
                            Action::Switch(Next::Export) => "Ctrl+Shift+E",
                            _ => "",
                        };
                        if widgets::menu_item(ui, on, label, keys) {
                            action = Some(a);
                        }
                    };
                    ui.menu_button("Berkas", |ui| {
                        entry(ui, true, "Beranda", Action::Switch(Next::Home));
                        entry(ui, true, "Project Saya", Action::Switch(Next::Projects));
                        ui.separator();
                        entry(ui, true, "Project 3D baru…", Action::Switch(Next::Library));
                        entry(ui, true, "Project pola baru", Action::Switch(Next::New));
                        entry(ui, true, "Buka project…", Action::Browse);
                        ui.separator();
                        entry(ui, open, "Simpan", Action::Save);
                        entry(ui, open, "Simpan sebagai…", Action::SaveAs);
                        entry(ui, open, "Duplikat project…", Action::Duplicate);
                        entry(ui, can_delete, "Hapus project", Action::Ask(Ask::Delete));
                        entry(ui, open, "Tutup project", Action::Switch(Next::Close));
                        ui.separator();
                        if admin {
                            entry(ui, true, "Impor model 3D…", Action::Switch(Next::Import));
                            entry(ui, designer, "Impor PDF pola…", Action::ImportPdf);
                        }
                        entry(ui, studio, "Impor desain…", Action::ImportDesign);
                        entry(
                            ui,
                            studio,
                            "Ekspor panduan UV (PDF)…",
                            Action::ExportGuide(true),
                        );
                        entry(
                            ui,
                            studio,
                            "Ekspor panduan UV (PNG)…",
                            Action::ExportGuide(false),
                        );
                        entry(
                            ui,
                            true,
                            "Ekspor gambar (JPEG/PNG)…",
                            Action::Switch(Next::Export),
                        );
                        ui.separator();
                        entry(ui, true, "Keluar", Action::Switch(Next::Quit));
                    });
                    ui.menu_button("Edit", |ui| {
                        entry(ui, undo, "Urungkan", Action::Undo(true));
                        entry(ui, redo, "Ulangi", Action::Undo(false));
                    });
                    ui.menu_button("Template", |ui| {
                        entry(ui, true, "Library Template", Action::Switch(Next::Library));
                        entry(ui, true, "Studio 3D", Action::Switch(Next::Studio));
                        if admin {
                            entry(ui, true, "Library Kain", Action::Switch(Next::Fabrics));
                            entry(ui, true, "Impor model 3D…", Action::Switch(Next::Import));
                        }
                        ui.separator();
                        entry(
                            ui,
                            true,
                            "Pattern Library (lama)",
                            Action::Switch(Next::Templates),
                        );
                        if admin {
                            entry(
                                ui,
                                true,
                                "Pattern Designer (lama)",
                                Action::Switch(Next::Designer),
                            );
                        }
                    });
                    ui.menu_button("Bantuan", |ui| {
                        if admin {
                            if ui.button("Ganti kata sandi admin…").clicked() {
                                change = true;
                                ui.close_menu();
                            }
                            let exit = egui::Button::new("Keluar mode admin");
                            if ui
                                .add_enabled(!busy, exit)
                                .on_disabled_hover_text("Selesaikan atau tutup kerja admin dulu")
                                .clicked()
                            {
                                leave = true;
                                ui.close_menu();
                            }
                        } else if ui.button("Masuk mode admin…").clicked() {
                            enter = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Tentang Garment Studio").clicked() {
                            self.settings_open = true;
                            ui.close_menu();
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.theme_switch(ui);
                        widgets::muted(ui, if admin { "Mode admin" } else { "Mode pengguna" });
                    });
                });
            });
        if enter {
            self.gate = Some(Gate::default());
        }
        if change {
            self.gate = Some(Gate::change());
        }
        if leave {
            self.set_admin(false);
        }
        action
    }

    fn tab_strip(&self, ctx: &egui::Context) -> Option<Action> {
        let (screens, documents) = self.tab_list();
        document_tabs(ctx, &screens, &documents)
    }

    #[allow(clippy::type_complexity)]
    fn tab_list(&self) -> (Vec<(Screen, String, bool)>, Vec<shell::Document>) {
        // Tab halaman tidak ada lagi; yang tersisa hanya pekerjaan yang sedang terbuka.
        let mut screens = Vec::new();
        if self.studio.wizard_open() {
            let shown = self.screen == Screen::Wizard;
            screens.push((Screen::Wizard, self.studio.wizard_title().to_owned(), shown));
        }
        let documents: Vec<_> = self
            .order
            .iter()
            .filter_map(|&key| {
                let active = self.session.is_some() && key == self.active;
                let session = match &self.session {
                    Some(s) if active => s,
                    _ => &self.parked.iter().find(|p| p.key == key)?.session,
                };
                let name = session.project().name.trim();
                let name = if name.is_empty() {
                    "(tanpa nama)"
                } else {
                    name
                };
                Some(shell::Document {
                    key,
                    name: name.to_owned(),
                    dirty: session.is_dirty(),
                    active: active && self.screen == Screen::Studio,
                    saved_to_disk: session.path().is_some(),
                })
            })
            .collect();
        (screens, documents)
    }

    /// Toolbar standar (berkas, edit, impor/ekspor) lalu property bar milik layar aktif.
    fn toolbar(&mut self, ctx: &egui::Context) -> Option<Action> {
        if self.welcome_shown() {
            return None;
        }
        let (undo, redo) = self.can_undo();
        let three_d = self.three_d();
        let on = shell::Enabled {
            project: self.session.is_some(),
            undo,
            redo,
            design: three_d == Some(Go::Studio) && self.studio.can_fill(Go::Studio),
            admin: self.admin.is_some(),
        };
        let mut action = None;
        egui::TopBottomPanel::top("toolbar")
            .frame(toolbar::frame(ctx))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.set_min_height(24.0);
                    ui.spacing_mut().item_spacing.x = 1.0;
                    if let Some(command) = shell::commands(ui, &on) {
                        action = Some(match command {
                            Command::Home => Action::Switch(Next::Home),
                            Command::Library | Command::New => Action::Switch(Next::Library),
                            Command::Open => Action::Browse,
                            Command::Save => Action::Save,
                            Command::SaveAs => Action::SaveAs,
                            Command::Undo => Action::Undo(true),
                            Command::Redo => Action::Undo(false),
                            Command::ImportDesign => Action::ImportDesign,
                            Command::ImportModel => Action::Switch(Next::Import),
                            Command::Export => Action::Switch(Next::Export),
                        });
                    }
                    if three_d == Some(Go::Studio) {
                        ui.separator();
                        let open = self.panel_open;
                        let tip = "Tampilkan / sembunyikan docker properti (F4)";
                        if widgets::icon_button(ui, Icon::Panel, tip, true, open).clicked() {
                            self.panel_open = !open;
                        }
                    }
                });
            });
        let property = toolbar::context_bar(ctx, |ui| self.context_controls(ui));
        property.or(action)
    }

    fn welcome_shown(&self) -> bool {
        matches!(self.screen, Screen::Home | Screen::Projects) && !self.pattern_open()
    }

    /// Kontrol layar aktif di toolbar.
    fn context_controls(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        if let Some(at) = self.three_d() {
            self.studio.property_bar(ui, at);
            return None;
        }
        // Library sudah berjudul di kanvasnya sendiri.
        if self.screen != Screen::Library || self.pattern_open() {
            let title = RichText::new(self.page_title()).family(theme::semibold());
            ui.add(egui::Label::new(title).truncate());
        }
        if let Some(pattern) = self
            .session
            .as_ref()
            .filter(|_| self.pattern_open())
            .and_then(|s| s.project().pattern.as_ref())
        {
            ui.separator();
            self.viewer.controls(ui, pattern);
        } else if !self.pattern_open() && self.screen == Screen::Templates {
            if let Some(pattern) = &self.preview {
                ui.separator();
                let back = widgets::button(ui, Icon::Back, "Kembali ke library").clicked();
                if widgets::primary(ui, Icon::New, "Pakai pola ini", true).clicked() {
                    let chosen = Box::new(pattern.clone());
                    action = Some(Action::Switch(Next::FromTemplate(chosen)));
                }
                ui.separator();
                self.viewer.controls(ui, pattern);
                if back {
                    self.preview = None;
                }
            }
        }
        action
    }

    /// Kotak alat kiri untuk kanvas 3D: hanya alat kamera.
    fn rail_3d(&mut self, ctx: &egui::Context, at: Go) {
        #[derive(Clone, Copy)]
        enum Pick {
            Orbit,
            Pan,
            Look(View),
        }
        let tools = [vec![
            item(Icon::Orbit, "Putar model (seret)", Pick::Orbit).active(!self.pan_3d),
            item(Icon::Pan, "Geser (seret)", Pick::Pan).active(self.pan_3d),
            toolbar::menu(
                Icon::Camera,
                "Sudut kamera (tekan dan tahan)",
                crate::studio::LOOKS
                    .iter()
                    .map(|&(view, label)| (Pick::Look(view), label))
                    .collect(),
            ),
        ]];
        match toolbar::rail(ctx, &tools) {
            Some(pick @ (Pick::Orbit | Pick::Pan)) => {
                self.pan_3d = matches!(pick, Pick::Pan);
                self.studio.set_pan(self.pan_3d);
            }
            Some(Pick::Look(view)) => self.studio.look(at, view),
            None => {}
        }
    }

    /// Palet warna di tepi kanan; hanya aktif bila warnanya punya sasaran.
    fn palette(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.three_d() {
            let ready = self.studio.can_fill(at);
            if let Some(color) = shell::palette(ctx, ready, "Buka model terlebih dahulu") {
                let data = self
                    .session
                    .as_mut()
                    .and_then(|s| s.project_mut().studio.as_mut());
                self.studio.fill(data, at, color);
            }
            return;
        }
        let ready = self.pattern_open() && self.viewer.has_selection();
        let why = "Pilih komponen pola di project untuk memberi warna";
        let Some(color) = shell::palette(ctx, ready, why) else {
            return;
        };
        if let Some(pattern) = self
            .session
            .as_mut()
            .and_then(|s| s.project_mut().pattern.as_mut())
        {
            self.viewer.fill_selected(pattern, color);
        }
    }

    fn settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let response = widgets::modal(ctx, "settings").show(ctx, |ui| {
            ui.set_width(360.0);
            widgets::title(ui, "Tentang Garment Studio");
            ui.horizontal(|ui| {
                ui.label("Tema");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.theme_switch(ui);
                });
            });
            ui.separator();
            widgets::muted(ui, format!("Garment Studio {}", env!("CARGO_PKG_VERSION")));
            if let Some(folder) = self.theme_file.parent() {
                widgets::muted(ui, format!("Folder data: {}", folder.display()));
            }
            ui.button("Tutup").clicked()
        });
        if response.inner || response.should_close() {
            self.settings_open = false;
        }
    }

    fn status_bar(&self, ctx: &egui::Context) {
        let library = (!self.pattern_open())
            .then_some(match self.screen {
                Screen::Library => Some(Go::Library),
                _ => self.three_d(),
            })
            .flatten()
            .map(|at| self.studio.status(at));
        let designer = self
            .admin
            .as_ref()
            .filter(|_| self.session.is_none() && self.screen == Screen::Designer);
        let shown = self.shown_pattern();
        status_bar::show(
            ctx,
            |ui| {
                if let Some(admin) = designer {
                    admin.status(ui);
                } else if shown.is_some() {
                    self.viewer.status(ui);
                }
                if self.session.is_some() {
                    ui.separator();
                    self.save_state(ui);
                }
            },
            |ui| {
                let p = theme::palette(ui);
                if !self.message.is_empty() {
                    let error = self.last_error.as_ref() == Some(&self.message);
                    let (icon, color) = if error {
                        (Icon::Alert, p.error)
                    } else {
                        (Icon::Info, p.accent)
                    };
                    widgets::glyph(ui, icon, 14.0, color);
                    ui.add(egui::Label::new(RichText::new(&self.message).small()).truncate())
                        .on_hover_text(&self.message);
                    ui.separator();
                }
                if let Some(admin) = designer {
                    admin.status_left(ui);
                } else if let Some(pattern) = shown {
                    self.viewer.status_left(ui, pattern);
                } else {
                    widgets::muted(ui, library.as_deref().unwrap_or("Siap"));
                }
            },
        );
    }

    /// Pola yang sedang tampil di kanvas viewer.
    fn shown_pattern(&self) -> Option<&Template> {
        if self.pattern_open() {
            self.session.as_ref()?.project().pattern.as_ref()
        } else {
            self.preview
                .as_ref()
                .filter(|_| self.screen == Screen::Templates)
        }
    }

    fn central(&mut self, ctx: &egui::Context) -> Option<Action> {
        let dark = ctx.style().visuals.dark_mode;
        // Kotak alat, palet, lalu dok harus dibuat sebelum panel tengah.
        if let Some(at) = self.three_d() {
            return self.central_3d(ctx, at);
        }
        let tab = self.tab_strip(ctx);
        if self.welcome_shown() {
            return self.welcome(ctx).or(tab);
        }
        if self.screen == Screen::Fabrics && self.admin.is_some() {
            self.fabric_screen.show(ctx, &mut self.studio);
            return tab;
        }
        if self.screen == Screen::Export {
            let mut open: Vec<(u64, &Session)> =
                self.parked.iter().map(|p| (p.key, &p.session)).collect();
            open.extend(self.session.as_ref().map(|s| (self.active, s)));
            open.sort_by_key(|(key, _)| self.order.iter().position(|k| k == key));
            let projects: Vec<_> = open
                .iter()
                .filter_map(|(_, s)| Some((s.project().name.clone(), s.project().studio.as_ref()?)))
                .collect();
            self.export.show(ctx, &self.studio, &projects);
            return tab;
        }
        let mut go = None;
        let pattern_open = self.pattern_open();
        if pattern_open {
            self.viewer.rail(ctx, true);
        } else if self.screen == Screen::Templates && self.preview.is_some() {
            self.viewer.rail(ctx, false);
        }
        // Palet hanya berguna bila ada komponen pola yang bisa diwarnai.
        if pattern_open {
            self.palette(ctx);
        }
        if !pattern_open && self.screen == Screen::Library {
            go = self.studio.library_dock(ctx);
        }
        if let Some(s) = self.session.as_mut().filter(|_| pattern_open) {
            let mut name = s.project().name.clone();
            let error = s.validate().err().map(|e| format!("{e:#}"));
            let mut changed = false;
            if let Some(pattern) = s.project_mut().pattern.as_mut() {
                self.viewer.dock(ctx, Some(pattern), |ui| {
                    widgets::section(ui, "Project", true, |ui| {
                        let label = ui.label("Nama project");
                        let field =
                            egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY);
                        changed = ui.add(field).labelled_by(label.id).changed();
                        if let Some(error) = &error {
                            let color = theme::palette(ui).error;
                            widgets::note(ui, Icon::Alert, error, color);
                        }
                    });
                });
            } else {
                let mut selected = None;
                egui::SidePanel::right("project_pattern_library")
                    .default_width(290.0)
                    .width_range(250.0..=400.0)
                    .show(ctx, |ui| {
                        widgets::section(ui, "Project", true, |ui| {
                            let label = ui.label("Nama project");
                            let field =
                                egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY);
                            changed = ui.add(field).labelled_by(label.id).changed();
                            if let Some(error) = &error {
                                let color = theme::palette(ui).error;
                                widgets::note(ui, Icon::Alert, error, color);
                            }
                        });
                        ui.separator();
                        widgets::title(ui, "Pustaka pola");
                        widgets::muted(ui, "Pilih template untuk mulai mengerjakan project.");
                        let entries = self.library.all().unwrap_or_default();
                        for entry in entries
                            .iter()
                            .filter(|e| e.status == garment_pattern::Status::Published)
                        {
                            widgets::card(ui, |ui| {
                                crate::canvas::preview(
                                    ui,
                                    &entry.template,
                                    egui::vec2(ui.available_width(), 88.0),
                                );
                                ui.strong(format!(
                                    "{} · {}",
                                    entry.template.name, entry.template.size
                                ));
                                widgets::muted(
                                    ui,
                                    format!(
                                        "{} · v{}",
                                        entry.template.category, entry.template.version
                                    ),
                                );
                                if widgets::primary(ui, Icon::New, "Pilih pola", true).clicked() {
                                    selected = Some(entry.template.clone());
                                }
                            });
                        }
                        if entries
                            .iter()
                            .all(|e| e.status != garment_pattern::Status::Published)
                        {
                            widgets::empty_state(
                                ui,
                                Icon::Library,
                                "Belum ada pola terbit",
                                "Admin perlu menerbitkan template terlebih dahulu.",
                            );
                        }
                    });
                if let Some(template) = selected {
                    s.apply_template(template);
                    self.message = "Pola berhasil ditambahkan ke project.".into();
                }
            }
            if changed {
                s.rename(&name);
                self.message.clear();
            }
        } else if self.screen == Screen::Templates && self.preview.is_some() {
            self.viewer.dock(ctx, None, |_| {});
        }
        let canvas = self.shown_pattern().is_some();
        let fill = if canvas {
            theme::of(dark).canvas
        } else {
            theme::of(dark).bg
        };
        let margin = if canvas { 0 } else { 12 };
        let action = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill).inner_margin(margin))
            .show(ctx, |ui| {
                if let Some(s) = self.session.as_mut().filter(|_| pattern_open) {
                    if let Some(pattern) = s.project_mut().pattern.as_mut() {
                        self.viewer.canvas(ui, pattern);
                    } else {
                        widgets::empty_state(
                            ui,
                            Icon::Library,
                            "Project ini belum memakai pola",
                            "Isinya tidak diubah.",
                        );
                    }
                    None
                } else if self.screen == Screen::Library {
                    self.studio.library_screen(ui).map(Self::go_to)
                } else if let Some(pattern) = &self.preview {
                    self.viewer.canvas(ui, pattern);
                    None
                } else {
                    let mut list = self.library.all().unwrap_or_else(|e| {
                        let color = theme::palette(ui).error;
                        ui.colored_label(color, format!("Library tidak bisa dibaca: {e}"));
                        Vec::new()
                    });
                    if self.admin.is_none() {
                        list.retain(|entry| entry.status == garment_pattern::Status::Published);
                    }
                    match templates::show(ui, &list, &mut self.templates)? {
                        templates::Choice::Select(t) => Some(Action::Switch(Next::FromTemplate(t))),
                        templates::Choice::Preview(t) => {
                            self.preview = Some(*t);
                            self.viewer = Viewer::default();
                            None
                        }
                    }
                }
            })
            .inner;
        let request = self
            .studio
            .take_request()
            .map(|data| Action::Switch(Next::NewStudio(Box::new(data))));
        request.or(action).or(go.map(Self::go_to)).or(tab)
    }

    fn central_3d(&mut self, ctx: &egui::Context, at: Go) -> Option<Action> {
        self.rail_3d(ctx, at);
        self.palette(ctx);
        let dark = ctx.style().visuals.dark_mode;
        let canvas = egui::Frame::new().fill(theme::of(dark).canvas);
        if at == Go::Wizard {
            let go = self.studio.wizard_dock(ctx);
            let tab = self.tab_strip(ctx);
            egui::CentralPanel::default()
                .frame(canvas)
                .show(ctx, |ui| self.studio.wizard_canvas(ui));
            return go.map(Self::go_to).or(tab);
        }
        let mut name = String::new();
        let mut menu = None;
        let mut tab = None;
        // Daftar tab diambil sebelum sesi dipinjam.
        let (screens, documents) = self.tab_list();
        let go = match &mut self.session {
            Some(s) => {
                let id = s.project().id.clone();
                name = s.project().name.clone();
                let go = match s.project_mut().studio.as_mut() {
                    Some(data) => {
                        self.studio.sync(ctx, &id, data);
                        let go = if self.panel_open {
                            self.studio.studio_dock(ctx, Some(data), &mut name)
                        } else {
                            None
                        };
                        // Perubahan dari dok langsung tampil pada frame ini.
                        self.studio.sync(ctx, &id, data);
                        tab = document_tabs(ctx, &screens, &documents);
                        let areas = egui::CentralPanel::default()
                            .frame(canvas)
                            .show(ctx, |ui| self.studio.canvas(ui, Some(&mut *data)))
                            .inner;
                        let undo = self
                            .history
                            .get(&id)
                            .map_or((false, false), |h| (h.can_undo(), h.can_redo()));
                        menu = canvas_menu(&mut self.studio, areas, data, undo);
                        go
                    }
                    None => None,
                };
                s.rename(&name);
                go
            }
            None => {
                let go = self.studio.studio_dock(ctx, None, &mut name);
                tab = document_tabs(ctx, &screens, &documents);
                egui::CentralPanel::default().frame(canvas).show(ctx, |ui| {
                    self.studio.canvas(ui, None);
                });
                go
            }
        };
        go.map(Self::go_to).or(menu).or(tab)
    }

    fn project_list(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.set_max_width(960.0);
        ui.horizontal(|ui| {
            ui.heading("Project Saya");
            ui.add_space(12.0);
            widgets::search(ui, &mut self.recent_query, "Cari project", 200.0);
            if widgets::primary(ui, Icon::New, "Project 3D baru", true).clicked() {
                action = Some(Action::Switch(Next::Library));
            }
            if widgets::button(ui, Icon::Open, "Buka file…").clicked() {
                action = Some(Action::Browse);
            }
        });
        let recent = self.recent.list().unwrap_or_default();
        let list = projects::all(&self.projects_folder, &recent);
        if list.is_empty() {
            widgets::empty_state(
                ui,
                Icon::Open,
                "Belum ada project",
                "Buat project dari template di Library.",
            );
        }
        for (path, name) in list {
            if !widgets::matches(&self.recent_query, &[&name, &path.to_string_lossy()]) {
                continue;
            }
            if let Some(command) = self.rows.show(ui, &path, &name) {
                action = Some(Self::project_command(command));
            }
        }
        action
    }

    fn project_command(command: projects::Command) -> Action {
        use projects::Command as P;
        match command {
            P::Open(path) => Action::Switch(Next::Open(path)),
            P::Rename(path, name) => Action::Ask(Ask::Rename(path, name)),
            P::Duplicate(path) => Action::DuplicateFile(path),
            P::Delete(path) => Action::Ask(Ask::DeleteFile(path)),
            P::Forget(path) => Action::Forget(path),
        }
    }

    fn welcome(&mut self, ctx: &egui::Context) -> Option<Action> {
        use welcome::Item;
        let start = self.screen == Screen::Home;
        let current = if start { Item::Start } else { Item::Projects };
        let (templates, _) = self.studio.totals();
        let counts = welcome::Counts {
            projects: self.recent.list().map_or(0, |list| list.len()),
            templates,
        };
        let nav = welcome::nav(ctx, current, counts).and_then(|item| match item {
            Item::Start => Some(Action::Switch(Next::Home)),
            Item::Projects => Some(Action::Switch(Next::Projects)),
            Item::Library => Some(Action::Switch(Next::Library)),
            Item::Open => Some(Action::Browse),
            Item::Patterns => Some(Action::Switch(Next::Templates)),
            Item::PatternProject => Some(Action::Switch(Next::New)),
            Item::About => {
                self.settings_open = true;
                None
            }
        });
        let p = theme::of(ctx.style().visuals.dark_mode);
        let page = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(20))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if start {
                            self.dashboard(ui)
                        } else {
                            self.project_list(ui)
                        }
                    })
                    .inner
            })
            .inner;
        nav.or(page)
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = welcome::start(ui).map(|pick| match pick {
            welcome::Pick::NewProject => Action::Switch(Next::Library),
            welcome::Pick::Open => Action::Browse,
        });
        ui.add_space(10.0);
        if !self.pending.is_empty() {
            widgets::title(ui, "Pemulihan");
            widgets::muted(ui, "Pekerjaan yang belum disimpan dari sesi sebelumnya.");
            // Dibatasi tingginya agar project terbaru tetap terlihat.
            let list = egui::ScrollArea::vertical()
                .id_salt("recovery")
                .max_height(150.0);
            list.show(ui, |ui| {
                for pending in &self.pending {
                    widgets::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            let name =
                                pending
                                    .project
                                    .as_ref()
                                    .map_or("Recovery tidak terbaca", |p| {
                                        if p.name.trim().is_empty() {
                                            "(tanpa nama)"
                                        } else {
                                            &p.name
                                        }
                                    });
                            let color = theme::palette(ui).muted;
                            widgets::glyph(ui, Icon::History, 16.0, color);
                            ui.label(name);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::danger(ui, Icon::Trash, "Hapus Recovery").clicked()
                                    {
                                        action = Some(Action::Ask(Ask::Discard(Box::new(
                                            pending.clone(),
                                        ))));
                                    }
                                    if ui.button("Abaikan").clicked() {
                                        action = Some(Action::Ignore(pending.clone()));
                                    }
                                    if pending.project.is_some()
                                        && widgets::primary(ui, Icon::History, "Pulihkan", true)
                                            .clicked()
                                    {
                                        action = Some(Action::Restore(pending.clone()));
                                    }
                                },
                            );
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::title(ui, "Project terbaru");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.recent_by_name, true, "Nama");
                    ui.selectable_value(&mut self.recent_by_name, false, "Terbaru");
                    widgets::search(ui, &mut self.recent_query, "Cari project", 200.0);
                });
            });
            let mut list = self.recent.list().unwrap_or_else(|error| {
                ui.label(format!("Daftar terbaru tidak tersedia: {error}"));
                Vec::new()
            });
            if list.is_empty() {
                widgets::empty_state(
                    ui,
                    Icon::Open,
                    "Belum ada project terbaru",
                    "Buat project baru atau buka file yang sudah ada.",
                );
                return;
            }
            list.retain(|(path, name)| {
                widgets::matches(&self.recent_query, &[name, &path.to_string_lossy()])
            });
            if self.recent_by_name {
                list.sort_by_key(|(_, name)| name.to_lowercase());
            }
            if list.is_empty() {
                widgets::muted(ui, "Tidak ada project yang cocok.");
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(18.0, 18.0);
                for (path, name) in list {
                    if let Some(command) = self.rows.tile(ui, &path, &name) {
                        action = Some(Self::project_command(command));
                    }
                }
            });
        });
        action
    }

    fn modal(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(ask) = &self.ask else { return Ok(()) };
        let mut name = match ask {
            Ask::Rename(_, name) | Ask::RenameTab(name) => Some(name.clone()),
            _ => None,
        };
        let (text, buttons): (String, &[&str]) = match ask {
            Ask::Rename(..) | Ask::RenameTab(_) => ("Nama project".into(), &["Ubah nama", "Batal"]),
            Ask::DeleteFile(path) => (
                format!(
                    "Pindahkan {} ke Recycle Bin? File cadangan .bak tetap ada.",
                    path.display()
                ),
                &["Hapus", "Batal"],
            ),
            Ask::Backup(path, error) => (
                format!(
                    "{} tidak bisa dibuka ({error}). Buka cadangan .bak-nya? File yang rusak tidak ditimpa.",
                    path.display()
                ),
                &["Buka cadangan", "Batal"],
            ),
            Ask::LeaveDesigner(_) => (
                "Draf pola belum disimpan. Buang perubahan?".into(),
                &["Buang", "Batal"],
            ),
            Ask::Close(_) => (
                format!(
                    "Simpan perubahan “{}” sebelum menutup?",
                    self.session
                        .as_ref()
                        .map_or("", |s| s.project().name.as_str())
                ),
                &["Simpan", "Jangan Simpan", "Batal"],
            ),
            Ask::Delete => (
                "Pindahkan file project ke Recycle Bin? Perubahan yang belum disimpan ikut dibuang. File cadangan .bak tetap ada.".into(),
                &["Hapus", "Batal"],
            ),
            Ask::Discard(_) => (
                "Hapus recovery ini secara permanen?".into(),
                &["Hapus Recovery", "Batal"],
            ),
        };
        let mut choice = None;
        widgets::modal(ctx, "ask").show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::title(ui, "Konfirmasi");
            ui.label(text);
            if let Some(name) = &mut name {
                ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for &b in buttons {
                    let clicked = match b {
                        "Simpan" | "Ubah nama" => {
                            widgets::primary(ui, Icon::Save, b, true).clicked()
                        }
                        "Buka cadangan" => widgets::primary(ui, Icon::History, b, true).clicked(),
                        "Batal" => ui.button(b).clicked(),
                        _ => widgets::danger(ui, Icon::Trash, b).clicked(),
                    };
                    if clicked {
                        choice = Some(b);
                    }
                }
            });
        });
        if let (Some(Ask::Rename(_, kept) | Ask::RenameTab(kept)), Some(name)) =
            (&mut self.ask, name)
        {
            *kept = name;
        }
        let Some(choice) = choice else { return Ok(()) };
        let Some(ask) = self.ask.take() else {
            return Ok(());
        };
        match (ask, choice) {
            (_, "Batal") => self.closing.clear(),
            (Ask::RenameTab(name), _) => {
                if let Some(s) = &mut self.session {
                    if !name.trim().is_empty() {
                        s.rename(name.trim());
                    }
                }
            }
            (Ask::Rename(path, name), _) => {
                let open = self.session.as_ref().and_then(Session::path) == Some(&path);
                if open {
                    let mut clean = false;
                    if let Some(s) = &mut self.session {
                        clean = !s.is_dirty();
                        s.rename(name.trim());
                    }
                    if clean {
                        self.try_save(false)?;
                    } else {
                        self.message = "Nama diubah. Simpan untuk mempertahankan.".into();
                    }
                } else {
                    rename_file(&path, &name)?;
                    self.remember(&path, name.trim());
                }
            }
            (Ask::DeleteFile(path), _) => {
                if self.session.as_ref().and_then(Session::path) == Some(&path) {
                    self.ask = Some(Ask::Delete);
                } else {
                    trash::delete(&path).context("Gagal memindahkan ke Recycle Bin")?;
                    self.recent.remove(&path)?;
                    self.message = "Dipindahkan ke Recycle Bin".into();
                }
            }
            (Ask::Backup(path, _), _) => {
                self.act(ctx, Action::Switch(Next::Backup(path)))?;
            }
            (Ask::LeaveDesigner(next), _) => {
                if let Some(admin) = &mut self.admin {
                    admin.discard();
                }
                self.go(ctx, next)?;
            }
            // Bila simpan gagal atau dibatalkan, project tetap terbuka.
            (Ask::Close(next), "Simpan") => {
                if self.try_save(false)? {
                    self.go(ctx, next)?;
                } else {
                    self.closing.clear();
                }
            }
            (Ask::Close(next), _) => self.go(ctx, next)?,
            (Ask::Delete, _) => {
                let deleted = self.autosave.with(&mut self.session, |s, r| {
                    let Some(open) = s.as_ref() else {
                        return Ok(None);
                    };
                    let path = open.delete(r, |p| {
                        trash::delete(p).context("Gagal memindahkan ke Recycle Bin")
                    })?;
                    *s = None;
                    anyhow::Ok(Some(path))
                })?;
                if deleted.is_some() {
                    self.drop_tab();
                }
                if let Some(path) = deleted {
                    self.recent.remove(&path)?;
                    self.message = "Dipindahkan ke Recycle Bin".into();
                }
            }
            (Ask::Discard(p), _) => {
                self.autosave.recovery().discard(&p)?;
                log::info!("Recovery dihapus oleh pengguna: {}", p.base.display());
                self.refresh_pending();
            }
        }
        Ok(())
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.export.tick(ctx, &self.studio);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.admin.as_ref().is_some_and(Admin::is_dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ask = Some(Ask::LeaveDesigner(Next::Quit));
            } else {
                match self.quit() {
                    Ok(true) => {}
                    Ok(false) => ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose),
                    Err(e) => self.report(Err(e)),
                }
            }
        }
        let menu = self.menu(ctx);
        self.gate(ctx);
        self.status_bar(ctx);
        let designer =
            self.session.is_none() && self.screen == Screen::Designer && self.admin.is_some();
        // Seperti Ctrl+Z: ketukan cepat tetap terbaca walau satu frame berjalan lambat.
        let shortcut = |modifiers, key| {
            !ctx.wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(modifiers, key))
        };
        let command = egui::Modifiers::COMMAND;
        let open_shortcut = shortcut(command, egui::Key::O);
        let new_shortcut = shortcut(command, egui::Key::N);
        // Shift diperiksa dulu karena `consume_key` mengabaikan shift tambahan.
        let save_as_shortcut =
            !designer && shortcut(command | egui::Modifiers::SHIFT, egui::Key::S);
        // Di Pattern Designer, Ctrl+S dibaca oleh editornya sendiri.
        let save_shortcut = !designer && shortcut(command, egui::Key::S);
        if shortcut(egui::Modifiers::NONE, egui::Key::F4) {
            self.panel_open = !self.panel_open;
        }
        let mut action = if save_as_shortcut {
            Some(Action::SaveAs)
        } else if save_shortcut {
            Some(Action::Save)
        } else {
            open_shortcut
                .then_some(Action::Browse)
                .or_else(|| new_shortcut.then_some(Action::Switch(Next::Library)))
                .or_else(|| self.undo_shortcut(ctx))
                .or(menu)
        };
        let bar = self.toolbar(ctx);
        action = bar.or(action);
        if designer {
            if let Some(admin) = &mut self.admin {
                match admin.show(ctx, &self.library) {
                    Ok(Some(message)) => self.message = message,
                    Ok(None) => {}
                    Err(e) => self.report(Err(e)),
                }
            }
        } else {
            action = self.central(ctx).or(action);
        }
        if let Some(a) = action {
            let r = self.act(ctx, a);
            self.report(r);
        }
        let r = self.close_queued(ctx);
        self.report(r);
        self.sticker_shortcuts(ctx);
        let r = self.studio_shortcuts(ctx);
        self.report(r);
        self.record_history(ctx);
        let r = self.modal(ctx);
        self.report(r);
        self.studio.modals(ctx);
        if let Some(message) = self.studio.take_message() {
            self.message = message;
        }
        self.new_project_modal(ctx);
        self.settings(ctx);
        // Serahkan keadaan terbaru ke thread autosave.
        self.autosave.sync(&mut self.session);
        if let Some(e) = self.autosave.take_error() {
            self.last_error = Some(e.clone());
            self.message = e;
        }
    }
}
