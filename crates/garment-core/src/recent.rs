//! Daftar project terbaru (SQLite), dengan pemulihan bila database rusak.
use anyhow::{Context, Result};
use rusqlite::{params, Connection, ErrorCode};
use std::path::{Path, PathBuf};

pub struct Recent(Connection);

fn prepare(c: Connection) -> rusqlite::Result<Connection> {
    let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(corrupt());
    }
    c.execute_batch("CREATE TABLE IF NOT EXISTS recent(path TEXT PRIMARY KEY, name TEXT NOT NULL, seq INTEGER NOT NULL)")?;
    // Tabel dengan kolom yang salah juga dianggap rusak.
    if c.prepare("SELECT path, name, seq FROM recent").is_err() {
        return Err(corrupt());
    }
    Ok(c)
}

fn corrupt() -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
        None,
    )
}

impl Recent {
    fn try_open(db: &Path) -> rusqlite::Result<Self> {
        Connection::open(db).and_then(prepare).map(Self)
    }

    /// Selalu menghasilkan daftar yang bisa dipakai. Teks kedua adalah peringatan untuk pengguna.
    /// Database rusak dipindahkan (tidak dihapus). Galat lain tidak menyentuh file sama sekali.
    pub fn open_or_repair(db: &Path) -> Result<(Self, Option<String>)> {
        let error = match Self::try_open(db) {
            Ok(r) => return Ok((r, None)),
            Err(e) => e,
        };
        log::error!("recent.db tidak bisa dibuka: {error}");
        let is_corrupt = matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        );
        if is_corrupt {
            let backup = db.with_extension(format!("db.rusak-{}", uuid::Uuid::new_v4()));
            std::fs::rename(db, &backup).context("Gagal mencadangkan database rusak")?;
            let journal = db.with_extension("db-journal");
            if journal.exists() {
                std::fs::rename(journal, backup.with_extension("journal"))?;
            }
            let warning = format!(
                "Daftar project terbaru rusak dan dibuat ulang. File project Anda tidak diubah. Cadangan: {}",
                backup.display()
            );
            return Ok((Self::try_open(db)?, Some(warning)));
        }
        let memory = prepare(Connection::open_in_memory()?)?;
        let warning = "Daftar project terbaru tidak bisa diakses, sehingga hanya disimpan sementara. File project Anda tidak diubah.";
        Ok((Self(memory), Some(warning.into())))
    }

    pub fn touch(&self, path: &Path, name: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO recent VALUES(?1, ?2, (SELECT COALESCE(MAX(seq),0)+1 FROM recent))",
            params![path.to_string_lossy(), name],
        )?;
        Ok(())
    }

    pub fn remove(&self, path: &Path) -> Result<()> {
        self.0
            .execute("DELETE FROM recent WHERE path=?1", [path.to_string_lossy()])?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<(PathBuf, String)>> {
        let mut q = self
            .0
            .prepare("SELECT path, name FROM recent ORDER BY seq DESC LIMIT 20")?;
        let rows = q.query_map([], |r| {
            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
