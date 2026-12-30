# Mode admin

Satu `garment-app.exe` untuk semua. Aplikasi selalu mulai sebagai pengguna.

| Pengguna | Admin (tambahan) |
|---|---|
| Buat dan simpan project dari template terbit | Impor FBX, versi baru, kelola pose |
| Impor desain, warna, stiker, pilih dan atur kain | Impor dan arsipkan kain (Library Kain) |
| Ekspor gambar, video, panduan UV | Pattern Designer (lama) dan impor PDF pola |

- Masuk: **Bantuan → Masuk mode admin…**. Kata sandi (minimal 6 karakter) dibuat saat pertama kali.
- Keluar atau ganti kata sandi: menu **Bantuan**. Menutup aplikasi juga keluar dari mode admin.
- Menjalankan dengan `--admin` hanya langsung memunculkan dialog kata sandi.
- Lupa kata sandi: hapus `admin.key` di folder data aplikasi, lalu buat lagi.

**Batasannya:** ini mencegah menu admin terbuka tak sengaja, bukan pengamanan. Di komputer yang
belum punya `admin.key`, siapa pun bisa membuat kata sandi, tetapi yang berubah hanya library di
komputer itu sendiri. Hak menerbitkan ke library online (bila nanti dibuat) harus diperiksa di
sisi server, tidak di aplikasi.
