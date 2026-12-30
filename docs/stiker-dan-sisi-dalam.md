# Stiker sablon, sisi dalam, dan video

## Stiker

- Ditambah dan diatur dari tampilan **2D** atau **2D + 3D**, panel "Stiker sablon".
  Gambar PNG tembus paling cocok; JPG, SVG, dan PDF juga diterima (maksimum 8 stiker, 20 MB per gambar).
- Di layout 2D: seret untuk memindah, tarik bulatan di sudut untuk mengubah ukuran.
- **Letak sablon**: sisi luar atau sisi dalam. Stiker sisi dalam (misalnya label ukuran di tengkuk)
  bergaris putus-putus oranye di 2D, dan otomatis dicerminkan agar terbaca dari dalam.
- Ukuran dalam cm adalah perkiraan dari skala model 3D, bukan ukuran cetak yang terjamin.

| Bahan | Tampilan |
|---|---|
| DTF | film tipis, rajutan kain masih terasa, permukaan berbutir |
| Polyflex | vinil rata, agak mengilap |
| 3D rubber | tebal dengan tepi menonjol |
| Hologram | warna pelangi yang berubah mengikuti sudut pandang |
| Reflektif | perak berbintik, menyala bila dilihat tegak lurus |

Semua tekstur dibuat di shader (prosedural); tidak ada aset pihak ketiga. Ini tampilan mockup,
bukan simulasi optik bahan asli.

## Sisi dalam

Bagian dalam badan dan lengan berwarna putih secara bawaan dan tidak ikut terkena desain. Sisi dalam
**kerah** dan **bisban** (lis leher dalam) mengikuti desain. Warnanya bisa
diganti di panel "Sisi dalam". Lapisan dalam dikenali dari bentuk model (`garment-mesh/src/inner.rs`);
kain satu lapis memakai sisi belakang segitiganya.

Keterbatasan: bila sebuah file pose membuat lapisan dalam menembus lapisan luar, bagian yang
menembus akan tampak berwarna sisi dalam.

## Video MP4

- Layar "Ekspor Gambar", bagian "Video animasi".
- **Latar video** (warna atau gambar) terpisah dari latar ekspor JPEG/PNG dan tersimpan.
- **▶ Pratinjau** memutar animasi di layar dalam ukuran sepertiga tanpa menulis file.
  Kelancarannya bergantung pada GPU.
