# Arsitektur Garment Studio

## Dependensi antar-crate
`garment-app` → `garment-core` → `garment-pattern`. Keduanya tidak mengenal UI maupun renderer.
`garment-pattern` berisi geometri, model, validasi, konversi skema lama, dan library master.

## Modul
| Modul | Tanggung jawab |
|---|---|
| core `file` | Model `Project`, format `.gstudio`, validasi, simpan atomik, `.bak` |
| core `session` | Buka, ubah nama, Simpan, Simpan sebagai, Duplikat, Tutup, Hapus, status berubah |
| core `recovery` | Autosave per sesi, daftar/pulihkan/buang recovery |
| core `autosave` | Thread autosave 15 detik, tidak bergantung pada loop UI; operasi project lewat `Autosaver::with` |
| core `recent` | SQLite daftar terbaru dan pemulihan database rusak |
| core `lib` | Kunci file (satu instance, sesi hidup) |
| app `main` | Folder data, satu instance, jendela |
| app `app` | Tampilan egui dan dialog |
| app `logging` | Log ke file |

## Aturan penyimpanan
- Simpan: ke file project. Simpan sebagai: pindah ke file baru dengan ID tetap.
- Duplikat: ID dan waktu baru; project yang terbuka tidak berpindah.
- Rename: mengubah nama di dalam project (bukan nama file), berlaku setelah disimpan.
- Hapus: file utama ke Recycle Bin, `.bak` dibiarkan.
- Recovery hanya dihapus setelah Simpan berhasil, "Jangan Simpan", "Buang", Hapus, atau bila project sudah sama dengan isi disk.

## Data aplikasi
Folder data pengguna (dari crate `directories`) berisi `recent.db`, `garment-studio.log`, `instance.lock`,
dan `recovery/<id sesi>/<id project>.gstudio`. Recovery format lama (datar) tetap dibaca.
File `.origin` di sebelahnya menyimpan path asal dan SHA-256 isi file saat terakhir dibuka atau disimpan.
Setelah pemulihan, Simpan hanya diarahkan ke file asal bila fingerprint masih sama (atau file sudah tidak ada).
Recovery lama tanpa fingerprint meminta lokasi baru. Simpan biasa (tanpa recovery) belum mendeteksi
perubahan file dari luar; versi sebelumnya tersimpan di `.bak`.

Log di atas 1 MB digeser ke `garment-studio.<detik>-<n>.log.lama`; lima terbaru disimpan.

## Format v1
ZIP: `manifest.json` dan `project.json` (`id`, `name`, `created_at`, `updated_at`; detik Unix UTC, 0 = tidak diketahui).
Timestamp bersifat opsional saat dibaca, sehingga file lama tetap terbuka. Entri baru (artwork dan lain-lain)
harus menaikkan `format_version` dan menyertakan migrasi dari v1.

## Rencana 2D (belum dibuat)
1. `garment-geometry` dan `garment-pattern`: kurva, outline, validasi, ID dan versi pola. Tanpa UI.
2. `garment-editor-2d`: transform artwork dalam koordinat pola (mm), perintah undo/redo.
3. UI menggambar pola dengan `egui::Painter`; artwork sebagai tekstur wgpu.

## 3D
| Modul | Tanggung jawab |
|---|---|
| pattern `assembly` | Graf perakitan dari jahitan |
| mesh `tess`, `service` | Triangulasi per panel di thread latar, cache per versi geometri, LOD |
| mesh `arrange`, `camera` | Penataan panel (berdasarkan kategori/nama) dan kamera |
| mesh `cloth` | Data partikel, constraint, dan jahitan untuk solver kelak |
| app `view3d` | Render wgpu offscreen memakai device eframe |

`garment-app` → `garment-mesh` → `garment-pattern`.
Belum ada solver fisika: tampilan 3D adalah penataan panel, bukan simulasi kain.
