# Winoxide — utilitas GUI Windows dengan Rust

Tujuan: aplikasi desktop (satu file `.exe`) untuk menyelesaikan masalah umum Windows:
1. Performa: pembersih penyimpanan/sampah, optimasi RAM, pengelola startup.
2. Bloatware: daftar dan penghapus aplikasi bawaan/OEM yang tidak diperlukan.

Bahasa UI: Indonesia. GUI: `eframe`/`egui` 0.31 (sudah ada di Cargo.toml).

## Status

| Bagian | Status |
|---|---|
| `src/sys.rs` (lapisan platform: admin, PowerShell, Recycle Bin, trim working set, `fmt_bytes`, `ps_quote`) | selesai, stub untuk non-Windows |
| `src/cleaner.rs` (kategori sampah, scan, clean, pengaman) | selesai + 4 tes |
| `src/memory.rs` (statistik RAM, grup proses, optimize, kill_by_name) | selesai + 3 tes |
| `src/startup.rs` | selesai + 2 tes |
| `src/bloat.rs` | selesai + 3 tes |
| `src/theme.rs` (tema macOS: terang/gelap mengikuti sistem, kartu, saklar, sidebar, tombol traffic-light; jendela tanpa dekorasi bawaan) | selesai |
| `src/main.rs` GUI egui | selesai (5 tab), belum diuji manual di semua alur |
| `src/mover.rs` (pindah folder program + junction, kembalikan, daftar dari registri Uninstall) | selesai + 4 tes (termasuk junction nyata di Windows) |
| README, ikon (`assets/`, `build.rs` + winres), CI (`.github/workflows/ci.yml`) | selesai; manifest tidak dipakai |

`cargo test` lulus di Linux (9 tes). Kode `cfg(windows)` di `sys.rs` BELUM pernah dikompilasi,
karena sandbox pembuat tidak bisa memasang target Windows. **Langkah pertama di Windows:
jalankan `cargo build` dan perbaiki error kompilasi di `sys.rs` bila ada.**
Tanda tangan API windows-sys 0.59 sudah dicek manual terhadap sumbernya
(`SHEmptyRecycleBinW`, `SHQueryRecycleBinW`, `K32EmptyWorkingSet` ada di `ProcessStatus`, `OpenProcess`, `IsUserAnAdmin`).

## Prinsip keamanan (jangan dilanggar)

