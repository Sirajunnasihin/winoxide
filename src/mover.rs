//! Memindahkan folder instalasi program ke lokasi lain (mis. drive D:).
//!
//! Cara kerja: folder disalin ke tujuan, hasil salinan diverifikasi (jumlah file dan
//! total byte), folder asli diganti nama, lalu junction dibuat di lokasi lama yang
//! menunjuk ke lokasi baru. Shortcut, registri, dan uninstaller tetap berfungsi.
//! Folder asli baru dihapus setelah junction terbukti bisa dibaca. Bila ada langkah
//! yang gagal, semua perubahan dibatalkan dan folder asli tetap utuh.

use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub dir: PathBuf,
    pub bytes: u64,
    pub needs_admin: bool,
    /// Bila sudah dipindah: lokasi sebenarnya (target junction).
    pub moved_to: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeStats {
    pub files: u64,
    pub bytes: u64,
    /// Jumlah tautan (junction/symlink) di dalam pohon; program seperti ini tidak dipindah.
    pub reparse: u64,
}

const OLD_SUFFIX: &str = ".winoxide-old";

/// Nama folder yang tidak pernah boleh dipindah.
const PROTECTED_NAMES: &[&str] = &[
    "common files", "windowsapps", "modifiablewindowsapps", "internet explorer",
    "reference assemblies", "msbuild", "windowspowershell", "dotnet", "winoxide",
];

pub(crate) fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn inside(child: &Path, parent: &Path) -> bool {
    let (c, p) = (norm(child), norm(parent));
    c == p || c.starts_with(&format!("{p}/"))
}

pub(crate) fn is_reparse(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

/// Hitung file dan byte tanpa mengikuti tautan; tautan hanya dihitung.
pub fn tree_stats(root: &Path) -> TreeStats {
    let mut st = TreeStats::default();
    let mut it = WalkDir::new(root).follow_links(false).into_iter();
    while let Some(next) = it.next() {
        let Ok(e) = next else { continue };
        let Ok(m) = e.metadata() else { continue };
        if e.depth() > 0 && is_reparse(&m) {
            st.reparse += 1;
            if e.file_type().is_dir() {
                it.skip_current_dir();
            }
        } else if m.is_file() {
            st.files += 1;
            st.bytes += m.len();
        }
    }
    st
}

/// Akar yang boleh menjadi induk langsung folder program yang dipindah.
pub fn allowed_roots() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    let mut v: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|k| env(k)).collect();
    if let Some(l) = env("LOCALAPPDATA") {
        v.push(l.join("Programs"));
    }
    v
}

/// Aturan pengaman: hanya folder tepat di bawah akar yang diizinkan, bukan komponen Windows.
pub fn allowed_source(roots: &[PathBuf], src: &Path) -> Result<(), String> {
    let parent = src.parent().ok_or("Lokasi tidak valid")?;
    if !roots.iter().any(|r| norm(r) == norm(parent)) {
        return Err("Hanya folder langsung di Program Files, Program Files (x86), atau AppData\\Local\\Programs yang boleh dipindah".into());
    }
    let name = src.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.starts_with("windows") || name.starts_with("microsoft") || PROTECTED_NAMES.contains(&name.as_str()) {
        return Err(format!("'{name}' adalah komponen sistem dan tidak boleh dipindah"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if inside(&exe, src) {
            return Err("Ini folder aplikasi Winoxide sendiri".into());
        }
    }
    Ok(())
}

/// Validasi umum dan hitung folder tujuan (`dest_base\<nama folder>`).
pub fn plan(src: &Path, dest_base: &Path) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(src).map_err(|e| format!("Folder sumber tidak terbaca: {e}"))?;
    if !meta.is_dir() || is_reparse(&meta) {
        return Err("Sumber bukan folder biasa (mungkin sudah berupa junction)".into());
    }
    let name = src.file_name().ok_or("Nama folder tidak valid")?;
    let base = dest_base.to_string_lossy();
    if !dest_base.is_absolute() || base.starts_with("\\\\") || base.starts_with("//") {
        return Err("Tujuan harus path lokal absolut (mis. D:\\Programs), bukan jaringan".into());
    }
    let dest = dest_base.join(name);
    if inside(&dest, src) || inside(src, dest_base) {
        return Err("Tujuan tidak boleh berada di dalam sumber (atau sebaliknya)".into());
    }
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(format!("Tujuan sudah ada: {}", dest.display()));
    }
    let old = old_path(src);
    if fs::symlink_metadata(&old).is_ok() {
        return Err(format!("Sisa pemindahan sebelumnya ditemukan: {}", old.display()));
    }
    Ok(dest)
}

