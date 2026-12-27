//! Kullanıcıya gösterilecek kurulum ve başlatma bilgisi. Hiçbir şey kurmaz, oyun başlatmaz.
//!
//! Ayar `MANGOHUD_CONFIG` ile verilir. `read_cfg` başta durur ki kullanıcının kendi MangoHud ayarı da okunsun;
//! ortam değişkenindeki değerler onu ezer (`src/overlay_params.cpp`).
//!
//! Kullanıcının ayarında `no_display` varsa 0.7.2 ve sonrasında `autostart_log` çalışmaz: sayaç gösterge
//! güncellenirken işler (`src/overlay.cpp`). O durumda kayıt oyunda Sol Shift+F2 ile başlatılmalı.

use std::ffi::OsStr;
use std::fmt;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Örnekleri anında dosyaya yazan ilk sürüm; öncekiler kayıt bitince yazar.
pub const CANLI_ICIN_EN_AZ: Surum = Surum(0, 6, 9);

/// Resmî indirme sayfası.
pub const RELEASES: &str = "https://github.com/flightlessmango/MangoHud/releases";

/// Resmî indirmelerden bu sistemde çalışanı; `None` ise en yenisi olur. `os_release`: `/etc/os-release` metni.
///
/// 0.8.2 - 0.8.4 glibc 2.38 ister, 22.04 ve öncesinde yoktur. 0.8.1, 22.04'te vkcube ve glmark2'yi
/// çıkışta çökertti; 0.7.2 birer denemede temiz kapandı. Az denendi.
pub fn onerilen_surum(os_release: &str) -> Option<Surum> {
    // Mint, Pop!_OS gibi türevler de Ubuntu tabanını bu alanda yazar.
    let taban = os_release.lines().find_map(|s| s.strip_prefix("UBUNTU_CODENAME="))?;
    matches!(taban.trim().trim_matches('"'), "focal" | "jammy").then_some(Surum(0, 7, 2))
}

/// MangoHud ayarı 256 baytlık sabit diziye sınır denetimi olmadan kopyalar; uzun yol oyunu çökertebilir.
const EN_UZUN_DEGER: usize = 250;
const KOMUT_SURESI: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Surum(pub u32, pub u32, pub u32);

