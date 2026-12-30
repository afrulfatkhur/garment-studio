# Beranda, navigasi, dan warna jahitan

## Navigasi

Tab halaman sudah dihapus. Baris tab hanya berisi project yang terbuka dan impor FBX yang belum
selesai.

| Tujuan | Jalan masuk |
|---|---|
| Beranda | ikon rumah, Berkas → Beranda |
| Project Saya | Berkas → Project Saya, Beranda → Semua Project |
| Library Template | ikon kisi, menu Template, Beranda |
| Ekspor Gambar | ikon panah keluar, Berkas → Ekspor gambar |
| Pattern Library / Designer (lama) | menu Template |
| Tema | ikon di kanan atas (menu Tampilan dihapus) |

Tanpa pilihan tema tersimpan, aplikasi mulai dalam tema gelap.

## Warna jahitan

Panel "Warna Jahitan" di project 3D. Pilihan disimpan per project (`material.stitches` di dalam
`.gstudio`, dikunci dengan nama material atau mesh). Tidak ada entri berarti benang mengikuti warna
dan desain kain, seperti bawaan. FBX dan template tidak diubah.

Pengenalan (`garment_mesh::stitch`):

- nama material atau mesh terpisah memuat `stitch`, `thread`, `jahit`, atau `benang`; atau
- material bersegitiga sangat halus: rata-rata luas segitiga kurang dari 1/200 material terluas,
  minimal 500 segitiga, dan total luasnya di bawah 15%.

Paling banyak 4 kelompok. Jahitan yang digambar di tekstur atau menyatu dengan material kain tidak
bisa diwarnai ulang; panel menjelaskannya. Pendekatan mask tidak dibuat.

Audit model uji (CLO, kaos kerah bulat): satu mesh, 4 material; `Material29702` berisi 1.147.692
segitiga benang dan dikenali dari geometrinya.