fn old_path(src: &Path) -> PathBuf {
    let mut s = src.as_os_str().to_os_string();
    s.push(OLD_SUFFIX);
    PathBuf::from(s)
}

/// Nama program yang sedang berjalan dari dalam `dir`, bila ada.
fn running_in(dir: &Path) -> Option<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new();
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    s.processes()
        .values()
        .find(|p| p.exe().is_some_and(|e| inside(e, dir)))
        .map(|p| p.name().to_string_lossy().to_string())
}

#[cfg(windows)]
fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let st = std::process::Command::new("robocopy")
        .arg(src)
        .arg(dst)
        .args(["/E", "/COPY:DATS", "/DCOPY:DAT", "/R:1", "/W:1", "/NFL", "/NDL", "/NJH", "/NJS", "/NP"])
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| format!("Gagal menjalankan robocopy: {e}"))?;
    // Kode keluar robocopy < 8 berarti sukses (bit rendah = info).
    match st.code() {
        Some(c) if c < 8 => Ok(()),
        c => Err(format!("robocopy gagal (kode {c:?})")),
    }
}

#[cfg(not(windows))]
fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    for e in WalkDir::new(src).follow_links(false) {
        let e = e.map_err(|e| e.to_string())?;
        let rel = e.path().strip_prefix(src).map_err(|e| e.to_string())?;
        let target = dst.join(rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if e.file_type().is_file() {
            fs::copy(e.path(), &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Lepas tautan tanpa menyentuh isi targetnya.
fn remove_link(p: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        fs::remove_dir(p) // RemoveDirectory pada junction hanya menghapus tautannya
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(p)
    }
}

#[cfg(windows)]
fn make_junction(link: &Path, target: &Path) -> Result<(), String> {
    crate::sys::powershell(&format!(
        "New-Item -ItemType Junction -Path {} -Target {} -ErrorAction Stop | Out-Null",
        crate::sys::ps_quote(&link.to_string_lossy()),
        crate::sys::ps_quote(&target.to_string_lossy())
    ))
    .map(|_| ())
}

#[cfg(not(windows))]
fn make_junction(link: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link).map_err(|e| e.to_string())
}

/// Salin `from` ke `to` (yang belum ada), verifikasi, lalu kembalikan statistik sumber.
fn copy_verified(from: &Path, to: &Path) -> Result<TreeStats, String> {
    let want = tree_stats(from);
    if want.reparse > 0 {
        return Err(format!(
            "Folder berisi {} tautan (junction/symlink); tidak dipindahkan demi keamanan",
            want.reparse
        ));
    }
    if let Some(free) = crate::sys::free_space(to) {
        if free < want.bytes + want.bytes / 20 {
            return Err(format!(
                "Ruang kosong tidak cukup di tujuan ({} tersedia, butuh {})",
                crate::sys::fmt_bytes(free),
                crate::sys::fmt_bytes(want.bytes + want.bytes / 20)
            ));
        }
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder tujuan: {e}"))?;
    }
    let result = copy_tree(from, to).and_then(|_| {
        let got = tree_stats(to);
        if got.files == want.files && got.bytes == want.bytes {
            Ok(())
        } else {
            Err(format!(
                "Verifikasi salinan gagal (asal {} file/{} B, salinan {} file/{} B)",
                want.files, want.bytes, got.files, got.bytes
            ))
        }
    });
    if let Err(e) = result {
        let _ = fs::remove_dir_all(to); // hanya salinan yang baru kita buat
        return Err(e);
    }
    Ok(want)
}

/// Pindahkan `src` ke `dest_base\<nama>` dan tinggalkan junction di `src`.
/// Mengembalikan pesan ringkas untuk log.
pub fn do_move(src: &Path, dest_base: &Path) -> Result<String, String> {
    let dest = plan(src, dest_base)?;
    if let Some(p) = running_in(src) {
        return Err(format!("Program masih berjalan ({p}). Tutup dulu lalu coba lagi."));
    }
    let stats = copy_verified(src, &dest)?;

    let old = old_path(src);
    if let Err(e) = fs::rename(src, &old) {
        let _ = fs::remove_dir_all(&dest);
        return Err(format!("Folder asli sedang dipakai atau terkunci ({e}). Tidak ada yang diubah."));
    }
    if let Err(e) = make_junction(src, &dest) {
        let _ = fs::rename(&old, src);
        let _ = fs::remove_dir_all(&dest);
        return Err(format!("Gagal membuat junction ({e}). Folder asli dipulihkan."));
    }
    if fs::read_dir(src).is_err() {
        let _ = remove_link(src);
        let _ = fs::rename(&old, src);
        let _ = fs::remove_dir_all(&dest);
        return Err("Junction tidak bisa dibaca. Folder asli dipulihkan.".into());
    }
    let tail = match fs::remove_dir_all(&old) {
        Ok(()) => String::new(),
        Err(e) => format!(" Catatan: folder lama belum terhapus sepenuhnya ({e}): {}", old.display()),
    };
    Ok(format!(
        "{} dipindah ke {} ({} file, {}).{tail}",
        src.display(),
        dest.display(),
        stats.files,
        crate::sys::fmt_bytes(stats.bytes)
    ))
}

/// Kembalikan program yang sudah dipindah: hapus junction lalu salin balik ke lokasi asal.
pub fn revert(src: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(src).map_err(|e| format!("Tidak terbaca: {e}"))?;
    if !is_reparse(&meta) {
        return Err("Lokasi ini bukan junction hasil pemindahan".into());
    }
    let target = fs::read_link(src).map_err(|e| format!("Target junction tidak terbaca: {e}"))?;
    if !target.is_dir() {
        return Err(format!("Target junction tidak ada: {}", target.display()));
    }
    if let Some(p) = running_in(&target) {
        return Err(format!("Program masih berjalan ({p}). Tutup dulu lalu coba lagi."));
    }
    remove_link(src).map_err(|e| format!("Gagal melepas junction: {e}"))?;
    match copy_verified(&target, src) {
        Ok(stats) => {
            let tail = match fs::remove_dir_all(&target) {
                Ok(()) => String::new(),
                Err(e) => format!(" Catatan: folder di {} belum terhapus sepenuhnya ({e})", target.display()),
            };
            Ok(format!("{} dikembalikan ({} file).{tail}", src.display(), stats.files))
        }
        Err(e) => {
            let _ = make_junction(src, &target); // pulihkan keadaan semula
            Err(format!("{e}. Junction dipulihkan, program tetap di {}.", target.display()))
        }
    }
}

// ---------- daftar program (registri Uninstall) ----------

fn clean_path(s: &str) -> Option<PathBuf> {
    let t = s.trim().trim_matches('"').trim_end_matches(['\\', '/']);
    (!t.is_empty()).then(|| PathBuf::from(t))
}

/// "C:\App\a.exe",0 -> C:\App\a.exe
pub(crate) fn icon_path(s: &str) -> Option<PathBuf> {
    let mut t = s.trim();
    if let Some((head, tail)) = t.rsplit_once(',') {
        if tail.trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) {
            t = head;
        }
    }
    clean_path(t)
}

/// Ancestor terdekat dengan root yang diizinkan sebagai induk langsungnya.
pub(crate) fn top_under_roots(roots: &[PathBuf], p: &Path) -> Option<PathBuf> {
    p.ancestors()
        .find(|a| a.parent().is_some_and(|par| roots.iter().any(|r| norm(r) == norm(par))))
        .map(Path::to_path_buf)
}

#[cfg(windows)]
pub fn list() -> Vec<Program> {
    use winreg::enums::*;
    use winreg::RegKey;
    let roots = allowed_roots();
    let mut out: Vec<Program> = Vec::new();
    let sources = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, path) in sources {
        let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ) else { continue };
        for sub in key.enum_keys().flatten() {
            let Ok(k) = key.open_subkey_with_flags(&sub, KEY_READ) else { continue };
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            if name.trim().is_empty()
                || k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
                || k.get_value::<String, _>("ParentKeyName").is_ok()
            {
                continue;
            }
            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
            let dir = clean_path(&loc).filter(|d| allowed_source(&roots, d).is_ok()).or_else(|| {
                let icon: String = k.get_value("DisplayIcon").unwrap_or_default();
                let top = top_under_roots(&roots, &icon_path(&icon)?)?;
                allowed_source(&roots, &top).ok().map(|_| top)
            });
            let Some(dir) = dir else { continue };
            if out.iter().any(|p| norm(&p.dir) == norm(&dir)) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&dir) else { continue };
            let moved_to = if is_reparse(&meta) { fs::read_link(&dir).ok() } else { None };
            if !meta.is_dir() && moved_to.is_none() {
                continue;
            }
            let measure = moved_to.as_deref().unwrap_or(&dir);
            let bytes = tree_stats(measure).bytes;
            let pf = roots.iter().take(2).any(|r| inside(&dir, r));
            out.push(Program { name, dir, bytes, needs_admin: pf, moved_to });
        }
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out
}

