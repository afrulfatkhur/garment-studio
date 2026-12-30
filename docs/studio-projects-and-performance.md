# Project Studio 3D dan performa FBX (Milestone 4)

## Keputusan format

Project 3D memakai file `.gstudio` yang sama dengan project pola, bukan folder terpisah.

Alasan: simpan atomik, cadangan `.bak`, autosave, recovery, daftar terbaru, Duplikat, dan Hapus
sudah bekerja untuk format ini. Sistem project kedua akan menduplikasi semuanya dan bisa saling
bertentangan.

- Format **6** dipakai hanya bila project punya data Studio 3D. Project pola tetap ditulis seperti
  sebelumnya, dan versi 1–5 tetap bisa dibuka.
- Isi tambahan: `studio.json`, `assets/artwork.<ext>` (byte asli file desain, tanpa diubah ukuran
  atau dikompresi ulang, diverifikasi SHA-256), dan `assets/preview.png` (gambar kecil).
- Aplikasi lama menolak format 6 dengan pesan versi, bukan membukanya setengah-setengah.

```text
<data>/                      Windows: %APPDATA%\GarmentStudio\data
  Library/<id>/              template dan versinya (tidak disalin ke project)
  Projects/*.gstudio         lokasi bawaan dialog Simpan (+ *.gstudio.bak)
  Cache/mesh/<id>-v<n>.mesh  hasil parse FBX; aman dihapus
  recovery/<sesi>/           autosave
```

Folder `Textures` tidak dibuat: preset kain belum ada.

### Yang disimpan

ID dan nama project, ID, nomor versi, nama, dan kategori template, warna dasar, desain (nama file
asli, format, dimensi, byte), mode pemetaan UV (`uv_layout_contain`), kekuatan peta normal,
kekasaran, kamera (putar, miring, jarak, geser, tampak), waktu dibuat dan diubah.

Tidak disimpan karena fiturnya belum ada: preset kain, skala tekstur, pemetaan per panel,
visibilitas bagian model.

## Template dan versinya

Project selalu memuat versi yang tercatat. Versi yang lebih baru hanya diberitahukan. Template
yang diarsipkan tetap bisa dibuka. Bila template atau versinya tidak ada, Studio 3D menampilkan
nama, versi, dan ID-nya; isi project tidak diubah.

## Autosave dan recovery

- Setiap 30 detik bila ada perubahan. Penulisan atomik di thread latar; UI tidak menunggu.
- Semua tab yang belum disimpan punya salinan recovery, bukan hanya tab aktif.
- Autosave menulis ke folder recovery, **tidak** ke file project. Menimpa file utama tetap
  keputusan pengguna (Simpan).
- Setelah keluar tidak wajar, Beranda menawarkan Pulihkan, Abaikan, atau Hapus Recovery.
- File project yang rusak: aplikasi menawarkan membuka `.bak`; file rusak tidak ditimpa.

Mode admin tetap hanya pemisah alur, bukan sistem keamanan multi-pengguna.

## Tab project dan Ekspor Gambar

- Satu tab per project. Dua tab tidak boleh memakai ID project yang sama (recovery disimpan per ID).
- Ekspor Gambar merender tiap tampak di luar layar (3072 px, latar tembus), lalu menyusunnya di
  kanvas seukuran latar (maksimal sisi 6000 px; tanpa latar 2000×1900).
- Ukuran pakaian mengikuti tinggi model dalam cm; atasan berjajar, celana di tengah bawah.
- Latar terakhir disalin ke `<data>/Export/latar`. Susunan dan catatan tidak disimpan ke file
  project; hilang saat aplikasi ditutup.
- Hasil render tidak punya lipatan kain dan tekstur foto seperti mockup Photoshop.

## Audit performa

Model uji: 1 mesh, 4 material, 1.400.628 segitiga, FBX 35 MB, peta normal dan desain 4096×4096.
Mesin uji: Linux, 2 inti, tanpa GPU (rendering perangkat lunak, llvmpipe). **FPS dan VRAM tidak
bisa diukur di sini**, dan angka waktu di komputer lain akan berbeda.

