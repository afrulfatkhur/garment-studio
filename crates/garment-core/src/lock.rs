//! Kunci mode admin: hash kata sandi bergaram di folder data.
//! Mencegah menu admin terbuka tak sengaja; bukan pengamanan terhadap pemilik komputer,
//! yang selalu bisa menghapus file ini atau mengubah data lokalnya sendiri.

use anyhow::{Context as _, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::hash_map::RandomState,
    fs,
    hash::{BuildHasher, Hasher},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const MIN_PASSWORD: usize = 6;
const ROUNDS: u32 = 100_000;

pub struct AdminLock {
    file: PathBuf,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(salt: &str, password: &str) -> String {
    let mut hash = Sha256::digest([salt.as_bytes(), password.as_bytes()].concat());
    for _ in 0..ROUNDS {
        hash = Sha256::digest([&hash[..], salt.as_bytes()].concat());
    }
    hex(&hash)
}

fn salt() -> String {
    // `RandomState` diberi benih acak oleh sistem operasi.
    let mut hasher = RandomState::new().build_hasher();
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    hasher.write_u128(now.map_or(0, |d| d.as_nanos()));
    format!("{:016x}", hasher.finish())
}

impl AdminLock {
    pub fn new(data: &Path) -> Self {
        Self {
            file: data.join("admin.key"),
        }
    }

    /// `false` berarti kata sandi belum pernah dibuat.
    pub fn is_set(&self) -> bool {
        self.file.exists()
    }

    pub fn set(&self, password: &str) -> Result<()> {
        anyhow::ensure!(
            password.chars().count() >= MIN_PASSWORD,
            "Kata sandi minimal {MIN_PASSWORD} karakter"
        );
        let salt = salt();
        let text = format!("{salt} {}\n", digest(&salt, password));
        let partial = self.file.with_extension("part");
        fs::write(&partial, text)
            .and_then(|()| fs::rename(&partial, &self.file))
            .context("Kata sandi admin tidak tersimpan")
    }

    /// File yang rusak tidak pernah membuka mode admin.
    pub fn verify(&self, password: &str) -> Result<bool> {
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e).context("File kata sandi admin tidak bisa dibaca"),
        };
        let mut parts = text.split_whitespace();
        Ok(match (parts.next(), parts.next()) {
            (Some(salt), Some(expected)) => digest(salt, password) == expected,
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_password_opens_and_it_is_not_stored_as_text() {
        let folder = tempfile::tempdir().unwrap();
        let lock = AdminLock::new(folder.path());
        assert!(!lock.is_set() && !lock.verify("").unwrap());
        assert!(lock.set("pendek").is_ok());
        assert!(lock.set("abc").is_err());
        lock.set("rahasia-123").unwrap();
        assert!(lock.verify("rahasia-123").unwrap());
        assert!(!lock.verify("rahasia-124").unwrap());
        assert!(!lock.verify("pendek").unwrap());
        let stored = fs::read_to_string(folder.path().join("admin.key")).unwrap();
        assert!(!stored.contains("rahasia"));
        fs::write(folder.path().join("admin.key"), "rusak").unwrap();
        assert!(!lock.verify("rahasia-123").unwrap());
    }
}
