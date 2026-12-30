# Audit lisensi dependency

Sumber: `cargo metadata --filter-platform x86_64-pc-windows-msvc` atas `Cargo.lock` proyek ini.
Cakupan: 240 crate runtime dan build (dev-only tidak dihitung). Yang diperiksa adalah deklarasi
lisensi SPDX tiap crate, **bukan** isi file lisensinya. Ini bukan nasihat hukum.

## Temuan
- Tidak ada GPL, LGPL, atau AGPL, dan tidak ada crate tanpa deklarasi lisensi.
- `option-ext` (MPL-2.0, lewat `directories`): copyleft tingkat file. Bila file crate itu diubah, perubahannya harus dibuka.
- `epaint_default_fonts`: font bawaan egui di bawah OFL-1.1 dan Ubuntu Font Licence; teks lisensinya perlu disertakan.
- SQLite (ikut dikompilasi oleh `libsqlite3-sys`) berstatus public domain.
- Lisensi MIT, Apache-2.0, BSD, ISC, dan lainnya mewajibkan atribusi.

- Ekspor video memakai `openh264` (kode BSD, dibangun dari sumber). Paten H.264 tidak tercakup lisensi kode; periksa sebelum distribusi komersial.
- Angka ringkasan di bawah belum menghitung crate yang ditambahkan untuk video (`mp4`, `openh264`, dan turunannya).

## Belum dilakukan
- `THIRD_PARTY_NOTICES` berisi teks lisensi lengkap belum dibuat. Wajib sebelum aplikasi didistribusikan.
- Lisensi Garment Studio sendiri belum ditentukan.

