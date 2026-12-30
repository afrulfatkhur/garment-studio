use garment_core::{
    fabrics::{Fabrics, NewFabric},
    studio::Material,
    templates::Role,
};
use std::fs;

#[test]
fn admin_builds_the_library_and_users_only_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("rabbit.jpg");
    fs::write(&image, b"gambar").unwrap();
    let new = |name: &str| NewFabric {
        name: name.into(),
        normal: Some(image.clone()),
        roughness: None,
        scale: 0.1,
        strength: 1.0,
        gloss: 0.0,
    };
    let root = dir.path().join("fabrics");
    let admin = Fabrics::new(&root, Role::Admin);
    let user = Fabrics::new(&root, Role::User);
    assert!(user.all().unwrap().is_empty());
    assert!(user.add(new("Rabbit")).is_err());
    assert!(admin.add(new("  ")).is_err());

    let fabric = admin.add(new("Rabbit")).unwrap();
    admin.set_default(Some(&fabric.id)).unwrap();
    assert_eq!(user.default_layer().unwrap(), fabric.layer());
    let (normal, roughness) = user.files(&fabric);
    assert_eq!(fs::read(normal.unwrap()).unwrap(), b"gambar");
    assert!(roughness.is_none());

    let mut renamed = fabric.clone();
    renamed.name = "Rabbit mesh".into();
    renamed.scale = 0.25;
    admin.update(&renamed).unwrap();
    assert_eq!(user.all().unwrap()[0].name, "Rabbit mesh");

    // Diarsipkan: tidak lagi jadi bawaan, tetapi filenya tetap ada untuk project lama.
    admin.set_archived(&fabric.id, true).unwrap();
    assert!(user.default_layer().is_none());
    assert!(user.files(&fabric).0.unwrap().is_file());
}

#[test]
fn each_panel_follows_the_shared_fabric_unless_told_otherwise() {
    let mut material = Material::default();
    assert!(material.layer_for("Kerah").is_none());
    let layer = |id: &str| garment_core::studio::FabricLayer {
        fabric: id.into(),
        scale: 0.1,
        strength: 1.0,
        gloss: 0.0,
    };
    material.fabric = Some(layer("a"));
    material.set_panel("Kerah", Some(Some(layer("rib"))));
    material.set_panel("Lengan", Some(None));
    assert_eq!(material.layer_for("Depan").unwrap().fabric, "a");
    assert_eq!(material.layer_for("Kerah").unwrap().fabric, "rib");
    assert!(material.layer_for("Lengan").is_none());
    material.set_panel("Lengan", None);
    assert_eq!(material.layer_for("Lengan").unwrap().fabric, "a");
    assert!(material.is_valid());

    // Pengaturan peta versi sebelumnya diabaikan tanpa menggagalkan pembukaan.
    let old: Material = serde_json::from_str(
        r#"{"normal_strength":1.5,"roughness":0.2,"roughness_strength":1.0,
            "normal_place":{"scale":0.1,"front":true,"back":false,"sleeve":true}}"#,
    )
    .unwrap();
    assert!(old.fabric.is_none() && old.panels.is_empty() && old.is_valid());
}
