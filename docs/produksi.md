# Workflow produksi: ringkasan dan batasan

## Material engine
Satu sistem (`garment_core::fabrics` + shader di `app/model.rs`):
- Library kain: peta normal (atau gambar abu-abu sebagai peta tinggi) dan roughness opsional.
  Sepuluh kain bawaan di `assets/fabrics` masih pola sementara.
- Per project: kain untuk semua panel, atau per panel (Depan, Belakang, Lengan kiri, Lengan kanan,
  Kerah, Manset, Lis leher dalam). "Ukuran motif" dan "Ketebalan" per kain; "Kilap" hanya bila kain
  punya peta roughness; "Kekasaran dasar" dan "Detail jahitan" per model.
- Pratinjau gambar kain tampil di daftar pilihan; perubahan langsung terlihat tanpa memuat ulang model.
- Project lama dengan satu entri "Lengan" tetap berlaku untuk kedua lengan.

## Bayangan
`garment_mesh::occlusion` menghitung bayangan celah per titik dari 32 arah saat model dimuat
(CPU; sekitar 1,2 detik untuk 1,4 juta segitiga di mesin uji), lalu disimpan di cache
(lihat `performa.md`). Tidak bergantung
pada kamera sehingga tidak berkedip. Bukan shadow map: tidak ada bayangan jatuh dari satu lampu.

## Alur FBX
Admin: Template → Impor model FBX. Langkah "Periksa mesh & UV" menampilkan laporan: mesh, UV,
normal, material, skala, kotak batas, arah depan (diperiksa admin), nama mesh, tangen, referensi
tekstur. Tiap baris berstatus **Valid**, **Peringatan**, **Error**, atau **Tidak dapat diverifikasi**.
Referensi tekstur hanyalah nama yang tercatat di FBX; file gambarnya tidak dibaca. Arah depan selalu
harus diperiksa admin. FBX tanpa normal atau UV ditolak saat impor dengan pesan penyebabnya.
File FBX sumber tidak pernah diubah.

## Pose dan jahitan
Pose: lihat `arm-pose.md`. Rig/skeleton dibaca tetapi **tidak** dipakai untuk menggerakkan model.
Warna jahitan: lihat `beranda-dan-jahitan.md`; hanya untuk jahitan yang berupa mesh/material terpisah.

## Penyimpanan dan Urungkan
`.gstudio` menyimpan warna, kain, desain, stiker, pose, dan kamera; template tidak diubah.
Autosave tiap 30 detik, cadangan `.bak`, pemulihan setelah aplikasi mati.
Ctrl+Z / Ctrl+Y (atau menu Edit) untuk warna, kain, desain, stiker, dan pemetaan, 100 langkah per
project, hilang saat tab ditutup. Kamera, pose, dan nama project tidak ikut.

## Ekspor
JPEG/PNG: tampak depan, belakang, samping, 3/4; beberapa pakaian dan project; latar warna, gambar,
atau tembus (PNG); catatan; resolusi 2000×1900, 3000×2850, 4000×3800 (bila memakai latar gambar,
ukurannya mengikuti gambar). Video MP4: lihat `kain-dan-mockup.md`.

## Build Windows
Lihat `windows.md`. **Belum pernah diuji di Windows** dari sesi pengembangan ini.

## Belum ada / batasan
- Impor model FBX oleh pengguna biasa, paket ekspor/impor template, installer, pembaruan online.
- Panel celana: pembagian depan/belakang/lengan dibuat untuk atasan; belum diuji dengan model celana.
- Sisi dalam manset memakai warna sisi dalam.

## Klik kanan di kanvas

Tampilan 2D dan 3D punya menu klik kanan: urungkan/ulangi, paskan ke layar, sudut kamera (3D), salin/tempel/duplikat/balik/pindah sisi/hapus stiker (2D, klik kanan pada stikernya), ganti atau lepas desain, ekspor, dan simpan. Tab project, kartu template di Library, dan kartu kain di Library Kain juga punya menu klik kanan.
Menahan tombol kanan sambil menyeret tetap menggeser tampilan.

## Shortcut

| Tombol | Aksi |
|---|---|
| Ctrl+N / Ctrl+O | Project 3D baru / buka project |
| Ctrl+S / Ctrl+Shift+S | Simpan / simpan sebagai |
| Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z | Urungkan / ulangi |
| Ctrl+C / Ctrl+V / Ctrl+D | Salin / tempel / duplikat stiker (tampilan 2D) |
| Delete / Esc | Hapus stiker / batal pilih |
| F4 | Tampilkan atau sembunyikan panel properti |
| F / R | Paskan ke layar / atur ulang kamera |
| 1 – 4 | Depan, belakang, samping kiri, samping kanan |
| 5 – 9 | 3/4 depan kiri, depan kanan, belakang kiri, belakang kanan, atas |
| Ctrl+I / Ctrl+Shift+I | Impor atau ganti desain / lepas desain |
| Ctrl+E / Ctrl+Shift+E | Ekspor panduan UV (PDF) / ekspor gambar |

Shortcut tidak berjalan saat mengetik di kolom isian.

## Model FBX dan GLB

Admin bisa mengimpor FBX biner atau GLB (glTF 2.0, satu file) untuk template dan pose lengan.

- GLB: jangan aktifkan kompresi Draco atau meshopt; tekstur harus PNG/JPG.
- Peta normal yang tertanam di GLB dipakai otomatis. Base color, metallic, dan roughness tetap
  tersimpan di dalam file model, tetapi belum ditampilkan.
- Bila model punya lebih dari satu set UV, admin memilihnya di langkah "Data pola".
- Template GLB (atau yang memakai set UV selain yang pertama) tidak bisa dibuka aplikasi versi lama.
- Bandingkan dua ekspor baju yang sama:
  `cargo run --release -p garment-mesh --example compare_models -- baju.fbx baju.glb`

