use garment_core::{load, save, Project, Recovery, Session};
use garment_pattern::basic_tee_m;
use std::io::Read;

fn manifest(path: &std::path::Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn template_project_roundtrips_as_v2_and_plain_stays_v1() {
    let d = tempfile::tempdir().unwrap();
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let file = d.path().join("tee.gstudio");
    let mut s = Session::from_template(basic_tee_m());
    s.save(Some(&file), &r).unwrap();
    assert!(manifest(&file).contains("\"format_version\":3"));
    assert_eq!(load(&file).unwrap(), *s.project());

    let (copy_path, copy) = s.duplicate(&d.path().join("copy.gstudio")).unwrap();
    assert_eq!(load(&copy_path).unwrap().pattern, Some(basic_tee_m()));
    assert_ne!(copy.id, s.project().id);

    let plain = d.path().join("plain.gstudio");
    save(&plain, &Project::new("Lama")).unwrap();
    assert!(manifest(&plain).contains("\"format_version\":1"));
    assert_eq!(load(&plain).unwrap().pattern, None);
}

#[test]
fn recovery_keeps_pattern_and_invalid_pattern_is_not_written() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("rec");
    {
        let r = Recovery::start(&root).unwrap();
        Session::from_template(basic_tee_m()).autosave(&r).unwrap();
    }
    let r = Recovery::start(&root).unwrap();
    let s = Session::restore(&r, &r.pending()[0]).unwrap();
    assert_eq!(s.project().pattern, Some(basic_tee_m()));

    let mut broken = s.project().clone();
    broken.pattern.as_mut().unwrap().pieces.clear();
    let file = d.path().join("x.gstudio");
    assert!(save(&file, &broken).is_err());
    assert!(!file.exists());
}

/// File yang dibuat build sebelumnya: format 2, pola di dalam project.json.
#[test]
fn previous_build_v2_project_opens_and_duplicate_keeps_pattern() {
    use std::io::Write;
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("lama.gstudio");
    let project = r#"{"id":"p1","name":"Lama","created_at":1,"updated_at":2,"pattern":
        {"id":"basic-tshirt-m","name":"Basic T-Shirt","garment":"T-Shirt","size":"M","version":1,
         "units":"mm","pieces":[{"id":"front","name":"Front","kind":"front",
         "outline":[{"x":0,"y":0},{"x":260,"y":0},{"x":260,"y":390},{"x":-10,"y":90}]}]}}"#;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(br#"{"format":"gstudio","format_version":2}"#)
        .unwrap();
    zip.start_file("project.json", options).unwrap();
    zip.write_all(project.as_bytes()).unwrap();
    zip.finish().unwrap();

    let s = Session::open(&file).unwrap();
    assert!(!s.is_dirty());
    let pattern = s.project().pattern.clone().unwrap();
    assert_eq!(pattern.pieces[0].outline[3].point.x, -10.0);
    let (copy, _) = s.duplicate(&d.path().join("salinan.gstudio")).unwrap();
    assert_eq!(load(&copy).unwrap().pattern, Some(pattern));
    assert!(manifest(&copy).contains("\"format_version\":3"));
}

#[test]
fn legacy_v1_project_is_not_given_a_pattern() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.gstudio");
    save(&file, &Project::new("Tanpa pola")).unwrap();
    let s = Session::open(&file).unwrap();
    assert!(!s.is_dirty() && s.project().pattern.is_none());
}

#[test]
fn sewing_and_annotations_survive_save_and_reopen() {
    use garment_pattern::sewing::{self, EdgeRef};
    let mut t = basic_tee_m();
    let edge = |i: usize| EdgeRef {
        piece: t.pieces[i].id.clone(),
        edge: t.pieces[i].outline[0].edge.clone(),
    };
    let (a, b) = (edge(0), edge(1));
    sewing::add(&mut t, a, b).unwrap();
    t.pieces[0].quantity = 2;
    t.pieces[0].allowances.insert("leher".into(), 7.0);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("jahit.gstudio");
    let r = Recovery::start(&dir.path().join("rec")).unwrap();
    let mut s = Session::from_template(t.clone());
    s.save(Some(&file), &r).unwrap();
    assert_eq!(load(&file).unwrap().pattern, Some(t));
}

#[test]
fn artwork_asset_roundtrips_inside_gstudio_and_old_project_migrates() {
    use garment_pattern::{ArtworkAsset, ArtworkInstance, PanelStyle};
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("artwork.gstudio");
    let r = Recovery::start(&d.path().join("rec")).unwrap();
    let mut template = basic_tee_m();
    template.artwork_assets.push(ArtworkAsset {
        id: "asset-1".into(),
        name: "motif.png".into(),
        mime: "image/png".into(),
        width_px: 2,
        height_px: 2,
        bytes: vec![137, 80, 78, 71, 13, 10, 26, 10],
    });
    template.artworks.push(ArtworkInstance {
        id: "art-1".into(),
        asset_id: "asset-1".into(),
        piece_id: "front".into(),
        x_mm: 100.0,
        y_mm: 100.0,
        width_mm: 200.0,
        height_mm: 200.0,
        rotation_deg: 15.0,
        flip_x: false,
        flip_y: false,
        locked: false,
        hidden: false,
        opacity: 0.75,
        layer: 3,
    });
    template.panel_styles.push(PanelStyle {
        piece_id: "front".into(),
        base_rgba: [20, 40, 60, 255],
        gradient: None,
        background_asset_id: Some("asset-1".into()),
    });
    let mut session = Session::from_template(template);
    session.save(Some(&file), &r).unwrap();
    assert!(manifest(&file).contains("\"format_version\":5"));
    let reopened = Session::open(&file).unwrap();
    let pattern = reopened.project().pattern.as_ref().unwrap();
    assert_eq!(pattern.artworks.len(), 1);
    assert_eq!(
        pattern.artwork_assets[0].bytes,
        vec![137, 80, 78, 71, 13, 10, 26, 10]
    );
}

#[test]
fn segment_sewing_is_saved_as_format_4_and_reopens_identically() {
    use garment_pattern::sewing::{self, Segment};
    let mut t = basic_tee_m();
    sewing::add_sides(
        &mut t,
        vec![
            Segment::whole("sleeve-left", "kepala_depan"),
            Segment::whole("sleeve-left", "kepala_belakang"),
        ],
        vec![
            Segment::part("front", "kerung_kiri", 1.0, 0.0),
            Segment::whole("back", "kerung_kiri"),
        ],
        true,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mn.gstudio");
    let r = Recovery::start(&dir.path().join("rec")).unwrap();
    let mut s = Session::from_template(t.clone());
    s.save(Some(&file), &r).unwrap();
    assert!(manifest(&file).contains("\"format_version\":4"));
    let reopened = Session::open(&file).unwrap();
    assert!(!reopened.is_dirty());
    assert_eq!(reopened.project().pattern, Some(t));
}
