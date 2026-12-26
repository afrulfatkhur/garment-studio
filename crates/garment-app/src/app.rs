//! Tampilan dan interaksi. Aturan penyimpanan ada di `garment_core::Session`.
use crate::{admin::Admin, templates, viewer::Viewer};
use anyhow::{Context as _, Result};
use eframe::egui;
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
        let autosave = Autosaver::start(recovery, AUTOSAVE, move || ctx.request_repaint())?;
        let (library, library_warning) = Library::open_or_repair(&data.join("patterns.db"))?;
        let message = [warning, library_warning]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        Ok(Self {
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

    fn discard(&mut self) -> Result<()> {
        self.autosave.with(&mut self.session, |s, r| {
            s.take().map_or(Ok(()), |s| s.discard(r))
        })
    }

    /// Tutup project aktif (sudah tersimpan atau dibuang), lalu lanjut.
    fn go(&mut self, ctx: &egui::Context, next: Next) -> Result<()> {
        self.discard()?;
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
                self.save(false)?;
            }
            Action::SaveAs => {
                self.save(true)?;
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

    fn toolbar(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("GARMENT STUDIO").strong().size(12.0));
            ui.separator();
            if ui.button("Home").clicked() {
                action = Some(Action::Switch(Next::Home));
            }
            if ui.button("Templates").clicked() {
                action = Some(Action::Switch(Next::Templates));
            }
            if self.admin.is_some() && ui.button("Pattern Designer").clicked() {
                action = Some(Action::Switch(Next::Designer));
            }
            ui.separator();
            if ui.button("+ New project").clicked() {
                action = Some(Action::Switch(Next::New));
            }
            if ui.button("Open").clicked() {
                action = Some(Action::Browse);
            }
            if let Some(session) = &self.session {
                ui.separator();
                if ui.button("Save").clicked() {
                    action = Some(Action::Save);
                }
                if ui.button("Save as").clicked() {
                    action = Some(Action::SaveAs);
                }
                if ui.button("Duplicate").clicked() {
                    action = Some(Action::Duplicate);
                }
                if session.path().is_some() && ui.button("Delete").clicked() {
                    action = Some(Action::Ask(Ask::Delete));
                }
                if ui.button("Close project").clicked() {
                    action = Some(Action::Switch(Next::Home));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let status = if session.is_dirty() {
                        "Unsaved changes"
                    } else {
                        "Saved"
                    };
                    ui.label(
                        egui::RichText::new(status)
                            .size(11.0)
                            .color(egui::Color32::GRAY),
                    );
                });
            }
        });
        action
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
                    ui.label("Nama project");
                    let mut name = s.project().name.clone();
                    if ui.text_edit_singleline(&mut name).changed() {
                        s.rename(&name);
                        self.message.clear();
                    }
                    if let Some(pattern) = &s.project().pattern {
                        self.viewer.canvas(ui, pattern);
                    }
                    None
                } else if self.screen == Screen::Home {
                    egui::ScrollArea::vertical()
                        .show(ui, |ui| self.dashboard(ui))
                        .inner
                } else if let Some(pattern) = &self.preview {
                    let mut action = None;
                    let mut back = false;
                    ui.horizontal(|ui| {
                        back = ui.button("Kembali ke library").clicked();
                        if ui.button("Select Template").clicked() {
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
                        ui.label(format!("Library tidak bisa dibaca: {e}"));
                        Vec::new()
                    });
                    match templates::show(ui, &list)? {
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

    fn dashboard(&self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("GARMENT DESIGN WORKSPACE")
                        .size(11.0)
                        .strong()
                        .color(egui::Color32::from_rgb(92, 125, 164)),
                );
                ui.add_space(6.0);
                ui.heading(
                    egui::RichText::new("Create your next garment.")
                        .size(30.0)
                        .strong(),
                );
                ui.label(
                    egui::RichText::new(
                        "Pattern making, artwork preparation and 3D presentation in one workspace.",
                    )
                    .color(egui::Color32::GRAY),
                );
            });
        });
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_size(egui::vec2(230.0, 112.0));
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("START")
                            .size(10.0)
                            .strong()
                            .color(egui::Color32::GRAY),
                    );
                    ui.heading("New project");
                    ui.label("Start with a garment workspace.");
                    if ui.button("+ Create project").clicked() {
                        action = Some(Action::Switch(Next::New));
                    }
                });
            });
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_size(egui::vec2(230.0, 112.0));
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("CONTINUE")
                            .size(10.0)
                            .strong()
                            .color(egui::Color32::GRAY),
                    );
                    ui.heading("Open project");
                    ui.label("Continue a saved .gstudio file.");
                    if ui.button("Browse files").clicked() {
                        action = Some(Action::Browse);
                    }
                });
            });
        });
        ui.add_space(24.0);
        if !self.pending.is_empty() {
            ui.heading("Recovery");
            ui.label(
                egui::RichText::new("Unsaved work from a previous session.")
                    .size(11.0)
                    .color(egui::Color32::GRAY),
            );
            for pending in &self.pending {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = pending.project.as_ref().map_or("Unreadable recovery", |p| {
                            if p.name.trim().is_empty() {
                                "(untitled project)"
                            } else {
                                &p.name
                            }
                        });
                        ui.label(name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Delete recovery").clicked() {
                                action = Some(Action::Ask(Ask::Discard(Box::new(pending.clone()))));
                            }
                            if ui.button("Ignore").clicked() {
                                action = Some(Action::Ignore(pending.clone()));
                            }
                            if pending.project.is_some() && ui.button("Restore").clicked() {
                                action = Some(Action::Restore(pending.clone()));
                            }
                        });
                    });
                });
            }
            ui.add_space(18.0);
        }
        ui.heading("Recent projects");
        ui.label(
            egui::RichText::new("Your latest work appears here.")
                .size(11.0)
                .color(egui::Color32::GRAY),
        );
        let list = self.recent.list().unwrap_or_else(|error| {
            ui.label(format!("Recent list unavailable: {error}"));
            Vec::new()
        });
        if list.is_empty() {
            ui.add_space(8.0);
            ui.label("No recent projects yet. Create a new project or open an existing one.");
        }
        for (path, name) in list {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&name).strong());
                        ui.label(
                            egui::RichText::new(path.display().to_string())
                                .size(10.0)
                                .color(egui::Color32::GRAY),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !path.exists() {
                            ui.label("File not found");
                            if ui.button("Remove").clicked() {
                                action = Some(Action::Forget(path.clone()));
                            }
                        } else if ui.button("Open project").clicked() {
                            action = Some(Action::Switch(Next::Open(path.clone())));
                        }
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
            ui.set_max_width(420.0);
            ui.label(text);
            ui.horizontal(|ui| {
                for &b in buttons {
                    if ui.button(b).clicked() {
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
                if self.save(false)? {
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
        let mut action = egui::TopBottomPanel::top("bar")
            .show(ctx, |ui| self.toolbar(ui))
            .inner;
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| ui.label(&self.message));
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
        // Serahkan keadaan terbaru ke thread autosave.
        self.autosave.sync(&mut self.session);
        if let Some(e) = self.autosave.take_error() {
            self.message = e;
        }
    }
}
