//! Autosave di thread sendiri, tidak bergantung pada loop gambar UI.
use crate::{Origin, Project, Recovery, Session};
use anyhow::{Context, Result};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

type Snapshot = (Project, Option<Origin>);
type Notify = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    /// Isi project aktif yang belum disimpan. `None` bila tidak ada perubahan.
    latest: Option<Snapshot>,
    /// Perubahan belum disimpan pada tab yang sedang tidak aktif.
    parked: Vec<Snapshot>,
    written: Vec<Snapshot>,
    due: Option<Instant>,
    error: Option<String>,
    /// Kapan recovery terakhir berhasil ditulis, selama masih ada perubahan.
    saved_at: Option<Instant>,
    stop: bool,
}

impl State {
    fn unsaved(&self) -> impl Iterator<Item = &Snapshot> {
        self.latest.iter().chain(&self.parked)
    }

    /// Yang belum ada salinan recovery-nya.
    fn pending(&self) -> Vec<Snapshot> {
        self.unsaved()
            .filter(|s| !self.written.contains(s))
            .cloned()
            .collect()
    }
}

struct Shared {
    state: Mutex<State>,
    /// Dipegang selama menulis atau menghapus recovery. Selalu diambil sebelum `state`,
    /// agar `sync` tiap frame tidak menunggu penulisan file besar.
    io: Mutex<()>,
    wake: Condvar,
    recovery: Recovery,
    interval: Duration,
    notify: Notify,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn io(&self) -> MutexGuard<'_, ()> {
        self.io.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) {
        let _io = self.io();
        let pending = self.lock().pending();
        if pending.is_empty() {
            self.lock().due = None;
            return;
        }
        let mut failed = None;
        for snapshot in pending {
            let (project, origin) = &snapshot;
            match self.recovery.write(project, origin.as_ref()) {
                Ok(path) => {
                    log::info!("Autosave berhasil: {}", path.display());
                    let mut state = self.lock();
                    state.written.retain(|w| w.0.id != project.id);
                    state.written.push(snapshot);
                    state.saved_at = Some(Instant::now());
                }
                Err(e) => {
                    log::error!("Autosave gagal (dicoba lagi): {e:#}");
                    failed = Some(format!("Autosave gagal: {e:#}"));
                }
            }
        }
        let mut state = self.lock();
        state.due = (failed.is_some() || !state.pending().is_empty())
            .then(|| Instant::now() + self.interval);
        state.error = failed;
        drop(state);
        (self.notify)();
    }

    /// Sesuaikan jadwal setelah daftar perubahan berubah.
    fn plan(&self, state: &mut State) {
        let ids: Vec<String> = state.unsaved().map(|s| s.0.id.clone()).collect();
        state.written.retain(|w| ids.contains(&w.0.id));
        if ids.is_empty() {
            state.due = None;
            state.error = None;
            state.saved_at = None;
        } else if state.pending().is_empty() {
            state.due = None;
        } else if state.due.is_none() {
            state.due = Some(Instant::now() + self.interval);
            self.wake.notify_all();
        }
    }

    fn run(&self) {
        let mut state = self.lock();
        while !state.stop {
            let now = Instant::now();
            state = match state.due {
                None => self
                    .wake
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(due) if due > now => {
                    self.wake
                        .wait_timeout(state, due - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                Some(_) => {
                    drop(state);
                    self.write();
                    self.lock()
                }
            };
        }
        // Keluar tanpa sempat menutup project (misalnya logoff): tulis yang tertunda.
        let pending = state.due.is_some();
        drop(state);
        if pending {
            self.write();
        }
    }
}

pub struct Autosaver {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Autosaver {
    pub fn start(
        recovery: Recovery,
        interval: Duration,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            io: Mutex::default(),
            wake: Condvar::new(),
            recovery,
            interval,
            notify: Box::new(notify),
        });
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("autosave".into())
            .spawn(move || worker.run())
            .context("Thread autosave tidak bisa dimulai")?;
        log::info!("Autosave aktif, jeda {} detik", interval.as_secs());
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn recovery(&self) -> &Recovery {
        &self.shared.recovery
    }

    /// Jalankan operasi project tanpa bisa disela autosave, lalu jadwalkan ulang.
    /// Ini mencegah recovery lama tertulis lagi setelah Simpan atau Jangan Simpan.
    pub fn with<T>(
        &self,
        session: &mut Option<Session>,
        f: impl FnOnce(&mut Option<Session>, &Recovery) -> T,
    ) -> T {
        let _io = self.shared.io();
        let result = f(session, &self.shared.recovery);
        self.schedule(session);
        result
    }

    /// Panggil setelah project mungkin berubah. Tidak pernah menunggu penulisan file.
    pub fn sync(&self, session: &mut Option<Session>) {
        self.schedule(session);
    }

    /// Daftarkan tab yang tidak aktif; isinya tidak berubah sampai dibuka lagi.
    pub fn park<'a>(&self, sessions: impl IntoIterator<Item = &'a Session>) {
        let parked = sessions.into_iter().filter_map(Session::unsaved).collect();
        let mut state = self.shared.lock();
        state.parked = parked;
        self.shared.plan(&mut state);
    }

    fn schedule(&self, session: &Option<Session>) {
        let mut state = self.shared.lock();
        state.latest = session.as_ref().and_then(Session::unsaved);
        self.shared.plan(&mut state);
    }

    /// Detik sejak recovery terakhir ditulis; `None` bila belum ada untuk perubahan sekarang.
    pub fn saved_seconds_ago(&self) -> Option<u64> {
        self.shared.lock().saved_at.map(|t| t.elapsed().as_secs())
    }

    pub fn take_error(&self) -> Option<String> {
        self.shared.lock().error.take()
    }
}

impl Drop for Autosaver {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
