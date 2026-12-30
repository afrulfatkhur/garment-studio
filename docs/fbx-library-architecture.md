# Arsitektur: template pakaian berbasis FBX

Arah produk: admin menyiapkan model di CLO3D sekali, menyimpannya sebagai template di Library,
lalu pengguna hanya memilih template, mendesain di CorelDRAW, dan melihat mockup 3D.

## Audit kondisi awal (commit a1c6a6f)

| Area | Keadaan | Keputusan |
|---|---|---|
| `garment-pattern` (geometri, jahitan, perakitan, PDF pola) | Lengkap dan teruji | **Legacy**, dipertahankan utuh |
| Pattern Designer (`admin.rs`), editor 2D (`viewer.rs`, `draw.rs`, `transform.rs`) | Dipakai project lama | **Legacy** |
| `mesh::{tess, solid, arrange, garment, pose, cloth}` | Merakit garmen dari pola | **Legacy** |
| `mesh::fbx` | Membaca posisi, normal, UV; mengabaikan transformasi, material, satuan | **Diperluas** |
| `app::model` (ujicoba) | Menumpang di viewer pola | **Dipisah** menjadi Studio |
| `core::file` (`.gstudio` v1–v5), `session`, `recovery`, `autosave` | Teruji | **Dipertahankan**; format tidak diubah |
| `core::recent`, `pattern::library` (SQLite) | Untuk project dan pola lama | Dipertahankan |
| Shell UI (`app.rs`) | Menu + toolbar + dok | **Diganti** tata letak gaya CorelDRAW |

## Pembagian tanggung jawab

| Crate | Isi baru |
|---|---|
| `garment-core` | `templates`: metadata, peran, status, versi, penyimpanan aman di disk |
| `garment-mesh` | `fbx` (transformasi node, banyak mesh, material), `inspect` (laporan validasi, thumbnail) |
| `garment-app` | `shell` (tata letak), `studio` (Library, wizard admin, ruang kerja 3D) |
| `garment-pattern` | Belum diubah. Format pola pendamping dan PDF UV guide masuk Milestone 3 |

Dependensi tetap satu arah: `app` → `core`/`mesh` → `pattern`.

## Penyimpanan Library

```
<data aplikasi>/Library/
  <template-id>/
    template.json              metadata + daftar versi
    versions/<n>/model.fbx     aset versi itu (tidak pernah diubah)
    versions/<n>/normal.png …
  .staging-<uuid>/             impor yang belum selesai; dibuang saat aplikasi dibuka
```

- Folder diberi nama ID, bukan kategori, agar mengganti kategori tidak memindahkan aset
  yang dirujuk project.
- Metadata memakai JSON per template, bukan database: tidak ada indeks yang bisa menyimpang
  dari isi disk, dan satu template rusak tidak merusak yang lain.
- Atomik: aset disalin ke `.staging-*`, baru di-`rename` ke tempatnya; `template.json`
  ditulis ke file sementara lalu diganti. Aplikasi yang dimatikan paksa di tengah impor tidak
  meninggalkan template setengah jadi.
- Path di `template.json` selalu relatif dan hanya nama file sederhana; `..` dan path absolut ditolak.

## Versi template

- `template-id` stabil; setiap penggantian aset membuat versi baru `n+1`.
- Versi lama tidak dihapus. Project kelak menyimpan `(template_id, version)` sehingga tidak
  berubah saat admin memperbarui template.
- Menghapus template memindahkan foldernya ke Recycle Bin. Untuk template yang sudah dipakai,
  gunakan **Arsipkan**.

## Peran dan batas keamanan

`Role::{Admin, User}` dan `Permission` diperiksa di `TemplateStore`, bukan hanya di UI.
Admin masuk dari menu dengan kata sandi (`mode-admin.md`). **Ini bukan pengamanan**: aplikasi
desktop lokal tanpa backend tidak bisa mencegah pemilik komputer mengubah file Library langsung.
Pemisahan yang sungguh aman membutuhkan server yang memegang Library dan autentikasi.

## Pola dan UV

UV **bukan** pola potong. Library menghasilkan *panduan desain UV*: PDF vektor (garis tepi layout
UV; ukuran halaman diperkirakan dari luas permukaan model 3D, 1000 mm bila tidak bisa diperkirakan)
atau PNG 4096 px. Keduanya bukan pola produksi. Data pola pendamping (Mode B) bisa dilampirkan admin dan disimpan apa adanya; aplikasi
belum membacanya, dan tidak membuat PDF produksi 1:1 darinya.

## Migrasi project lama

`.gstudio` v1–v5 dibuka seperti sebelumnya lewat alur pola lama (Pattern Library di menu Template, dan project pola). Tidak ada
konversi otomatis. Project berbasis template memakai format 6 (lihat `studio-projects-and-performance.md`).

## Milestone dan kriteria selesai

| # | Isi | Selesai bila |
|---|---|---|
| 1 | Audit dan fondasi | Dokumen ini; model data dan penyimpanan teruji |
| 2 | Library template | Impor → validasi → draft/publish → daftar → pakai, teruji di aplikasi |
| 3 | Pola dan artwork | Label panel UV oleh admin, PDF UV guide, data pendamping, pratinjau artwork |
| 4 | Project | Simpan/buka, referensi versi template, aset hilang ditangani |
| 5 | Texture Studio | Preset kain, normal/roughness, skala, pratinjau |
| 6 | Integrasi | Navigasi akhir, bayangan lembut, memori, uji Windows dan project lama |

Modul legacy baru boleh dihapus setelah Milestone 4 terbukti berjalan di Windows.

### Status saat ini

- **Milestone 1:** selesai.
- **Milestone 2:** alur impor → periksa → terbitkan → Library → pakai template → tempel desain
  teruji di Linux (Xvfb) dengan satu model CLO nyata. Belum diuji di Windows. Belum dicoba lewat
  UI: versi model baru, arsip, draft, dan hapus (penyimpanannya diuji unit).
- **Milestone 4:** project Studio 3D tersimpan, dengan autosave, recovery, dan Project Saya;
  optimasi pemuatan FBX. Teruji di Linux, belum di Windows.
- **Milestone 3 dan 5:** belum dibuat.
- **UI:** tata letak gaya CorelDRAW (menu, toolbar standar, bar properti, tab dokumen, kotak alat,
  docker, palet, status bar). Penggaris hanya ada di kanvas pola.
