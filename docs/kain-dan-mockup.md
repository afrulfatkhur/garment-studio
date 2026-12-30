# Peta kain dan transformasi mockup

## Peta kain

- Diatur di langkah impor "2 · Aset pendukung" (bawaan template) dan di panel "Material" tiap
  project.
- Per peta (normal, roughness): ketebalan, ukuran motif (1–400%; 100% = satu gambar menutup
  seluruh layout UV), dan aktif di depan, belakang, atau lengan.
- Peta normal hasil ekspor CLO terikat pada layout UV: biarkan 100%. Ukuran kecil ditujukan untuk
  gambar motif kain yang berulang, yang menggantikan peta CLO beserta detail jahitannya.
- Gambar yang tidak kebiruan dianggap peta tinggi (terang menonjol) dan diubah menjadi peta normal.
- Bagian ditentukan dari letak pulau mesh (`garment_mesh::region`): model menghadap +Z dengan
  lengan di kiri-kanan. Jenis pakaian lain (celana) belum diuji.

## Mockup

Tiap gambar punya W, H (piksel hasil), X, Y (sudut kiri atas sebelum diputar), kunci rasio,
sudut, balik mendatar/tegak, dan reset. Susunan mockup belum disimpan setelah aplikasi ditutup.
