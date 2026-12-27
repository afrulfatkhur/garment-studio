//! Tampilan dan interaksi. Aturan penyimpanan ada di `garment_core::Session`.
use crate::{
    admin::Admin,
    templates, theme,
    viewer::Viewer,
    widgets::{self, icon},
};
use anyhow::{Context as _, Result};
use eframe::egui::{self, RichText};
use garment_core::{file_name_for, load, Autosaver, Pending, Recent, Recovery, Session};
use garment_pattern::{basic_tee_m, Library, Template};
use rfd::FileDialog;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

const AUTOSAVE: Duration = Duration::from_secs(15);

/// Tujuan setelah project aktif ditutup.
#[derive(Clone)]
enum Next {
    Home,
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
}

enum Action {
    Switch(Next),
    Browse,
    Save,
    SaveAs,
    Duplicate,
    Ask(Ask),
    Restore(Pending),
    Ignore(Pending),
    Forget(PathBuf),
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Templates,
    Designer,
}

pub struct App {
    library: Library,
    screen: Screen,
    viewer: Viewer,
    /// Template yang sedang dilihat tanpa membuat project.
    preview: Option<Template>,
    /// `Some` hanya bila dijalankan dengan `--admin`.
    admin: Option<Admin>,
    recent: Recent,
    autosave: Autosaver,
    /// Recovery yang diabaikan selama jendela ini terbuka. Filenya tidak disentuh.
    ignored: HashSet<PathBuf>,
    pending: Vec<Pending>,
    session: Option<Session>,
    ask: Option<Ask>,
    message: String,
    quitting: bool,
    /// Pesan galat terakhir; dipakai untuk memberi ikon galat di status bar.
    last_error: Option<String>,
    save_failed: bool,
    theme_file: PathBuf,
    /// `None` = ikuti lebar jendela.
    sidebar_collapsed: Option<bool>,
    settings_open: bool,
    templates: templates::Filter,
    recent_query: String,
    recent_by_name: bool,
}

