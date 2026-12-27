//! Ekran kartlarının bulunması. Yalnız kartı uyandırmayan dosyalar okunur: `uevent`, `power/*` ve dizin adları.

use crate::toplayici::metin;
use ortak::kayit::temiz_ad;
use ortak::olcum::{Gpu, GpuEki, GpuSatici};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const EN_UZUN_AD: usize = 64;
const EN_COK_KART: usize = 16;
const PCI_ADLARI: [&str; 2] = ["usr/share/misc/pci.ids", "usr/share/hwdata/pci.ids"];

#[derive(Debug, Clone, PartialEq)]
pub struct Kart {
    /// ör. `0000:00:02.0`
    pub pci: String,
    pub satici: GpuSatici,
    pub surucu: String,
    /// `/sys/class/drm/cardN`
    pub drm: PathBuf,
    /// Kartın PCI klasörü.
    pub aygit: PathBuf,
    pub hwmon: Option<PathBuf>,
    pub paylasimli: bool,
    pub ad: String,
    pub mimari: Option<String>,
    /// `/dev/dri` altındaki adları, ör. `card1`, `renderD128`.
    pub dugumler: Vec<String>,
}

impl Kart {
    /// NVIDIA'nın kendi sürücüsü; değerleri NVML'den gelir. nouveau öbür kartlar gibi okunur.
    pub fn nvml_mi(&self) -> bool {
        self.surucu == "nvidia"
    }

    pub fn uykuda(&self) -> bool {
        uykuda(&self.aygit)
    }

    /// Boşta kalınca kendiliğinden uyuyabilir mi? Ekranı besleyen kart uyuyamaz.
    pub fn uyuyabilir(&self) -> bool {
        let ekran = |g: std::fs::DirEntry| metin(g.path().join("enabled")).is_some_and(|e| e.trim() == "enabled");
        metin(self.aygit.join("power/control")).is_some_and(|k| k.trim() == "auto")
            && !klasor(&self.drm).any(ekran)
    }

    /// Ölçüm değeri olmayan kayıt.
    pub fn bos(&self, uykuda: bool) -> (Gpu, GpuEki) {
        let gpu = Gpu { ad: self.ad.clone(), mimari: self.mimari.clone(), ..Default::default() };
        let ek = GpuEki {
            satici: self.satici,
            paylasimli: self.paylasimli,
            uykuda,
            pci: self.pci.clone(),
            cekirdek_surucusu: Some(self.surucu.clone()),
            ..Default::default()
        };
        (gpu, ek)
    }
}

pub fn uykuda(aygit: &Path) -> bool {
    metin(aygit.join("power/runtime_status")).is_some_and(|d| matches!(d.trim(), "suspended" | "suspending"))
}

/// NVIDIA sürücüsüne bağlı aygıtların PCI klasörleri. Sürücü yüklü değilse boş.
pub fn nvidia_aygitlari(kok: &Path) -> Vec<PathBuf> {
    let pci = |g: &std::fs::DirEntry| g.file_name().to_string_lossy().contains(':');
    klasor(&kok.join("sys/bus/pci/drivers/nvidia")).filter(pci).map(|g| g.path()).collect()
}

pub fn klasor(yol: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(yol).into_iter().flatten().flatten()
}

/// Kart arar; bulduğu adları saklar ki `pci.ids` bir kez okunsun.
pub struct Kesif {
    kok: PathBuf,
    adlar: HashMap<(u16, u16), (String, Option<String>)>,
}

impl Kesif {
    pub fn yeni(kok: &Path) -> Self {
        Kesif { kok: kok.to_owned(), adlar: HashMap::new() }
    }

    /// Önce harici, sonra paylaşımlı; aynı türde PCI adresi sırasında. `cardN` numarası açılışta değişebilir.
    pub fn bul(&mut self) -> Vec<Kart> {
        let mut kartlar: Vec<Kart> = Vec::new();
        for g in klasor(&self.kok.join("sys/class/drm")) {
            let ad = g.file_name();
            let numara = ad.to_str().and_then(|a| a.strip_prefix("card"));
            if !numara.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            if let Some(k) = self.kart(g.path()).filter(|k| !kartlar.iter().any(|v| v.pci == k.pci)) {
                kartlar.push(k);
            }
        }
        kartlar.sort_by(|a, b| (a.paylasimli, &a.pci).cmp(&(b.paylasimli, &b.pci)));
        kartlar.truncate(EN_COK_KART);
        kartlar
    }