impl fmt::Display for Surum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Surum {
    /// `v0.8.1`, `0.6.9-1`, `1:0.8.1-1build2`, `v0.7.2-4-gabc`. Satırda başka söz varsa `None`:
    /// 0.7.0 öncesinin `mangohud --version` çıktısı `env (GNU coreutils) 8.32` olur.
    pub fn coz(metin: &str) -> Option<Self> {
        let s = metin.trim();
        let s = s.split_once(':').map_or(s, |(_, s)| s);
        let s = s.strip_prefix('v').unwrap_or(s);
        if s.is_empty() || s.contains(char::is_whitespace) {
            return None;
        }
        let mut p = s.split(['-', '+', '~']).next()?.split('.').map(|p| p.parse().ok());
        Some(Self(p.next()??, p.next()??, p.next()??))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MangoHud {
    Yok,
    /// Kurulu ama sürümü öğrenilemedi. 0.7.0 öncesi, paket dışı kurulumda sürümünü söylemez.
    SurumBilinmiyor,
    /// FPS'i yalnız kayıt bittikten sonra verebilir.
    CanliYok(Surum),
    Uygun(Surum),
}

impl MangoHud {
    pub fn surumden(s: Option<Surum>) -> Self {
        match s {
            None => Self::SurumBilinmiyor,
            Some(s) if s < CANLI_ICIN_EN_AZ => Self::CanliYok(s),
            Some(s) => Self::Uygun(s),
        }
    }
}

/// `PATH` değerinde `mangohud` komutu. Göreli klasörlere bakılmaz.
pub fn mangohud_bul(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path).filter(|k| k.is_absolute()).map(|k| k.join("mangohud")).find(|y| {
        std::fs::metadata(y).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

/// Komutu ve sürümünü arar. `dpkg-query` ve `mangohud --version` çalıştırır, birkaç saniye sürebilir;
/// arayüz iş parçacığında çağrılmamalı.
pub fn mangohud_durumu() -> MangoHud {
    let Some(yol) = std::env::var_os("PATH").and_then(|p| mangohud_bul(&p)) else { return MangoHud::Yok };
    let paketten = || {
        let dpkg = Path::new("/usr/bin/dpkg-query");
        yol.starts_with("/usr/bin").then(|| cikti(dpkg, &["-W", "-f=${Version}", "mangohud"])).flatten()
    };
    // Önce komuta sorulur: Releases kurulumu depo paketinin dosyalarını ezer, paket kaydı eski sürümde kalır.
    let surum = Surum::coz(&cikti(&yol, &["--version"]).unwrap_or_default()).or_else(|| Surum::coz(&paketten()?));
    MangoHud::surumden(surum)
}

/// Başarıyla biten komutun çıktısı; süresinde bitmezse durdurulur.
fn cikti(komut: &Path, argumanlar: &[&str]) -> Option<String> {
    let mut surec = Command::new(komut)
        .args(argumanlar)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let bas = Instant::now();
    let durum = loop {
        match surec.try_wait() {
            Ok(Some(d)) => break d,
            Ok(None) if bas.elapsed() < KOMUT_SURESI => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = surec.kill();
                let _ = surec.wait();
                return None;
            }
        }
    };
    let mut metin = String::new();
    surec.stdout.take()?.take(4096).read_to_string(&mut metin).ok()?;
    durum.success().then_some(metin)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YolHatasi {
    MutlakDegil,
    /// Ters bölü, denetim karakteri, UTF-8 dışı bayt ya da sonda boşluk: MangoHud bunları bozar.
    GecersizKarakter,
    CokUzun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baslatma {
    /// `MANGOHUD_CONFIG` değişkeninin ham değeri; kabuk için kaçırılmamıştır.
    pub ayar: String,
}

impl Baslatma {
    /// Her kareyi `klasor`e yazan ayar. Klasör önceden var olmalı, MangoHud oluşturmaz.
    /// `gecikme_sn`: oyun açıldıktan sonra kaydın başlaması; 0 kapalı demek olduğundan en az 1'dir.
    pub fn yeni(klasor: &Path, gecikme_sn: u32) -> Result<Self, YolHatasi> {
        if !klasor.is_absolute() {
            return Err(YolHatasi::MutlakDegil);
        }
        let yol = klasor.to_str().ok_or(YolHatasi::GecersizKarakter)?;
        if yol.contains(|c: char| c == '\\' || c.is_control()) || yol.ends_with(char::is_whitespace) {
            return Err(YolHatasi::GecersizKarakter);
        }
        if yol.len() > EN_UZUN_DEGER {
            return Err(YolHatasi::CokUzun);
        }
        let mut kacmis = String::with_capacity(yol.len());
        for c in yol.chars() {
            if matches!(c, ',' | ':' | ';' | '=') {
                kacmis.push('\\');
            }
            kacmis.push(c);
        }
        let gecikme = gecikme_sn.max(1);
        Ok(Self { ayar: format!("read_cfg,output_folder={kacmis},autostart_log={gecikme},log_interval=0") })
    }

    /// Oyunu `mangohud` komutu olmadan başlatanlar için. `MANGOHUD=1` yalnız Vulkan oyunlarında yeter.
    pub fn ortam(&self) -> [(&'static str, &str); 2] {
        [("MANGOHUD", "1"), ("MANGOHUD_CONFIG", &self.ayar)]
    }

    /// Uçbirime yapıştırılacak komut. `oyun` boşsa kullanıcının oyun komutunu ekleyeceği önek.
    pub fn kabuk(&self, oyun: &[&str]) -> String {
        let mut k = format!("MANGOHUD_CONFIG={} mangohud", kabuk_kacisi(&self.ayar));
        for a in oyun {
            k.push(' ');
            k.push_str(&kabuk_kacisi(a));
        }
        k
    }

    /// Steam'de oyunun başlatma seçenekleri. Klasör adında `%` varsa Steam'in değişkenleriyle karışacağından `None`.
    pub fn steam(&self) -> Option<String> {
        (!self.ayar.contains('%')).then(|| format!("{} %command%", self.kabuk(&[])))
    }
}

/// POSIX kabuğunda tek sözcük olarak okunan metin.
pub fn kabuk_kacisi(s: &str) -> String {
    let duz = |c: char| c.is_ascii_alphanumeric() || "/._-+,@".contains(c);
    if !s.is_empty() && s.chars().all(duz) {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::deneme::GeciciKlasor;

    #[test]
    fn surum_cozme() {
        for (metin, s) in [
            ("v0.8.1\n", Surum(0, 8, 1)),
            ("0.6.5-1", Surum(0, 6, 5)),
            ("1:0.6.9-1build2", Surum(0, 6, 9)),
            ("v0.7.2-4-gabc", Surum(0, 7, 2)),
            ("0.8.1+dfsg-1~22.04", Surum(0, 8, 1)),
        ] {
            assert_eq!(Surum::coz(metin), Some(s), "{metin}");
        }
        for metin in ["", "env (GNU coreutils) 8.32\nCopyright", "8.32", "v", "a.b.c", "0.6.99999999999"] {
            assert_eq!(Surum::coz(metin), None, "{metin}");
        }
    }

    #[test]
    fn eski_ubuntuya_calisan_surum_onerilir() {
        let os = |ad: &str| format!("NAME=\"Ubuntu\"\nID=ubuntu\nUBUNTU_CODENAME={ad}\n");
        for ad in ["jammy", "focal", "\"jammy\""] {
            assert_eq!(onerilen_surum(&os(ad)), Some(Surum(0, 7, 2)), "{ad}");
        }
        assert_eq!(onerilen_surum(&os("noble")), None);
        assert_eq!(onerilen_surum("ID=debian\n"), None);
        assert!(MangoHud::surumden(onerilen_surum(&os("jammy"))) == MangoHud::Uygun(Surum(0, 7, 2)));
    }

    #[test]
    fn surum_yeterliligi() {
        assert_eq!(MangoHud::surumden(Some(Surum(0, 6, 8))), MangoHud::CanliYok(Surum(0, 6, 8)));
        assert_eq!(MangoHud::surumden(Some(Surum(0, 6, 9))), MangoHud::Uygun(Surum(0, 6, 9)));
        assert_eq!(MangoHud::surumden(Some(Surum(0, 10, 0))), MangoHud::Uygun(Surum(0, 10, 0)));
        assert_eq!(MangoHud::surumden(None), MangoHud::SurumBilinmiyor);
    }

    #[test]
    fn komut_aranir_ve_surumu_okunur() {
        let k = GeciciKlasor::yeni();
        assert_eq!(mangohud_bul(k.yol().as_os_str()), None);
        let yol = k.yaz("mangohud", "#!/bin/sh\necho v0.8.1\n");
        assert_eq!(mangohud_bul(k.yol().as_os_str()), None, "çalıştırılamayan dosya");
        std::fs::set_permissions(&yol, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([Path::new("."), Path::new("/yok"), k.yol()]).unwrap();
        assert_eq!(mangohud_bul(&path), Some(yol));
        // Betik doğrudan çalıştırılmaz: paralel testte "Text file busy" verebilir.
        let sh = Path::new("/bin/sh");
        assert_eq!(cikti(sh, &["-c", "echo v0.8.1"]).as_deref(), Some("v0.8.1\n"));
        assert_eq!(cikti(sh, &["-c", "echo v0.8.1; exit 1"]), None);
        assert_eq!(cikti(Path::new("/yok/komut"), &[]), None);
        let bas = Instant::now();
        assert_eq!(cikti(Path::new("/bin/sleep"), &["30"]), None);
        assert!(bas.elapsed() < Duration::from_secs(15));
    }

    /// MangoHud `parse_string` işlevinin karşılığı.
    fn mangohud_gibi_coz(s: &str) -> Vec<(String, String)> {
        let ayrac = |b: u8| matches!(b, b',' | b':' | b';' | b'=');
        let b = s.as_bytes();
        let (mut i, mut v) = (0, Vec::new());
        while i < b.len() {
            let (mut ad, mut deger) = (Vec::new(), Vec::new());
            while i < b.len() && !ayrac(b[i]) {
                ad.push(b[i]);
                i += 1;
            }
            if b.get(i) == Some(&b'=') {
                i += 1;
                while i < b.len() && !ayrac(b[i]) {
                    if b[i] == b'\\' && b.get(i + 1).is_some_and(|c| ayrac(*c)) {
                        i += 1;
                    }
                    deger.push(b[i]);
                    i += 1;
                }
            } else {
                deger.push(b'1');
            }
            i += 1;
            v.push((String::from_utf8(ad).unwrap(), String::from_utf8(deger).unwrap()));
        }
        v
    }

    #[test]
    fn klasor_kabuktan_ve_mangohuddan_aynen_gecer() {
        for klasor in ["/a/b", "/ev/Oyun Kayıtları", "/a'b\"c$HOME`id`;rm -rf x,y=z:w", "/a/*?[x]!#&|<>()"] {
            let b = Baslatma::yeni(Path::new(klasor), 0).unwrap();
            let bekle = [("read_cfg", "1"), ("output_folder", klasor), ("autostart_log", "1"), ("log_interval", "0")];
            let bekle: Vec<_> = bekle.iter().map(|(a, d)| (a.to_string(), d.to_string())).collect();
            assert_eq!(mangohud_gibi_coz(&b.ayar), bekle);
            // Gerçek kabuk: `mangohud` yerine değişkeni ve argümanı yazan işlev.
            let betik = format!(r#"mangohud() {{ printf '%s|%s' "$MANGOHUD_CONFIG" "$1"; }}; {}"#, b.kabuk(&["./oy'un $(id)"]));
            let c = cikti(Path::new("/bin/sh"), &["-c", &betik]).unwrap();
            assert_eq!(c, format!("{}|./oy'un $(id)", b.ayar));
        }
    }

    #[test]
    fn steam_ve_ortam() {
        let b = Baslatma::yeni(Path::new("/k"), 5).unwrap();
        let ayar = "read_cfg,output_folder=/k,autostart_log=5,log_interval=0";
        assert_eq!(b.steam().unwrap(), format!("MANGOHUD_CONFIG='{ayar}' mangohud %command%"));
        assert_eq!(b.ortam(), [("MANGOHUD", "1"), ("MANGOHUD_CONFIG", ayar)]);
        assert_eq!(Baslatma::yeni(Path::new("/%command%"), 1).unwrap().steam(), None);
        assert_eq!(kabuk_kacisi(""), "''");
    }

    #[test]
    fn uygunsuz_klasor() {
        let h = |s: &str| Baslatma::yeni(Path::new(s), 1).unwrap_err();
        assert_eq!(h("goreli"), YolHatasi::MutlakDegil);
        for s in ["/a\\b", "/a\nb", "/a "] {
            assert_eq!(h(s), YolHatasi::GecersizKarakter);
        }
        assert_eq!(h(&format!("/{}", "a".repeat(300))), YolHatasi::CokUzun);
    }
}
