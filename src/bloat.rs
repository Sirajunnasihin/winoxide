//! Daftar dan penghapus aplikasi bawaan/OEM (paket AppX).
//! Paket sistem dan framework diklasifikasikan `Protected` dan tidak pernah ditawarkan.

use crate::sys;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Recommended,
    Optional,
    Other,
    Protected,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Tier::Recommended => "Aman dihapus (disarankan)",
            Tier::Optional => "Opsional (hati-hati)",
            Tier::Other => "Lainnya (pihak ketiga tak dikenal)",
            Tier::Protected => "Dilindungi",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub full_name: String,
    pub publisher: String,
    pub tier: Tier,
}

const PROTECTED: &[&str] = &[
    "Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.DesktopAppInstaller",
    "Microsoft.VCLibs*", "Microsoft.NET*", "Microsoft.UI.Xaml*", "Microsoft.WindowsAppRuntime*",
    "MicrosoftCorporationII.WindowsAppRuntime*", "Microsoft.Windows.*", "MicrosoftWindows.*",
    "Windows.*", "Microsoft.LockApp*", "Microsoft.SecHealthUI", "Microsoft.AAD.BrokerPlugin",
    "Microsoft.AccountsControl", "Microsoft.CredDialogHost", "Microsoft.WebpImageExtension",
    "Microsoft.HEIFImageExtension", "Microsoft.VP9VideoExtensions", "Microsoft.WebMediaExtensions",
    "Microsoft.RawImageExtension", "Microsoft.HEVCVideoExtension*", "Microsoft.AV1VideoExtension",
    "Microsoft.MPEG2VideoExtension", "Microsoft.MicrosoftEdge*", "Microsoft.WindowsNotepad",
    "Microsoft.WindowsTerminal*",
];

const RECOMMENDED: &[&str] = &[
    "Microsoft.BingNews", "Microsoft.BingWeather", "Microsoft.BingFinance", "Microsoft.BingSports",
    "Microsoft.BingSearch", "Microsoft.GetHelp", "Microsoft.Getstarted",
    "Microsoft.MicrosoftSolitaireCollection", "Microsoft.MicrosoftOfficeHub",
    "Microsoft.Microsoft3DViewer", "Microsoft.MixedReality.Portal", "Microsoft.People",
    "Microsoft.SkypeApp", "Microsoft.WindowsFeedbackHub", "Microsoft.ZuneMusic",
    "Microsoft.ZuneVideo", "Microsoft.549981C3F5F10", "Microsoft.PowerAutomateDesktop",
    "Clipchamp.Clipchamp", "MicrosoftTeams", "MSTeams",
    "king.com.*", "SpotifyAB.*", "Disney.*", "*.Netflix", "BytedancePte.*", "AmazonVideo.*",
    "Facebook.*", "Twitter", "*.Twitter", "*.ROBLOX", "*Duolingo*", "*.Flipboard", "*iHeartRadio*",
    "*Pandora*", "*AdobePhotoshopExpress*", "*Adobe*PhotoshopExpress*",
];

const OPTIONAL: &[&str] = &[
    "Microsoft.YourPhone", "Microsoft.WindowsMaps", "Microsoft.MicrosoftStickyNotes",
    "Microsoft.XboxGamingOverlay", "Microsoft.XboxApp", "Microsoft.GamingApp",
    "Microsoft.WindowsCamera", "Microsoft.WindowsAlarms", "Microsoft.Windows.Photos",
    "Microsoft.Paint", "Microsoft.WindowsSoundRecorder", "Microsoft.ScreenSketch",
    "Microsoft.Office.OneNote", "Microsoft.OutlookForWindows", "Microsoft.Todos",
    "DellInc.*", "AD2F1837.HP*", "E0469640.Lenovo*", "AcerIncorporated.*", "B9ECED6F.ASUS*",
];

fn matches(pattern: &str, name: &str) -> bool {
    let p = pattern.to_lowercase();
    let n = name.to_lowercase();
    let (lead, trail) = (p.starts_with('*'), p.ends_with('*') && p.len() > 1);
    let core = p.trim_matches('*');
    match (lead, trail) {
        (true, true) => n.contains(core),
        (true, false) => n.ends_with(core),
        (false, true) => n.starts_with(core),
        (false, false) => n == p,
    }
}

fn any(list: &[&str], name: &str) -> bool {
    list.iter().any(|p| matches(p, name))
}

/// Protected dicek lebih dulu; paket Microsoft lain yang tak dikenal juga Protected.
/// Paket opsional dicek sebelum Recommended hanya bila tidak bentrok (daftar tidak tumpang tindih).
pub fn classify(name: &str, publisher: &str) -> Tier {
    // Paket yang sengaja ada di daftar Optional/Recommended lebih spesifik daripada
    // pola luas di Protected (mis. Microsoft.Windows.Photos vs Microsoft.Windows.*).
    if OPTIONAL.iter().any(|p| !p.contains('*') && matches(p, name)) {
        return Tier::Optional;
    }
    if any(PROTECTED, name) {
        return Tier::Protected;
    }
    if any(RECOMMENDED, name) {
        return Tier::Recommended;
    }
    if any(OPTIONAL, name) {
        return Tier::Optional;
    }
    let ms = name.starts_with("Microsoft") || name.starts_with("Windows")
        || publisher.to_lowercase().contains("cn=microsoft");
    if ms { Tier::Protected } else { Tier::Other }
}

