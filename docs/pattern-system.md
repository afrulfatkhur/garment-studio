# Pattern System (Milestone 2)

## Model
`Template { id, name, category, size, version, pieces }`. Komponen: `id, name, outline, seam_allowance,
notches, internal_lines, grainline, material`. Tiap `Vertex { point, curve, edge }` memulai satu sisi;
`curve` berisi dua titik kontrol Bezier kubik. Koordinat dalam milimeter, x ke kanan, y ke bawah.

## Master dan versi
Master disimpan di `patterns.db` dengan kunci (id, ukuran, versi). Versi terbit tidak pernah diubah;
perubahan dibuat sebagai draf versi baru. Project menyimpan salinan pola di `pattern.json`.

## Format `.gstudio`
| Versi | Isi | Ditulis | Dibaca |
|---|---|---|---|
| 1 | tanpa pola | project tanpa pola | ya |
| 2 | pola di `project.json` (skema lama) | tidak | ya, dikonversi tanpa mengubah koordinat |
| 3 | pola di `pattern.json` | project berpola | ya |

Build lama tidak dapat membuka file versi 3.

## Pemakaian
- Templates → Select Template, atau New project (master T-Shirt terbit terbaru).
- Kanvas: scroll untuk zoom, seret untuk pan, klik komponen untuk ukuran sisi.
- Pattern Designer: jalankan `garment-app --admin`. Flag ini memisahkan tampilan, bukan pengamanan.
  Pilih versi terbit → Buat versi baru → seret titik atau pegangan kurva → Simpan draf → Terbitkan.

## Batasan
- Basic T-Shirt M adalah pola dasar contoh, belum diverifikasi untuk produksi.
- Baru tersedia T-Shirt ukuran M. Ukuran lain disalin lalu diedit manual (belum ada grading otomatis).
- Belum ada: multi-seleksi, transformasi/penskalaan komponen, edit garis dalam, import PDF.
- Garis kampuh adalah perkiraan offset; sudut tajam dibatasi.
- Draf yang belum disimpan tidak diautosave.
- Komponen yang disembunyikan tetap tersimpan.
