use garment_core::{load, try_lock, Origin, Project, Recent, Recovery, Session};
use std::{fs, io::Write, path::Path};

fn dirty(name: &str) -> Session {
    let mut s = Session::create();
    s.rename(name);
    s
}

#[test]
fn save_save_as_duplicate_rename() {
    let d = tempfile::tempdir().unwrap();
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let mut s = dirty("Kaos");
    assert!(s.is_dirty() && s.save(None, &r).is_err());
    let a = s.save(Some(&d.path().join("a")), &r).unwrap();
    assert_eq!(a, d.path().join("a.gstudio"));
    assert!(!s.is_dirty());

    s.rename("Jersey");
    assert!(s.is_dirty());
    s.rename("Kaos");
    assert!(!s.is_dirty());

    s.rename("  ");
    assert!(s.validate().is_err());
    assert!(s.save(None, &r).is_err());
    assert!(s.duplicate(&d.path().join("c.gstudio")).is_err());
    assert_eq!(load(&a).unwrap().name, "Kaos");

    s.rename("Jersey");
    let b = s.save(Some(&d.path().join("b.gstudio")), &r).unwrap();
    assert_eq!(load(&a).unwrap().id, load(&b).unwrap().id);
    assert!(s.duplicate(&b).is_err());
    let (_, copy) = s.duplicate(&d.path().join("c.gstudio")).unwrap();
    assert_ne!(copy.id, s.project().id);
    assert_eq!(s.path(), Some(b.as_path()));
    // Menambah ekstensi tidak boleh menimpa file yang ada.
    assert!(s.save(Some(&d.path().join("a")), &r).is_err());
}

#[test]
fn failed_save_keeps_recovery_and_delete_is_safe() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("rec");
    let r = Recovery::start(&root).unwrap();
    let mut s = dirty("A");
    s.autosave(&r).unwrap();
    assert!(s
        .save(Some(&d.path().join("tidak/ada/a.gstudio")), &r)
        .is_err());
    drop(r);
    let r = Recovery::start(&root).unwrap();
    assert_eq!(r.pending().len(), 1);

    let a = s.save(Some(&d.path().join("a.gstudio")), &r).unwrap();
    assert!(s.delete(&r, |_| anyhow::bail!("gagal")).is_err());
    assert!(a.exists());
    s.delete(&r, |p| Ok(fs::remove_file(p)?)).unwrap();
    assert!(!a.exists());
}

#[test]
fn two_projects_after_crash() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("rec");
    for name in ["Satu", "Dua"] {
        let r = Recovery::start(&root).unwrap();
        dirty(name).autosave(&r).unwrap();
    }
    let r = Recovery::start(&root).unwrap();
    let pending = r.pending();
    assert_eq!(pending.len(), 2);
    let mut first = Session::restore(&r, &pending[0]).unwrap();
    assert!(first.is_dirty());
    assert_eq!(r.pending().len(), 1, "yang lain tetap menunggu");
    first.save(Some(&d.path().join("x.gstudio")), &r).unwrap();
    assert_eq!(r.pending().len(), 1);
    r.discard(&r.pending()[0]).unwrap();
    assert!(r.pending().is_empty());
}

#[test]
fn live_session_is_invisible_to_another() {
    let d = tempfile::tempdir().unwrap();
    let a = Recovery::start(d.path()).unwrap();
    let b = Recovery::start(d.path()).unwrap();
    let s = dirty("Milik A");
    s.autosave(&a).unwrap();
    assert!(b.pending().is_empty());
    b.clear(&s.project().id).unwrap();
    drop(a);
    assert_eq!(b.pending().len(), 1);
}

#[test]
fn corrupt_recovery_uses_backup_and_is_never_auto_deleted() {
    let d = tempfile::tempdir().unwrap();
    let r = Recovery::start(d.path()).unwrap();
    let mut s = dirty("Versi 1");
    s.autosave(&r).unwrap();
    s.rename("Versi 2");
    s.autosave(&r).unwrap();
    drop(r);
    let r = Recovery::start(d.path()).unwrap();
    let base = r.pending()[0].base.clone();
    fs::write(base.with_extension("gstudio"), "rusak").unwrap();
    let p = r.pending().remove(0);
    assert!(p.from_backup);
    assert_eq!(p.project.unwrap().name, "Versi 1");
    fs::write(base.with_extension("gstudio.bak"), "rusak").unwrap();
    let p = r.pending().remove(0);
    assert!(p.project.is_none() && Session::restore(&r, &p).is_err());
    assert!(base.with_extension("gstudio").exists());
}

