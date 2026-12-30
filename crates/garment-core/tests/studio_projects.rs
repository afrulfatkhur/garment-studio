//! Siklus hidup project Studio 3D lewat API publik yang dipakai aplikasi.

use garment_core::{
    duplicate_file, load, rename_file, save,
    studio::{
        Artwork, CameraState, FabricLayer, Material, PoseKind, PoseRef, Preview, SavedView,
        Sticker, StickerKind, StudioData,
    },
    summary,
    templates::Category,
    Autosaver, Project, Recovery, Session,
};
use std::{fs, io::Write, path::Path, sync::Arc, time::Duration};
use zip::{write::SimpleFileOptions, ZipWriter};

const TEMPLATE: &str = "1b3436d6-8b52-4f83-83fc-95a38603f4cd";

fn data() -> StudioData {
    let mut data = StudioData::new(
        TEMPLATE,
        2,
        "Jersey Leher V",
        Category::Jersey,
        [10, 20, 30],
    );
    data.material = Material {
        normal_strength: 0.6,
        roughness: 0.8,
        fabric: Some(FabricLayer {
            fabric: "kain".into(),
            scale: 0.05,
            strength: 1.5,
            gloss: 0.75,
        }),
        ..Material::default()
    };
    data.camera = Some(CameraState {
        yaw: 3.1,
        pitch: -0.2,
        distance: 1800.0,
        target: [5.0, -10.0, 0.0],
        view: Some(SavedView::Back),
    });
    data.artwork = Some(artwork(64 << 10));
    data.preview = Preview(Arc::new(vec![1, 2, 3]));
    data
}

fn artwork(size: u32) -> Artwork {
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    Artwork::new("Desain Tim.PNG", "PNG", 4096, 2048, bytes)
}

fn recovery(root: &Path) -> Recovery {
    Recovery::start(&root.join("recovery")).unwrap()
}

#[test]
fn save_reopen_keeps_every_field_and_the_original_artwork_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = recovery(dir.path());
    // Lebih besar dari batas aset project pola, untuk memastikan batas khusus Studio berlaku.
    let mut large = data();
    large.artwork = Some(artwork(70 << 20));
    let mut session = Session::studio("Tim Garuda", large);
    assert!(session.is_dirty());
    let path = session
        .save(Some(&dir.path().join("tim")), &recovery)
        .unwrap();
    assert!(!session.is_dirty());

    let opened = Session::open(&path).unwrap();
    assert_eq!(opened.project(), session.project());
    let (a, b) = (
        opened.project().studio.as_ref().unwrap(),
        session.project().studio.as_ref().unwrap(),
    );
    assert_eq!(a.template_id, TEMPLATE);
    assert_eq!(a.template_version, 2);
    assert_eq!(a.camera, b.camera);
    assert_eq!(a.material, b.material);
    assert_eq!(a.color, [10, 20, 30]);
    let art = a.artwork.as_ref().unwrap();
    assert_eq!(art.bytes, b.artwork.as_ref().unwrap().bytes);
    assert_eq!((art.width, art.height), (4096, 2048));
    assert_eq!(art.format, "png");
    assert_eq!(a.preview.0, b.preview.0);
    assert!(opened.project().pattern.is_none());

    let info = summary(&path).unwrap();
    assert_eq!(info.name, "Tim Garuda");
    assert_eq!(info.template, Some(("Jersey Leher V".into(), 2)));
    assert_eq!(info.preview, [1, 2, 3]);
}

#[test]
fn preview_does_not_mark_the_project_changed_but_color_and_camera_do() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = recovery(dir.path());
    let mut session = Session::studio("A", data());
    session
        .save(Some(&dir.path().join("a")), &recovery)
        .unwrap();
    let studio = |s: &mut Session| s.project_mut().studio.as_mut().unwrap().clone();
    let mut changed = studio(&mut session);
    changed.preview = Preview(Arc::new(vec![9]));
    session.project_mut().studio = Some(changed.clone());
    assert!(!session.is_dirty());
    changed.color = [0, 0, 0];
    session.project_mut().studio = Some(changed.clone());
    assert!(session.is_dirty());
    session.save(None, &recovery).unwrap();
    changed.camera.as_mut().unwrap().yaw = 1.0;
    session.project_mut().studio = Some(changed);
    assert!(session.is_dirty());
}

