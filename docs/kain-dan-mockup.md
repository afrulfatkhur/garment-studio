# Library kain, kamera, video, dan mockup

## Library kain

- Sepuluh kain bawaan ada di `assets/fabrics` (lihat README di folder itu); semua pengguna mendapatkannya.
- Admin (menu Bantuan → Masuk mode admin) mengimpor kain lewat menu Template → **Library Kain**: nama, peta normal atau
  gambar tekstur rajutan, peta roughness (opsional), ukuran motif, ketebalan, kilap, dan bawaan
  project baru. Disimpan di `Fabrics/` pada folder data; kain diarsipkan, tidak dihapus.
- Gambar yang tidak kebiruan dianggap peta tinggi (terang menonjol) dan diubah menjadi peta normal.
- Pengguna memilih kain di panel **Kain**: untuk semua panel, lalu bisa berbeda per panel. Ukuran
  motif 100% = satu gambar menutup seluruh layout UV.
- Peta normal hasil ekspor CLO bukan kain; ia tetap bagian template (jahitan dan lipatan).
- Pengaturan peta per project dari versi sebelumnya (depan/belakang/lengan) tidak dibaca lagi.
- Project hanya menyimpan id kain. Di komputer tanpa kain itu, panel tampil tanpa kain.

## Panel

Depan, Belakang, Lengan kiri, dan Lengan kanan dibaca dari letak pulau mesh (model menghadap +Z, lengan di
kiri-kanan). Material CLO lain menjadi panel sendiri: Kerah, Manset lengan, Lis leher dalam.
Jenis pakaian lain (celana) belum diuji.

## Kamera

Tombol kamera di toolbar kiri: klik atau tekan-tahan untuk 9 sudut (depan, belakang, samping,
3/4, atas). Delapan sudut pertama juga bisa dicentang di Ekspor Gambar.

## Video MP4

Ekspor Gambar → **Video animasi**: turntable 360°, ayun, zoom detail, melayang; 1080×1920,
1080×1080, atau 1920×1080; 4–20 detik, 30 fps, H.264. Latar video diatur sendiri, terpisah dari latar mockup (lihat stiker-dan-sisi-dalam.md); catatan dan
bayangan tidak ikut. Animasi berjalan tidak ada karena FBX tidak memiliki rig.

H.264 dikodekan `openh264` yang dibangun dari sumber (BSD). Paten H.264 terpisah dari lisensi
kode; bila aplikasi didistribusikan komersial, periksa dulu (lisensi biner Cisco tidak mencakup
build dari sumber).

## Mockup

Tiap gambar punya W, H (piksel hasil), X, Y (sudut kiri atas sebelum diputar), kunci rasio,
sudut, balik mendatar/tegak, dan reset. Susunan mockup belum disimpan setelah aplikasi ditutup.
