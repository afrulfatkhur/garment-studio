# Garment Studio (Milestone 2)

Pemakaian pola dan Pattern Designer: `docs/pattern-system.md`.

Arsitektur: `docs/architecture.md`. Lisensi: `docs/licenses.md`.

## Windows: setup, build, test
1. Pasang Rust stable (MSVC) dari https://rustup.rs dan Visual Studio Build Tools (Desktop development with C++).
2. `cargo run -p garment-app` atau `cargo build --release` (hasil di `target\release\garment-app.exe`).
3. `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

Pattern Designer: `cargo run -p garment-app -- --admin` (tutup dulu jendela yang lain).

## Library template 3D

1. Admin: `cargo run --release -p garment-app -- --admin`, lalu **Impor FBX** (FBX biner).
2. Ikuti wizard sampai **Terbitkan**.
3. Pengguna: `cargo run --release -p garment-app`, buka **Library Template**, **Pakai template**,
   ekspor panduan UV, hias di CorelDRAW, lalu **Impor desain**.

`--admin` memisahkan alur, bukan pengamanan. Lihat `docs/fbx-library-architecture.md`.

## Troubleshooting
- `link.exe not found`: pasang Build Tools C++. Rust minimal 1.89.
- Log: `%APPDATA%\GarmentStudio\data\garment-studio.log`.
- File utama rusak: salin `nama.gstudio.bak` menjadi file baru berakhiran `.gstudio`.

## Checklist uji manual Windows (wajib sebelum Milestone 2)

Uji autosave: Baru, ketik `TEST AUTOSAVE`, tunggu 20 detik. Harus ada
`%APPDATA%\GarmentStudio\data\recovery\<sesi>\<id>.gstudio` (di dalam subfolder sesi, di samping `.lock`)
dan baris `Autosave berhasil` di log. Ulangi dengan jendela diminimalkan. Lalu End task dan buka lagi:
muncul Pulihkan, Abaikan, Hapus Recovery. Abaikan hanya menyembunyikan sampai aplikasi dibuka lagi.

- [ ] `cargo test --workspace` lulus dengan toolchain MSVC.
- [ ] Project berpola dari build sebelumnya terbuka dan bentuknya sama.
- [ ] Templates, New project, zoom/pan/seleksi, Simpan lalu buka ulang.
- [ ] `--admin`: versi baru, seret titik dan kurva, Urungkan/Ulangi, Simpan draf, Terbitkan.
- [ ] Baru, ganti nama, Simpan, Tutup, buka dari daftar terbaru.
- [ ] Buka, Simpan sebagai, Duplikat lewat dialog Windows, termasuk nama tanpa ekstensi.
- [ ] Hapus memindahkan file ke Recycle Bin.
- [ ] Tombol X dan Alt+F4 pada project berubah: Simpan, Jangan Simpan, Batal.
- [ ] Buka instance kedua: muncul pemberitahuan.
- [ ] Matikan lewat Task Manager setelah 20 detik, buka lagi, Pulihkan (ulangi untuk dua project).
- [ ] Logoff/shutdown saat ada perubahan: pekerjaan muncul sebagai recovery.
- [ ] Buat log di atas 1 MB saat `.log.lama` sudah ada, buka aplikasi: cadangan baru dibuat, yang lama utuh.
- [ ] Jadikan log besar read-only atau kunci dengan program lain: aplikasi tetap terbuka (atau tampil pesan jelas).
- [ ] Buat recovery, ubah file asli, Pulihkan: Simpan meminta lokasi.
- [ ] Rusakkan `recent.db`: aplikasi terbuka dengan peringatan.
- [ ] Build release menulis file log; tidak muncul jendela konsol.
- [ ] Skala layar 100% dan 150%, dan folder dengan nama non-ASCII.