## Ringkasan
| Lisensi | Jumlah |
|---|---|
| MIT OR Apache-2.0 | 131 |
| MIT | 19 |
| Unicode-3.0 | 18 |
| Apache-2.0 OR MIT | 17 |
| Apache-2.0 | 12 |
| MIT/Apache-2.0 | 8 |
| Unlicense OR MIT | 7 |
| MIT OR Apache-2.0 OR Zlib | 5 |
| Zlib | 3 |
| Zlib OR Apache-2.0 OR MIT | 2 |
| BSL-1.0 | 2 |
| MIT OR Zlib OR Apache-2.0 | 2 |
| BSD-3-Clause OR Apache-2.0 | 2 |
| Apache-2.0/MIT | 2 |
| BSD-2-Clause OR Apache-2.0 OR MIT | 2 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 1 |
| Apache-2.0 AND MIT | 1 |
| (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | 1 |
| CC0-1.0 | 1 |
| ISC | 1 |
| MPL-2.0 | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |

## Seluruh crate
`*` = dependency langsung.

| Crate | Versi | Lisensi |
|---|---|---|
| ab_glyph | 0.2.33 | Apache-2.0 |
| ab_glyph_rasterizer | 0.1.10 | Apache-2.0 |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| ahash | 0.8.17 | MIT OR Apache-2.0 |
| aho-corasick | 1.1.5 | Unlicense OR MIT |
| anstream | 1.0.1 | MIT OR Apache-2.0 |
| anstyle | 1.0.15 | MIT OR Apache-2.0 |
| anstyle-parse | 1.0.1 | MIT OR Apache-2.0 |
| anstyle-query | 1.1.6 | MIT OR Apache-2.0 |
| anstyle-wincon | 3.0.12 | MIT OR Apache-2.0 |
| anyhow * | 1.0.105 | MIT OR Apache-2.0 |
| arboard | 3.7.0 | MIT OR Apache-2.0 |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 |
| ash | 0.38.0+1.3.281 | MIT OR Apache-2.0 |
| autocfg | 1.5.2 | Apache-2.0 OR MIT |
| bit-set | 0.8.0 | Apache-2.0 OR MIT |
| bit-vec | 0.8.0 | Apache-2.0 OR MIT |
| bitflags | 2.13.2 | MIT OR Apache-2.0 |
| block-buffer | 0.12.3 | MIT OR Apache-2.0 |
| bumpalo | 3.20.4 | MIT OR Apache-2.0 |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| bytemuck_derive | 1.12.1 | Zlib OR Apache-2.0 OR MIT |
| byteorder | 1.5.1 | Unlicense OR MIT |
| byteorder-lite | 0.1.0 | Unlicense OR MIT |
| bytes | 1.12.2 | MIT |
| cc | 1.15.0 | MIT OR Apache-2.0 |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| cfg_aliases | 0.2.2 | MIT |
| clipboard-win | 5.5.1 | BSL-1.0 |
| codespan-reporting | 0.11.1 | Apache-2.0 |
| colorchoice | 1.0.6 | MIT OR Apache-2.0 |
| const-oid | 0.10.3 | Apache-2.0 OR MIT |
| constant_time_eq | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| cpufeatures | 0.3.2 | MIT OR Apache-2.0 |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 |
| cursor-icon | 1.2.0 | MIT OR Apache-2.0 OR Zlib |
| digest | 0.11.3 | MIT OR Apache-2.0 |
| directories * | 6.0.0 | MIT OR Apache-2.0 |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 |
| displaydoc | 0.2.7 | MIT OR Apache-2.0 |
| document-features | 0.2.12 | MIT OR Apache-2.0 |
| dpi | 0.1.2 | Apache-2.0 AND MIT |
| ecolor | 0.31.1 | MIT OR Apache-2.0 |
| eframe * | 0.31.1 | MIT OR Apache-2.0 |
| egui | 0.31.1 | MIT OR Apache-2.0 |
| egui-wgpu | 0.31.1 | MIT OR Apache-2.0 |
| egui-winit | 0.31.1 | MIT OR Apache-2.0 |
| egui_glow | 0.31.1 | MIT OR Apache-2.0 |
| emath | 0.31.1 | MIT OR Apache-2.0 |
| env_filter | 2.1.0 | MIT OR Apache-2.0 |
| env_logger * | 0.11.13 | MIT OR Apache-2.0 |
| epaint | 0.31.1 | MIT OR Apache-2.0 |
| epaint_default_fonts | 0.31.1 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |
| error-code | 3.4.0 | BSL-1.0 |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 |
| fastrand | 2.5.0 | Apache-2.0 OR MIT |
| fax | 0.2.7 | MIT |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 |
| flate2 | 1.1.11 | MIT OR Apache-2.0 |
| foldhash | 0.1.5 | Zlib |
| foldhash | 0.2.0 | Zlib |
| form_urlencoded | 1.2.3 | MIT OR Apache-2.0 |
| getrandom | 0.4.4 | MIT OR Apache-2.0 |
| gl_generator | 0.14.0 | Apache-2.0 |
| glow | 0.16.0 | MIT OR Apache-2.0 OR Zlib |
| glutin | 0.32.3 | Apache-2.0 |
| glutin-winit | 0.5.0 | MIT |
| glutin_egl_sys | 0.7.1 | Apache-2.0 |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 |
| gpu-alloc | 0.6.2 | MIT OR Apache-2.0 |
| gpu-alloc-types | 0.3.1 | MIT OR Apache-2.0 |
| gpu-descriptor | 0.3.2 | MIT OR Apache-2.0 |
| gpu-descriptor-types | 0.2.0 | MIT OR Apache-2.0 |
| half | 2.7.1 | MIT OR Apache-2.0 |
| hashbrown | 0.15.5 | MIT OR Apache-2.0 |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 |
| hashlink | 0.12.3 | MIT OR Apache-2.0 |
| heck | 0.5.0 | MIT OR Apache-2.0 |
| hexf-parse | 0.2.1 | CC0-1.0 |
| hybrid-array | 0.4.16 | MIT OR Apache-2.0 |
| icu_collections | 2.4.0 | Unicode-3.0 |
| icu_locale_core | 2.4.0 | Unicode-3.0 |
| icu_normalizer | 2.4.0 | Unicode-3.0 |
| icu_normalizer_data | 2.4.0 | Unicode-3.0 |
| icu_properties | 2.4.0 | Unicode-3.0 |
| icu_properties_data | 2.4.0 | Unicode-3.0 |
| icu_provider | 2.4.0 | Unicode-3.0 |
| idna | 1.1.0 | MIT OR Apache-2.0 |
| idna_adapter | 1.2.2 | Apache-2.0 OR MIT |
| image | 0.25.10 | MIT OR Apache-2.0 |
| indexmap | 2.15.0 | Apache-2.0 OR MIT |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| jiff | 1.1.1 | Unlicense OR MIT |
| jiff-core | 1.1.1 | Unlicense OR MIT |
| jobserver | 0.1.36 | MIT OR Apache-2.0 |
| khronos-egl | 6.0.0 | MIT/Apache-2.0 |
| khronos_api | 3.1.0 | Apache-2.0 |
| libc | 0.2.192 | MIT OR Apache-2.0 |
| libloading | 0.8.9 | ISC |
| libsqlite3-sys | 0.41.0 | MIT |
| litemap | 0.8.3 | Unicode-3.0 |
| litrs | 1.1.0 | MIT OR Apache-2.0 |
| lock_api | 0.4.14 | MIT OR Apache-2.0 |
| log * | 0.4.35 | MIT OR Apache-2.0 |
| memchr | 2.8.4 | Unlicense OR MIT |
| memoffset | 0.9.1 | MIT |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| moxcms | 0.8.2 | BSD-3-Clause OR Apache-2.0 |
| mp4 | 0.14.0 | MIT |
| naga | 24.0.0 | MIT OR Apache-2.0 |
| nasm-rs | 0.3.2 | MIT OR Apache-2.0 |
| nohash-hasher | 0.2.0 | Apache-2.0 OR MIT |
| num-bigint | 0.4.8 | MIT OR Apache-2.0 |
| num-integer | 0.1.47 | MIT OR Apache-2.0 |
| num-rational | 0.4.2 | MIT OR Apache-2.0 |
| num-traits | 0.2.19 | MIT OR Apache-2.0 |
| once_cell | 1.21.4 | MIT OR Apache-2.0 |
| once_cell_polyfill | 1.70.2 | MIT OR Apache-2.0 |
| openh264 | 0.9.10 | BSD-2-Clause |
| openh264-sys2 | 0.9.10 | BSD-2-Clause |
| option-ext | 0.2.0 | MPL-2.0 |
| ordered-float | 4.6.0 | MIT |
| owned_ttf_parser | 0.25.3 | Apache-2.0 |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 |
| png | 0.18.1 | MIT OR Apache-2.0 |
| pollster | 0.4.0 | Apache-2.0/MIT |
| potential_utf | 0.1.6 | Unicode-3.0 |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| profiling | 1.0.18 | MIT OR Apache-2.0 |
| pxfm | 0.2.3 | BSD-3-Clause OR Apache-2.0 |
| quick-error | 2.0.1 | MIT/Apache-2.0 |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| regex | 1.13.2 | MIT OR Apache-2.0 |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 |
| renderdoc-sys | 1.1.0 | MIT OR Apache-2.0 |
| rfd * | 0.18.0 | MIT |
| rusqlite * | 0.44.0 | MIT |
| rustc-hash | 1.1.0 | Apache-2.0/MIT |
| rustc-hash | 2.1.5 | Apache-2.0 OR MIT |
| rustversion | 1.0.23 | MIT OR Apache-2.0 |
| same-file | 1.0.6 | Unlicense/MIT |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 |
| serde * | 1.0.230 | MIT OR Apache-2.0 |
| serde_core | 1.0.230 | MIT OR Apache-2.0 |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 |
| serde_json * | 1.0.157 | MIT OR Apache-2.0 |
| sha2 * | 0.11.3 | MIT OR Apache-2.0 |
| shlex | 2.0.1 | MIT OR Apache-2.0 |
| simd-adler32 | 0.3.10 | MIT |
| smallvec | 1.16.7 | MIT OR Apache-2.0 |
| smol_str | 0.2.2 | MIT OR Apache-2.0 |
| spirv | 0.3.0+sdk-1.3.268.0 | Apache-2.0 |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 |
| strum | 0.26.3 | MIT |
| strum_macros | 0.26.4 | MIT |
| syn | 2.0.119 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| synstructure | 0.14.0 | MIT |
| tempfile * | 3.27.0 | MIT OR Apache-2.0 |
| termcolor | 1.4.1 | Unlicense OR MIT |
| thiserror | 1.0.69 | MIT OR Apache-2.0 |
| thiserror | 2.0.24 | MIT OR Apache-2.0 |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 |
| thiserror-impl | 2.0.24 | MIT OR Apache-2.0 |
| tiff | 0.11.3 | MIT |
| tinystr | 0.8.5 | Unicode-3.0 |
| tracing | 0.1.45 | MIT |
| tracing-core | 0.1.37 | MIT |
| trash * | 5.4.2 | MIT |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 |
| type-map | 0.5.1 | MIT/Apache-2.0 |
| typed-path | 0.13.0 | MIT OR Apache-2.0 |
| typenum | 1.20.1 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |
| unicode-width | 0.1.14 | MIT OR Apache-2.0 |
| unicode-xid | 0.2.6 | MIT OR Apache-2.0 |
| url | 2.5.9 | MIT OR Apache-2.0 |
| utf8_iter | 1.1.0 | Apache-2.0 OR MIT |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT |
| utf_types | 1.0.0 | Apache-2.0 OR MIT |
| uuid * | 1.30.0 | Apache-2.0 OR MIT |
| vcpkg | 0.2.15 | MIT/Apache-2.0 |
| version_check | 0.9.5 | MIT/Apache-2.0 |
| walkdir | 2.5.1 | Unlicense/MIT |
| web-time | 1.1.0 | MIT OR Apache-2.0 |
| webbrowser | 1.2.8 | MIT OR Apache-2.0 |
| weezl | 0.1.12 | MIT OR Apache-2.0 |
| wgpu | 24.0.5 | MIT OR Apache-2.0 |
| wgpu-core | 24.0.5 | MIT OR Apache-2.0 |
| wgpu-hal | 24.0.4 | MIT OR Apache-2.0 |
| wgpu-types | 24.0.0 | MIT OR Apache-2.0 |
| wide | 1.8.0 | Zlib OR Apache-2.0 OR MIT |
| winapi | 0.3.9 | MIT/Apache-2.0 |
| winapi-util | 0.1.11 | Unlicense OR MIT |
| windows | 0.58.0 | MIT OR Apache-2.0 |
| windows | 0.62.2 | MIT OR Apache-2.0 |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 |
| windows-core | 0.58.0 | MIT OR Apache-2.0 |
| windows-core | 0.62.2 | MIT OR Apache-2.0 |
| windows-future | 0.3.2 | MIT OR Apache-2.0 |
| windows-implement | 0.58.0 | MIT OR Apache-2.0 |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 |
| windows-interface | 0.58.0 | MIT OR Apache-2.0 |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 |
| windows-link | 0.2.1 | MIT OR Apache-2.0 |
| windows-link | 0.101.0 | MIT OR Apache-2.0 |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 |
| windows-result | 0.2.0 | MIT OR Apache-2.0 |
| windows-result | 0.4.1 | MIT OR Apache-2.0 |
| windows-strings | 0.1.0 | MIT OR Apache-2.0 |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 |
| windows-sys | 0.52.0 | MIT OR Apache-2.0 |
| windows-sys | 0.59.0 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 |
| winit | 0.30.13 | Apache-2.0 |
| writeable | 0.6.4 | Unicode-3.0 |
| xml-rs | 0.8.29 | MIT |
| yoke | 0.8.4 | Unicode-3.0 |
| yoke-derive | 0.8.4 | Unicode-3.0 |
| zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| zerocopy-derive | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| zerofrom | 0.1.8 | Unicode-3.0 |
| zerofrom-derive | 0.1.8 | Unicode-3.0 |
| zeroize | 1.9.2 | Apache-2.0 OR MIT |
| zeroize_derive | 1.5.0 | Apache-2.0 OR MIT |
| zerotrie | 0.2.5 | Unicode-3.0 |
| zerovec | 0.11.9 | Unicode-3.0 |
| zerovec-derive | 0.11.7 | Unicode-3.0 |
| zip * | 9.10.1 | MIT |
| zlib-rs | 0.6.10 | Zlib |
| zmij | 1.0.23 | MIT |
| zopfli | 0.8.4 | Apache-2.0 |
| zune-core | 0.5.6 | MIT OR Apache-2.0 OR Zlib |
| zune-jpeg | 0.5.19 | MIT OR Apache-2.0 OR Zlib |

## Aset font bawaan (`crates/garment-app/assets`)

- Inter 4.1 (SIL OFL 1.1), lihat `Inter-LICENSE.txt`. Glyph area privat (U+E000–F8FF) dibuang agar tidak bentrok dengan ikon.
- Ikon antarmuka: gambar asli Garment Studio di `src/icons.rs`; tidak ada pustaka ikon pihak ketiga.