/// Buka file, ubah, autosave, lalu "crash".
fn crash_with_edit(dir: &Path) -> std::path::PathBuf {
    let file = dir.join("a.gstudio");
    let mut original = Project::new("Asli");
    original.updated_at = 10;
    garment_core::save(&file, &original).unwrap();
    let r = Recovery::start(&dir.join("rec")).unwrap();
    let mut s = Session::open(&file).unwrap();
    s.rename("Draf");
    s.autosave(&r).unwrap();
    file
}

#[test]
fn restore_targets_unchanged_original() {
    let d = tempfile::tempdir().unwrap();
    let file = crash_with_edit(d.path());
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let s = Session::restore(&r, &r.pending()[0]).unwrap();
    assert_eq!(s.path(), Some(file.as_path()));
}

#[test]
fn restore_rejects_changed_original_with_same_timestamp() {
    let d = tempfile::tempdir().unwrap();
    let file = crash_with_edit(d.path());
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let pending = r.pending().remove(0);
    let recovered = pending.project.clone().unwrap();
    // ID dan timestamp sama persis, isi berbeda.
    let newer = Project {
        name: "Lebih baru".into(),
        ..recovered.clone()
    };
    garment_core::save(&file, &newer).unwrap();
    assert_eq!(load(&file).unwrap().updated_at, recovered.updated_at);

    let mut s = Session::restore(&r, &pending).unwrap();
    assert_eq!(s.path(), None);
    assert!(s.save(None, &r).is_err());
    assert_eq!(load(&file).unwrap(), newer);
}

#[test]
fn second_crash_after_restore_still_verifies_original() {
    let d = tempfile::tempdir().unwrap();
    let file = crash_with_edit(d.path());
    let root = d.path().join("rec");
    {
        let r = Recovery::start(&root).unwrap();
        Session::restore(&r, &r.pending()[0]).unwrap();
    }
    garment_core::save(&file, &Project::new("Lain")).unwrap();
    let r = Recovery::start(&root).unwrap();
    assert_eq!(Session::restore(&r, &r.pending()[0]).unwrap().path(), None);
}

#[test]
fn recovery_from_previous_build_is_not_aimed_at_existing_file() {
    let d = tempfile::tempdir().unwrap();
    let file = crash_with_edit(d.path());
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let base = r.pending()[0].base.clone();
    let legacy = serde_json::to_vec(&Some(&file)).unwrap();
    fs::write(base.with_extension("origin"), legacy).unwrap();
    let pending = r.pending().remove(0);
    assert!(matches!(&pending.origin, Some(Origin { sha256: None, .. })));
    assert_eq!(Session::restore(&r, &pending).unwrap().path(), None);
}

fn package(path: &Path, project: &str) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("manifest.json", o).unwrap();
    z.write_all(br#"{"format":"gstudio","format_version":1}"#)
        .unwrap();
    z.start_file("project.json", o).unwrap();
    z.write_all(project.as_bytes()).unwrap();
    z.finish().unwrap();
}

#[test]
fn files_and_flat_recovery_from_previous_build_still_work() {
    let d = tempfile::tempdir().unwrap();
    package(
        &d.path().join("lama.gstudio"),
        r#"{"id":"lama","name":"Lama"}"#,
    );
    let r = Recovery::start(d.path()).unwrap();
    let pending = r.pending();
    assert_eq!(pending.len(), 1);
    let s = Session::restore(&r, &pending[0]).unwrap();
    assert_eq!(
        (s.project().name.as_str(), s.project().created_at),
        ("Lama", 0)
    );
}

#[test]
fn corrupt_database_is_backed_up() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("recent.db");
    fs::write(&db, "bukan database, isi penting").unwrap();
    let (recent, warning) = Recent::open_or_repair(&db).unwrap();
    assert!(warning.is_some());
    recent.touch(Path::new("a"), "A").unwrap();
    assert_eq!(recent.list().unwrap().len(), 1);
    let backup = fs::read_dir(d.path())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().contains("rusak"))
        .unwrap();
    assert_eq!(
        fs::read_to_string(backup.path()).unwrap(),
        "bukan database, isi penting"
    );
    drop(recent);
    let (again, warning) = Recent::open_or_repair(&db).unwrap();
    assert!(warning.is_none() && again.list().unwrap().len() == 1);
}

#[test]
fn lock_is_exclusive() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("l");
    let first = try_lock(&path).unwrap();
    assert!(first.is_some() && try_lock(&path).unwrap().is_none());
    drop(first);
    assert!(try_lock(&path).unwrap().is_some());
}
