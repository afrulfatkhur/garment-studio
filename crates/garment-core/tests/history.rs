use garment_core::{
    history::History,
    studio::{Artwork, FabricLayer, Material, Sticker, StickerKind, StudioData},
    templates::Category,
};

fn layer(id: &str) -> FabricLayer {
    FabricLayer {
        fabric: id.into(),
        scale: 0.1,
        strength: 1.0,
        gloss: 0.5,
    }
}

fn data() -> StudioData {
    StudioData::new(
        "00000000-0000-0000-0000-000000000000",
        1,
        "Kaos",
        Category::TShirt,
        [200, 0, 0],
    )
}

#[test]
fn undo_and_redo_restore_the_project_state() {
    let mut data = data();
    let mut history = History::default();
    history.observe(&data);
    assert!(!history.can_undo());
    data.color = [0, 0, 255];
    history.observe(&data);
    data.material.fabric = Some(layer("a"));
    history.observe(&data);
    history.observe(&data);

    assert!(history.step(&mut data, true));
    assert_eq!((data.color, &data.material.fabric), ([0, 0, 255], &None));
    assert!(history.step(&mut data, true));
    assert_eq!(data.color, [200, 0, 0]);
    assert!(!history.step(&mut data, true));
    assert!(history.step(&mut data, false));
    assert_eq!(data.color, [0, 0, 255]);

    // Perubahan baru membuang jalur ulangi.
    data.color = [1, 2, 3];
    history.observe(&data);
    assert!(!history.can_redo());
}

#[test]
fn old_sleeve_setting_covers_both_sleeves_until_one_is_changed() {
    let mut material = Material::default();
    material.set_panel("Lengan", Some(Some(layer("a"))));
    for side in ["Lengan kiri", "Lengan kanan"] {
        assert_eq!(material.layer_for(side).unwrap().fabric, "a");
    }
    material.set_panel("Lengan kiri", None);
    assert!(material.layer_for("Lengan kiri").is_none());
    assert_eq!(material.layer_for("Lengan kanan").unwrap().fabric, "a");

    let mut old = Material::default();
    old.set_panel("Lengan", Some(Some(layer("a"))));
    old.set_panel_layer("Lengan kanan", layer("b"));
    assert_eq!(old.layer_for("Lengan kiri").unwrap().fabric, "a");
    assert_eq!(old.layer_for("Lengan kanan").unwrap().fabric, "b");
}

/// Satu tindakan pengguna: bergiliran warna, kain, desain, stiker, dan kekasaran.
fn edit(data: &mut StudioData, i: usize) {
    let image = || Artwork::new(&format!("{i}.png"), "png", 8, 8, vec![i as u8; 16]);
    match i % 5 {
        0 => data.color = [(i % 256) as u8, (i / 256) as u8, 1],
        1 => data.material.fabric = Some(layer(&format!("kain-{i}"))),
        2 => data.artwork = Some(image()),
        3 => {
            data.stickers = vec![Sticker {
                kind: StickerKind::Hologram,
                image: image(),
                center: [0.5, 0.5],
                width: 0.2,
                angle: 0.0,
                inside: false,
                flip: false,
            }]
        }
        _ => data.material.roughness = (i % 100) as f32 / 100.0,
    }
}

fn state(data: &StudioData) -> impl PartialEq + std::fmt::Debug {
    (
        data.color,
        data.material.clone(),
        data.artwork.clone(),
        data.stickers.clone(),
        data.mapping,
    )
}

#[test]
fn a_hundred_operations_undo_and_redo_to_the_exact_same_states() {
    let mut data = data();
    let mut history = History::default();
    history.observe(&data);
    let mut states = vec![state(&data)];
    for i in 0..100 {
        edit(&mut data, i);
        history.observe(&data);
        states.push(state(&data));
    }
    // Berkali-kali bolak-balik tanpa kehilangan data.
    for _ in 0..3 {
        for expected in states.iter().rev().skip(1) {
            assert!(history.step(&mut data, true));
            assert_eq!(&state(&data), expected);
        }
        assert!(!history.can_undo());
        for expected in states.iter().skip(1) {
            assert!(history.step(&mut data, false));
            assert_eq!(&state(&data), expected);
        }
        assert!(!history.can_redo());
    }
}

#[test]
fn only_the_latest_hundred_steps_are_kept_and_each_project_has_its_own() {
    let (mut first, mut second) = (data(), data());
    let (mut a, mut b) = (History::default(), History::default());
    a.observe(&first);
    b.observe(&second);
    for i in 0..150 {
        edit(&mut first, i);
        a.observe(&first);
    }
    second.color = [9, 9, 9];
    b.observe(&second);

    let untouched = state(&second);
    let mut steps = 0;
    while a.step(&mut first, true) {
        steps += 1;
    }
    assert_eq!(steps, 100);
    assert_eq!(state(&second), untouched);
    assert!(b.step(&mut second, true));
    assert_eq!(second.color, [200, 0, 0]);
}