fn dialog(name: &str) -> FileDialog {
    FileDialog::new()
        .add_filter("Garment Studio", &["gstudio"])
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
        ctx_theme.set_theme(theme::load(&theme_file));
        Ok(Self {
            theme_file,
            last_error: None,
            save_failed: false,
            sidebar_collapsed: None,
            settings_open: false,
            templates: templates::Filter::default(),
            recent_query: String::new(),
            recent_by_name: false,
            library,
            screen: Screen::Home,
            viewer: Viewer::default(),
            preview: None,
            admin: admin.then(Admin::default),
            pending,
            recent,
            autosave,
            ignored: HashSet::new(),
            session: None,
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

    /// Peringatkan bila versi pola project tidak ada atau berbeda di library.
    /// Project tetap memakai salinannya sendiri dan tidak pernah diganti otomatis.
    fn check_pattern(&mut self) {
        let Some(project) = self.session.as_ref().map(Session::project) else {
            return;
        };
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
        let Some(s) = &mut self.session else {
            return Ok(false);
        };
        s.validate()?;
        let target = if choose || s.path().is_none() {
            match dialog(&file_name_for(&s.project().name)).save_file() {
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

    /// Tutup project aktif (sudah tersimpan atau dibuang), lalu lanjut.
    fn go(&mut self, ctx: &egui::Context, next: Next) -> Result<()> {
        self.discard()?;
        self.save_failed = false;
        self.message.clear();
        self.preview = None;
        self.viewer = Viewer::default();
        if let Some(admin) = &mut self.admin {
            admin.discard();
        }
        self.screen = match next {
            Next::Templates => Screen::Templates,
            Next::Designer => Screen::Designer,
            _ => Screen::Home,
        };
        match next {
            Next::Home | Next::Templates | Next::Designer => {}
            Next::New => {
                // Project baru memakai master T-Shirt terbit terbaru.
                let tee = self
                    .library
                    .published()?
                    .into_iter()
                    .find(|t| t.id == basic_tee_m().id);
                self.session = Some(tee.map_or_else(Session::create, Session::from_template));
            }
            Next::FromTemplate(t) => self.session = Some(Session::from_template(*t)),
            Next::Open(path) => {
                let s = Session::open(&path)?;
                self.remember(&path, &s.project().name.clone());
                self.session = Some(s);
                self.check_pattern();
            }
            Next::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        Ok(())
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) -> Result<()> {
        match action {
            Action::Switch(next) => {
                // Validasi dulu agar file rusak tidak menutup project aktif.
                if let Next::Open(path) = &next {
                    load(path)?;
                }
                if self.admin.as_ref().is_some_and(Admin::is_dirty) {
                    self.ask = Some(Ask::LeaveDesigner(next));
                } else if self.session.as_ref().is_some_and(Session::is_dirty) {
                    self.ask = Some(Ask::Close(next));
                } else {
                    self.go(ctx, next)?;
                }
            }
            Action::Browse => {
                if let Some(path) = dialog("").pick_file() {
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
                let Some(s) = &self.session else {
                    return Ok(());
                };
                s.validate()?;
                let suggested = file_name_for(&format!("{} (salinan)", s.project().name));
                if let Some(target) = dialog(&suggested).save_file() {
                    let (path, copy) = s.duplicate(&target)?;
                    self.remember(&path, &copy.name);
                    self.message = "Salinan dibuat".into();
                }
            }
            Action::Ask(ask) => self.ask = Some(ask),
            Action::Restore(p) => {
                self.autosave
                    .with(&mut self.session, |s, r| -> Result<()> {
                        *s = Some(Session::restore(r, &p)?);
                        Ok(())
                    })?;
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
                self.check_pattern();
                log::info!("Recovery dipulihkan: {}", p.base.display());
            }
            Action::Ignore(p) => {
                log::info!("Recovery diabaikan: {}", p.base.display());
                self.ignored.insert(p.base);
                self.refresh_pending();
            }
            Action::Forget(path) => self.recent.remove(&path)?,
        }
        Ok(())
    }

    fn save_state(&self, ui: &mut egui::Ui) {
        let Some(session) = &self.session else { return };
        let p = theme::palette(ui);
        if let Err(e) = session.validate() {
            widgets::badge(ui, icon::ALERT, "Belum bisa disimpan", p.error)
                .on_hover_text(format!("{e:#}"));
        } else if self.save_failed {
            widgets::badge(ui, icon::ALERT, "Gagal menyimpan", p.error)
                .on_hover_text("Lihat pesan di status bar.");
        } else if session.is_dirty() {
            widgets::badge(ui, icon::WARNING, "Belum disimpan", p.warning);
        } else {
            widgets::badge(ui, icon::CHECK, "Tersimpan", p.success);
        }
    }

    fn theme_switch(&self, ui: &mut egui::Ui) {
        let current = ui.ctx().options(|o| o.theme_preference);
        // Urutan dibalik karena diletakkan dari kanan.
        for (preference, glyph, tip) in [
            (
                egui::ThemePreference::System,
                icon::MONITOR,
                "Tema: ikuti sistem",
            ),
            (egui::ThemePreference::Dark, icon::MOON, "Tema gelap"),
            (egui::ThemePreference::Light, icon::SUN, "Tema terang"),
        ] {
            if widgets::icon_button(ui, glyph, tip, true, current == preference).clicked() {
                ui.ctx().set_theme(preference);
                ui.ctx().request_repaint();
                theme::save(&self.theme_file, preference);
            }
        }
    }

    fn page_title(&self) -> String {
        match &self.session {
            Some(s) if s.project().name.trim().is_empty() => "(tanpa nama)".into(),
            Some(s) => s.project().name.clone(),
            None => match self.screen {
                Screen::Home => "Dashboard".into(),
                Screen::Templates => "Pattern Library".into(),
                Screen::Designer => "Pattern Designer".into(),
            },
        }
    }

    fn toolbar(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.theme_switch(ui);
                ui.separator();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let title = RichText::new(self.page_title())
                            .family(theme::semibold())
                            .size(16.0);
                        ui.add(egui::Label::new(title).truncate());
                        self.save_state(ui);
                        ui.separator();
                        if widgets::icon_button(ui, icon::FILE_PLUS, "Project baru", true, false)
                            .clicked()
                        {
                            action = Some(Action::Switch(Next::New));
                        }
                        if widgets::icon_button(ui, icon::FOLDER_OPEN, "Buka project", true, false)
                            .clicked()
                        {
                            action = Some(Action::Browse);
                        }
                        let Some(session) = &self.session else { return };
                        ui.separator();
                        if widgets::primary(ui, icon::SAVE, "Simpan", true).clicked() {
                            action = Some(Action::Save);
                        }
                        if widgets::icon_button(ui, icon::SAVE_AS, "Simpan sebagai", true, false)
                            .clicked()
                        {
                            action = Some(Action::SaveAs);
                        }
                        if widgets::icon_button(ui, icon::COPY, "Duplikat project", true, false)
                            .clicked()
                        {
                            action = Some(Action::Duplicate);
                        }
                        let saved_once = session.path().is_some();
                        let tip = if saved_once {
                            "Hapus project (ke Recycle Bin)"
                        } else {
                            "Belum ada file untuk dihapus"
                        };
                        if widgets::icon_button(ui, icon::TRASH, tip, saved_once, false).clicked() {
                            action = Some(Action::Ask(Ask::Delete));
                        }
                        if widgets::icon_button(ui, icon::CLOSE, "Tutup project", true, false)
                            .clicked()
                        {
                            action = Some(Action::Switch(Next::Home));
                        }
                    });
                });
            });
        });
        action
    }

    fn sidebar(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        let collapsed = self
            .sidebar_collapsed
            .unwrap_or_else(|| ctx.screen_rect().width() < 1280.0);
        let width = if collapsed { 52.0 } else { 200.0 };
        let fill = theme::of(ctx.style().visuals.dark_mode).sidebar;
        egui::SidePanel::left("nav")
            .exact_width(width)
            .resizable(false)
            .frame(egui::Frame::new().fill(fill).inner_margin(8))
            .show(ctx, |ui| {
                let item = |ui: &mut egui::Ui, glyph: &str, label: &str, selected: bool| {
                    let text = if collapsed {
                        RichText::new(glyph).size(16.0)
                    } else {
                        RichText::new(format!("{glyph}   {label}"))
                    };
                    let response = ui.add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new(text)
                            .selected(selected)
                            .frame(selected)
                            .wrap_mode(egui::TextWrapMode::Truncate),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                    });
                    if collapsed {
                        response.on_hover_text(label).clicked()
                    } else {
                        response.clicked()
                    }
                };
                ui.vertical_centered_justified(|ui| {
                    if !collapsed {
                        ui.label(
                            RichText::new(format!("{}  Garment Studio", icon::SHIRT))
                                .family(theme::semibold())
                                .size(16.0),
                        );
                    } else {
                        ui.label(RichText::new(icon::SHIRT).size(20.0));
                    }
                    ui.separator();
                    let at = |screen| self.session.is_none() && self.screen == screen;
                    if item(ui, icon::HOUSE, "Dashboard", at(Screen::Home)) {
                        action = Some(Action::Switch(Next::Home));
                    }
                    if item(ui, icon::SHAPES, "Pattern Library", at(Screen::Templates)) {
                        action = Some(Action::Switch(Next::Templates));
                    }
                    if self.admin.is_some()
                        && item(ui, icon::DESIGNER, "Pattern Designer", at(Screen::Designer))
                    {
                        action = Some(Action::Switch(Next::Designer));
                    }
                    if self.session.is_some() {
                        item(ui, icon::SHIRT, "Project aktif", true);
                    }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let (glyph, label) = if collapsed {
                        (icon::PANEL_OPEN, "Lebarkan menu")
                    } else {
                        (icon::PANEL_CLOSE, "Ciutkan menu")
                    };
                    if item(ui, glyph, label, false) {
                        self.sidebar_collapsed = Some(!collapsed);
                    }
                    if item(ui, icon::INFO, "Tentang & tampilan", false) {
                        self.settings_open = true;
                    }
                });
            });
        action
    }

    fn settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let response = egui::Modal::new(egui::Id::new("settings")).show(ctx, |ui| {
            ui.set_width(380.0);
            widgets::title(ui, "Tampilan");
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

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let p = theme::palette(ui);
            if !self.message.is_empty() {
                let error = self.last_error.as_ref() == Some(&self.message);
                let (glyph, color) = if error {
                    (icon::ALERT, p.error)
                } else {
                    (icon::INFO, p.accent)
                };
                ui.label(RichText::new(glyph).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.session.is_some() {
                    self.viewer.status(ui);
                } else if self.screen == Screen::Designer {
                    if let Some(admin) = &self.admin {
                        admin.status(ui);
                    }
                } else if self.preview.is_some() {
                    self.viewer.status(ui);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.message).small()).truncate())
                        .on_hover_text(&self.message);
                });
            });
        });
    }

    fn central(&mut self, ctx: &egui::Context) -> Option<Action> {
        // Panel samping harus dibuat sebelum panel tengah.
        let shown = match &self.session {
            Some(s) => s.project().pattern.as_ref(),
            None => self
                .preview
                .as_ref()
                .filter(|_| self.screen == Screen::Templates),
        };
        if let Some(pattern) = shown {
            self.viewer.panels(ctx, pattern);
        }
        egui::CentralPanel::default()
            .show(ctx, |ui| {
                if let Some(s) = &mut self.session {
                    let mut name = s.project().name.clone();
                    ui.horizontal(|ui| {
                        let label = ui.label("Nama project");
                        let field = egui::TextEdit::singleline(&mut name)
                            .desired_width(ui.available_width().min(360.0));
                        if ui.add(field).labelled_by(label.id).changed() {
                            s.rename(&name);
                            self.message.clear();
                        }
                    });
                    if let Err(e) = s.validate() {
                        let color = theme::palette(ui).error;
                        ui.colored_label(color, format!("{}  {e:#}", icon::ALERT));
                    }
                    if let Some(pattern) = &s.project().pattern {
                        self.viewer.canvas(ui, pattern);
                    } else {
                        widgets::empty_state(
                            ui,
                            icon::SHAPES,
                            "Project ini belum memakai pola",
                            "Isinya tidak diubah.",
                        );
                    }
                    None
                } else if self.screen == Screen::Home {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.dashboard(ui))
                        .inner
                } else if let Some(pattern) = &self.preview {
                    let mut action = None;
                    let mut back = false;
                    ui.horizontal(|ui| {
                        back = widgets::button(ui, icon::BACK, "Kembali ke library").clicked();
                        if widgets::primary(ui, icon::FILE_PLUS, "Pakai pola ini", true).clicked() {
                            let chosen = Box::new(pattern.clone());
                            action = Some(Action::Switch(Next::FromTemplate(chosen)));
                        }
                    });
                    self.viewer.canvas(ui, pattern);
                    if back {
                        self.preview = None;
                    }
                    action
                } else {
                    let list = self.library.published().unwrap_or_else(|e| {
                        let color = theme::palette(ui).error;
                        ui.colored_label(color, format!("Library tidak bisa dibaca: {e}"));
                        Vec::new()
                    });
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
            .inner
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.set_max_width(960.0);
        ui.add_space(12.0);
        ui.heading("Selamat datang");
        widgets::muted(ui, "Mulai pola baru atau lanjutkan project Anda.");
        ui.add_space(12.0);
        ui.columns(3, |columns| {
            let cards = [
                (
                    icon::FILE_PLUS,
                    "Project baru",
                    "Mulai dari pola T-Shirt terbit.",
                    "Buat project",
                ),
                (
                    icon::FOLDER_OPEN,
                    "Buka project",
                    "Lanjutkan file .gstudio.",
                    "Cari file",
                ),
                (
                    icon::SHAPES,
                    "Pattern Library",
                    "Lihat pola yang tersedia.",
                    "Buka library",
                ),
            ];
            for (i, (glyph, title, hint, label)) in cards.into_iter().enumerate() {
                let ui = &mut columns[i];
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::title(ui, title);
                    widgets::muted(ui, hint);
                    let clicked = if i == 0 {
                        widgets::primary(ui, glyph, label, true).clicked()
                    } else {
                        widgets::button(ui, glyph, label).clicked()
                    };
                    if clicked {
                        action = Some(match i {
                            0 => Action::Switch(Next::New),
                            1 => Action::Browse,
                            _ => Action::Switch(Next::Templates),
                        });
                    }
                });
            }
        });
        ui.add_space(16.0);
        if !self.pending.is_empty() {
            widgets::title(ui, "Pemulihan");
            widgets::muted(ui, "Pekerjaan yang belum disimpan dari sesi sebelumnya.");
            for pending in &self.pending {
                widgets::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = pending
                            .project
                            .as_ref()
                            .map_or("Recovery tidak terbaca", |p| {
                                if p.name.trim().is_empty() {
                                    "(tanpa nama)"
                                } else {
                                    &p.name
                                }
                            });
                        ui.label(format!("{}  {name}", icon::HISTORY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::danger(ui, icon::TRASH, "Hapus Recovery").clicked() {
                                action = Some(Action::Ask(Ask::Discard(Box::new(pending.clone()))));
                            }
                            if ui.button("Abaikan").clicked() {
                                action = Some(Action::Ignore(pending.clone()));
                            }
                            if pending.project.is_some()
                                && widgets::primary(ui, icon::HISTORY, "Pulihkan", true).clicked()
                            {
                                action = Some(Action::Restore(pending.clone()));
                            }
                        });
                    });
                });
            }
            ui.add_space(16.0);
        }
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
                icon::FOLDER_OPEN,
                "Belum ada project terbaru",
                "Buat project baru atau buka file yang sudah ada.",
            );
            return action;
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
        for (path, name) in list {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !path.exists() {
                            if ui.button("Keluarkan dari daftar").clicked() {
                                action = Some(Action::Forget(path.clone()));
                            }
                            let color = theme::palette(ui).warning;
                            widgets::badge(ui, icon::WARNING, "File tidak ditemukan", color);
                        } else if widgets::button(ui, icon::FOLDER_OPEN, "Buka").clicked() {
                            action = Some(Action::Switch(Next::Open(path.clone())));
                        }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&name).family(theme::semibold()))
                                    .truncate(),
                            );
                            let mut detail = path.display().to_string();
                            if let Some(age) = modified.and_then(|t| t.elapsed().ok()) {
                                detail = format!("Diubah {} · {detail}", ago(age));
                            }
                            let color = theme::palette(ui).muted;
                            ui.add(
                                egui::Label::new(RichText::new(&detail).small().color(color))
                                    .truncate(),
                            )
                            .on_hover_text(&detail);
                        });
                    });
                });
            });
        }
        action
    }

    fn modal(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(ask) = &self.ask else { return Ok(()) };
        let (text, buttons): (String, &[&str]) = match ask {
            Ask::LeaveDesigner(_) => (
                "Draf pola belum disimpan. Buang perubahan?".into(),
                &["Buang", "Batal"],
            ),
            Ask::Close(_) => (
                "Simpan perubahan sebelum menutup?".into(),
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
        egui::Modal::new(egui::Id::new("ask")).show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::title(ui, "Konfirmasi");
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for &b in buttons {
                    let clicked = match b {
                        "Simpan" => widgets::primary(ui, icon::SAVE, b, true).clicked(),
                        "Batal" => ui.button(b).clicked(),
                        _ => widgets::danger(ui, icon::TRASH, b).clicked(),
                    };
                    if clicked {
                        choice = Some(b);
                    }
                }
            });
        });
        let Some(choice) = choice else { return Ok(()) };
        let Some(ask) = self.ask.take() else {
            return Ok(());
        };
        match (ask, choice) {
            (_, "Batal") => {}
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
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.admin.as_ref().is_some_and(Admin::is_dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ask = Some(Ask::LeaveDesigner(Next::Quit));
            } else if self.session.as_ref().is_some_and(Session::is_dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ask = Some(Ask::Close(Next::Quit));
            } else {
                let r = self.discard();
                self.report(r);
            }
        }
        let nav = self.sidebar(ctx);
        let top = egui::TopBottomPanel::top("bar")
            .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(8))
            .show(ctx, |ui| self.toolbar(ui))
            .inner;
        let mut action = nav.or(top);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| self.status_bar(ui));
        if self.session.is_none() && self.screen == Screen::Designer {
            if let Some(admin) = &mut self.admin {
                match admin.show(ctx, &self.library) {
                    Ok(Some(message)) => self.message = message,
                    Ok(None) => {}
                    Err(e) => self.report(Err(e)),
                }
            }
        } else {
            let next = self.central(ctx);
            action = next.or(action);
        }
        if let Some(a) = action {
            let r = self.act(ctx, a);
            self.report(r);
        }
        let r = self.modal(ctx);
        self.report(r);
        self.settings(ctx);
        // Serahkan keadaan terbaru ke thread autosave.
        self.autosave.sync(&mut self.session);
        if let Some(e) = self.autosave.take_error() {
            self.last_error = Some(e.clone());
            self.message = e;
        }
    }
}

fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..=59 => "baru saja".into(),
        s @ 60..=3599 => format!("{} menit lalu", s / 60),
        s @ 3600..=86_399 => format!("{} jam lalu", s / 3600),
        s => format!("{} hari lalu", s / 86_400),
    }
}
