//! Tampilan dan interaksi. Aturan penyimpanan ada di `garment_core::Session`.
use crate::{
    admin::Admin, icons::Icon, status_bar, templates, theme, toolbar, viewer::Viewer, widgets,
};
use anyhow::{Context as _, Result};
use eframe::egui::{self, RichText};
use garment_core::{file_name_for, load, Autosaver, Pending, Recent, Recovery, Session};
use garment_pattern::{Library, Template};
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
    ImportPdf,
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
    settings_open: bool,
    templates: templates::Filter,
    recent_query: String,
    recent_by_name: bool,
    new_project_open: bool,
    new_project_name: String,
    new_project_error: Option<String>,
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
            settings_open: false,
            templates: templates::Filter::default(),
            recent_query: String::new(),
            recent_by_name: false,
            new_project_open: false,
            new_project_name: String::new(),
            new_project_error: None,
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
                self.session = Some(session);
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
                self.new_project_open = true;
                self.new_project_error = None;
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
            Action::ImportPdf => {
                if self.session.is_none() && self.screen == Screen::Designer {
                    if let Some(admin) = &mut self.admin {
                        admin.choose_pdf();
                    }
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
            widgets::badge(ui, Icon::Alert, "Belum bisa disimpan", p.error)
                .on_hover_text(format!("{e:#}"));
        } else if self.save_failed {
            widgets::badge(ui, Icon::Alert, "Gagal menyimpan", p.error)
                .on_hover_text("Lihat pesan di status bar.");
        } else if session.is_dirty() {
            widgets::badge(ui, Icon::Warning, "Belum disimpan", p.warning);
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

    fn delete_tip(&self) -> (bool, &'static str) {
        if self.session.as_ref().is_some_and(|s| s.path().is_some()) {
            (true, "Hapus project (ke Recycle Bin)")
        } else {
            (false, "Belum ada file untuk dihapus")
        }
    }

    /// Menu utama dan pemilih ruang kerja.
    fn menu(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::TopBottomPanel::top("menu")
            .frame(toolbar::frame(ctx))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("Berkas", |ui| {
                        let open = self.session.is_some();
                        let mut entry = |ui: &mut egui::Ui, on: bool, label: &str, a: Action| {
                            if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                                action = Some(a);
                                ui.close_menu();
                            }
                        };
                        entry(ui, true, "Project baru", Action::Switch(Next::New));
                        entry(ui, true, "Buka project…", Action::Browse);
                        entry(
                            ui,
                            self.admin.is_some()
                                && self.session.is_none()
                                && self.screen == Screen::Designer,
                            "Import Pattern PDF…",
                            Action::ImportPdf,
                        );
                        ui.separator();
                        entry(ui, open, "Simpan", Action::Save);
                        entry(ui, open, "Simpan sebagai…", Action::SaveAs);
                        entry(ui, open, "Duplikat project…", Action::Duplicate);
                        let (can_delete, _) = self.delete_tip();
                        entry(ui, can_delete, "Hapus project", Action::Ask(Ask::Delete));
                        entry(ui, open, "Tutup project", Action::Switch(Next::Home));
                        ui.separator();
                        entry(ui, true, "Keluar", Action::Switch(Next::Quit));
                    });
                    ui.menu_button("Tampilan", |ui| {
                        let current = ui.ctx().options(|o| o.theme_preference);
                        for (preference, label) in [
                            (egui::ThemePreference::Light, "Tema terang"),
                            (egui::ThemePreference::Dark, "Tema gelap"),
                            (egui::ThemePreference::System, "Ikuti sistem"),
                        ] {
                            if ui.radio(current == preference, label).clicked() {
                                self.set_theme(ui.ctx(), preference);
                                ui.close_menu();
                            }
                        }
                    });
                    ui.menu_button("Bantuan", |ui| {
                        if ui.button("Tentang & tampilan").clicked() {
                            self.settings_open = true;
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    let at = |screen| self.session.is_none() && self.screen == screen;
                    if ui.selectable_label(at(Screen::Home), "Dashboard").clicked() {
                        action = Some(Action::Switch(Next::Home));
                    }
                    if ui
                        .selectable_label(at(Screen::Templates), "Pattern Library")
                        .clicked()
                    {
                        action = Some(Action::Switch(Next::Templates));
                    }
                    if self.admin.is_some()
                        && ui
                            .selectable_label(at(Screen::Designer), "Pattern Designer")
                            .clicked()
                    {
                        action = Some(Action::Switch(Next::Designer));
                    }
                    if self.session.is_some() {
                        let _ = ui.selectable_label(true, "Project aktif");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.theme_switch(ui);
                    });
                });
            });
        action
    }

    /// Toolbar kontekstual untuk layar selain Pattern Designer.
    fn context_bar(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        toolbar::context_bar(ctx, |ui| {
            let mut command = |ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool, a: Action| {
                if widgets::icon_button(ui, icon, tip, on, false).clicked() {
                    action = Some(a);
                }
            };
            command(
                ui,
                Icon::New,
                "Project baru",
                true,
                Action::Switch(Next::New),
            );
            command(ui, Icon::Open, "Buka project", true, Action::Browse);
            if self.session.is_some() {
                command(ui, Icon::Save, "Simpan", true, Action::Save);
                command(ui, Icon::SaveAs, "Simpan sebagai", true, Action::SaveAs);
                command(
                    ui,
                    Icon::Duplicate,
                    "Duplikat project",
                    true,
                    Action::Duplicate,
                );
                let (can_delete, tip) = self.delete_tip();
                command(ui, Icon::Trash, tip, can_delete, Action::Ask(Ask::Delete));
                command(
                    ui,
                    Icon::Close,
                    "Tutup project",
                    true,
                    Action::Switch(Next::Home),
                );
            }
            ui.separator();
            let title = RichText::new(self.page_title()).family(theme::semibold());
            ui.add(egui::Label::new(title).truncate());
            if let Some(pattern) = self
                .session
                .as_ref()
                .and_then(|s| s.project().pattern.as_ref())
            {
                ui.separator();
                self.viewer.controls(ui, pattern);
            } else if self.session.is_none() && self.screen == Screen::Templates {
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
        });
        action
    }

    fn settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let response = widgets::modal(ctx, "settings").show(ctx, |ui| {
            ui.set_width(360.0);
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

    fn status_bar(&self, ctx: &egui::Context) {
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
                    widgets::muted(ui, "Siap");
                }
            },
        );
    }

    /// Pola yang sedang tampil di kanvas viewer.
    fn shown_pattern(&self) -> Option<&Template> {
        match &self.session {
            Some(s) => s.project().pattern.as_ref(),
            None => self
                .preview
                .as_ref()
                .filter(|_| self.screen == Screen::Templates),
        }
    }

    fn central(&mut self, ctx: &egui::Context) -> Option<Action> {
        let dark = ctx.style().visuals.dark_mode;
        // Rel dan dok harus dibuat sebelum panel tengah.
        if let Some(s) = &mut self.session {
            self.viewer.rail(ctx, true);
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
        } else if self.screen == Screen::Templates {
            if let Some(_pattern) = &self.preview {
                self.viewer.rail(ctx, false);
                self.viewer.dock(ctx, None, |_| {});
            }
        }
        let canvas = self.shown_pattern().is_some();
        let fill = if canvas {
            theme::of(dark).canvas
        } else {
            theme::of(dark).bg
        };
        let margin = if canvas { 0 } else { 12 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill).inner_margin(margin))
            .show(ctx, |ui| {
                if let Some(s) = &mut self.session {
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
                } else if self.screen == Screen::Home {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.dashboard(ui))
                        .inner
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
            .inner
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.set_max_width(960.0);
        ui.heading("Selamat datang");
        widgets::muted(ui, "Mulai pola baru atau lanjutkan project Anda.");
        ui.add_space(6.0);
        ui.columns(3, |columns| {
            let cards = [
                (
                    Icon::New,
                    "Project baru",
                    "Mulai dari pola T-Shirt terbit.",
                    "Buat project",
                ),
                (
                    Icon::Open,
                    "Buka project",
                    "Lanjutkan file .gstudio.",
                    "Cari file",
                ),
                (
                    Icon::Library,
                    "Pattern Library",
                    "Lihat pola yang tersedia.",
                    "Buka library",
                ),
            ];
            for (i, (icon, title, hint, label)) in cards.into_iter().enumerate() {
                let ui = &mut columns[i];
                widgets::card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    widgets::title(ui, title);
                    widgets::muted(ui, hint);
                    let clicked = if i == 0 {
                        widgets::primary(ui, icon, label, true).clicked()
                    } else {
                        widgets::button(ui, icon, label).clicked()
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
        ui.add_space(10.0);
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
                        let color = theme::palette(ui).muted;
                        widgets::glyph(ui, Icon::History, 16.0, color);
                        ui.label(name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::danger(ui, Icon::Trash, "Hapus Recovery").clicked() {
                                action = Some(Action::Ask(Ask::Discard(Box::new(pending.clone()))));
                            }
                            if ui.button("Abaikan").clicked() {
                                action = Some(Action::Ignore(pending.clone()));
                            }
                            if pending.project.is_some()
                                && widgets::primary(ui, Icon::History, "Pulihkan", true).clicked()
                            {
                                action = Some(Action::Restore(pending.clone()));
                            }
                        });
                    });
                });
            }
            ui.add_space(10.0);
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
                Icon::Open,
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
                            widgets::badge(ui, Icon::Warning, "File tidak ditemukan", color);
                        } else if widgets::button(ui, Icon::Open, "Buka").clicked() {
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
        widgets::modal(ctx, "ask").show(ctx, |ui| {
            ui.set_width(420.0);
            widgets::title(ui, "Konfirmasi");
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for &b in buttons {
                    let clicked = match b {
                        "Simpan" => widgets::primary(ui, Icon::Save, b, true).clicked(),
                        "Batal" => ui.button(b).clicked(),
                        _ => widgets::danger(ui, Icon::Trash, b).clicked(),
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
        let menu = self.menu(ctx);
        self.status_bar(ctx);
        let open_shortcut = !ctx.wants_keyboard_input()
            && ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::O));
        let save_shortcut = !ctx.wants_keyboard_input()
            && ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::S));
        let designer =
            self.session.is_none() && self.screen == Screen::Designer && self.admin.is_some();
        let mut action = if !designer && save_shortcut {
            Some(Action::Save)
        } else {
            open_shortcut.then_some(Action::Browse).or(menu)
        };
        if designer {
            if let Some(admin) = &mut self.admin {
                match admin.show(ctx, &self.library) {
                    Ok(Some(message)) => self.message = message,
                    Ok(None) => {}
                    Err(e) => self.report(Err(e)),
                }
            }
        } else {
            let bar = self.context_bar(ctx);
            let next = self.central(ctx);
            action = next.or(bar).or(action);
        }
        if let Some(a) = action {
            let r = self.act(ctx, a);
            self.report(r);
        }
        let r = self.modal(ctx);
        self.report(r);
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

fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..=59 => "baru saja".into(),
        s @ 60..=3599 => format!("{} menit lalu", s / 60),
        s @ 3600..=86_399 => format!("{} jam lalu", s / 3600),
        s => format!("{} hari lalu", s / 86_400),
    }
}
