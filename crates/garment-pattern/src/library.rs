//! Library template berversi di SQLite (`patterns.db`).
//! Versi terbit tidak pernah diubah; perubahan dibuat sebagai draf versi baru.
use crate::{basic_tee_m, basic_tee_m_sewn, validate, Piece, Template};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, ErrorCode, OptionalExtension};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Draft,
    Published,
    Retired,
}

impl Status {
    fn parse(s: &str) -> Status {
        match s {
            "published" => Status::Published,
            "retired" => Status::Retired,
            _ => Status::Draft,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub id: String,
    pub size: String,
    pub version: u32,
}

impl Template {
    pub fn key(&self) -> Key {
        Key {
            id: self.id.clone(),
            size: self.size.clone(),
            version: self.version,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub template: Template,
    pub status: Status,
}

pub struct Library(Connection);

fn prepare(c: Connection) -> rusqlite::Result<Connection> {
    let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let corrupt = || {
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            None,
        )
    };
    if check != "ok" {
        return Err(corrupt());
    }
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS pattern_versions(
            id TEXT NOT NULL, size TEXT NOT NULL, version INTEGER NOT NULL,
            status TEXT NOT NULL, data TEXT NOT NULL,
            PRIMARY KEY(id, size, version))",
    )?;
    if c.prepare("SELECT id, size, version, status, data FROM pattern_versions")
        .is_err()
    {
        return Err(corrupt());
    }
    Ok(c)
}

impl Library {
    fn init(c: Connection) -> Result<Self> {
        let library = Self(c);
        let tee = basic_tee_m_sewn();
        let data = serde_json::to_string(&tee)?;
        library.0.execute(
            "INSERT OR IGNORE INTO pattern_versions VALUES(?1, ?2, ?3, 'published', ?4)",
            params![tee.id, tee.size, tee.version, data],
        )?;
        // Bawaan lama tanpa jahitan yang belum pernah diubah diganti dengan yang berjahitan.
        library.0.execute(
            "UPDATE pattern_versions SET data = ?4
             WHERE id = ?1 AND size = ?2 AND version = ?3 AND data = ?5",
            params![
                tee.id,
                tee.size,
                tee.version,
                data,
                serde_json::to_string(&basic_tee_m())?
            ],
        )?;
        Ok(library)
    }

    fn try_open(db: &Path) -> rusqlite::Result<Connection> {
        Connection::open(db).and_then(prepare)
    }

    /// Database rusak dipindahkan (tidak dihapus). Galat lain: hanya template bawaan di memori.
    pub fn open_or_repair(db: &Path) -> Result<(Self, Option<String>)> {
        let error = match Self::try_open(db) {
            Ok(c) => return Ok((Self::init(c)?, None)),
            Err(e) => e,
        };
        log::error!("patterns.db tidak bisa dibuka: {error}");
        if matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        ) {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let backup = db.with_extension(format!("db.rusak-{stamp}"));
            std::fs::rename(db, &backup).context("Gagal mencadangkan library pola")?;
            let journal = db.with_extension("db-journal");
            if journal.exists() {
                std::fs::rename(journal, backup.with_extension("journal"))?;
            }
            let warning = format!(
                "Library pola rusak dan dibuat ulang dengan template bawaan. Cadangan: {}",
                backup.display()
            );
            return Ok((Self::init(Self::try_open(db)?)?, Some(warning)));
        }
        let memory = prepare(Connection::open_in_memory()?)?;
        let warning = "Library pola tidak bisa diakses; hanya template bawaan yang tersedia.";
        Ok((Self::init(memory)?, Some(warning.into())))
    }

    /// Semua versi, terbaru dulu. Baris yang tidak terbaca dilewati dan dicatat.
    pub fn all(&self) -> Result<Vec<Entry>> {
        let mut q = self
            .0
            .prepare("SELECT status, data FROM pattern_versions ORDER BY id, size, version DESC")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (status, data) = row?;
            match serde_json::from_str::<Template>(&data) {
                Ok(template) if validate(&template).is_empty() => out.push(Entry {
                    template,
                    status: Status::parse(&status),
                }),
                _ => log::warn!("Template tidak valid di library, dilewati"),
            }
        }
        Ok(out)
    }

    /// Yang dilihat pengguna biasa: versi terbit tertinggi tiap (id, ukuran).
    pub fn published(&self) -> Result<Vec<Template>> {
        let mut out: Vec<Template> = Vec::new();
        for e in self.all()? {
            let t = e.template;
            if e.status == Status::Published
                && !out.iter().any(|o| o.id == t.id && o.size == t.size)
            {
                out.push(t);
            }
        }
        Ok(out)
    }

