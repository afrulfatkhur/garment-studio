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
    /// Isi yang belum disimpan pengguna. `None` bila tidak ada perubahan.
    latest: Option<Snapshot>,
    written: Option<Snapshot>,
    due: Option<Instant>,
    error: Option<String>,
    /// Kapan recovery terakhir berhasil ditulis, selama masih ada perubahan.
    saved_at: Option<Instant>,
    stop: bool,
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
        let Some(snapshot) = self.lock().latest.clone() else {
            self.lock().due = None;
            return;
        };
        let (project, origin) = &snapshot;
        let result = self.recovery.write(project, origin.as_ref());
        let mut state = self.lock();
        match result {
            Ok(path) => {
                log::info!("Autosave berhasil: {}", path.display());
                state.due = (state.latest.as_ref() != Some(&snapshot))
                    .then(|| Instant::now() + self.interval);
                state.written = Some(snapshot);
                state.saved_at = Some(Instant::now());
                state.error = None;
            }
            Err(e) => {
                log::error!("Autosave gagal (dicoba lagi): {e:#}");
                state.due = Some(Instant::now() + self.interval);
                state.error = Some(format!("Autosave gagal: {e:#}"));
            }
        }
        drop(state);
        (self.notify)();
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

    fn schedule(&self, session: &Option<Session>) {
        let mut state = self.shared.lock();
        state.latest = session.as_ref().and_then(Session::unsaved);
        if state.latest.is_none() {
            state.written = None;
            state.due = None;
            state.error = None;
            state.saved_at = None;
        } else if state.latest == state.written {
            state.due = None;
        } else if state.due.is_none() {
            state.due = Some(Instant::now() + self.shared.interval);
            self.shared.wake.notify_all();
        }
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
