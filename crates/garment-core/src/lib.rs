//! Domain, format `.gstudio`, sesi project, dan penyimpanan lokal. Tidak bergantung pada UI.
mod autosave;
pub mod fabrics;
mod file;
pub mod history;
mod lock;
mod recent;
mod recovery;
mod session;
pub mod studio;
mod summary;
pub mod templates;

pub use autosave::Autosaver;
pub use file::{load, save, Project, FORMAT_VERSION};
pub use lock::{AdminLock, MIN_PASSWORD};
pub use recent::Recent;
pub use recovery::{Origin, Pending, Recovery};
pub use session::{file_name_for, Session};
pub use summary::{duplicate_file, rename_file, summary, Summary};

use std::{fs, io, path::Path};

/// Kunci file eksklusif. `Ok(None)` berarti sedang dipegang proses lain.
/// Kunci dilepas otomatis oleh sistem operasi saat proses berakhir, termasuk crash.
pub fn try_lock(path: &Path) -> io::Result<Option<fs::File>> {
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}
