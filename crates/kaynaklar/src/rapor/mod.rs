//! Sistem raporu: donanım, sürücü ve son ölçümün özeti.
//!
//! Kullanıcı adı, makine adı, ev yolu, seri numarası, UUID, ağ adresi ve bağlama yolu hiç okunmaz.
//! Bu yüzden `/proc/version` (derleyen kişinin adı), disk modeli ve PCI adresi de alınmaz.

mod donanim;
mod markdown;

pub use markdown::{markdown, Basliklar};

use crate::metin;
use ortak::kayit::temiz_ad;
use ortak::olcum::AjanOlcumu;
use std::path::Path;

const EN_UZUN_METIN: usize = 128;
const EN_COK_PROGRAM: usize = 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SistemRaporu {
    pub dagitim: Option<String>,
    pub cekirdek: Option<String>,
    pub oturum: Option<Oturum>,
    pub masaustu: Option<String>,
    pub cpu: Option<String>,
    pub mantiksal_islemci: Option<usize>,
    pub gpular: Vec<EkranKarti>,
    /// Bayt.
    pub ram: Option<u64>,
    pub takas: Option<u64>,
    pub diskler: Vec<RaporDiski>,
    pub olcum: Option<SonOlcum>,
    /// Çağıran açıkça vermedikçe boştur.
    pub programlar: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Oturum {
    X11,
    Wayland,
    Konsol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EkranKarti {
    /// Ad listesinde yoksa `10de:1f91` gibi üretici ve model numarası.
    pub ad: String,
    pub surucu: Option<String>,
    /// Çekirdekle gelen sürücülerin ayrı sürümü yoktur.
    pub surucu_surumu: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskTuru {
    Nvme,
    Ssd,
    Hdd,
    /// SD kart ve eMMC.
    Kart,
    Cikarilabilir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaporDiski {
    pub tur: DiskTuru,
    pub boyut: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SonOlcum {
    pub cpu_yuzde: f32,
    pub cpu_sicaklik_c: Option<f32>,
    pub ram_kullanilan: u64,
    pub takas_kullanilan: u64,
    pub gpular: Vec<GpuOlcumu>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpuOlcumu {
    pub kullanim_yuzde: Option<u32>,
    pub sicaklik_c: Option<u32>,
    pub vram_kullanilan: Option<u64>,
}

impl From<&AjanOlcumu> for SonOlcum {
    fn from(a: &AjanOlcumu) -> Self {
        let o = &a.olcum;
        SonOlcum {
            cpu_yuzde: o.cpu.kullanim_yuzde,
            cpu_sicaklik_c: o.cpu.sicaklik_c,
            ram_kullanilan: o.bellek.kullanilan,
            takas_kullanilan: o.bellek.takas_kullanilan,
            gpular: o
                .gpular
                .iter()
                .map(|g| GpuOlcumu {
                    kullanim_yuzde: g.kullanim_yuzde,
                    sicaklik_c: g.sicaklik_c,
                    vram_kullanilan: g.vram_kullanilan,
                })
                .collect(),
        }
    }
}

/// Rapora giren iki ortam değişkeni; başkası okunmaz.
#[derive(Debug, Clone, Default)]
pub struct Ortam {
    pub oturum_turu: Option<String>,
    pub masaustu: Option<String>,
}

impl Ortam {
    pub fn surecten() -> Self {
        let al = |ad| std::env::var(ad).ok();
        Ortam { oturum_turu: al("XDG_SESSION_TYPE"), masaustu: al("XDG_CURRENT_DESKTOP") }
    }
}

impl SistemRaporu {
    /// `kok` gerçek sistemde `/`. Son ölçüm ve programlar boş gelir.
    pub fn topla(kok: &Path, ortam: &Ortam) -> Self {
        let cpuinfo = metin(&kok.join("proc/cpuinfo")).unwrap_or_default();
        let meminfo = metin(&kok.join("proc/meminfo")).unwrap_or_default();
        SistemRaporu {
            dagitim: metin(&kok.join("etc/os-release")).and_then(|m| dagitim_ayristir(&m)),
            cekirdek: metin(&kok.join("proc/sys/kernel/osrelease")).and_then(|c| kisa_metin(&c)),
            oturum: ortam.oturum_turu.as_deref().and_then(oturum_coz),
            masaustu: ortam.masaustu.as_deref().and_then(kisa_metin),
            cpu: cpu_modeli(&cpuinfo),
            mantiksal_islemci: donanim::islemci_sayisi(kok),
            gpular: donanim::ekran_kartlari(kok),
            ram: meminfo_bayt(&meminfo, "MemTotal:"),
            takas: meminfo_bayt(&meminfo, "SwapTotal:"),
            diskler: donanim::diskler(kok),
            olcum: None,
            programlar: Vec::new(),
        }
    }

    pub fn olcumle(mut self, olcum: &AjanOlcumu) -> Self {
        self.olcum = Some(olcum.into());
        self
    }

    /// Yalnız kullanıcı isterse çağrılır. Yol verilse de son parçası alınır.
    pub fn programlarla(mut self, adlar: &[String]) -> Self {
        let kisa = |a: &String| kisa_metin(a.rsplit('/').next().unwrap_or_default());
        self.programlar = adlar.iter().filter_map(kisa).take(EN_COK_PROGRAM).collect();
        self
    }
}

/// Denetim karakterleri atılmış, kısaltılmış metin; boşsa `None`.
fn kisa_metin(s: &str) -> Option<String> {
    let s = temiz_ad(s.trim(), EN_UZUN_METIN);
    (!s.is_empty()).then_some(s)
}

fn dagitim_ayristir(m: &str) -> Option<String> {
    let al = |anahtar: &str| {
        let deger = m.lines().find_map(|s| s.strip_prefix(anahtar)?.strip_prefix('='))?;
        kisa_metin(deger.trim().trim_matches(['"', '\'']))
    };
    al("PRETTY_NAME").or_else(|| {
        let ad = al("NAME")?;
        Some(al("VERSION_ID").map_or(ad.clone(), |s| format!("{ad} {s}")))
    })
}

fn oturum_coz(s: &str) -> Option<Oturum> {
    match s {
        "x11" => Some(Oturum::X11),
        "wayland" => Some(Oturum::Wayland),
        "tty" => Some(Oturum::Konsol),
        _ => None,
    }
}

/// ARM işlemcilerde bu satır bulunmaz.
fn cpu_modeli(cpuinfo: &str) -> Option<String> {
    let satir = cpuinfo.lines().find(|s| s.starts_with("model name"))?;
    kisa_metin(satir.split_once(':')?.1)
}

fn meminfo_bayt(m: &str, anahtar: &str) -> Option<u64> {
    let deger = m.lines().find_map(|s| s.strip_prefix(anahtar))?;
    deger.split_whitespace().next()?.parse::<u64>().ok()?.checked_mul(1024)
}

#[cfg(test)]
mod testler;
