use garment_core::{
    history::History,
    studio::{FabricLayer, Material, StudioData},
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
