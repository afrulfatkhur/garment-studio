# Performa muat model

## Yang di-cache
Folder `Cache` di data aplikasi, satu pasang file per versi template dan pose:
- `.mesh`: hasil parse FBX, laporan inspeksi, dan info tangen/referensi tekstur. Dipakai hanya bila
  ukuran, waktu ubah, **dan sidik isi** file FBX sama.
- `.shadow`: bayangan celah. Dipakai hanya bila posisi, normal, segitiga, dan versi algoritmanya sama,
  jadi ganti pose atau file otomatis menghitung ulang.

File rusak atau tidak cocok diabaikan lalu dibuat ulang. Menghapus folder `Cache` aman.

Vertex hanya digabung bila posisi, normal, UV, dan material sama persis.

## Hasil ukur
Model uji 37 MB, 599.356 titik, 1.400.628 segitiga, 4 material. Linux, 2 core, tanpa GPU.
Angka di PC lain akan berbeda.

| Tahap | Sebelum | Sesudah |
| --- | --- | --- |
| Parse FBX + info tangen/tekstur | 2,1 + 0,4 dtk (parse dua kali) | 1,7 dtk (sekali) |
| Bayangan celah, muat ulang | 1,2 dtk (dihitung lagi) | 0,03 dtk (dari cache) |
| Bayangan celah, muat pertama | 1,2 dtk | 1,2 dtk |
| Sidik isi file (baru) | – | 0,01 dtk |

Di aplikasi, membuka project yang sudah pernah dimuat: **1,7–2,2 dtk menjadi 0,7 dtk**.

Disk per model uji: `.mesh` 37 MB, `.shadow` 0,6 MB. RAM puncak saat ekspor 4000×3800 sekitar 1,9 GB;
mesin uji tanpa GPU menaruh memori grafis di RAM, jadi angka di PC ber-GPU berbeda (belum diukur).

Kualitas bayangan tidak diubah. Alat ukur:

```bash
GARMENT_BENCH_FBX=model.fbx cargo test --release -p garment-mesh --test bench -- --ignored --nocapture
```

## Sisa hambatan
- Muat pertama masih didominasi parse FBX dan bayangan celah (CPU).
- Hanya satu model 3D disimpan di memori: pindah antar tab dengan template berbeda memuat ulang
  (dari cache).
