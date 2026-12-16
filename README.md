# Winoxide

Utilitas GUI Windows (satu file `.exe`) untuk membersihkan sampah, mengelola RAM dan startup,
serta menghapus bloatware. Bahasa UI: Indonesia.

## Build

Di Windows dengan Rust terpasang:

```
cargo build --release
```

Hasil: `target\release\winoxide.exe`. Tes: `cargo test`.

## Fitur

- **Pembersih**: temp (termasuk tombol "Bersihkan cepat"), cache, Prefetch, log lama, Recycle Bin, dll. File lebih baru dari N jam dilewati. Tidak menyentuh cookie, riwayat, kata sandi, atau dokumen.
- **Pindah**: pindahkan folder program ke drive lain (mis. D:) dengan junction, jadi shortcut dan uninstaller tetap jalan; bisa dikembalikan.
- **Memori**: pemakaian RAM/swap, program paling boros, "Optimalkan RAM" (efek sementara).
- **Startup**: aktif/nonaktifkan entri (reversibel, tidak pernah menghapus).
- **Bloatware**: hapus aplikasi AppX bawaan/OEM; paket sistem tidak pernah ditawarkan.
- **Log**: semua aksi dicatat di `%LOCALAPPDATA%\Winoxide\winoxide.log`.

Berjalan sebagai pengguna biasa; gunakan tombol "Jalankan ulang sebagai Administrator" untuk fitur yang butuh hak admin.