#[cfg(not(windows))]
pub fn list() -> Vec<Program> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("winoxide_mv_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[cfg(windows)]
    #[test]
    fn allowed_rules() {
        let roots = vec![PathBuf::from(r"C:\Program Files"), PathBuf::from(r"C:\Program Files (x86)")];
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\Foo")).is_ok());
        assert!(allowed_source(&roots, Path::new(r"c:\program files (x86)\Bar")).is_ok());
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\Foo\bin")).is_err());
        assert!(allowed_source(&roots, Path::new(r"C:\Windows")).is_err());
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\WindowsApps")).is_err());
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\Common Files")).is_err());
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\Microsoft Office")).is_err());
        assert!(allowed_source(&roots, Path::new(r"C:\Program Files\Windows Defender")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn icon_and_toplevel() {
        assert_eq!(icon_path(r#""C:\App\a.exe",0"#), Some(PathBuf::from(r"C:\App\a.exe")));
        assert_eq!(icon_path(r"C:\App\a.exe,-12"), Some(PathBuf::from(r"C:\App\a.exe")));
        assert_eq!(icon_path(r"C:\App\a.exe"), Some(PathBuf::from(r"C:\App\a.exe")));
        let roots = vec![PathBuf::from(r"C:\Program Files")];
        assert_eq!(
            top_under_roots(&roots, Path::new(r"C:\Program Files\Foo\bin\x.exe")),
            Some(PathBuf::from(r"C:\Program Files\Foo"))
        );
        assert_eq!(top_under_roots(&roots, Path::new(r"D:\Other\x.exe")), None);
    }

    #[test]
    fn plan_rejects_bad_targets() {
        let t = tmp("plan");
        let src = t.join("App");
        fs::create_dir_all(&src).unwrap();
        assert!(plan(&src, &src.join("inner")).is_err()); // di dalam sumber
        assert!(plan(&src, Path::new("relatif")).is_err()); // bukan absolut
        assert!(plan(&src, Path::new(r"\\server\share")).is_err()); // jaringan
        let base = t.join("Moved");
        assert_eq!(plan(&src, &base).unwrap(), base.join("App"));
        fs::create_dir_all(base.join("App")).unwrap();
        assert!(plan(&src, &base).is_err()); // tujuan sudah ada
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn move_and_revert_roundtrip() {
        let t = tmp("roundtrip");
        let src = t.join("App");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"halo").unwrap();
        fs::write(src.join("sub").join("b.bin"), vec![7u8; 5000]).unwrap();
        let base = t.join("Moved");

        let msg = do_move(&src, &base).unwrap();
        assert!(msg.contains("2 file"), "{msg}");
        // lokasi lama kini tautan yang tetap bisa dibaca
        assert!(is_reparse(&fs::symlink_metadata(&src).unwrap()));
        assert_eq!(fs::read(src.join("a.txt")).unwrap(), b"halo");
        assert_eq!(fs::read(base.join("App").join("sub").join("b.bin")).unwrap().len(), 5000);
        assert!(!old_path(&src).exists());

        // tidak bisa dipindah dua kali
        assert!(do_move(&src, &t.join("Lagi")).is_err());

        revert(&src).unwrap();
        let m = fs::symlink_metadata(&src).unwrap();
        assert!(m.is_dir() && !is_reparse(&m));
        assert_eq!(fs::read(src.join("a.txt")).unwrap(), b"halo");
        assert!(!base.join("App").exists());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn refuses_tree_with_links() {
        let t = tmp("links");
        let src = t.join("App");
        let other = t.join("Other");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&other).unwrap();
        make_junction(&src.join("link"), &other).unwrap();
        let err = do_move(&src, &t.join("Moved")).unwrap_err();
        assert!(err.contains("tautan"), "{err}");
        assert!(src.join("link").exists()); // tidak ada yang diubah
        assert!(!t.join("Moved").join("App").exists());
        let _ = fs::remove_dir_all(&t);
    }
}
