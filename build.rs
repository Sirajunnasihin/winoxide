// Menyematkan ikon dan metadata versi ke winoxide.exe (hanya saat build di Windows).
fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/winoxide.ico");
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/winoxide.ico");
        res.set("ProductName", "Winoxide");
        res.set("FileDescription", "Winoxide - utilitas pembersih dan pengoptimal Windows");
        res.set("LegalCopyright", "Winoxide");
        if let Err(e) = res.compile() {
            // Jangan gagalkan build bila rc.exe tidak tersedia; ikon saja yang hilang.
            println!("cargo:warning=Gagal menyematkan ikon/metadata: {e}");
        }
    }
}
