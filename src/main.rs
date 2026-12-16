#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)]

mod bloat;
mod cleaner;
mod memory;
mod mover;
mod startup;
mod sys;
mod theme;

use eframe::egui;
use std::collections::HashSet;
use std::io::Write;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Cleaner,
    Memory,
    Startup,
    Bloat,
    Move,
    Log,
}

enum Msg {
    Log(String),
    Scanned(Vec<cleaner::Scanned>),
    Cleaned(cleaner::CleanReport),
    Mem(memory::MemStats, Vec<memory::ProcGroup>),
    Optimized(memory::OptimizeReport),
    Startup(Vec<startup::Entry>),
    Bloat(Result<Vec<bloat::Package>, String>),
    BloatDone,
    Programs(Vec<mover::Program>),
}

enum Confirm {
    Clean,
    Kill(String),
    Bloat,
    Move(usize),
    Revert(usize),
}

struct App {
    tab: Tab,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
    admin: bool,
    log: Vec<String>,
    // pembersih
    cats: Vec<cleaner::Category>,
    checked: Vec<bool>,
    scans: Vec<Option<cleaner::Scanned>>,
    min_age_hours: u32,
    scanning: bool,
    cleaning: bool,
    last_clean: Option<cleaner::CleanReport>,
    // memori
    mem: memory::MemStats,
    groups: Vec<memory::ProcGroup>,
    mem_busy: bool,
    mem_last: Option<Instant>,
    optimizing: bool,
    last_opt: Option<memory::OptimizeReport>,
    // startup
    entries: Vec<startup::Entry>,
    startup_loaded: bool,
    startup_busy: bool,
    // bloatware
    packages: Vec<bloat::Package>,
    bloat_loaded: bool,
    bloat_busy: bool,
    bloat_error: Option<String>,
    show_all: bool,
    selected: HashSet<String>,
    opt_provisioned: bool,
    opt_restore: bool,
    // pindah program
    programs: Vec<mover::Program>,
    prog_loaded: bool,
    prog_busy: bool,
    dest_base: String,
    confirm: Option<Confirm>,
}

fn log_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("Winoxide").join("winoxide.log"))
}

