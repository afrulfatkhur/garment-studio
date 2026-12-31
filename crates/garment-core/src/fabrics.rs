//! Library kain: admin mengimpor peta kain sekali, pengguna memilihnya per panel.
//! Kain tidak pernah dihapus dari disk, hanya diarsipkan, agar project lama tetap terbuka.

use crate::{
    studio::{FabricLayer, MAP_SCALE, MAX_NORMAL_STRENGTH},
    templates::Role,
};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const INDEX: &str = "library.json";
/// Di folder kain bawaan: sidik gambar yang terakhir dipasang aplikasi.
const STAMP: &str = "bawaan.txt";
const MAX_IMAGE_BYTES: u64 = 100 << 20;
const MAX_NAME: usize = 80;

/// Kain yang ikut di dalam aplikasi: `(nama file tanpa akhiran, isi)`.
macro_rules! builtin {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../../../assets/fabrics/", $name, ".jpeg")).as_slice(),
        )
    };
}

/// Ganti file di `assets/fabrics` lalu build ulang untuk memakai gambar kain sendiri.
pub const BUILTIN: [(&str, &[u8]); 10] = [
    builtin!("Rabbit"),
    builtin!("Millano"),
    builtin!("Jarum"),
    builtin!("Monolog"),
    builtin!("Straw"),
    builtin!("Emboss-Topo"),
    builtin!("Air-Walk-"),
    builtin!("Dropnadle"),
    builtin!("Benzema"),
    builtin!("Cotton"),
];

/// FNV-1a: cukup untuk mengenali file yang sudah diganti, dan sama di semua build.
fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

