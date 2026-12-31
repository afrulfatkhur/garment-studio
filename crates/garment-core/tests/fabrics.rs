use garment_core::{
    fabrics::{Fabrics, NewFabric, BUILTIN},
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

#[test]
fn builtin_fabrics_are_installed_once_and_keep_admin_changes() {
    let folder = tempfile::tempdir().unwrap();
    let user = Fabrics::new(folder.path(), Role::User);
    user.install_builtin().unwrap();
    let all = user.all().unwrap();
    assert_eq!(all.len(), BUILTIN.len());
    let names: Vec<_> = all.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"Emboss Topo") && names.contains(&"Air Walk"));
    assert!(all.iter().all(|f| f.layer().is_valid()));

    let admin = Fabrics::new(folder.path(), Role::Admin);
    let mut rabbit = all[0].clone();
    rabbit.name = "Rabbit 160 gsm".into();
    admin.update(&rabbit).unwrap();
    admin.set_archived(&all[1].id, true).unwrap();
    let image = user.files(&rabbit).0.unwrap();
    std::fs::write(&image, b"lama").unwrap();

    user.install_builtin().unwrap();
    let again = user.all().unwrap();
    assert_eq!(again.len(), BUILTIN.len());
    assert_eq!(again[0].name, "Rabbit 160 gsm");
    assert!(again[1].archived);
    // Gambar yang diganti pengguna tidak ditimpa.
    assert_eq!(std::fs::read(&image).unwrap(), b"lama");

    // Dihapus: kembali ke bawaan.
    std::fs::remove_file(&image).unwrap();
    user.install_builtin().unwrap();
    assert_eq!(std::fs::read(&image).unwrap(), BUILTIN[0].1);
}

#[test]
fn untouched_builtin_images_follow_the_application() {
    let folder = tempfile::tempdir().unwrap();
    let user = Fabrics::new(folder.path(), Role::User);
    user.install_builtin().unwrap();
    let first = &user.all().unwrap()[0];
    let image = user.files(first).0.unwrap();
    // Tiru pemasangan versi aplikasi lama: gambar dan sidiknya cocok satu sama lain.
    std::fs::write(&image, b"versi lama").unwrap();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &b in b"versi lama" {
        hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    std::fs::write(image.with_file_name("bawaan.txt"), format!("{hash:016x}")).unwrap();

    user.install_builtin().unwrap();
    assert_eq!(std::fs::read(&image).unwrap(), BUILTIN[0].1);
}
