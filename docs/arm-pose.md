# Pose lengan

## Audit (commit ba00e77)

- Model uji (`Crew_Neck_Football_Shirt`) berisi satu Geometry tanpa Skin/Cluster/LimbNode. Ia
  tidak bisa digerakkan dengan tulang, dan aplikasi tidak memalsukannya.
- Jalur yang dipakai karena itu: **Pose Variants**, satu FBX per pose.

## Data

- Pose adalah bagian dari versi template (`Version::poses`). Menerbitkan pose membuat versi baru;
  versi lama tidak diubah.
- Project menyimpan `pose {id, name, kind}` (skema studio 2 hanya bila pose dipakai). FBX tidak
  disalin ke project.
- Project lama tetap memakai versinya. Tombol "Pakai versi N" muncul hanya bila model bawaan
  versi baru identik byte demi byte.
- File pose hilang: pose bawaan ditampilkan dengan peringatan, pilihan di project tidak diubah,
  dan ekspor project itu ditolak.

## Validasi variant (`garment_mesh::variant`)

Ditolak bila: layout UV sama kurang dari 98% (untuk mesh yang berbeda), sisi kiri/kanan atau
depan/belakang cocok kurang dari 90%, atau luas permukaan beda lebih dari 10%. Peringatan: tinggi
beda lebih dari 5%, jumlah material beda, susunan mesh beda. Peringatan harus dicentang sebelum
terbit. Belum ada pemetaan UV khusus untuk variant yang ditolak.

Variant ditempatkan dengan skala fisik yang sama dan puncak (kerah) sejajar, sehingga kamera tidak
berubah saat pose diganti.

## Rig (`garment_mesh::rig`)

Sudah: membaca tulang, hierarki, bind pose, inverse bind, bobot (maks. 4 per titik), dan linear
blend skinning di CPU. Diuji hanya dengan FBX sintetis.

Belum: tampilan 3D tidak memakai rig; tidak ada pemetaan tulang, preset berbasis tulang, pose
Custom, skinning GPU, normal hasil skinning, atau uji dengan FBX ber-rig asli. Layar admin hanya
melaporkan jumlah tulang.

## Pengukuran (Linux, llvmpipe tanpa GPU, 1,4 juta segitiga)

| Ukuran | Hasil |
|---|---|
| Muat pose pertama kali (parse FBX) | ±1,7–2,0 dtk |
| Ganti pose dari cache | ±0,3–0,4 dtk |
| RAM proses | ±1,4 GB → 2,0–2,2 GB saat ganti-ganti, puncak 2,4 GB, lalu stabil |

Angka RAM termasuk memori grafis karena tidak ada GPU. Windows belum diukur.

## Pengujian UI

Dilakukan dengan FBX uji buatan (lengan model asli diputar kasar dan satu file dengan UV yang
sengaja diubah). File itu bukan pose CLO3D dan tidak ada di repositori.
