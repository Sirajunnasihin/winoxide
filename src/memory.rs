//! Informasi dan optimasi RAM.
//!
//! Catatan jujur: "membersihkan RAM" pada Windows hanya memindahkan halaman proses
//! yang jarang dipakai ke standby list. Efeknya sementara; memori kembali terisi
//! saat program aktif. Yang benar-benar membantu adalah menutup program berat.

use crate::sys;
use std::collections::HashMap;
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};

#[derive(Clone, Copy, Debug, Default)]
pub struct MemStats {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
}

#[derive(Clone, Debug)]
pub struct ProcGroup {
    pub name: String,
    pub count: usize,
    pub mem: u64,
    pub protected: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OptimizeReport {
    pub avail_before: u64,
    pub avail_after: u64,
    pub trimmed: usize,
    pub skipped: usize,
}

/// Proses yang tidak boleh diakhiri dari aplikasi ini.
const PROTECTED: &[&str] = &[
    "system", "system idle process", "registry", "memory compression", "memcompression",
    "secure system", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe",
    "lsass.exe", "svchost.exe", "dwm.exe", "explorer.exe", "fontdrvhost.exe", "sihost.exe",
    "taskhostw.exe", "ctfmon.exe", "msmpeng.exe", "securityhealthservice.exe", "spoolsv.exe",
    "audiodg.exe", "winoxide.exe",
];

pub fn is_protected(name: &str) -> bool {
    let n = name.to_lowercase();
    PROTECTED.contains(&n.as_str())
}

pub fn stats(sys: &mut System) -> MemStats {
    sys.refresh_memory();
    MemStats {
        total: sys.total_memory(),
        used: sys.used_memory(),
        available: sys.available_memory(),
        swap_total: sys.total_swap(),
        swap_used: sys.used_swap(),
    }
}

/// Kelompokkan proses berdasarkan nama, urut dari yang paling boros memori.
pub fn top_groups(sys: &mut System, n: usize) -> Vec<ProcGroup> {
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut map: HashMap<String, (usize, u64)> = HashMap::new();
    for p in sys.processes().values() {
        let e = map.entry(p.name().to_string_lossy().to_string()).or_default();
        e.0 += 1;
        e.1 += p.memory();
    }
    let mut v: Vec<ProcGroup> = map
        .into_iter()
        .map(|(name, (count, mem))| ProcGroup {
            protected: is_protected(&name),
            name,
            count,
            mem,
        })
        .collect();
    v.sort_by(|a, b| b.mem.cmp(&a.mem));
    v.truncate(n);
    v
}

/// Kecilkan working set semua proses yang boleh diakses. Hanya Windows.
pub fn optimize() -> OptimizeReport {
    let mut sys = System::new();
    sys.refresh_memory();
    let before = sys.available_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let me = std::process::id();

    let mut rep = OptimizeReport {
        avail_before: before,
        ..Default::default()
    };
    for (pid, p) in sys.processes() {
        let pid = pid.as_u32();
        if pid == 0 || pid == 4 || pid == me {
            continue;
        }
        let name = p.name().to_string_lossy().to_string();
        if is_protected(&name) {
            rep.skipped += 1;
            continue;
        }
        if sys::trim_working_set(pid) {
            rep.trimmed += 1;
        } else {
            rep.skipped += 1;
        }
    }
    std::thread::sleep(Duration::from_millis(700));
    sys.refresh_memory();
    rep.avail_after = sys.available_memory();
    rep
}

/// Akhiri semua proses dengan nama tertentu. Mengembalikan jumlah yang berhasil.
pub fn kill_by_name(name: &str) -> Result<usize, String> {
    if is_protected(name) {
        return Err(format!("{name} adalah proses sistem dan tidak boleh diakhiri"));
    }
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let me = std::process::id();
    let mut n = 0;
    for (pid, p) in sys.processes() {
        if pid.as_u32() != me && p.name().to_string_lossy().eq_ignore_ascii_case(name) && p.kill() {
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_is_case_insensitive() {
        assert!(is_protected("LSASS.EXE"));
        assert!(is_protected("Explorer.exe"));
        assert!(!is_protected("chrome.exe"));
    }

    #[test]
    fn kill_refuses_protected() {
        assert!(kill_by_name("lsass.exe").is_err());
    }

    #[test]
    fn stats_report_nonzero_total() {
        let mut s = System::new();
        let st = stats(&mut s);
        assert!(st.total > 0);
    }
}