fn builtin_id(file: &str) -> String {
    format!("bawaan-{}", file.trim_end_matches('-').to_lowercase())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fabric {
    pub id: String,
    pub name: String,
    /// Nama file di folder kain: peta normal atau gambar tinggi (abu-abu).
    pub normal: Option<String>,
    pub roughness: Option<String>,
    /// Nilai awal saat dipilih di project.
    pub scale: f32,
    pub strength: f32,
    pub gloss: f32,
    #[serde(default)]
    pub archived: bool,
}

impl Fabric {
    pub fn layer(&self) -> FabricLayer {
        FabricLayer {
            fabric: self.id.clone(),
            scale: self.scale,
            strength: self.strength,
            gloss: self.gloss,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    fabrics: Vec<Fabric>,
    /// Kain untuk project baru.
    default: Option<String>,
}

/// Isian admin; `normal`/`roughness` adalah file sumber yang akan disalin.
pub struct NewFabric {
    pub name: String,
    pub normal: Option<PathBuf>,
    pub roughness: Option<PathBuf>,
    pub scale: f32,
    pub strength: f32,
    pub gloss: f32,
}

pub struct Fabrics {
    root: PathBuf,
    role: Role,
}

fn check(name: &str, scale: f32, strength: f32, gloss: f32) -> Result<()> {
    ensure!(!name.trim().is_empty(), "Isi nama kain");
    ensure!(
        name.chars().count() <= MAX_NAME,
        "Nama kain terlalu panjang"
    );
    ensure!(
        MAP_SCALE.contains(&scale)
            && (0.0..=MAX_NORMAL_STRENGTH).contains(&strength)
            && (0.0..=1.0).contains(&gloss),
        "Pengaturan kain di luar batas"
    );
    Ok(())
}

impl Fabrics {
    pub fn new(root: &Path, role: Role) -> Self {
        Self {
            root: root.to_path_buf(),
            role,
        }
    }

    pub fn set_role(&mut self, role: Role) {
        self.role = role;
    }

    fn index(&self) -> Result<Index> {
        match fs::read(self.root.join(INDEX)) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("Daftar kain rusak"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Index::default()),
            Err(e) => Err(e).context("Daftar kain tidak bisa dibaca"),
        }
    }

    fn write(&self, index: &Index) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let partial = self.root.join("library.part");
        fs::write(&partial, serde_json::to_vec_pretty(index)?)?;
        fs::rename(&partial, self.root.join(INDEX)).context("Daftar kain tidak bisa disimpan")
    }

    /// Pasang kain bawaan ke library. Gambar yang sudah diganti di folder data dibiarkan, begitu
    /// juga nama, pengaturan, dan status arsip yang diubah admin. Gambar yang belum disentuh
    /// ikut diperbarui bersama aplikasi; hapus filenya untuk kembali ke bawaan.
    /// Bagian dari aplikasi, jadi tidak memerlukan peran admin.
    pub fn install_builtin(&self) -> Result<()> {
        let mut index = self.index()?;
        let mut changed = false;
        for (file, bytes) in BUILTIN {
            let id = builtin_id(file);
            let folder = self.root.join(&id);
            let target = folder.join("normal.jpeg");
            let stamp = folder.join(STAMP);
            let current = fs::read(&target).ok();
            let installed = fs::read_to_string(&stamp).ok();
            let untouched = current
                .as_deref()
                .is_none_or(|c| c == bytes || installed == Some(fingerprint(c)));
            if untouched {
                let failed = || format!("Kain bawaan {file} tidak bisa disalin");
                if current.as_deref() != Some(bytes) {
                    fs::create_dir_all(&folder)?;
                    fs::write(&target, bytes).with_context(failed)?;
                }
                if installed != Some(fingerprint(bytes)) {
                    fs::write(&stamp, fingerprint(bytes)).with_context(failed)?;
                }
            }
            if !index.fabrics.iter().any(|f| f.id == id) {
                index.fabrics.push(Fabric {
                    id,
                    name: file.replace('-', " ").trim().to_owned(),
                    normal: Some("normal.jpeg".into()),
                    roughness: None,
                    scale: 0.1,
                    strength: 1.0,
                    gloss: 0.5,
                    archived: false,
                });
                changed = true;
            }
        }
        if changed {
            self.write(&index)?;
        }
        Ok(())
    }

    fn admin(&self) -> Result<()> {
        if self.role != Role::Admin {
            bail!("Hanya admin yang bisa mengubah library kain");
        }
        Ok(())
    }

    /// Semua kain, termasuk yang diarsipkan.
    pub fn all(&self) -> Result<Vec<Fabric>> {
        Ok(self.index()?.fabrics)
    }

    pub fn default_layer(&self) -> Option<FabricLayer> {
        let index = self.index().ok()?;
        let id = index.default?;
        let found = index.fabrics.iter().find(|f| f.id == id && !f.archived)?;
        Some(found.layer())
    }

    pub fn default_id(&self) -> Option<String> {
        self.index().ok()?.default
    }

    /// File peta kain di disk: (normal, roughness).
    pub fn files(&self, fabric: &Fabric) -> (Option<PathBuf>, Option<PathBuf>) {
        let folder = self.root.join(&fabric.id);
        let file = |name: &Option<String>| name.as_ref().map(|n| folder.join(n));
        (file(&fabric.normal), file(&fabric.roughness))
    }

    pub fn add(&self, new: NewFabric) -> Result<Fabric> {
        self.admin()?;
        check(&new.name, new.scale, new.strength, new.gloss)?;
        ensure!(
            new.normal.is_some() || new.roughness.is_some(),
            "Pilih minimal satu gambar kain"
        );
        let mut index = self.index()?;
        let id = uuid::Uuid::new_v4().to_string();
        let folder = self.root.join(&id);
        fs::create_dir_all(&folder)?;
        let copy = |source: &Option<PathBuf>, stem: &str| -> Result<Option<String>> {
            let Some(source) = source else {
                return Ok(None);
            };
            let extension = source
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_lowercase)
                .filter(|e| ["png", "jpg", "jpeg"].contains(&e.as_str()))
                .context("Gambar kain harus PNG atau JPG")?;
            ensure!(
                fs::metadata(source)?.len() <= MAX_IMAGE_BYTES,
                "Gambar kain terlalu besar (maksimum 100 MB)"
            );
            let name = format!("{stem}.{extension}");
            fs::copy(source, folder.join(&name))?;
            Ok(Some(name))
        };
        let copied =
            copy(&new.normal, "normal").and_then(|n| Ok((n, copy(&new.roughness, "roughness")?)));
        let (normal, roughness) = match copied {
            Ok(files) => files,
            Err(e) => {
                let _ = fs::remove_dir_all(&folder);
                return Err(e);
            }
        };
        let fabric = Fabric {
            id,
            name: new.name.trim().to_owned(),
            normal,
            roughness,
            scale: new.scale,
            strength: new.strength,
            gloss: new.gloss,
            archived: false,
        };
        index.fabrics.push(fabric.clone());
        self.write(&index)?;
        Ok(fabric)
    }

    fn change(&self, id: &str, edit: impl FnOnce(&mut Fabric)) -> Result<()> {
        self.admin()?;
        let mut index = self.index()?;
        let fabric = index
            .fabrics
            .iter_mut()
            .find(|f| f.id == id)
            .context("Kain tidak ditemukan")?;
        edit(fabric);
        check(&fabric.name, fabric.scale, fabric.strength, fabric.gloss)?;
        self.write(&index)
    }

    /// Ubah nama dan nilai awal; gambar tidak berubah.
    pub fn update(&self, edited: &Fabric) -> Result<()> {
        self.change(&edited.id, |f| {
            f.name = edited.name.trim().to_owned();
            (f.scale, f.strength, f.gloss) = (edited.scale, edited.strength, edited.gloss);
        })
    }

    pub fn set_archived(&self, id: &str, archived: bool) -> Result<()> {
        self.change(id, |f| f.archived = archived)
    }

    pub fn set_default(&self, id: Option<&str>) -> Result<()> {
        self.admin()?;
        let mut index = self.index()?;
        index.default = id.map(str::to_owned);
        self.write(&index)
    }
}