/// Hanya karakter aman yang boleh masuk ke skrip PowerShell.
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '~' | '-'))
}

/// Parse keluaran `ConvertTo-Json`: kosong, satu objek, atau array.
pub fn parse_packages(json: &str) -> Result<Vec<Package>, String> {
    let t = json.trim();
    if t.is_empty() {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_str(t).map_err(|e| format!("JSON tidak valid: {e}"))?;
    let items = match v {
        Value::Array(a) => a,
        Value::Object(_) => vec![v],
        Value::Null => Vec::new(),
        _ => return Err("Format keluaran tidak dikenal".into()),
    };
    let s = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut out = Vec::new();
    for o in &items {
        let (name, full_name, publisher) = (s(o, "Name"), s(o, "PackageFullName"), s(o, "Publisher"));
        if name.is_empty() || full_name.is_empty() {
            continue;
        }
        let tier = classify(&name, &publisher);
        out.push(Package { name, full_name, publisher, tier });
    }
    Ok(out)
}

/// Daftar paket yang boleh ditampilkan (tanpa Protected), urut per tier lalu nama.
pub fn list() -> Result<Vec<Package>, String> {
    let json = sys::powershell(
        "Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable } | \
         Select-Object Name,PackageFullName,Publisher,SignatureKind | ConvertTo-Json -Compress",
    )?;
    let mut v: Vec<Package> = parse_packages(&json)?
        .into_iter()
        .filter(|p| p.tier != Tier::Protected)
        .collect();
    v.sort_by(|a, b| a.tier.cmp(&b.tier).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(v)
}

/// Hapus satu paket. `provisioned` (butuh Admin) juga mencabut paket dari image
/// supaya tidak kembali untuk akun baru.
pub fn remove(p: &Package, provisioned: bool) -> Result<(), String> {
    if p.tier == Tier::Protected {
        return Err(format!("{} dilindungi dan tidak boleh dihapus", p.name));
    }
    if !valid_id(&p.full_name) || !valid_id(&p.name) {
        return Err(format!("Nama paket tidak aman: {}", p.name));
    }
    sys::powershell(&format!(
        "Remove-AppxPackage -Package {} -ErrorAction Stop",
        sys::ps_quote(&p.full_name)
    ))?;
    if provisioned {
        sys::powershell(&format!(
            "Get-AppxProvisionedPackage -Online | Where-Object {{ $_.DisplayName -eq {} }} | \
             Remove-AppxProvisionedPackage -Online -ErrorAction Stop",
            sys::ps_quote(&p.name)
        ))
        .map_err(|e| format!("Paket dihapus, tetapi pencabutan provisioned gagal: {e}"))?;
    }
    Ok(())
}

pub fn create_restore_point() -> Result<(), String> {
    sys::powershell(
        "Checkpoint-Computer -Description 'Winoxide' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop",
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(classify("Microsoft.BingNews", ""), Tier::Recommended);
        assert_eq!(classify("king.com.CandyCrushSaga", ""), Tier::Recommended);
        assert_eq!(classify("4DF9E0F8.Netflix", ""), Tier::Recommended);
        assert_eq!(classify("Microsoft.YourPhone", ""), Tier::Optional);
        assert_eq!(classify("Microsoft.Windows.Photos", ""), Tier::Optional);
        assert_eq!(classify("DellInc.DellSupportAssist", ""), Tier::Optional);
        assert_eq!(classify("Microsoft.WindowsStore", ""), Tier::Protected);
        assert_eq!(classify("Microsoft.VCLibs.140.00", ""), Tier::Protected);
        assert_eq!(classify("MicrosoftWindows.Client.CBS", ""), Tier::Protected);
        assert_eq!(classify("Microsoft.Windows.ShellExperienceHost", ""), Tier::Protected);
        assert_eq!(classify("Microsoft.SomethingNew", "CN=Microsoft"), Tier::Protected);
        assert_eq!(classify("Foo.Bar", "CN=Foo"), Tier::Other);
    }

    #[test]
    fn json_shapes() {
        assert!(parse_packages("").unwrap().is_empty());
        let one = r#"{"Name":"Microsoft.BingNews","PackageFullName":"Microsoft.BingNews_1.0_x64__8wekyb3d8bbwe","Publisher":"CN=Microsoft","SignatureKind":3}"#;
        assert_eq!(parse_packages(one).unwrap().len(), 1);
        let arr = format!("[{one},{one}]");
        assert_eq!(parse_packages(&arr).unwrap().len(), 2);
        assert!(parse_packages("garbage").is_err());
    }

    #[test]
    fn id_validation_and_protection() {
        assert!(valid_id("Microsoft.BingNews_1.0_x64__8wekyb3d8bbwe"));
        assert!(!valid_id("a'; Remove-Item C:\\ #"));
        assert!(!valid_id(""));
        let p = Package {
            name: "Microsoft.WindowsStore".into(),
            full_name: "x".into(),
            publisher: String::new(),
            tier: Tier::Protected,
        };
        assert!(remove(&p, false).is_err());
    }
}
