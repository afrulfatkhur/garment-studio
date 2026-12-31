# Windows 11: kompatibilitas dan cara uji

Status: **belum pernah dijalankan di Windows**. Pengembangan dan uji dilakukan di Linux tanpa GPU.

## Siapkan dan build
1. Pasang Visual Studio Build Tools 2022, pilih "Desktop development with C++" (termasuk Windows SDK).
2. Pasang Rust dari https://rustup.rs (toolchain `stable-x86_64-pc-windows-msvc`, minimal 1.89).
3. Di PowerShell, di folder repo:

```powershell
git checkout feature/fbx-library-workflow
git pull
cargo test --workspace
cargo build --release -p garment-app
.\target\release\garment-app.exe
```

## Lokasi data
`%APPDATA%\GarmentStudio\data\`: `Library`, `Fabrics`, `Cache`, `Projects`, `recovery`,
`recent.db`, `admin.key`, `garment-studio.log`. Tidak perlu hak Administrator.
`Cache` boleh dihapus kapan saja.

## Uji (catat lulus/gagal)
- [ ] Jendela terbuka tanpa jendela konsol; GPU: putar model, tidak patah-patah.
- [ ] Mode admin: impor FBX, laporan validasi tampil, Terbitkan.
- [ ] Buka project, tutup aplikasi, buka lagi. Di log, pemuatan kedua menyebut
      `Bayangan celah dari cache`.
- [ ] Ganti warna, kain, desain, stiker; Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, menu Edit.
- [ ] Dua tab: urungkan di satu tab tidak mengubah tab lain.
- [ ] Ctrl+S, Simpan sebagai ke folder dengan spasi dan huruf non-Latin, buka ulang.
- [ ] Task Manager: End task setelah 40 detik, buka lagi, Pulihkan.
- [ ] Ekspor JPEG dan PNG 4000×3800; catat RAM puncak di Task Manager.
- [ ] Ekspor MP4; ganti pose (bila template punya pose).

Kirim `garment-studio.log` bila ada yang gagal.

## Installer

`installer/garment-studio.nsi` (NSIS 3) membuat installer per pengguna: shortcut Desktop dan Start Menu, serta uninstaller. Data di `%APPDATA%\GarmentStudio` tidak dihapus saat uninstall.

```powershell
cargo build --release -p garment-app
makensis -DEXE="$PWD\target\release\garment-app.exe" -DOUT="$PWD\GarmentStudio-Setup.exe" installer\garment-studio.nsi
```