#[test]
fn save_as_duplicate_and_rename_leave_the_original_intact() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = recovery(dir.path());
    let mut session = Session::studio("Asli", data());
    let first = session
        .save(Some(&dir.path().join("asli")), &recovery)
        .unwrap();
    let second = session
        .save(Some(&dir.path().join("lain")), &recovery)
        .unwrap();
    assert_eq!(load(&first).unwrap().id, load(&second).unwrap().id);

    let (copy, project) = duplicate_file(&first).unwrap();
    assert_ne!(project.id, load(&first).unwrap().id);
    assert_eq!(load(&copy).unwrap().studio, load(&first).unwrap().studio);
    let (again, _) = duplicate_file(&first).unwrap();
    assert_ne!(again, copy);

    rename_file(&copy, "  Nama Baru  ").unwrap();
    assert_eq!(load(&copy).unwrap().name, "Nama Baru");
    assert_eq!(load(&first).unwrap().name, "Asli");
    assert!(rename_file(&copy, "   ").is_err());
}

#[test]
fn damaged_projects_are_reported_and_the_backup_still_opens() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = recovery(dir.path());
    let mut session = Session::studio("B", data());
    let path = session
        .save(Some(&dir.path().join("b")), &recovery)
        .unwrap();
    session.rename("B2");
    session.save(None, &recovery).unwrap();
    fs::write(&path, b"bukan zip").unwrap();
    assert!(Session::open(&path).is_err());
    assert!(summary(&path).is_err());
    let restored = Session::open_backup(&path).unwrap();
    assert_eq!(restored.project().name, "B");
    assert!(restored.path().is_none() && restored.is_dirty());

    // studio.json rusak, rujukan template berupa path, dan gambar yang tidak cocok hash-nya.
    let package = |studio: &str, art: &[u8]| {
        let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
        for (name, body) in [
            (
                "manifest.json",
                br#"{"format":"gstudio","format_version":6}"#.to_vec(),
            ),
            ("project.json", br#"{"id":"x","name":"x"}"#.to_vec()),
            ("studio.json", studio.as_bytes().to_vec()),
            ("assets/artwork", art.to_vec()),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&body).unwrap();
        }
        zip.finish().unwrap();
    };
    package("{", b"");
    assert!(load(&path).is_err());
    let mut json = serde_json::to_value(data()).unwrap();
    json["artwork"] = serde_json::Value::Null;
    json["template_id"] = "../../etc".into();
    package(&json.to_string(), b"");
    assert!(load(&path).is_err());
    let json = serde_json::to_string(&data()).unwrap();
    package(&json, b"isi lain");
    assert!(load(&path)
        .unwrap_err()
        .to_string()
        .contains("Gambar desain"));
}

#[test]
fn autosave_writes_only_changes_and_the_next_start_can_restore_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let autosave = Autosaver::start(
        Recovery::start(&root).unwrap(),
        Duration::from_millis(40),
        || {},
    )
    .unwrap();
    let mut session = Some(Session::studio("Belum disimpan", data()));
    autosave.sync(&mut session);
    let mut waited = 0;
    while autosave.saved_seconds_ago().is_none() && waited < 500 {
        std::thread::sleep(Duration::from_millis(20));
        waited += 1;
    }
    assert!(autosave.saved_seconds_ago().is_some());
    // Proses mati tanpa menutup project.
    drop(autosave);

    let next = Recovery::start(&root).unwrap();
    let pending = next.pending();
    assert_eq!(pending.len(), 1);
    let restored = Session::restore(&next, &pending[0]).unwrap();
    assert_eq!(restored.project().name, "Belum disimpan");
    assert_eq!(
        restored.project().studio,
        session.as_ref().unwrap().project().studio
    );
    assert!(restored.is_dirty() && restored.path().is_none());
}

#[test]
fn active_pose_survives_save_reopen_and_marks_the_project_changed() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = Recovery::start(&dir.path().join("recovery")).unwrap();
    let path = dir.path().join("pose.gstudio");
    let mut session = Session::studio("Pose", data());
    session.save(Some(&path), &recovery).unwrap();
    assert!(!session.is_dirty());

    let pose = PoseRef {
        id: "half-down".into(),
        name: "Half Down".into(),
        kind: PoseKind::Variant,
    };
    let studio = session.project_mut().studio.as_mut().unwrap();
    assert_eq!(studio.schema, 1);
    studio.set_pose(Some(pose.clone()));
    assert!(session.is_dirty());
    session.save(Some(&path), &recovery).unwrap();

    let reopened = Session::open(&path).unwrap();
    let studio = reopened.project().studio.as_ref().unwrap();
    assert_eq!(studio.pose, Some(pose));
    assert_eq!(studio.schema, 2);
}