- Tidak pernah menghapus cookie, riwayat, kata sandi, atau dokumen pengguna.
- Semua aksi destruktif lewat dialog konfirmasi yang menyebut apa yang akan dihapus.
- Setiap aksi dicatat ke panel Log dan file `%LOCALAPPDATA%\Winoxide\winoxide.log`.
- Pembersih: file lebih baru dari N jam dilewati (default 1 jam, bisa diatur); symlink/junction tidak diikuti;
  root dangkal (mis. `C:\`) ditolak oleh `safe_root`.
- Startup: hanya menonaktifkan/mengaktifkan (reversibel), tidak pernah menghapus entri.
- Bloatware: paket sistem dan framework tidak pernah ditawarkan. Opsional buat restore point.
- Proses sistem tidak bisa diakhiri (`memory::PROTECTED`).
- Pindah program (`mover.rs`): hanya folder tepat di bawah Program Files / Program Files (x86) / AppData\Local\Programs; komponen Windows/Microsoft ditolak; folder berisi junction/symlink ditolak; program yang sedang berjalan ditolak; salinan diverifikasi (jumlah file + byte) sebelum folder asli diganti junction; semua kegagalan memulihkan folder asli.
- Jalankan sebagai user biasa secara default; tombol "Jalankan ulang sebagai Administrator"
  memakai `sys::relaunch_as_admin()` (tanpa manifest `requireAdministrator`).

## Yang perlu dibuat

### 1. `src/startup.rs` (hanya `cfg(windows)`; non-Windows: stub kosong)

Sumber entri:

| Label | Hive | Key Run | Key StartupApproved (`...\Explorer\StartupApproved\`) |
|---|---|---|---|
| Registri pengguna | HKCU | `Software\Microsoft\Windows\CurrentVersion\Run` | `Run` |
| Registri mesin | HKLM | `SOFTWARE\Microsoft\Windows\CurrentVersion\Run` | `Run` |
| Registri mesin 32-bit | HKLM | `SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run` | `Run32` |
| Folder Startup pengguna | HKCU | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` | `StartupFolder` |
| Folder Startup semua pengguna | HKLM | `%ProgramData%\Microsoft\Windows\Start Menu\Programs\StartUp` | `StartupFolder` |

(Key StartupApproved ada di bawah `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\` pada hive yang sama.)

- Status aktif: baca nilai biner `StartupApproved\<jenis>` bernama sama dengan nama entri
  (untuk folder: nama file). Byte pertama genap (0x02/0x06) = aktif; ganjil (0x03) = nonaktif;
  nilai tidak ada = aktif.
- Nonaktifkan: tulis `REG_BINARY` 12 byte `[0x03, 0, ... 0]`. Aktifkan: `[0x02, 0, ... 0]`.
  Ini cara yang dipakai Task Manager. Tulis ke HKLM butuh Administrator, tampilkan pesan jelas bila gagal.
- API winreg 0.55 (sudah dicek): `RegKey::predef(HKEY_CURRENT_USER)`, `open_subkey_with_flags(path, KEY_READ)`,
  `create_subkey_with_flags(path, KEY_WRITE)` → `(RegKey, RegDisposition)`, `enum_values()` →
  `io::Result<(String, RegValue)>`, `get_value::<String,_>(name)`, `get_raw_value(name)`,
  `set_raw_value(name, &RegValue { bytes: Vec<u8>, vtype: RegType::REG_BINARY })`.
  Konstanta di `winreg::enums`. Crate ini `compile_error!` di non-Windows, jadi hanya dipakai di `cfg(windows)`.
- Struct yang disarankan: `Entry { name, command, source_label, enabled, needs_admin, ... }`
  dengan `list() -> Vec<Entry>` dan `set_enabled(&Entry, bool) -> Result<(), String>`.
- Di luar cakupan awal: Scheduled Tasks dan Services (sebutkan sebagai pengembangan lanjutan).

### 2. `src/bloat.rs`

- Daftar paket: `sys::powershell("Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable } | Select-Object Name,PackageFullName,Publisher,SignatureKind | ConvertTo-Json -Compress")`.
  Output bisa kosong, satu objek (bukan array), atau array; tangani ketiganya dengan `serde_json::Value`.
- Klasifikasi (`Tier`): 
  - `Recommended` (aman dihapus): BingNews/Weather/Finance/Sports, GetHelp, Getstarted, MicrosoftSolitaireCollection,
    MicrosoftOfficeHub, Microsoft3DViewer, MixedReality.Portal, People, SkypeApp, WindowsFeedbackHub,
    ZuneMusic/ZuneVideo, 549981C3F5F10 (Cortana), PowerAutomateDesktop, Clipchamp, MicrosoftTeams (consumer),
    BingSearch, serta pihak ketiga: `king.com.*`, SpotifyAB.*, Disney.*, `*.Netflix`, BytedancePte.*,
    AmazonVideo.*, Facebook.*, Twitter, ROBLOX, Duolingo*, Flipboard, iHeartRadio, Pandora, Adobe Photoshop Express.
  - `Optional` (hati-hati, user memutuskan): YourPhone, WindowsMaps, MicrosoftStickyNotes, XboxGamingOverlay,
    XboxApp, WindowsCamera, WindowsAlarms, Photos, Paint, SoundRecorder, ScreenSketch, OneNote, OutlookForWindows,
    Todos, serta paket OEM (`DellInc.*`, `AD2F1837.HP*`, `E0469640.Lenovo*`, `AcerIncorporated.*`, `B9ECED6F.ASUS*`).
  - `Protected` (disembunyikan, tidak pernah bisa dihapus): WindowsStore, StorePurchaseApp, DesktopAppInstaller,
    VCLibs*, NET*, UI.Xaml*, WindowsAppRuntime*, ShellExperienceHost, StartMenuExperienceHost, LockApp,
    Windows.Search, SecHealthUI, CloudExperienceHost, AAD.BrokerPlugin, AccountsControl, CredDialogHost,
    `MicrosoftWindows.Client.*`, `Windows.*`, WebpImageExtension dan ekstensi codec, MicrosoftEdge*, WindowsNotepad,
    WindowsTerminal; juga SEMUA paket Microsoft lain yang tidak ada di daftar di atas.
  - `Other`: pihak ketiga yang tidak dikenal; hanya tampil bila "Tampilkan semua (lanjutan)" dicentang.
- Pencocokan: nama sama persis, atau awalan bila pola berakhiran `*`. Protected dicek lebih dulu.
- Hapus: satu panggilan PowerShell per paket agar hasilnya per-item:
  `Remove-AppxPackage -Package '<PackageFullName>' -ErrorAction Stop`.
  VALIDASI `PackageFullName`/`Name` dengan regex `^[A-Za-z0-9._~-]+$` sebelum disisipkan ke skrip
  (pakai `sys::ps_quote` juga). Opsi (butuh Admin): hapus paket provisioned agar tidak kembali untuk akun baru:
  `Get-AppxProvisionedPackage -Online | Where-Object { $_.DisplayName -eq '<Name>' } | Remove-AppxProvisionedPackage -Online`.
- Opsi restore point sebelum menghapus: `Checkpoint-Computer -Description 'Winoxide' -RestorePointType MODIFY_SETTINGS`
  (butuh Admin dan System Protection aktif; kegagalan tidak menghentikan proses, cukup dicatat).
- Tes unit untuk klasifikasi dan parser JSON (satu objek, array, kosong) dengan data tiruan; tidak butuh Windows.

### 3. GUI di `src/main.rs`

- `eframe::run_native` (API 0.31: closure kreator mengembalikan `Ok(Box::new(App))`),
  jendela ±900×640, min 760×520. Tambahkan `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]`.
- Panel atas: tab `Pembersih | Memori | Startup | Bloatware | Log`, badge "Administrator"/"Pengguna biasa",
  tombol "Jalankan ulang sebagai Administrator" bila bukan admin.
- Semua kerja berat (scan, clean, optimize, daftar startup, PowerShell) di thread terpisah;
  hasil dikirim lewat `mpsc::channel<Msg>`, lalu `ctx.request_repaint()`. UI tidak boleh membeku.
- **Pembersih**: daftar `cleaner::categories()` dengan checkbox, ukuran hasil scan, tanda "butuh Admin";
  slider "lewati file lebih baru dari N jam"; tombol Pindai dan Bersihkan (dengan konfirmasi, total ukuran,
  laporan hasil: dibebaskan/dihapus/gagal; pindai ulang otomatis). Pindai otomatis saat aplikasi dibuka.
- **Memori**: bar penggunaan RAM dan swap (refresh ±1,5 dtk hanya saat tab aktif, `request_repaint_after`),
  tabel 15 grup proses teratas dengan tombol "Akhiri" (nonaktif bila `protected`, dengan konfirmasi),
  tombol "Optimalkan RAM" + teks penjelas jujur (efek sementara; lihat komentar di `memory.rs`).
- **Startup**: tabel entri dengan toggle aktif/nonaktif, kolom sumber dan perintah, pesan bila butuh Admin.
- **Bloatware**: muat daftar saat tab pertama dibuka (PowerShell butuh beberapa detik, tampilkan spinner),
  dikelompokkan per `Tier`, checkbox, opsi provisioned dan restore point, konfirmasi menyebut paket yang dipilih.
- **Log**: riwayat aksi; juga ditulis ke `%LOCALAPPDATA%\Winoxide\winoxide.log`.
- Hindari emoji/ikon Unicode eksotis (font bawaan egui tidak punya glifnya).

### 4. Penutup

- `README.md` (cara build: `cargo build --release` di Windows; hasil `target\release\winoxide.exe`).
- Opsional: ikon dan metadata versi lewat `winres`/`embed-resource` (di `[target.'cfg(windows)'.build-dependencies]`).
- Pertimbangkan CI GitHub Actions `windows-latest` untuk `cargo test` dan `cargo build --release`.
- Ide lanjutan: daftar program Win32 (kunci Uninstall) dengan tombol uninstaller, Scheduled Tasks/Services,
  mode dry-run global, ekspor laporan.

## Perintah

```
cargo test                 # semua tes (jalan di Linux/macOS/Windows)
cargo run                  # Windows: jalankan GUI
cargo build --release      # build rilis (LTO, strip, ukuran kecil)
```