| Di aplikasi (build release) | Sebelum | Sesudah |
|---|---|---|
| Muat model, pertama kali (dari FBX) | 2,64 dtk¹ | 1,53 dtk |
| Muat model, berikutnya (dari cache) | 2,64 dtk¹ | 0,21 dtk |
| Peta normal: mipmap dan konversi di thread UI | 766 ms | dipindah ke thread latar |
| Tekstur desain: susun dan mipmap | 720 ms di thread UI | 127–223 ms di thread latar |
| Unggah GPU (thread UI) | tidak diukur terpisah | 72–83 ms mesh, 12–14 ms tekstur |
| Puncak RAM proses, buka template | 1,35 GB | 1,20 GB (dari FBX) |
| Puncak RAM proses, impor desain 4096² | 1,61 GB | 1,56 GB |
| Titik mesh | 799.908 | 599.356 |

¹ Satu kali pengukuran; 473 ms di antaranya membaca file, kemungkinan cache disk masih dingin.
Sebagian selisih pemuatan pertama berasal dari hal itu.

Pengukuran pustaka (`tests/bench.rs`, 3 kali): baca FBX 10–32 ms, parse 1,19–1,25 dtk, inspeksi
130 ms, tulis cache 32 ms, baca cache 27–30 ms, ukuran cache 37 MB, puncak RAM 623 MB.

Ukur ulang:

```sh
GARMENT_BENCH_FBX=<model.fbx> cargo test --release -p garment-mesh --test bench -- --ignored --nocapture
```

Aplikasi juga mencatat waktu muat, unggah GPU, tekstur, dan frame pertama di log.

### Temuan pada mesh

- 200.552 dari 799.908 titik (25%) duplikat persis. Digabung hanya bila posisi, normal, **dan** UV
  identik bit demi bit, jadi bentuk, seam UV, dan jumlah segitiga tidak berubah.
- Tidak ada titik tak terpakai atau normal tidak wajar. 18 segitiga tanpa luas dibiarkan
  (dampaknya tidak terukur).
- ACMR 1,007: urutan indeks sudah baik, tidak diurutkan ulang.
- Parser tetap menjadi bagian terbesar pemuatan pertama.

### Perubahan lain

- Cache mesh terikat ukuran dan waktu ubah FBX, berchecksum; cache rusak diabaikan.
- Pipeline GPU dipakai ulang antar model. Buffer mesh tidak dibuat ulang per frame.
- Ganti warna tidak men-decode ulang desain. Ganti material hanya mengubah uniform.
- Hanya satu model di memori; dilepas saat project ditutup. Library hanya memuat gambar kecil.
- Daftar project membaca gambar kecil dari file tanpa membuka desain atau merender model.
- Desain lebih besar dari 4096 px diperkecil **hanya untuk tampilan**; file asli tetap utuh.

### LOD: dievaluasi, tidak dibuat

Penyederhanaan yang aman harus menjaga seam UV, kerah, lengan, dan jahitan; belum ada
penyederhana seperti itu di proyek, dan menambahkannya perlu diuji visual pada beberapa model.
Segitiga juga bukan penyebab utama waktu muat. Bila FPS di Windows dengan GPU terintegrasi
ternyata rendah, LOD layak dievaluasi lagi dengan angka dari sana.

## Belum ada

- Urungkan/Ulangi di Studio 3D (tombolnya tidak ditampilkan).
- Preset kain dan skala tekstur (Milestone 5).

## Belum diuji di Windows 11

Semua di atas diuji di Linux. Yang perlu dicek di Windows: dialog file dan folder `Projects`,
rename atomik saat file dipakai antivirus atau sinkronisasi cloud, recovery setelah End task,
Recycle Bin, nama non-ASCII, dan performa dengan GPU asli.
