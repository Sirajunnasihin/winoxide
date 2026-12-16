//! Pembersih file sampah. Hanya menyentuh lokasi cache/temp yang aman;
//! tidak pernah menghapus cookie, riwayat, kata sandi, atau dokumen pengguna.

use crate::sys;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub enum Source {
    /// Isi folder dihapus (foldernya sendiri dipertahankan).
    Dirs(Vec<PathBuf>),
    /// File tertentu saja.
    Files(Vec<PathBuf>),
    /// File di satu folder yang namanya diawali salah satu prefix dan berakhiran ekstensi.
    Pattern {
        dir: PathBuf,
        prefixes: Vec<&'static str>,
        ext: &'static str,
    },
    RecycleBin,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Butuh hak Administrator untuk hasil penuh.
    pub admin: bool,
    pub default_on: bool,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Scanned {
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CleanReport {
    pub freed: u64,
    pub removed: u64,
    pub failed: u64,
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

/// Folder profil browser: "Default" dan "Profile N".
fn chromium_dirs(user_data: &Path, subs: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(user_data) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name == "Default" || name.starts_with("Profile ") {
                for s in subs {
                    out.push(e.path().join(s));
                }
            }
        }
    }
    out
}

fn firefox_dirs(profiles: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(profiles) {
        for e in rd.flatten() {
            out.push(e.path().join("cache2"));
        }
    }
    out
}

/// Kategori yang dipilih oleh tombol "Bersihkan cepat" (hanya file sementara).
pub const QUICK_IDS: &[&str] = &["user_temp", "win_temp"];

/// Folder Temp milik akun lain (bukan akun aktif, Public, atau profil bawaan).
fn other_users_temp() -> Vec<PathBuf> {
    let Some(me) = env_path("USERPROFILE") else { return vec![] };
    let Some(users) = me.parent().map(Path::to_path_buf) else { return vec![] };
    let skip = ["public", "default", "default user", "all users"];
    let my_name = me.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let Ok(rd) = fs::read_dir(&users) else { return vec![] };
    rd.flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            !skip.contains(&n.as_str()) && Some(&n) != my_name.as_ref()
        })
        .map(|e| e.path().join("AppData").join("Local").join("Temp"))
        .filter(|p| p.is_dir())
        .collect()
}