    /// Tanınmayan satıcı (sanal makine, sunucu yongası) atlanır.
    fn kart(&mut self, drm: PathBuf) -> Option<Kart> {
        let aygit = drm.join("device");
        let uevent = metin(aygit.join("uevent"))?;
        let al = |ad: &str| uevent.lines().find_map(|s| s.strip_prefix(ad)?.strip_prefix('='));
        let (v, d) = al("PCI_ID")?.split_once(':')?;
        let kimlik = (u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(d, 16).ok()?);
        let satici = match kimlik.0 {
            0x10de => GpuSatici::Nvidia,
            0x1002 => GpuSatici::Amd,
            0x8086 => GpuSatici::Intel,
            _ => return None,
        };
        let pci = al("PCI_SLOT_NAME")?.to_owned();
        let hwmon = klasor(&aygit.join("hwmon")).map(|g| g.path()).min();
        let paylasimli = match satici {
            // İşlemcinin içindeki Intel kart hep ilk PCI yolundadır; harici olan köprü arkasındadır.
            GpuSatici::Intel => pci.starts_with("0000:00:") && !drm.join("lmem_total_bytes").exists(),
            // Çekirdek kuzey köprüsü gerilimini (vddnb) yalnız APU'da verir.
            GpuSatici::Amd => hwmon.as_ref().is_some_and(|h| h.join("in1_input").exists()),
            _ => false,
        };
        let kok = &self.kok;
        let (ad, mimari) = self.adlar.entry(kimlik).or_insert_with(|| kart_adi(kok, satici, kimlik)).clone();
        Some(Kart {
            pci,
            satici,
            surucu: al("DRIVER").map(|s| temiz_ad(s, EN_UZUN_AD)).unwrap_or_default(),
            hwmon,
            paylasimli,
            ad,
            mimari,
            dugumler: klasor(&aygit.join("drm")).filter_map(|g| g.file_name().into_string().ok()).collect(),
            drm,
            aygit,
        })
    }
}

/// `CoffeeLake-H GT2 [UHD Graphics 630]` -> (`Intel UHD Graphics 630`, `CoffeeLake-H GT2`)
fn kart_adi(kok: &Path, satici: GpuSatici, kimlik: (u16, u16)) -> (String, Option<String>) {
    let marka = match satici {
        GpuSatici::Nvidia => "NVIDIA",
        GpuSatici::Amd => "AMD",
        _ => "Intel",
    };
    let Some(ham) = PCI_ADLARI.iter().find_map(|y| pci_adi(&kok.join(y), kimlik)) else {
        return (format!("{marka} [{:04x}:{:04x}]", kimlik.0, kimlik.1), None);
    };
    let (ad, mimari) = match ham.strip_suffix(']').and_then(|h| h.rsplit_once('[')) {
        Some((yonga, urun)) => (urun.trim(), Some(yonga.trim()).filter(|y| !y.is_empty())),
        None => (ham.as_str(), None),
    };
    (temiz_ad(&format!("{marka} {ad}"), EN_UZUN_AD), mimari.map(|m| temiz_ad(m, EN_UZUN_AD)))
}

/// Dosya 1 MB'tan büyüktür; belleğe alınmaz, satır satır aranır.
fn pci_adi(yol: &Path, (satici, aygit): (u16, u16)) -> Option<String> {
    let mut dosya = BufReader::new(std::fs::File::open(yol).ok()?);
    let (satici, aygit) = (format!("{satici:04x}  "), format!("\t{aygit:04x}  "));
    let (mut satir, mut icinde) = (Vec::new(), false);
    loop {
        satir.clear();
        if dosya.read_until(b'\n', &mut satir).ok()? == 0 {
            return None;
        }
        if satir.starts_with(satici.as_bytes()) {
            icinde = true;
        } else if icinde && satir.starts_with(aygit.as_bytes()) {
            return Some(String::from_utf8_lossy(&satir[aygit.len()..]).trim().to_owned());
        } else if icinde && !satir.starts_with(b"\t") && !satir.starts_with(b"#") {
            return None;
        }
    }
}
