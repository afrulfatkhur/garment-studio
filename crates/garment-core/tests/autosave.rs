use garment_core::{Autosaver, Recovery, Session};
use std::{
    path::Path,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_millis(100);

fn saver(root: &Path) -> Autosaver {
    Autosaver::start(Recovery::start(root).unwrap(), TICK, || {}).unwrap()
}

fn wait_for(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "waktu habis");
        sleep(Duration::from_millis(20));
    }
}

/// Nama project di semua file recovery, dibaca langsung dari disk.
fn on_disk(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for dir in std::fs::read_dir(root).unwrap().flatten() {
        for file in std::fs::read_dir(dir.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if file.path().extension().is_some_and(|e| e == "gstudio") {
                if let Ok(p) = garment_core::load(&file.path()) {
                    names.push(p.name);
                }
            }
        }
    }
    names
}

fn edited(name: &str) -> Option<Session> {
    let mut s = Session::create();
    s.rename(name);
    Some(s)
}

#[test]
fn writes_without_further_calls_and_follows_edits() {
    let d = tempfile::tempdir().unwrap();
    let a = saver(d.path());
    let mut s = edited("TEST AUTOSAVE");
    a.sync(&mut s);
    // Tidak ada panggilan lagi: thread harus menulis sendiri.
    wait_for(|| on_disk(d.path()) == ["TEST AUTOSAVE"]);
    s.as_mut().unwrap().rename("Ubah");
    a.sync(&mut s);
    wait_for(|| on_disk(d.path()) == ["Ubah"]);
}

#[test]
fn saved_or_discarded_work_is_not_written_back() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("rec");
    let a = saver(&root);
    let mut s = edited("Simpan");
    a.sync(&mut s);
    wait_for(|| !on_disk(&root).is_empty());
    let file = d.path().join("a.gstudio");
    a.with(&mut s, |s, r| s.as_mut().unwrap().save(Some(&file), r))
        .unwrap();
    sleep(TICK * 4);
    assert!(on_disk(&root).is_empty());

    // Perubahan setelah Simpan ditulis lagi, lalu "Jangan Simpan".
    s.as_mut().unwrap().rename("Draf");
    a.sync(&mut s);
    wait_for(|| on_disk(&root) == ["Draf"]);
    a.with(&mut s, |s, r| s.take().unwrap().discard(r)).unwrap();
    sleep(TICK * 4);
    assert!(on_disk(&root).is_empty());
}

#[test]
fn clean_project_writes_nothing_and_drop_flushes() {
    let d = tempfile::tempdir().unwrap();
    let recovery = Recovery::start(d.path()).unwrap();
    let a = Autosaver::start(recovery, Duration::from_secs(3600), || {}).unwrap();
    a.sync(&mut None);
    a.sync(&mut edited("Tertunda"));
    assert!(on_disk(d.path()).is_empty());
    drop(a);
    assert_eq!(on_disk(d.path()), ["Tertunda"]);
}

#[test]
fn failure_is_reported_and_retried() {
    let d = tempfile::tempdir().unwrap();
    let a = saver(d.path());
    let session_dir = std::fs::read_dir(d.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut s = edited("Gagal dulu");
    // Folder dengan nama file recovery membuat penulisan gagal di semua OS.
    let id = s.as_ref().unwrap().project().id.clone();
    let blocker = session_dir.join(format!("{id}.gstudio"));
    std::fs::create_dir(&blocker).unwrap();
    a.sync(&mut s);
    let mut error = None;
    wait_for(|| {
        error = a.take_error();
        error.is_some()
    });
    assert!(error.unwrap().contains("Autosave gagal"));
    std::fs::remove_dir(&blocker).unwrap();
    wait_for(|| on_disk(d.path()) == ["Gagal dulu"]);
}

/// Proses anak: autosave lalu menunggu dibunuh. Tidak berbuat apa-apa pada run biasa.
#[test]
fn crash_child() {
    let Ok(root) = std::env::var("GSTUDIO_CRASH_ROOT") else {
        return;
    };
    let a = saver(Path::new(&root));
    a.sync(&mut edited("Sebelum crash"));
    sleep(Duration::from_secs(60));
}

#[test]
fn killed_process_is_recoverable() {
    let d = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["crash_child", "--exact"])
        .env("GSTUDIO_CRASH_ROOT", d.path())
        .spawn()
        .unwrap();
    wait_for(|| d.path().read_dir().unwrap().count() > 0 && on_disk(d.path()) == ["Sebelum crash"]);
    let me = Recovery::start(d.path()).unwrap();
    assert!(me.pending().is_empty(), "proses lain masih hidup");
    child.kill().unwrap(); // TerminateProcess di Windows: tidak ada pembersihan.
    child.wait().unwrap();
    let pending = me.pending();
    assert_eq!(pending.len(), 1);
    let restored = Session::restore(&me, &pending[0]).unwrap();
    assert_eq!(restored.project().name, "Sebelum crash");
}

#[test]
fn parked_tabs_stay_recoverable_while_another_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let a = saver(dir.path());
    let first = edited("tab satu");
    let mut active = edited("tab dua");
    a.park(first.iter());
    a.sync(&mut active);
    wait_for(|| on_disk(dir.path()).len() == 2);

    // Tab pertama diaktifkan lalu dibuang: hanya yang tersisa yang punya recovery.
    let mut reopened = first;
    a.park(active.iter());
    a.sync(&mut reopened);
    a.with(&mut reopened, |s, r| s.take().unwrap().discard(r))
        .unwrap();
    wait_for(|| on_disk(dir.path()) == ["tab dua"]);
}