pub fn categories() -> Vec<Category> {
    let local = env_path("LOCALAPPDATA");
    let win = env_path("SystemRoot").or_else(|| env_path("WINDIR"));
    let l = |rel: &str| local.as_ref().map(|p| p.join(rel));
    let w = |rel: &str| win.as_ref().map(|p| p.join(rel));

    let mut v = Vec::new();

    v.push(Category {
        id: "user_temp",
        name: "File sementara pengguna",
        desc: "Isi folder %TEMP% milik akun Anda.",
        admin: false,
        default_on: true,
        source: Source::Dirs(env_path("TEMP").into_iter().collect()),
    });
    v.push(Category {
        id: "win_temp",
        name: "File sementara Windows",
        desc: "C:\\Windows\\Temp. Sebagian file hanya bisa dihapus sebagai Administrator.",
        admin: true,
        default_on: true,
        source: Source::Dirs(w("Temp").into_iter().collect()),
    });
    v.push(Category {
        id: "crash",
        name: "Laporan error dan crash dump",
        desc: "CrashDumps, Windows Error Reporting, minidump, dan MEMORY.DMP.",
        admin: true,
        default_on: true,
        source: Source::Dirs(
            [
                l("CrashDumps"),
                l("Microsoft\\Windows\\WER\\ReportArchive"),
                l("Microsoft\\Windows\\WER\\ReportQueue"),
                w("Minidump"),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
    });
    v.push(Category {
        id: "memdump",
        name: "Dump memori sistem (MEMORY.DMP)",
        desc: "Berkas dump setelah BSOD; ukurannya bisa beberapa GB.",
        admin: true,
        default_on: false,
        source: Source::Files(w("MEMORY.DMP").into_iter().collect()),
    });
    v.push(Category {
        id: "thumbs",
        name: "Cache thumbnail dan ikon",
        desc: "Dibuat ulang otomatis oleh Explorer. Sebagian file mungkin sedang terkunci.",
        admin: false,
        default_on: false,
        source: match l("Microsoft\\Windows\\Explorer") {
            Some(dir) => Source::Pattern {
                dir,
                prefixes: vec!["thumbcache_", "iconcache_"],
                ext: "db",
            },
            None => Source::Files(vec![]),
        },
    });
    v.push(Category {
        id: "wu_cache",
        name: "Cache unduhan Windows Update",
        desc: "SoftwareDistribution\\Download. Update yang tertunda akan diunduh ulang bila perlu.",
        admin: true,
        default_on: false,
        source: Source::Dirs(w("SoftwareDistribution\\Download").into_iter().collect()),
    });
    v.push(Category {
        id: "do_cache",
        name: "Cache Delivery Optimization",
        desc: "Cache distribusi update antar-PC.",
        admin: true,
        default_on: false,
        source: Source::Dirs(
            w("ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache")
                .into_iter()
                .collect(),
        ),
    });

    v.push(Category {
        id: "other_temp",
        name: "File sementara akun pengguna lain",
        desc: "Folder Temp milik akun lain di PC ini. Hanya bisa dibaca sebagai Administrator.",
        admin: true,
        default_on: false,
        source: Source::Dirs(other_users_temp()),
    });
    v.push(Category {
        id: "inet_cache",
        name: "Cache internet Windows (INetCache)",
        desc: "Cache bawaan Windows untuk komponen web lama. Dibuat ulang otomatis.",
        admin: false,
        default_on: false,
        source: Source::Dirs(l("Microsoft\\Windows\\INetCache").into_iter().collect()),
    });
    v.push(Category {
        id: "prefetch",
        name: "Prefetch",
        desc: "C:\\Windows\\Prefetch. Dibuat ulang Windows; peluncuran pertama program setelahnya bisa sedikit lebih lambat.",
        admin: true,
        default_on: false,
        source: Source::Dirs(w("Prefetch").into_iter().collect()),
    });
    v.push(Category {
        id: "win_logs",
        name: "Log Windows lama (CBS dan Windows Update)",
        desc: "Log servicing dan Windows Update. Hanya berguna untuk diagnosis masalah update.",
        admin: true,
        default_on: false,
        source: Source::Dirs(
            [w("Logs\\CBS"), w("Logs\\WindowsUpdate")].into_iter().flatten().collect(),
        ),
    });

    let mut browsers: Vec<(&'static str, &'static str, Vec<PathBuf>)> = Vec::new();
    for (id, name, rel) in [
        ("chrome", "Cache Google Chrome", "Google\\Chrome\\User Data"),
        ("edge", "Cache Microsoft Edge", "Microsoft\\Edge\\User Data"),
        ("brave", "Cache Brave", "BraveSoftware\\Brave-Browser\\User Data"),
    ] {
        let dirs = l(rel)
            .map(|ud| chromium_dirs(&ud, &["Cache", "Code Cache", "GPUCache"]))
            .unwrap_or_default();
        browsers.push((id, name, dirs));
    }
    let ff = l("Mozilla\\Firefox\\Profiles")
        .map(|p| firefox_dirs(&p))
        .unwrap_or_default();
    browsers.push(("firefox", "Cache Mozilla Firefox", ff));
    for (id, name, dirs) in browsers {
        if dirs.is_empty() {
            continue; // browser tidak terpasang
        }
        v.push(Category {
            id,
            name,
            desc: "Hanya cache. Cookie, riwayat, dan kata sandi tidak disentuh. Tutup browser dulu.",
            admin: false,
            default_on: true,
            source: Source::Dirs(dirs),
        });
    }

    v.push(Category {
        id: "recycle",
        name: "Recycle Bin",
        desc: "Mengosongkan Recycle Bin secara permanen.",
        admin: false,
        default_on: false,
        source: Source::RecycleBin,
    });
    v
}

/// Tolak akar yang terlalu dangkal (mis. "C:\") sebagai pengaman terakhir.
fn safe_root(p: &Path) -> bool {
    p.components().count() >= 3
}

fn old_enough(meta: &fs::Metadata, min_age: Duration) -> bool {
    if min_age.is_zero() {
        return true;
    }
    match meta.modified().and_then(|m| m.elapsed().map_err(std::io::Error::other)) {
        Ok(age) => age >= min_age,
        Err(_) => true,
    }
}

/// File reguler (bukan symlink/junction) di bawah `root` yang cukup tua.
fn eligible_files(root: &Path, min_age: Duration) -> Vec<(PathBuf, u64)> {
    if !safe_root(root) || !root.is_dir() {
        return vec![];
    }
    WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            old_enough(&m, min_age).then(|| (e.into_path(), m.len()))
        })
        .collect()
}

fn pattern_files(dir: &Path, prefixes: &[&str], ext: &str, min_age: Duration) -> Vec<(PathBuf, u64)> {
    let Ok(rd) = fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !prefixes.iter().any(|p| name.starts_with(p)) || !name.ends_with(ext) {
                return None;
            }
            let m = e.metadata().ok()?;
            (m.is_file() && old_enough(&m, min_age)).then(|| (e.path(), m.len()))
        })
        .collect()
}

