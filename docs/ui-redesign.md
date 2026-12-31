# Redesain antarmuka

## Gaya terkini: seperti aplikasi desain vektor (menggantikan gaya pink)

Abu-abu netral, sudut hampir siku, sorotan biru pucat. Dari atas: menu, toolbar standar, property
bar, lalu toolbox kiri, tab dokumen, kanvas, docker "Properti", dan palet warna. Bagian di bawah
ini yang menyebut aksen pink, kartu ringkasan, atau tab di menu bar sudah tidak berlaku.
Penggaris hanya ada di Pattern Designer (satuan mm); tampilan UV tidak punya ukuran fisik pasti.

## Sistem desain

- Token warna, spasi, dan radius hanya di `theme.rs`. Terang (bawaan): panel putih membulat di atas abu muda dengan aksen soft pink; gelap tetap tersedia.
- Komponen bersama di `widgets.rs` (tombol ikon dengan tooltip, butir menu dengan shortcut, bagian dok yang bisa dilipat).
- Ikon hanya dari `icons.rs`; tombol ikon wajib bertooltip. Menu klik kanan selalu berupa teks.

## Susunan workspace

1. Bar atas: logo, menu, tab project, mode, tema.
2. Toolbar: berkas, edit, impor/ekspor, lalu kontrol layar aktif.
3. Rel kiri: alat kamera (3D) atau alat pola (Pattern Designer).
4. Kanvas, panel properti kanan (bisa disembunyikan), palet warna.
5. Status bar.

## Inventaris audit

| Keputusan | Komponen |
|---|---|
| Dipertahankan | Registri ikon, rel alat, palet, dok per layar, dialog, tema terang |
| Didesain ulang | Warna dan spasi, tab project, panel properti (hanya Project dan Desain terbuka) |
| Digabung | Menu + tab; toolbar berkas + toolbar properti |
| Dipindahkan | Duplikat/Hapus/Tutup project ke menu Berkas dan menu tab; impor desain dari rel ke toolbar; header Beranda ke bar atas |
| Dihapus | `admin.rs.rej` (sisa patch yang ditolak, bukan modul yang dikompilasi) |

## Belum dibuat karena fiturnya belum ada

- Tampilkan/sembunyikan grid dan lantai 3D.
- Menu klik kanan per panel jersey di 3D (belum ada pemilihan panel di model).
- Kunci dan sembunyikan stiker, rata tengah terhadap panel.
- Duplikat template.