#[test]
fn fabric_settings_out_of_range_are_not_saved() {
    let mut material = Material::default();
    assert!(material.is_valid());
    material.fabric = Some(FabricLayer {
        fabric: "a".into(),
        scale: 0.0,
        strength: 1.0,
        gloss: 0.0,
    });
    assert!(!material.is_valid());
}

#[test]
fn stitch_colors_stay_with_their_own_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut studio = data();
    studio
        .material
        .set_stitch("Material29702", Some([200, 20, 35]));
    studio.material.set_stitch("Jahitan kerah", Some([0, 0, 0]));
    studio.material.set_stitch("Jahitan kerah", None);
    let recovery = recovery(dir.path());
    let first = Session::studio("Merah", studio)
        .save(Some(&dir.path().join("merah")), &recovery)
        .unwrap();
    let plain = Session::studio("Polos", data())
        .save(Some(&dir.path().join("polos")), &recovery)
        .unwrap();

    let saved = load(&first).unwrap().studio.unwrap().material;
    assert_eq!(saved.stitch("Material29702"), Some([200, 20, 35]));
    assert_eq!(saved.stitches.len(), 1);
    let other = load(&plain).unwrap().studio.unwrap().material;
    assert!(other.stitches.is_empty());
    // Tanpa warna jahitan, isi yang ditulis sama seperti versi sebelumnya.
    let json = serde_json::to_string(&other).unwrap();
    assert!(!json.contains("stitches"));
}

#[test]
fn stickers_survive_save_and_reopen_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stiker.gstudio");
    let mut data = StudioData::new(
        "7f0c4b0e-2b5b-4a57-9f3e-0d6d4f2a1c11",
        1,
        "Kaos",
        Category::Jersey,
        [1, 2, 3],
    );
    data.material.inner = Some([250, 250, 250]);
    for (name, bytes, inside) in [
        ("logo.png", vec![1, 2, 3], false),
        ("size.png", vec![9; 40], true),
    ] {
        data.stickers.push(Sticker {
            kind: StickerKind::Hologram,
            image: Artwork::new(name, "png", 200, 100, bytes),
            center: [0.25, 0.5],
            width: 0.2,
            angle: 15.0,
            inside,
            flip: false,
        });
    }
    data.update_schema();
    assert_eq!(data.schema, 3);
    assert_eq!(data.stickers[0].height(), 0.1);
    let mut project = Project::new("Stiker");
    project.studio = Some(data.clone());
    save(&path, &project).unwrap();
    let found = load(&path).unwrap().studio.unwrap();
    assert_eq!(found.stickers, data.stickers);
    assert_eq!(found.stickers[1].image.bytes, data.stickers[1].image.bytes);
    assert_eq!(found.material.inner, Some([250, 250, 250]));

    // Posisi di luar layout ditolak, bukan disimpan.
    project.studio.as_mut().unwrap().stickers[0].center = [1.5, 0.0];
    assert!(save(&path, &project).is_err());
}

#[test]
fn many_tabs_with_large_designs_are_all_recovered_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let autosave = Autosaver::start(
        Recovery::start(&root).unwrap(),
        Duration::from_millis(20),
        || {},
    )
    .unwrap();
    let tabs: Vec<Session> = (0..8)
        .map(|i| {
            let mut data = data();
            data.artwork = Some(artwork((4 << 20) + i));
            data.color = [i as u8, 0, 0];
            Session::studio(&format!("Tab {i}"), data)
        })
        .collect();
    let mut active = None;
    autosave.park(&tabs);
    autosave.sync(&mut active);
    // Proses berhenti segera; yang tertunda ditulis saat autosave ditutup.
    drop(autosave);

    let next = Recovery::start(&root).unwrap();
    let mut pending = next.pending();
    assert_eq!(pending.len(), tabs.len());
    pending.sort_by_key(|p| p.project.as_ref().map(|p| p.name.clone()));
    for (found, original) in pending.iter().zip(&tabs) {
        let restored = Session::restore(&next, found).unwrap();
        assert_eq!(restored.project().studio, original.project().studio);
    }
}
