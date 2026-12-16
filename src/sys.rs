//! Lapisan platform: semua panggilan khusus Windows ada di sini.
//! Di OS lain fungsi-fungsi ini berupa stub supaya proyek tetap bisa di-compile
//! dan diuji logikanya (misalnya di Linux/CI).

/// Format ukuran byte menjadi teks yang mudah dibaca.
pub fn fmt_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", b, UNITS[0])
    } else {
        format!("{:.1} {}", v, UNITS[i])
    }
}

/// Escape string untuk dipakai di dalam kutip tunggal PowerShell.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(windows)]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
    };
    use windows_sys::Win32::UI::Shell::{
        IsUserAnAdmin, SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION,
        SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHQUERYRBINFO,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub const SUPPORTED: bool = true;

    pub fn is_admin() -> bool {
        unsafe { IsUserAnAdmin() != 0 }
    }

    /// Jalankan skrip PowerShell tanpa jendela konsol. Mengembalikan stdout.
    pub fn powershell(script: &str) -> Result<String, String> {
        let full = format!(
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; {}",
            script
        );
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &full,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Gagal menjalankan PowerShell: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() {
            Ok(stdout)
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if stderr.is_empty() { stdout } else { stderr })
        }
    }

    /// Jalankan ulang aplikasi ini dengan hak Administrator (muncul prompt UAC).
    pub fn relaunch_as_admin() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let script = format!(
            "Start-Process -FilePath {} -Verb RunAs",
            super::ps_quote(&exe.to_string_lossy())
        );
        powershell(&script).map(|_| ())
    }

    pub fn recycle_bin_info() -> (u64, u64) {
        unsafe {
            let mut info = SHQUERYRBINFO {
                cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
                i64Size: 0,
                i64NumItems: 0,
            };
            let hr = SHQueryRecycleBinW(std::ptr::null(), &mut info);
            if hr >= 0 {
                let size = info.i64Size;
                let items = info.i64NumItems;
                (size.max(0) as u64, items.max(0) as u64)
            } else {
                (0, 0)
            }
        }
    }

    pub fn empty_recycle_bin() -> Result<(), String> {
        let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
        let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), flags) };
        if hr >= 0 {
            Ok(())
        } else {
            Err(format!("HRESULT 0x{:08X}", hr as u32))
        }
    }

    /// Ruang kosong (byte) pada drive yang memuat `path` (naik ke folder induk yang ada).
    pub fn free_space(path: &std::path::Path) -> Option<u64> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let mut p = path;
        while !p.exists() {
            p = p.parent()?;
        }
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut avail = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut())
        };
        (ok != 0).then_some(avail)
    }

    /// Kecilkan working set proses (halaman memori dipindah ke standby/pagefile).
    pub fn trim_working_set(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
            if h.is_null() {
                return false;
            }
            let ok = K32EmptyWorkingSet(h) != 0;
            CloseHandle(h);
            ok
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub const SUPPORTED: bool = false;

    pub fn is_admin() -> bool {
        false
    }
    pub fn powershell(_script: &str) -> Result<String, String> {
        Err("PowerShell hanya tersedia di Windows".into())
    }
    pub fn relaunch_as_admin() -> Result<(), String> {
        Err("Hanya tersedia di Windows".into())
    }
    pub fn recycle_bin_info() -> (u64, u64) {
        (0, 0)
    }
    pub fn empty_recycle_bin() -> Result<(), String> {
        Err("Hanya tersedia di Windows".into())
    }
    pub fn trim_working_set(_pid: u32) -> bool {
        false
    }
    pub fn free_space(_path: &std::path::Path) -> Option<u64> {
        None
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_format() {
        assert_eq!(fmt_bytes(0), "0 B");
        assert_eq!(fmt_bytes(1023), "1023 B");
        assert_eq!(fmt_bytes(1024), "1.0 KB");
        assert_eq!(fmt_bytes(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn quote_escapes_single_quote() {
        assert_eq!(ps_quote("a'b"), "'a''b'");
    }
}