fn collect(cat: &Category, min_age: Duration) -> Vec<(PathBuf, u64)> {
    match &cat.source {
        Source::Dirs(dirs) => dirs.iter().flat_map(|d| eligible_files(d, min_age)).collect(),
        Source::Files(files) => files
            .iter()
            .filter_map(|p| {
                let m = fs::symlink_metadata(p).ok()?;
                (m.is_file() && old_enough(&m, min_age)).then(|| (p.clone(), m.len()))
            })
            .collect(),
        Source::Pattern { dir, prefixes, ext } => pattern_files(dir, prefixes, ext, min_age),
        Source::RecycleBin => vec![],
    }
}

pub fn scan(cat: &Category, min_age: Duration) -> Scanned {
    if matches!(cat.source, Source::RecycleBin) {
        let (bytes, files) = sys::recycle_bin_info();
        return Scanned { bytes, files };
    }
    let files = collect(cat, min_age);
    Scanned {
        bytes: files.iter().map(|(_, s)| *s).sum(),
        files: files.len() as u64,
    }
}

fn remove_file_force(p: &Path) -> bool {
    if fs::remove_file(p).is_ok() {
        return true;
    }
    // Coba lepas atribut read-only lalu ulangi sekali.
    if let Ok(m) = fs::metadata(p) {
        let mut perm = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        let _ = fs::set_permissions(p, perm);
    }
    fs::remove_file(p).is_ok()
}

/// Hapus folder kosong di bawah root (root dipertahankan). Gagal = diabaikan.
fn prune_empty_dirs(root: &Path) {
    if !safe_root(root) {
        return;
    }
    for e in WalkDir::new(root)
        .follow_links(false)
        .contents_first(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if e.depth() > 0 && e.file_type().is_dir() {
            let _ = fs::remove_dir(e.path()); // gagal bila tidak kosong
        }
    }
}

pub fn clean(cat: &Category, min_age: Duration) -> CleanReport {
    let mut rep = CleanReport::default();
    if matches!(cat.source, Source::RecycleBin) {
        let (bytes, items) = sys::recycle_bin_info();
        if sys::empty_recycle_bin().is_ok() {
            rep.freed = bytes;
            rep.removed = items;
        } else {
            rep.failed = items.max(1);
        }
        return rep;
    }
    for (path, size) in collect(cat, min_age) {
        if remove_file_force(&path) {
            rep.freed += size;
            rep.removed += 1;
        } else {
            rep.failed += 1; // biasanya sedang dipakai program lain
        }
    }
    if let Source::Dirs(dirs) = &cat.source {
        for d in dirs {
            prune_empty_dirs(d);
        }
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("winoxide_test_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn make(cat_dir: &Path) -> Category {
        Category {
            id: "t",
            name: "t",
            desc: "",
            admin: false,
            default_on: true,
            source: Source::Dirs(vec![cat_dir.to_path_buf()]),
        }
    }

    #[test]
    fn scan_and_clean_directory() {
        let root = tmpdir("clean");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::File::create(root.join("a/b/x.tmp")).unwrap().write_all(&[0u8; 100]).unwrap();
        fs::File::create(root.join("y.tmp")).unwrap().write_all(&[0u8; 50]).unwrap();
        let cat = make(&root);

        let s = scan(&cat, Duration::ZERO);
        assert_eq!((s.files, s.bytes), (2, 150));

        let r = clean(&cat, Duration::ZERO);
        assert_eq!((r.removed, r.freed, r.failed), (2, 150, 0));
        assert!(root.exists(), "folder akar harus tetap ada");
        assert!(!root.join("a").exists(), "subfolder kosong dibersihkan");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn min_age_skips_fresh_files() {
        let root = tmpdir("age");
        fs::File::create(root.join("new.tmp")).unwrap().write_all(&[1u8; 10]).unwrap();
        let cat = make(&root);
        let s = scan(&cat, Duration::from_secs(3600));
        assert_eq!(s.files, 0);
        assert_eq!(clean(&cat, Duration::from_secs(3600)).removed, 0);
        assert!(root.join("new.tmp").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn shallow_root_is_rejected() {
        #[cfg(windows)]
        let shallow = PathBuf::from("C:\\");
        #[cfg(not(windows))]
        let shallow = PathBuf::from("/");
        assert!(!safe_root(&shallow));
        assert!(eligible_files(&shallow, Duration::ZERO).is_empty());
    }

    #[test]
    fn pattern_matches_only_prefix_and_ext() {
        let root = tmpdir("pat");
        for n in ["thumbcache_32.db", "iconcache_16.db", "thumbcache_32.txt", "other.db"] {
            fs::File::create(root.join(n)).unwrap();
        }
        let f = pattern_files(&root, &["thumbcache_", "iconcache_"], "db", Duration::ZERO);
        assert_eq!(f.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }
}
