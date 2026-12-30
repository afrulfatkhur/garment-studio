# Garment Studio

Pemakaian pola dan Pattern Designer: `docs/pattern-system.md`.

Ringkasan alur produksi dan batasan: `docs/produksi.md`.

Arsitektur: `docs/architecture.md`. Lisensi: `docs/licenses.md`.

## Windows: setup, build, test
1. Pasang Rust stable (MSVC) dari https://rustup.rs dan Visual Studio Build Tools (Desktop development with C++).
2. `cargo run -p garment-app` atau `cargo build --release` (hasil di `target\release\garment-app.exe`).
3. `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

Satu aplikasi untuk pengguna dan admin: selalu mulai sebagai pengguna. Admin masuk lewat menu
**Bantuan → Masuk mode admin…** (kata sandi dibuat saat pertama kali masuk; lihat `docs/mode-admin.md`).

## Library template 3D

1. Admin: `cargo run --release -p garment-app`, masuk mode admin, lalu **Impor FBX** (FBX biner).
2. Ikuti wizard sampai **Terbitkan**.
3. Pengguna: `cargo run --release -p garment-app`, buka **Library Template**, **Project baru dari
   template ini**, ekspor panduan UV (PDF vektor atau PNG), hias di CorelDRAW, **Impor desain**,
   lalu **Simpan**. Mode **2D**, **2D + 3D**, **3D** ada di toolbar.
4. Project tersimpan ada di Beranda → **Semua Project**. Lihat `docs/studio-projects-and-performance.md`.

Setiap project terbuka punya tab sendiri. Layar **Ekspor gambar** (tombol toolbar atau menu Berkas)
menyusun tampak depan, belakang, atau samping dari beberapa project di atas latar unggahan, dengan catatan opsional, lalu
mengekspor JPEG atau PNG.

Kata sandi admin memisahkan alur, bukan pengamanan. Lihat `docs/fbx-library-architecture.md`.

## Pose lengan

Ekspor tiap pose dari CLO3D sebagai FBX dengan pola dan UV yang sama. Mode admin: Library Template,
pilih template, "Kelola pose lengan…", pilih FBX per pose, lalu "Simpan versi baru". Pengguna
memilih pose di panel kanan "Pose lengan". Rincian dan batasannya ada di `docs/arm-pose.md`.

## Troubleshooting
- `link.exe not found`: pasang Build Tools C++. Rust minimal 1.89.
- Log: `%APPDATA%\GarmentStudio\data\garment-studio.log`.
- File utama rusak: salin `nama.gstudio.bak` menjadi file baru berakhiran `.gstudio`.
- Model tampil salah atau laporan aneh: tutup aplikasi, hapus folder `%APPDATA%\GarmentStudio\data\Cache`,
  buka lagi.
- "Model tidak punya UV/normal": ekspor ulang FBX dari CLO3D dengan UV dan normal.
- Pemuatan lambat: baris `Model dimuat` dan `Bayangan celah` di log menunjukkan lamanya.
- Lainnya: `docs/windows.md`, `docs/performa.md`, `docs/produksi.md`.

## Checklist uji manual Windows

Uji autosave: Baru, ketik `TEST AUTOSAVE`, tunggu 40 detik. Harus ada
`%APPDATA%\GarmentStudio\data\recovery\<sesi>\<id>.gstudio` (di dalam subfolder sesi, di samping `.lock`)
dan baris `Autosave berhasil` di log. Ulangi dengan jendela diminimalkan. Lalu End task dan buka lagi:
muncul Pulihkan, Abaikan, Hapus Recovery. Abaikan hanya menyembunyikan sampai aplikasi dibuka lagi.

- [ ] `cargo test --workspace` lulus dengan toolchain MSVC.
- [ ] Project berpola dari build sebelumnya terbuka dan bentuknya sama.
- [ ] Templates, New project, zoom/pan/seleksi, Simpan lalu buka ulang.
- [ ] Mode admin: versi baru, seret titik dan kurva, Urungkan/Ulangi, Simpan draf, Terbitkan.
- [ ] Baru, ganti nama, Simpan, Tutup, buka dari daftar terbaru.
- [ ] Buka, Simpan sebagai, Duplikat lewat dialog Windows, termasuk nama tanpa ekstensi.
- [ ] Hapus memindahkan file ke Recycle Bin.
- [ ] Tombol X dan Alt+F4 pada project berubah: Simpan, Jangan Simpan, Batal.
- [ ] Buka instance kedua: muncul pemberitahuan.
- [ ] Matikan lewat Task Manager setelah 40 detik, buka lagi, Pulihkan (ulangi untuk dua project).
- [ ] Logoff/shutdown saat ada perubahan: pekerjaan muncul sebagai recovery.
- [ ] Buat log di atas 1 MB saat `.log.lama` sudah ada, buka aplikasi: cadangan baru dibuat, yang lama utuh.
- [ ] Project 3D: impor desain, ganti warna dan tampak, Simpan, tutup aplikasi, buka lagi: sama persis.
- [ ] Project 3D: ubah, tunggu 40 detik, End task, Pulihkan.
- [ ] Jadikan log besar read-only atau kunci dengan program lain: aplikasi tetap terbuka (atau tampil pesan jelas).
- [ ] Buat recovery, ubah file asli, Pulihkan: Simpan meminta lokasi.
- [ ] Rusakkan `recent.db`: aplikasi terbuka dengan peringatan.
- [ ] Build release menulis file log; tidak muncul jendela konsol.
- [ ] Dua atau lebih tab project: pindah tab, tutup tab berubah, Keluar menanyakan tiap tab.
- [ ] Buka panduan UV PDF di CorelDRAW: garis berupa kurva, ukuran halaman sesuai.
- [ ] Ekspor Gambar: unggah latar, ambil depan dan belakang, catatan, Ekspor JPEG dan PNG.
- [ ] Skala layar 100% dan 150%, dan folder dengan nama non-ASCII.
