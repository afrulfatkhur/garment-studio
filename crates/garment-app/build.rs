fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    // Tidak melakukan apa pun bila targetnya bukan Windows.
    embed_resource::compile("app.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("ikon aplikasi gagal ditanam ke .exe");
}