    pub fn get(&self, key: &Key) -> Result<Option<Entry>> {
        let row: Option<(String, String)> = self
            .0
            .query_row(
                "SELECT status, data FROM pattern_versions WHERE id=?1 AND size=?2 AND version=?3",
                params![key.id, key.size, key.version],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(status, data)| {
            Ok(Entry {
                template: serde_json::from_str(&data)?,
                status: Status::parse(&status),
            })
        })
        .transpose()
    }

    fn insert(&self, t: &Template) -> Result<()> {
        let errors = validate(t);
        if !errors.is_empty() {
            bail!("{}", errors.join("; "));
        }
        self.0
            .execute(
                "INSERT INTO pattern_versions VALUES(?1, ?2, ?3, 'draft', ?4)",
                params![t.id, t.size, t.version, serde_json::to_string(t)?],
            )
            .context("Template dengan ukuran dan versi itu sudah ada")?;
        Ok(())
    }

    /// Simpan draf. `key` adalah identitas draf sebelum diedit.
    pub fn save_draft(&self, key: &Key, t: &Template) -> Result<()> {
        if t.id != key.id || t.version != key.version {
            bail!("ID dan versi tidak boleh diubah");
        }
        if t.size != key.size && key.version != 1 {
            bail!("Ukuran hanya bisa diubah pada draf versi 1");
        }
        let errors = validate(t);
        if !errors.is_empty() {
            bail!("{}", errors.join("; "));
        }
        let changed = self
            .0
            .execute(
                "UPDATE pattern_versions SET size=?4, data=?5
                 WHERE id=?1 AND size=?2 AND version=?3 AND status='draft'",
                params![
                    key.id,
                    key.size,
                    key.version,
                    t.size,
                    serde_json::to_string(t)?
                ],
            )
            .context("Ukuran itu sudah ada")?;
        if changed == 0 {
            // Draf yang baru ada di memori (mis. hasil import PDF) disimpan sebagai baris baru.
            if self.get(key)?.is_none() {
                return self.insert(t);
            }
            bail!("Hanya draf yang bisa diubah");
        }
        Ok(())
    }

    /// Draf versi berikutnya. Bila sudah ada draf, draf itu yang dikembalikan.
    pub fn new_version(&self, id: &str, size: &str) -> Result<Template> {
        let versions: Vec<Entry> = self
            .all()?
            .into_iter()
            .filter(|e| e.template.id == id && e.template.size == size)
            .collect();
        if let Some(draft) = versions.iter().find(|e| e.status == Status::Draft) {
            return Ok(draft.template.clone());
        }
        let mut t = versions
            .first()
            .context("Template tidak ditemukan")?
            .template
            .clone();
        t.version += 1;
        self.insert(&t)?;
        Ok(t)
    }

    /// Template baru (draf) dengan satu komponen persegi sebagai awal.
    pub fn create(&self, name: &str, size: &str) -> Result<Template> {
        let t = Template {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            category: "T-Shirt".into(),
            size: size.into(),
            version: 1,
            pieces: vec![Piece::rectangle(
                "piece-1".into(),
                "Komponen 1",
                300.0,
                400.0,
            )],
            pdf_imports: Vec::new(),
            seams: Vec::new(),
            artwork_assets: Vec::new(),
            artworks: Vec::new(),
            panel_styles: Vec::new(),
        };
        self.insert(&t)?;
        Ok(t)
    }

    /// Salin sebagai ukuran lain dari template yang sama (geometri diedit sesudahnya).
    pub fn new_size(&self, source: &Template, size: &str) -> Result<Template> {
        if self
            .all()?
            .iter()
            .any(|e| e.template.id == source.id && e.template.size == size)
        {
            bail!("Ukuran {size} sudah ada");
        }
        let t = Template {
            size: size.into(),
            version: 1,
            ..source.clone()
        };
        self.insert(&t)?;
        Ok(t)
    }

    pub fn publish(&self, key: &Key) -> Result<()> {
        let entry = self.get(key)?.context("Draf tidak ditemukan")?;
        if entry.status != Status::Draft || !validate(&entry.template).is_empty() {
            bail!("Hanya draf yang valid yang bisa diterbitkan");
        }
        self.0.execute(
            "UPDATE pattern_versions SET status='published' WHERE id=?1 AND size=?2 AND version=?3",
            params![key.id, key.size, key.version],
        )?;
        Ok(())
    }

    /// Sembunyikan dari pengguna. Datanya tetap ada untuk project lama.
    pub fn retire(&self, id: &str, size: &str) -> Result<()> {
        self.0.execute(
            "UPDATE pattern_versions SET status='retired' WHERE id=?1 AND size=?2 AND status='published'",
            params![id, size],
        )?;
        Ok(())
    }
}
