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
| 4 | seperti 3, jahitan memakai rentang atau banyak ruas | hanya bila jahitan memerlukannya | ya |

Jahitan satu tepi utuh tetap ditulis dalam bentuk lama (versi 3). Build lama tidak dapat membuka versi yang lebih baru.

## Jahitan
`SeamPair { id, a, b, reversed, ease_mm, enabled, lengths_mm }`; `a` dan `b` berisi ruas berurutan
`Segment { piece, edge, start, end }`. `start`/`end` adalah pecahan panjang busur tepi (`start > end` = terbalik).
Acuan memakai ID komponen dan nama tepi, bukan indeks. Memecah tepi memetakan ulang ruas.
Validasi hanya melaporkan; bentuk pola tidak pernah diubah otomatis. Penyuntingan jahitan ada di Pattern Designer.

## Pemakaian
- Templates → Select Template, atau New project (master T-Shirt terbit terbaru).
- Kanvas: scroll untuk zoom, seret untuk pan, klik komponen untuk ukuran sisi.
- Pattern Designer: hanya di mode admin (lihat `mode-admin.md`). Ini memisahkan tampilan, bukan pengamanan.
  Pilih versi terbit → Buat versi baru → seret titik atau pegangan kurva → Simpan draf → Terbitkan.

## Batasan
- Basic T-Shirt M adalah pola dasar contoh, belum diverifikasi untuk produksi.
- Baru tersedia T-Shirt ukuran M. Ukuran lain disalin lalu diedit manual (belum ada grading otomatis).
- Urutan ruas jahitan mengikuti urutan klik (dapat diubah dengan "Naik").
- Komponen berjumlah dua tetap menjadi satu panel 3D.
- Garis kampuh adalah perkiraan offset; sudut tajam dibatasi.
- Draf yang belum disimpan tidak diautosave.
- Komponen yang disembunyikan tetap tersimpan.
