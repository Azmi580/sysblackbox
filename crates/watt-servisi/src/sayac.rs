//! powercap güç sayacından ortalama watt. Ham sayaç bu modülden dışarı çıkmaz.

use rustix::time::{clock_gettime, ClockId};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

pub const KOK: &str = "/sys/class/powercap";

/// Ortalama bundan kısa süreden hesaplanmaz (PLATYPUS, CVE-2020-8694).
pub const EN_KISA_ARALIK: Duration = Duration::from_secs(1);
/// Bu kadar geç kalan okumanın ortalaması güncel sayılmaz.
const EN_UZUN_ARALIK: Duration = Duration::from_secs(10);
/// İki saat arasındaki fark bunu aşarsa bilgisayar askıya girmiştir.
const ASKI_PAYI: Duration = Duration::from_millis(100);
/// Tek paket için akla yatkın üst sınır. Sıfırlanan sayaç taşma gibi görünür ve bunu çok aşar.
const PAKET_TAVANI_W: f64 = 2000.0;

/// Açılıştan beri geçen süre. Duvar saati kullanılmaz: ileri geri alınabilir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct An {
    /// Askıda geçen süreyi saymaz.
    pub uyanik: Duration,
    /// Askıda geçen süreyi de sayar.
    pub toplam: Duration,
}

impl An {
    pub fn simdi() -> Self {
        let oku = |saat| Duration::try_from(clock_gettime(saat)).unwrap_or_default();
        An { uyanik: oku(ClockId::Monotonic), toplam: oku(ClockId::Boottime) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Okuma {
    /// Paket alanı yok ya da okunamıyor.
    KaynakYok,
    /// Ortalama için geçerli bir önceki okuma yok.
    Bekle,
    /// Bütün paketlerin toplamı, tam watt.
    Watt(u16),
}

#[derive(Clone, Copy)]
struct Paket {
    enerji_uj: u64,
    /// Sayacın başa döndüğü değer.
    tavan_uj: Option<u64>,
}

type Paketler = BTreeMap<String, Paket>;

#[derive(Default)]
pub struct Sayac {
    onceki: Option<(An, Paketler)>,
}

impl Sayac {
    /// Önceki okumayı unutur; sıradaki okuma yeni başlangıç olur.
    pub fn sifirla(&mut self) {
        self.onceki = None;
    }

    pub fn oku(&mut self, kok: &Path, an: An) -> Okuma {
        if let Some((eski, _)) = &self.onceki {
            if an.uyanik.checked_sub(eski.uyanik).is_some_and(|gecen| gecen < EN_KISA_ARALIK) {
                return Okuma::Bekle;
            }
        }
        let Some(paketler) = paketleri_oku(kok) else {
            self.sifirla();
            return Okuma::KaynakYok;
        };
        let watt = self.onceki.as_ref().and_then(|(eski_an, eski)| ortalama(*eski_an, eski, an, &paketler));
        self.onceki = Some((an, paketler));
        watt.map_or(Okuma::Bekle, Okuma::Watt)
    }
}

/// Paketlerden biri okunamazsa toplam yanıltır; o yüzden hiçbiri verilmez.
fn paketleri_oku(kok: &Path) -> Option<Paketler> {
    let mut paketler = Paketler::new();
    for girdi in fs::read_dir(kok).ok()?.flatten() {
        let Ok(ad) = girdi.file_name().into_string() else { continue };
        // Alt alanlar (intel-rapl:0:0) ve aynı paketi yineleyen intel-rapl-mmio:0 dışarıda kalır.
        let no = ad.strip_prefix("intel-rapl:").unwrap_or_default();
        if no.is_empty() || !no.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let k = girdi.path();
        // psys bütün makineyi ölçer, işlemciyi değil.
        if !fs::read_to_string(k.join("name")).is_ok_and(|m| m.starts_with("package-")) {
            continue;
        }
        let paket = Paket { enerji_uj: sayi(&k.join("energy_uj"))?, tavan_uj: sayi(&k.join("max_energy_range_uj")) };
        paketler.insert(ad, paket);
    }
    (!paketler.is_empty()).then_some(paketler)
}

fn sayi<T: FromStr>(yol: &Path) -> Option<T> {
    fs::read_to_string(yol).ok()?.trim().parse().ok()
}

fn ortalama(eski_an: An, eski: &Paketler, an: An, yeni: &Paketler) -> Option<u16> {
    let gecen = an.uyanik.checked_sub(eski_an.uyanik)?;
    let askida = an.toplam.checked_sub(eski_an.toplam)?.saturating_sub(gecen);
    // Askıda sayaç sıfırlanmış ya da durmuş olabilir.
    if gecen > EN_UZUN_ARALIK || askida > ASKI_PAYI || !eski.keys().eq(yeni.keys()) {
        return None;
    }
    let mut toplam = 0.0;
    for (e, y) in eski.values().zip(yeni.values()) {
        let watt = fark(*e, *y)? as f64 / 1e6 / gecen.as_secs_f64();
        if watt > PAKET_TAVANI_W {
            return None;
        }
        toplam += watt;
    }
    Some(toplam.round() as u16)
}

/// Hiç ilerlemeyen sayaç çalışmıyordur (sanal makinelerde görülür); "0 W" denmez.
fn fark(eski: Paket, yeni: Paket) -> Option<u64> {
    let f = match yeni.enerji_uj.checked_sub(eski.enerji_uj) {
        Some(f) => f,
        None => yeni.tavan_uj?.checked_sub(eski.enerji_uj)?.checked_add(yeni.enerji_uj)?,
    };
    (f > 0).then_some(f)
}
