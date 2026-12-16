//! Pengelola startup. Hanya menonaktifkan/mengaktifkan lewat `StartupApproved`
//! (cara yang sama dengan Task Manager); tidak pernah menghapus entri.
//! Scheduled Tasks dan Services belum didukung (pengembangan lanjutan).

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub source_label: &'static str,
    pub enabled: bool,
    pub needs_admin: bool,
    /// Indeks sumber di tabel `SOURCES`.
    pub(crate) src: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Registry,
    Folder,
}

pub(crate) struct Source {
    pub label: &'static str,
    pub hklm: bool,
    pub kind: Kind,
    /// Key Run (registri) atau nama variabel lingkungan folder + sisa path (folder).
    pub path: &'static str,
    pub approved: &'static str,
}

pub(crate) const SOURCES: &[Source] = &[
    Source { label: "Registri pengguna", hklm: false, kind: Kind::Registry,
        path: r"Software\Microsoft\Windows\CurrentVersion\Run", approved: "Run" },
    Source { label: "Registri mesin", hklm: true, kind: Kind::Registry,
        path: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", approved: "Run" },
    Source { label: "Registri mesin 32-bit", hklm: true, kind: Kind::Registry,
        path: r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", approved: "Run32" },
    Source { label: "Folder Startup pengguna", hklm: false, kind: Kind::Folder,
        path: r"APPDATA|Microsoft\Windows\Start Menu\Programs\Startup", approved: "StartupFolder" },
    Source { label: "Folder Startup semua pengguna", hklm: true, kind: Kind::Folder,
        path: r"ProgramData|Microsoft\Windows\Start Menu\Programs\StartUp", approved: "StartupFolder" },
];

/// Byte pertama genap = aktif; ganjil = nonaktif; tidak ada data = aktif.
pub(crate) fn approved_enabled(bytes: Option<&[u8]>) -> bool {
    match bytes {
        Some(b) if !b.is_empty() => b[0] % 2 == 0,
        _ => true,
    }
}

pub(crate) fn approved_bytes(enabled: bool) -> Vec<u8> {
    let mut v = vec![0u8; 12];
    v[0] = if enabled { 0x02 } else { 0x03 };
    v
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::enums::*;
    use winreg::{RegKey, RegValue};

    const APPROVED_BASE: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

    fn hive(hklm: bool) -> RegKey {
        RegKey::predef(if hklm { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
    }

    fn folder_path(s: &Source) -> Option<std::path::PathBuf> {
        let (var, rest) = s.path.split_once('|')?;
        let base = std::env::var_os(var)?;
        Some(std::path::PathBuf::from(base).join(rest))
    }

    fn read_approved(s: &Source, name: &str) -> Option<Vec<u8>> {
        let key = hive(s.hklm)
            .open_subkey_with_flags(format!(r"{APPROVED_BASE}\{}", s.approved), KEY_READ)
            .ok()?;
        key.get_raw_value(name).ok().map(|v| v.bytes)
    }

    pub fn list() -> Vec<Entry> {
        let mut out = Vec::new();
        for (i, s) in SOURCES.iter().enumerate() {
            match s.kind {
                Kind::Registry => {
                    let Ok(key) = hive(s.hklm).open_subkey_with_flags(s.path, KEY_READ) else {
                        continue;
                    };
                    for (name, _) in key.enum_values().flatten() {
                        let command = key.get_value::<String, _>(&name).unwrap_or_default();
                        let enabled = approved_enabled(read_approved(s, &name).as_deref());
                        out.push(Entry {
                            name, command, source_label: s.label, enabled,
                            needs_admin: s.hklm, src: i,
                        });
                    }
                }
                Kind::Folder => {
                    let Some(dir) = folder_path(s) else { continue };
                    let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.eq_ignore_ascii_case("desktop.ini") || !e.path().is_file() {
                            continue;
                        }
                        let enabled = approved_enabled(read_approved(s, &name).as_deref());
                        out.push(Entry {
                            name, command: e.path().to_string_lossy().to_string(),
                            source_label: s.label, enabled, needs_admin: s.hklm, src: i,
                        });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }

    pub fn set_enabled(e: &Entry, enabled: bool) -> Result<(), String> {
        let s = &SOURCES[e.src];
        let (key, _) = hive(s.hklm)
            .create_subkey_with_flags(format!(r"{APPROVED_BASE}\{}", s.approved), KEY_WRITE)
            .map_err(|err| {
                if s.hklm {
                    format!("Gagal menulis ke registri mesin ({err}). Jalankan Winoxide sebagai Administrator.")
                } else {
                    format!("Gagal menulis ke registri: {err}")
                }
            })?;
        key.set_raw_value(
            &e.name,
            &RegValue { bytes: approved_bytes(enabled), vtype: REG_BINARY },
        )
        .map_err(|err| format!("Gagal mengubah status '{}': {err}", e.name))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn list() -> Vec<Entry> {
        Vec::new()
    }
    pub fn set_enabled(_e: &Entry, _enabled: bool) -> Result<(), String> {
        Err("Hanya tersedia di Windows".into())
    }
}

pub use imp::{list, set_enabled};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_parsing() {
        assert!(approved_enabled(None));
        assert!(approved_enabled(Some(&[0x02, 0, 0])));
        assert!(approved_enabled(Some(&[0x06, 0, 0])));
        assert!(!approved_enabled(Some(&[0x03, 0, 0])));
    }

    #[test]
    fn approved_roundtrip() {
        let off = approved_bytes(false);
        assert_eq!(off.len(), 12);
        assert!(!approved_enabled(Some(&off)));
        assert!(approved_enabled(Some(&approved_bytes(true))));
    }
}