fn timestamp() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}:{:02} UTC", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        let cats = cleaner::categories();
        let checked = cats.iter().map(|c| c.default_on).collect();
        let n = cats.len();
        let mut app = App {
            tab: Tab::Cleaner,
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            admin: sys::is_admin(),
            log: Vec::new(),
            cats,
            checked,
            scans: vec![None; n],
            min_age_hours: 1,
            scanning: false,
            cleaning: false,
            last_clean: None,
            mem: Default::default(),
            groups: Vec::new(),
            mem_busy: false,
            mem_last: None,
            optimizing: false,
            last_opt: None,
            entries: Vec::new(),
            startup_loaded: false,
            startup_busy: false,
            packages: Vec::new(),
            bloat_loaded: false,
            bloat_busy: false,
            bloat_error: None,
            show_all: false,
            selected: HashSet::new(),
            opt_provisioned: false,
            opt_restore: false,
            programs: Vec::new(),
            prog_loaded: false,
            prog_busy: false,
            dest_base: String::new(),
            confirm: None,
        };
        app.log("Winoxide dibuka");
        app.start_scan();
        app
    }

    fn log(&mut self, s: &str) {
        let line = format!("[{}] {}", timestamp(), s);
        if let Some(p) = log_path() {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "{line}");
            }
        }
        self.log.push(line);
    }

    /// Jalankan kerja berat di thread terpisah, lalu bangunkan UI.
    fn spawn<F: FnOnce(&Sender<Msg>) + Send + 'static>(&self, f: F) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            f(&tx);
            ctx.request_repaint();
        });
    }

    fn min_age(&self) -> Duration {
        Duration::from_secs(self.min_age_hours as u64 * 3600)
    }

    fn start_scan(&mut self) {
        if self.scanning || self.cleaning {
            return;
        }
        self.scanning = true;
        let cats = self.cats.clone();
        let age = self.min_age();
        self.spawn(move |tx| {
            let r = cats.iter().map(|c| cleaner::scan(c, age)).collect();
            let _ = tx.send(Msg::Scanned(r));
        });
    }

    fn start_clean(&mut self) {
        self.cleaning = true;
        let age = self.min_age();
        let sel: Vec<cleaner::Category> = self
            .cats
            .iter()
            .zip(&self.checked)
            .filter(|(_, on)| **on)
            .map(|(c, _)| c.clone())
            .collect();
        let all = self.cats.clone();
        self.spawn(move |tx| {
            let mut total = cleaner::CleanReport::default();
            for c in &sel {
                let r = cleaner::clean(c, age);
                let _ = tx.send(Msg::Log(format!(
                    "Bersihkan '{}': dibebaskan {}, dihapus {}, gagal {}",
                    c.name,
                    sys::fmt_bytes(r.freed),
                    r.removed,
                    r.failed
                )));
                total.freed += r.freed;
                total.removed += r.removed;
                total.failed += r.failed;
            }
            let _ = tx.send(Msg::Cleaned(total));
            let r = all.iter().map(|c| cleaner::scan(c, age)).collect();
            let _ = tx.send(Msg::Scanned(r));
        });
    }

    fn refresh_mem(&mut self) {
        if self.mem_busy {
            return;
        }
        self.mem_busy = true;
        self.spawn(|tx| {
            let mut s = sysinfo::System::new();
            let st = memory::stats(&mut s);
            let g = memory::top_groups(&mut s, 15);
            let _ = tx.send(Msg::Mem(st, g));
        });
    }

    fn start_optimize(&mut self) {
        self.optimizing = true;
        self.log("Optimalkan RAM dimulai");
        self.spawn(|tx| {
            let _ = tx.send(Msg::Optimized(memory::optimize()));
        });
    }

    fn kill(&mut self, name: String) {
        self.log(&format!("Mengakhiri proses: {name}"));
        self.spawn(move |tx| {
            let m = match memory::kill_by_name(&name) {
                Ok(n) => format!("Proses {name} diakhiri ({n} proses)"),
                Err(e) => format!("Gagal mengakhiri {name}: {e}"),
            };
            let _ = tx.send(Msg::Log(m));
        });
        self.mem_last = None;
    }

    fn load_startup(&mut self) {
        self.startup_busy = true;
        self.spawn(|tx| {
            let _ = tx.send(Msg::Startup(startup::list()));
        });
    }

    fn set_startup(&mut self, e: startup::Entry, enable: bool) {
        self.startup_busy = true;
        self.spawn(move |tx| {
            let word = if enable { "diaktifkan" } else { "dinonaktifkan" };
            let m = match startup::set_enabled(&e, enable) {
                Ok(()) => format!("Startup '{}' {word}", e.name),
                Err(err) => format!("Startup '{}': {err}", e.name),
            };
            let _ = tx.send(Msg::Log(m));
            let _ = tx.send(Msg::Startup(startup::list()));
        });
    }

    fn load_bloat(&mut self) {
        self.bloat_busy = true;
        self.bloat_error = None;
        self.spawn(|tx| {
            let _ = tx.send(Msg::Bloat(bloat::list()));
        });
    }

    fn start_bloat_remove(&mut self) {
        self.bloat_busy = true;
        let pkgs: Vec<bloat::Package> = self
            .packages
            .iter()
            .filter(|p| self.selected.contains(&p.full_name))
            .cloned()
            .collect();
        let (prov, restore) = (self.opt_provisioned && self.admin, self.opt_restore);
        self.selected.clear();
        self.spawn(move |tx| {
            if restore {
                let m = match bloat::create_restore_point() {
                    Ok(()) => "Restore point dibuat".to_string(),
                    Err(e) => format!("Restore point gagal (dilanjutkan): {e}"),
                };
                let _ = tx.send(Msg::Log(m));
            }
            for p in &pkgs {
                let m = match bloat::remove(p, prov) {
                    Ok(()) => format!("Dihapus: {}", p.name),
                    Err(e) => format!("Gagal menghapus {}: {e}", p.name),
                };
                let _ = tx.send(Msg::Log(m));
            }
            let _ = tx.send(Msg::BloatDone);
            let _ = tx.send(Msg::Bloat(bloat::list()));
        });
    }

    fn load_programs(&mut self) {
        self.prog_busy = true;
        self.spawn(|tx| {
            let _ = tx.send(Msg::Programs(mover::list()));
        });
    }

    fn start_move(&mut self, idx: usize) {
        let Some(p) = self.programs.get(idx).cloned() else { return };
        let base = std::path::PathBuf::from(self.dest_base.trim());
        self.prog_busy = true;
        self.log(&format!("Memindahkan '{}' ke {}", p.name, base.display()));
        self.spawn(move |tx| {
            let roots = mover::allowed_roots();
            let m = match mover::allowed_source(&roots, &p.dir).and_then(|_| mover::do_move(&p.dir, &base)) {
                Ok(msg) => format!("Pindah '{}': {msg}", p.name),
                Err(e) => format!("Pindah '{}' gagal: {e}", p.name),
            };
            let _ = tx.send(Msg::Log(m));
            let _ = tx.send(Msg::Programs(mover::list()));
        });
    }

    fn start_revert(&mut self, idx: usize) {
        let Some(p) = self.programs.get(idx).cloned() else { return };
        self.prog_busy = true;
        self.log(&format!("Mengembalikan '{}'", p.name));
        self.spawn(move |tx| {
            let m = match mover::revert(&p.dir) {
                Ok(msg) => format!("Kembalikan '{}': {msg}", p.name),
                Err(e) => format!("Kembalikan '{}' gagal: {e}", p.name),
            };
            let _ = tx.send(Msg::Log(m));
            let _ = tx.send(Msg::Programs(mover::list()));
        });
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Log(s) => self.log(&s),
                Msg::Scanned(v) => {
                    self.scans = v.into_iter().map(Some).collect();
                    self.scanning = false;
                }
                Msg::Cleaned(r) => {
                    self.cleaning = false;
                    self.log(&format!(
                        "Pembersihan selesai: dibebaskan {}, dihapus {} file, gagal {}",
                        sys::fmt_bytes(r.freed),
                        r.removed,
                        r.failed
                    ));
                    self.last_clean = Some(r);
                }
                Msg::Mem(s, g) => {
                    self.mem = s;
                    self.groups = g;
                    self.mem_busy = false;
                    self.mem_last = Some(Instant::now());
                }
                Msg::Optimized(r) => {
                    self.optimizing = false;
                    self.log(&format!(
                        "Optimalkan RAM: {} proses dipangkas, {} dilewati, tersedia {} -> {}",
                        r.trimmed,
                        r.skipped,
                        sys::fmt_bytes(r.avail_before),
                        sys::fmt_bytes(r.avail_after)
                    ));
                    self.last_opt = Some(r);
                    self.mem_last = None;
                }
                Msg::Startup(v) => {
                    self.entries = v;
                    self.startup_busy = false;
                    self.startup_loaded = true;
                }
                Msg::Bloat(r) => {
                    self.bloat_busy = false;
                    self.bloat_loaded = true;
                    match r {
                        Ok(v) => self.packages = v,
                        Err(e) => {
                            self.log(&format!("Gagal memuat daftar paket: {e}"));
                            self.bloat_error = Some(e);
                        }
                    }
                }
                Msg::BloatDone => self.log("Penghapusan paket selesai"),
                Msg::Programs(v) => {
                    self.programs = v;
                    self.prog_busy = false;
                    self.prog_loaded = true;
                }
            }
        }
    }

    fn confirm_text(&self, c: &Confirm) -> String {
        match c {
            Confirm::Clean => {
                let mut total = 0;
                let mut lines = String::new();
                for (i, c) in self.cats.iter().enumerate() {
                    if self.checked[i] {
                        let b = self.scans[i].map(|s| s.bytes).unwrap_or(0);
                        total += b;
                        lines += &format!("  - {} ({})\n", c.name, sys::fmt_bytes(b));
                    }
                }
                format!(
                    "Hapus file sampah berikut?\n\n{lines}\nPerkiraan total: {}\nFile yang lebih baru dari {} jam dilewati. Cookie, riwayat, kata sandi, dan dokumen tidak disentuh.",
                    sys::fmt_bytes(total),
                    self.min_age_hours
                )
            }
            Confirm::Kill(n) => format!(
                "Akhiri semua proses '{n}'?\nPekerjaan yang belum disimpan di program itu akan hilang."
            ),
            Confirm::Move(i) => match self.programs.get(*i) {
                Some(p) => format!(
                    "Pindahkan '{}' ({})?\n\nDari: {}\nKe:    {}\n\nFolder disalin dan diverifikasi, lalu folder lama diganti junction (tautan) ke lokasi baru sehingga shortcut dan uninstaller tetap jalan. Pastikan program sudah ditutup. Bila ada langkah yang gagal, folder asli dipulihkan.",
                    p.name,
                    sys::fmt_bytes(p.bytes),
                    p.dir.display(),
                    std::path::Path::new(self.dest_base.trim()).join(p.dir.file_name().unwrap_or_default()).display()
                ),
                None => String::new(),
            },
            Confirm::Revert(i) => match self.programs.get(*i) {
                Some(p) => format!(
                    "Kembalikan '{}' ke lokasi asal?\n\nJunction di {} dilepas, isi program disalin balik dari {} lalu folder di lokasi baru dihapus.",
                    p.name,
                    p.dir.display(),
                    p.moved_to.as_ref().map(|t| t.display().to_string()).unwrap_or_default()
                ),
                None => String::new(),
            },
            Confirm::Bloat => {
                let names: Vec<String> = self
                    .packages
                    .iter()
                    .filter(|p| self.selected.contains(&p.full_name))
                    .map(|p| format!("  - {}", p.name))
                    .collect();
                format!(
                    "Hapus {} aplikasi berikut?\n\n{}\n\nPenghapusan tidak bisa dibatalkan dari Winoxide (aplikasi bisa dipasang ulang dari Microsoft Store).",
                    names.len(),
                    names.join("\n")
                )
            }
        }
    }

    fn ui_cleaner(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label("Lewati file yang baru diubah");
                    theme::hint(ui, "File lebih baru dari batas ini tidak disentuh.");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Slider::new(&mut self.min_age_hours, 0..=168).suffix(" jam"));
                });
            });
            ui.add_space(8.0);
        });
        theme::section_title(ui, "Kategori");
        theme::card(ui, |ui| {
            for i in 0..self.cats.len() {
                if i > 0 {
                    theme::divider(ui);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 190.0).max(160.0));
                        ui.horizontal(|ui| {
                            ui.label(self.cats[i].name);
                            if self.cats[i].admin {
                                theme::pill(ui, "Admin", theme::ORANGE);
                            }
                        });
                        theme::hint(ui, self.cats[i].desc);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::toggle(ui, &mut self.checked[i]);
                        ui.add_space(6.0);
                        match self.scans[i] {
                            Some(s) => {
                                ui.label(format!("{}  ·  {} file", sys::fmt_bytes(s.bytes), s.files));
                            }
                            None => {
                                ui.spinner();
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
    }

    fn bar_cleaner(&mut self, ui: &mut egui::Ui) {
        let total: u64 = (0..self.cats.len())
            .filter(|i| self.checked[*i])
            .filter_map(|i| self.scans[i].map(|s| s.bytes))
            .sum();
        let busy = self.scanning || self.cleaning;
        let any = self.checked.iter().any(|c| *c);
        ui.horizontal(|ui| {
            if busy {
                ui.spinner();
                ui.label(if self.cleaning { "Membersihkan..." } else { "Memindai..." });
            } else if let Some(r) = self.last_clean {
                theme::hint(
                    ui,
                    format!(
                        "Terakhir: dibebaskan {}, dihapus {} file, gagal {}",
                        sys::fmt_bytes(r.freed),
                        r.removed,
                        r.failed
                    ),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary(ui, &format!("Bersihkan  {}", sys::fmt_bytes(total)), !busy && any) {
                    self.confirm = Some(Confirm::Clean);
                }
                if theme::secondary_button(ui, "Bersihkan cepat", !busy) {
                    for i in 0..self.cats.len() {
                        self.checked[i] = cleaner::QUICK_IDS.contains(&self.cats[i].id);
                    }
                    self.confirm = Some(Confirm::Clean);
                }
                if theme::secondary_button(ui, "Pindai ulang", !busy) {
                    self.start_scan();
                }
            });
        });
    }

    fn ui_memory(&mut self, ui: &mut egui::Ui) {
        let m = self.mem;
        let frac = if m.total > 0 { m.used as f32 / m.total as f32 } else { 0.0 };
        theme::card(ui, |ui| {
            ui.add_space(10.0);
            theme::meter(
                ui,
                "RAM",
                frac,
                &format!(
                    "{} dari {}  ·  tersedia {}",
                    sys::fmt_bytes(m.used),
                    sys::fmt_bytes(m.total),
                    sys::fmt_bytes(m.available)
                ),
            );
            if m.swap_total > 0 {
                ui.add_space(10.0);
                theme::meter(
                    ui,
                    "Swap / pagefile",
                    m.swap_used as f32 / m.swap_total as f32,
                    &format!("{} dari {}", sys::fmt_bytes(m.swap_used), sys::fmt_bytes(m.swap_total)),
                );
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if theme::primary(ui, "Optimalkan RAM", !self.optimizing) {
                    self.start_optimize();
                }
                if self.optimizing {
                    ui.spinner();
                }
                if let Some(r) = self.last_opt {
                    theme::hint(
                        ui,
                        format!(
                            "{} proses dipangkas, tersedia {} -> {}",
                            r.trimmed,
                            sys::fmt_bytes(r.avail_before),
                            sys::fmt_bytes(r.avail_after)
                        ),
                    );
                }
            });
            ui.add_space(8.0);
            theme::hint(
                ui,
                "Catatan jujur: ini hanya memindahkan halaman memori yang jarang dipakai ke standby. Efeknya sementara; memori terisi lagi saat program aktif. Yang benar-benar membantu adalah menutup program yang berat.",
            );
            ui.add_space(10.0);
        });
        theme::section_title(ui, "15 program teratas berdasarkan memori");
        let mut kill = None;
        theme::card(ui, |ui| {
            if self.groups.is_empty() {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Memuat...");
                });
                ui.add_space(12.0);
            }
            for (i, g) in self.groups.iter().enumerate() {
                if i > 0 {
                    theme::divider(ui);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(&g.name);
                    theme::pill(ui, &format!("{} proses", g.count), theme::ACCENT);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::secondary_button(ui, "Akhiri", !g.protected) {
                            kill = Some(g.name.clone());
                        }
                        ui.label(sys::fmt_bytes(g.mem));
                    });
                });
                ui.add_space(6.0);
            }
        });
        if let Some(n) = kill {
            self.confirm = Some(Confirm::Kill(n));
        }
    }

    fn ui_startup(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if theme::secondary_button(ui, "Muat ulang", !self.startup_busy) {
                self.load_startup();
            }
            if self.startup_busy {
                ui.spinner();
            }
        });
        theme::hint(
            ui,
            "Hanya menonaktifkan/mengaktifkan (bisa dibalik); entri tidak pernah dihapus. Entri 'mesin' butuh Administrator.",
        );
        ui.add_space(10.0);
        let mut action = None;
        theme::card(ui, |ui| {
            if self.entries.is_empty() {
                ui.add_space(12.0);
                ui.label(if self.startup_busy { "Memuat..." } else { "Tidak ada entri startup." });
                ui.add_space(12.0);
            }
            for (i, e) in self.entries.iter().enumerate() {
                if i > 0 {
                    theme::divider(ui);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 90.0).max(160.0));
                        ui.horizontal(|ui| {
                            ui.label(&e.name);
                            theme::pill(ui, e.source_label, theme::ACCENT);
                            if e.needs_admin {
                                theme::pill(ui, "Admin", theme::ORANGE);
                            }
                        });
                        ui.add(egui::Label::new(egui::RichText::new(&e.command).size(12.0).weak()).truncate());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let blocked = e.needs_admin && !self.admin;
                        let mut on = e.enabled;
                        let r = ui.add_enabled_ui(!blocked && !self.startup_busy, |ui| theme::toggle(ui, &mut on));
                        if r.inner.changed() {
                            action = Some((e.clone(), on));
                        }
                        if blocked {
                            r.response.on_disabled_hover_text("Butuh Administrator");
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some((e, en)) = action {
            self.set_startup(e, en);
        }
    }

    fn ui_bloat(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if theme::secondary_button(ui, "Muat ulang", !self.bloat_busy) {
                self.load_bloat();
            }
            if self.bloat_busy {
                ui.spinner();
                ui.label("Bekerja (PowerShell butuh beberapa detik)...");
            }
        });
        if let Some(e) = &self.bloat_error {
            ui.colored_label(theme::DANGER, e);
        }
        ui.add_space(10.0);
        theme::card(ui, |ui| {
            let rows: [(&str, &str, bool); 3] = [
                ("Tampilkan semua (lanjutan)", "Termasuk aplikasi pihak ketiga yang tidak dikenal.", true),
                ("Hapus juga paket provisioned", "Agar tidak kembali untuk akun baru. Butuh Administrator.", self.admin),
                ("Buat restore point dulu", "Butuh Administrator dan System Protection aktif.", self.admin),
            ];
            for (i, (name, desc, enabled)) in rows.iter().enumerate() {
                if i > 0 {
                    theme::divider(ui);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(*name);
                        theme::hint(ui, *desc);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let flag = match i {
                            0 => &mut self.show_all,
                            1 => &mut self.opt_provisioned,
                            _ => &mut self.opt_restore,
                        };
                        ui.add_enabled_ui(*enabled, |ui| theme::toggle(ui, flag));
                    });
                });
                ui.add_space(8.0);
            }
        });

        let mut groups: Vec<(bloat::Tier, Vec<usize>)> = Vec::new();
        for (i, p) in self.packages.iter().enumerate() {
            if p.tier == bloat::Tier::Other && !self.show_all {
                continue;
            }
            match groups.last_mut() {
                Some((t, v)) if *t == p.tier => v.push(i),
                _ => groups.push((p.tier, vec![i])),
            }
        }
        if groups.is_empty() && !self.bloat_busy {
            theme::hint(ui, "Tidak ada paket untuk ditampilkan.");
        }
        for (tier, idx) in groups {
            theme::section_title(ui, tier.label());
            theme::card(ui, |ui| {
                for (n, i) in idx.iter().enumerate() {
                    if n > 0 {
                        theme::divider(ui);
                    }
                    let p = &self.packages[*i];
                    let mut on = self.selected.contains(&p.full_name);
                    ui.add_space(6.0);
                    if ui.checkbox(&mut on, &p.name).changed() {
                        if on {
                            self.selected.insert(p.full_name.clone());
                        } else {
                            self.selected.remove(&p.full_name);
                        }
                    }
                    ui.add_space(6.0);
                }
            });
        }
    }

    fn bar_bloat(&mut self, ui: &mut egui::Ui) {
        let n = self.selected.len();
        ui.horizontal(|ui| {
            theme::hint(ui, format!("{n} aplikasi dipilih"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::danger(ui, &format!("Hapus terpilih ({n})"), n > 0 && !self.bloat_busy) {
                    self.confirm = Some(Confirm::Bloat);
                }
            });
        });
    }

    fn ui_move(&mut self, ui: &mut egui::Ui) {
        let dest_ok = {
            let b = self.dest_base.trim();
            let path = std::path::Path::new(b);
            path.is_absolute() && !b.starts_with("\\\\")
        };
        theme::card(ui, |ui| {
            ui.add_space(10.0);
            ui.label("Pindahkan ke folder");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.dest_base)
                        .hint_text("mis. D:\\Programs")
                        .desired_width((ui.available_width() - 110.0).max(120.0)),
                );
                if theme::secondary_button(ui, "Muat ulang", !self.prog_busy) {
                    self.load_programs();
                }
                if self.prog_busy {
                    ui.spinner();
                }
            });
            if !self.dest_base.trim().is_empty() && !dest_ok {
                ui.colored_label(theme::DANGER, "Tujuan harus path lokal absolut, mis. D:\\Programs");
            }
            ui.add_space(4.0);
            theme::hint(
                ui,
                "Folder program disalin ke lokasi baru lalu diganti junction di lokasi lama, jadi shortcut dan uninstaller tetap jalan. Tutup programnya dulu. Hanya folder di Program Files / AppData\\Local\\Programs yang ditampilkan; komponen Windows tidak pernah.",
            );
            ui.add_space(10.0);
        });
        let mut action = None;
        theme::card(ui, |ui| {
            if self.programs.is_empty() {
                ui.add_space(12.0);
                ui.label(if self.prog_busy { "Memuat..." } else { "Tidak ada program yang bisa dipindahkan." });
                ui.add_space(12.0);
            }
            for (i, p) in self.programs.iter().enumerate() {
                if i > 0 {
                    theme::divider(ui);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 130.0).max(160.0));
                        ui.horizontal(|ui| {
                            ui.label(&p.name);
                            theme::pill(ui, &sys::fmt_bytes(p.bytes), theme::ACCENT);
                            if p.moved_to.is_some() {
                                theme::pill(ui, "Dipindah", theme::GREEN);
                            }
                        });
                        let loc = match &p.moved_to {
                            Some(t) => format!("{}  ->  {}", p.dir.display(), t.display()),
                            None => p.dir.display().to_string(),
                        };
                        ui.add(egui::Label::new(egui::RichText::new(loc).size(12.0).weak()).truncate());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let blocked = p.needs_admin && !self.admin;
                        if p.moved_to.is_some() {
                            if theme::secondary_button(ui, "Kembalikan", !self.prog_busy && !blocked) {
                                action = Some(Confirm::Revert(i));
                            }
                        } else {
                            let r = ui
                                .add_enabled(
                                    !self.prog_busy && dest_ok && !blocked,
                                    egui::Button::new("Pindahkan").min_size(egui::vec2(0.0, 28.0)),
                                );
                            if blocked {
                                r.on_disabled_hover_text("Butuh Administrator");
                            } else if r.clicked() {
                                action = Some(Confirm::Move(i));
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(a) = action {
            self.confirm = Some(a);
        }
    }

    fn ui_log(&mut self, ui: &mut egui::Ui) {
        if let Some(p) = log_path() {
            theme::hint(ui, format!("File log: {}", p.display()));
            ui.add_space(6.0);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            theme::card(ui, |ui| {
                ui.add_space(8.0);
                for l in &self.log {
                    ui.label(egui::RichText::new(l).monospace());
                }
                ui.add_space(8.0);
            });
        });
    }

    fn ui_sidebar(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        theme::drag_region(ui, egui::Rect::from_min_size(full.min, egui::vec2(full.width(), 56.0)));
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            theme::traffic_lights(ui);
        });
        ui.add_space(22.0);
        let items = [
            (Tab::Cleaner, "Pembersih", "P", egui::Color32::from_rgb(10, 132, 255)),
            (Tab::Memory, "Memori", "M", egui::Color32::from_rgb(48, 176, 199)),
            (Tab::Startup, "Startup", "S", egui::Color32::from_rgb(255, 159, 10)),
            (Tab::Bloat, "Bloatware", "B", egui::Color32::from_rgb(255, 69, 58)),
            (Tab::Move, "Pindah Program", ">", egui::Color32::from_rgb(94, 92, 230)),
            (Tab::Log, "Log", "L", egui::Color32::from_rgb(142, 142, 147)),
        ];
        ui.spacing_mut().item_spacing.y = 3.0;
        for (t, name, glyph, color) in items {
            if theme::nav_item(ui, self.tab == t, color, glyph, name).clicked() {
                self.tab = t;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(16.0);
            if !self.admin {
                let r = ui.add_sized([ui.available_width(), 30.0], egui::Button::new("Jalankan sebagai Admin"));
                if r.clicked() {
                    match sys::relaunch_as_admin() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.log(&format!("Gagal menjalankan ulang sebagai Admin: {e}")),
                    }
                }
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                if self.admin {
                    theme::pill(ui, "Administrator", theme::GREEN);
                } else {
                    theme::pill(ui, "Pengguna biasa", egui::Color32::from_gray(140));
                }
            });
        });
    }

    fn page_header(&self) -> (&'static str, &'static str) {
        match self.tab {
            Tab::Cleaner => ("Pembersih", "Hapus file sementara dan sampah dengan aman."),
            Tab::Memory => ("Memori", "Pantau RAM dan program yang paling boros."),
            Tab::Startup => ("Startup", "Atur program yang berjalan saat Windows menyala."),
            Tab::Bloat => ("Bloatware", "Hapus aplikasi bawaan dan OEM yang tidak dibutuhkan."),
            Tab::Move => ("Pindah Program", "Pindahkan program ke drive lain tanpa merusak shortcut."),
            Tab::Log => ("Log", "Riwayat semua aksi Winoxide."),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();

        // Muat data tab saat pertama dibuka; segarkan memori hanya saat tabnya aktif.
        match self.tab {
            Tab::Memory => {
                let due = self.mem_last.map_or(true, |t| t.elapsed() > Duration::from_millis(1500));
                if due {
                    self.refresh_mem();
                }
                ctx.request_repaint_after(Duration::from_millis(1500));
            }
            Tab::Startup if !self.startup_loaded && !self.startup_busy => self.load_startup(),
            Tab::Bloat if !self.bloat_loaded && !self.bloat_busy => self.load_bloat(),
            Tab::Move if !self.prog_loaded && !self.prog_busy => self.load_programs(),
            _ => {}
        }

        let dark = ctx.style().visuals.dark_mode;
        egui::SidePanel::left("nav")
            .exact_width(220.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::sidebar_bg(dark)).inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| self.ui_sidebar(ui));

        if matches!(self.tab, Tab::Cleaner | Tab::Bloat) {
            egui::TopBottomPanel::bottom("action_bar")
                .frame(
                    egui::Frame::new()
                        .fill(theme::content_bg(dark))
                        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_gray(if dark { 50 } else { 220 })))
                        .inner_margin(egui::Margin::symmetric(28, 12)),
                )
                .show(ctx, |ui| match self.tab {
                    Tab::Cleaner => self.bar_cleaner(ui),
                    _ => self.bar_bloat(ui),
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::content_bg(dark)).inner_margin(egui::Margin::symmetric(28, 0)))
            .show(ctx, |ui| {
                let full = ui.max_rect();
                theme::drag_region(
                    ui,
                    egui::Rect::from_min_size(
                        egui::pos2(full.left() - 28.0, full.top()),
                        egui::vec2(full.width() + 56.0, 80.0),
                    ),
                );
                let (title, sub) = self.page_header();
                theme::page_title(ui, title, sub);
                if self.tab == Tab::Log {
                    self.ui_log(ui);
                } else {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        match self.tab {
                            Tab::Cleaner => self.ui_cleaner(ui),
                            Tab::Memory => self.ui_memory(ui),
                            Tab::Startup => self.ui_startup(ui),
                            Tab::Bloat => self.ui_bloat(ui),
                            Tab::Move => self.ui_move(ui),
                            Tab::Log => {}
                        }
                        ui.add_space(8.0);
                    });
                }
            });

        // Dialog konfirmasi untuk semua aksi destruktif.
        let mut decision = None;
        if let Some(c) = &self.confirm {
            let text = self.confirm_text(c);
            let destructive = matches!(c, Confirm::Clean | Confirm::Kill(_) | Confirm::Bloat);
            let modal = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Konfirmasi").size(18.0).strong());
                ui.add_space(6.0);
                ui.label(text);
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = if destructive {
                        theme::danger(ui, "Lanjutkan", true)
                    } else {
                        theme::primary(ui, "Lanjutkan", true)
                    };
                    if ok {
                        decision = Some(true);
                    }
                    if theme::secondary_button(ui, "Batal", true) {
                        decision = Some(false);
                    }
                });
            });
            if modal.should_close() && decision.is_none() {
                decision = Some(false);
            }
        }
        if let Some(yes) = decision {
            if let Some(c) = self.confirm.take() {
                if yes {
                    match c {
                        Confirm::Clean => self.start_clean(),
                        Confirm::Kill(n) => self.kill(n),
                        Confirm::Bloat => self.start_bloat_remove(),
                        Confirm::Move(i) => self.start_move(i),
                        Confirm::Revert(i) => self.start_revert(i),
                    }
                }
            }
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Winoxide")
            .with_decorations(false)
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Winoxide",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(App::new(cc)))
        }),
    )
}
