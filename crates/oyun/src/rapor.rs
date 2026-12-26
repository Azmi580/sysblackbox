//! Oyun raporu: takılma anlarını aynı andaki sistem ölçümleriyle eşleştirir.
//!
//! Cümle üretmez. Kanıt her zaman verilir; `Neden` yalnız eşiği aşan ve oturumun geneline göre
//! ayırt edici olan bir ölçü varsa söylenir, yoksa `Bilinmiyor`dur. Saniyelik ortalamalar milisaniyelik
//! takılmanın nedenini kesinleştiremez: `Neden`, takılmaya eşlik eden durum demektir.

use crate::bicim::Ornek;
use crate::istatistik::{istatistik, takilmalar, Istatistik, Takilma, TakilmaAyari};
use crate::izleyici::Kayit;

/// Bir andaki sistem ölçümü; okunamayan değer `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SistemOrnegi {
    /// Ölçümün alındığı Unix zamanı. Yüzdeler bu andan önceki kısa sürenin ortalaması sayılır.
    pub zaman_ms: u64,
    pub cpu_yuzde: Option<f64>,
    pub gpu_yuzde: Option<f64>,
    pub cpu_sicaklik_c: Option<f64>,
    pub gpu_sicaklik_c: Option<f64>,
    pub ram_yuzde: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RaporAyari {
    pub takilma: TakilmaAyari,
    /// Takılmanın bitişinden sonra bu süre içinde alınan ölçümler o anı da kapsar sayılır.
    /// Ölçüm aralığından kısa olmamalı.
    pub eslesme_ms: u64,
    pub ram_dolu_yuzde: f64,
    pub cpu_sicak_c: f64,
    pub gpu_sicak_c: f64,
    pub cpu_dolu_yuzde: f64,
    pub gpu_dolu_yuzde: f64,
    /// Durum, oturumdaki ölçümlerin bu yüzdesinden çoğunda varsa takılmayı açıklamaz:
    /// oyun boyunca %99 çalışan ekran kartı olağandır.
    pub olagan_yuzde: f64,
}

impl Default for RaporAyari {
    fn default() -> Self {
        Self {
            takilma: TakilmaAyari::default(),
            eslesme_ms: 2000,
            ram_dolu_yuzde: 95.0,
            cpu_sicak_c: 95.0,
            gpu_sicak_c: 87.0,
            cpu_dolu_yuzde: 90.0,
            gpu_dolu_yuzde: 97.0,
            olagan_yuzde: 30.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Olcu {
    RamYuzde,
    CpuSicaklikC,
    GpuSicaklikC,
    CpuYuzde,
    GpuYuzde,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kanit {
    pub olcu: Olcu,
    /// Takılma anındaki en yüksek değer.
    pub deger: f64,
    /// Aynı ölçünün oturum ortalaması.
    pub oturum_ort: f64,
}

/// Birden çoğu varsa ilk sıradaki söylenir: bellek ve ısı, dolu görünen işlemcinin kök nedeni olabilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Neden {
    RamDolu,
    CpuSicak,
    GpuSicak,
    CpuDolu,
    GpuDolu,
    Bilinmiyor,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TakilmaKaydi {
    pub takilma: Takilma,
    /// Başlangıcın Unix zamanı; kaydın başlangıcı bilinmiyorsa `None`.
    pub zaman_ms: Option<u64>,
    pub neden: Neden,
    /// O ana denk gelen ölçüm yoksa boş.
    pub kanit: Vec<Kanit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oturum {
    /// Kaydın ilk ve son örneği; oyunun açılıp kapandığı an değildir.
    pub baslangic_ms: Option<u64>,
    pub bitis_ms: Option<u64>,
    pub sure_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rapor {
    pub oyun: Option<String>,
    pub oturum: Oturum,
    pub istatistik: Istatistik,
    pub takilmalar: Vec<TakilmaKaydi>,
    /// Kaydın sonu okuma sınırına takıldı; rapor baştaki bölümü anlatır.
    pub eksik: bool,
}

pub fn oturum(ornekler: &[Ornek], baslangic_ms: Option<u64>) -> Option<Oturum> {
    let ilk = ornekler.first()?;
    let bas = ilk.gecen_ns.saturating_sub((ilk.kare_ms * 1e6) as u64) / 1_000_000;
    let son = ornekler.last()?.gecen_ns / 1_000_000;
    let an = |ms: u64| baslangic_ms.map(|b| b.saturating_add(ms));
    Some(Oturum { baslangic_ms: an(bas), bitis_ms: an(son), sure_ms: son.saturating_sub(bas) })
}

/// Kayıtta örnek yoksa `None`. `sistem` herhangi bir sırada olabilir.
pub fn rapor(kayit: &Kayit, sistem: &[SistemOrnegi], a: &RaporAyari) -> Option<Rapor> {
    let oturum = oturum(&kayit.ornekler, kayit.baslangic_ms)?;
    let mut sistem: Vec<SistemOrnegi> = match (oturum.baslangic_ms, oturum.bitis_ms) {
        (Some(b), Some(s)) => {
            sistem.iter().filter(|o| (b..=s.saturating_add(a.eslesme_ms)).contains(&o.zaman_ms)).copied().collect()
        }
        _ => Vec::new(),
    };
    sistem.sort_by_key(|o| o.zaman_ms);
    let olculer = olculer(&sistem, a);

    let takilmalar = takilmalar(&kayit.ornekler, &a.takilma)
        .into_iter()
        .map(|t| {
            let an = |ns: u64| kayit.baslangic_ms.map(|b| b.saturating_add(ns / 1_000_000));
            let zaman_ms = an(t.baslangic_ns);
            let denk: &[SistemOrnegi] = match (zaman_ms, an(t.bitis_ns)) {
                (Some(b), Some(s)) => {
                    let ilk = sistem.partition_point(|o| o.zaman_ms < b);
                    let son = sistem.partition_point(|o| o.zaman_ms <= s.saturating_add(a.eslesme_ms));
                    &sistem[ilk..son.max(ilk)]
                }
                _ => &[],
            };
            let (neden, kanit) = eslestir(denk, &olculer);
            TakilmaKaydi { takilma: t, zaman_ms, neden, kanit }
        })
        .collect();
    Some(Rapor {
        oyun: kayit.oyun.clone(),
        oturum,
        istatistik: istatistik(&kayit.ornekler)?,
        takilmalar,
        eksik: kayit.sinir_asildi,
    })
}

struct OlcuBilgisi {
    olcu: Olcu,
    neden: Neden,
    al: fn(&SistemOrnegi) -> Option<f64>,
    esik: f64,
    oturum_ort: f64,
    /// Eşik oturumun genelinde aşılmıyor.
    ayirt_edici: bool,
}

fn olculer(sistem: &[SistemOrnegi], a: &RaporAyari) -> Vec<OlcuBilgisi> {
    type Al = fn(&SistemOrnegi) -> Option<f64>;
    let liste: [(Olcu, Neden, Al, f64); 5] = [
        (Olcu::RamYuzde, Neden::RamDolu, |o| o.ram_yuzde, a.ram_dolu_yuzde),
        (Olcu::CpuSicaklikC, Neden::CpuSicak, |o| o.cpu_sicaklik_c, a.cpu_sicak_c),
        (Olcu::GpuSicaklikC, Neden::GpuSicak, |o| o.gpu_sicaklik_c, a.gpu_sicak_c),
        (Olcu::CpuYuzde, Neden::CpuDolu, |o| o.cpu_yuzde, a.cpu_dolu_yuzde),
        (Olcu::GpuYuzde, Neden::GpuDolu, |o| o.gpu_yuzde, a.gpu_dolu_yuzde),
    ];
    liste
        .into_iter()
        .filter_map(|(olcu, neden, al, esik)| {
            let d: Vec<f64> = sistem.iter().filter_map(al).filter(|d| d.is_finite()).collect();
            let n = (!d.is_empty()).then_some(d.len() as f64)?;
            let asan = d.iter().filter(|d| **d >= esik).count() as f64;
            let ayirt_edici = asan * 100.0 / n <= a.olagan_yuzde;
            Some(OlcuBilgisi { olcu, neden, al, esik, oturum_ort: d.iter().sum::<f64>() / n, ayirt_edici })
        })
        .collect()
}

fn eslestir(denk: &[SistemOrnegi], olculer: &[OlcuBilgisi]) -> (Neden, Vec<Kanit>) {
    let mut neden = Neden::Bilinmiyor;
    let mut kanit = Vec::new();
    for o in olculer {
        let Some(deger) = denk.iter().filter_map(o.al).filter(|d| d.is_finite()).reduce(f64::max) else { continue };
        if neden == Neden::Bilinmiyor && o.ayirt_edici && deger >= o.esik {
            neden = o.neden;
        }
        kanit.push(Kanit { olcu: o.olcu, deger, oturum_ort: o.oturum_ort });
    }
    (neden, kanit)
}

#[cfg(test)]
mod testler {
    use super::*;

    const BAS: u64 = 1_800_000_000_000;

    /// 60 saniye, 100 FPS; 30. saniyede 200 ms'lik takılma.
    fn kayit() -> Kayit {
        let mut gecen_ns = 0;
        let ornekler = (0..6000)
            .map(|i| {
                let kare_ms = if i == 3000 { 200.0 } else { 10.0 };
                gecen_ns += (kare_ms * 1e6) as u64;
                Ornek { gecen_ns, kare_ms }
            })
            .collect();
        Kayit { oyun: Some("oyun".into()), ornekler, baslangic_ms: Some(BAS), ..Default::default() }
    }

    fn sistem(degistir: impl Fn(u64, &mut SistemOrnegi)) -> Vec<SistemOrnegi> {
        (1..=60)
            .map(|sn| {
                let mut o = SistemOrnegi {
                    zaman_ms: BAS + sn * 1000,
                    cpu_yuzde: Some(40.0),
                    gpu_yuzde: Some(99.0),
                    cpu_sicaklik_c: Some(70.0),
                    gpu_sicaklik_c: None,
                    ram_yuzde: Some(50.0),
                };
                degistir(sn, &mut o);
                o
            })
            .collect()
    }

    fn tek(s: &[SistemOrnegi]) -> TakilmaKaydi {
        let mut r = rapor(&kayit(), s, &RaporAyari::default()).unwrap();
        assert_eq!(r.takilmalar.len(), 1);
        r.takilmalar.remove(0)
    }

    #[test]
    fn oturum_ve_ozet() {
        let r = rapor(&kayit(), &[], &RaporAyari::default()).unwrap();
        assert_eq!(r.oturum, Oturum { baslangic_ms: Some(BAS), bitis_ms: Some(BAS + 60_190), sure_ms: 60_190 });
        assert_eq!(r.oyun.as_deref(), Some("oyun"));
        assert!(!r.eksik);
        assert_eq!(r.takilmalar[0].zaman_ms, Some(BAS + 30_000));
        assert_eq!(rapor(&Kayit::default(), &[], &RaporAyari::default()), None);
    }

    #[test]
    fn olcum_yoksa_bilinmiyor() {
        let t = tek(&[]);
        assert_eq!((t.neden, t.kanit.len()), (Neden::Bilinmiyor, 0));
        // Yalnız uzak anlarda ölçüm var.
        let t = tek(&sistem(|_, _| ())[..20]);
        assert_eq!((t.neden, t.kanit.len()), (Neden::Bilinmiyor, 0));
    }

    #[test]
    fn hep_dolu_gpu_neden_sayilmaz_ama_kanitta_gorunur() {
        let t = tek(&sistem(|_, _| ()));
        assert_eq!(t.neden, Neden::Bilinmiyor);
        assert!(t.kanit.contains(&Kanit { olcu: Olcu::GpuYuzde, deger: 99.0, oturum_ort: 99.0 }));
        assert!(!t.kanit.iter().any(|k| k.olcu == Olcu::GpuSicaklikC));
    }

    #[test]
    fn o_ana_ozgu_durum_nedendir() {
        // Sıralı olmayan liste de çalışır.
        let mut s = sistem(|sn, o| {
            if sn == 31 {
                o.cpu_yuzde = Some(98.0);
            }
        });
        s.reverse();
        let t = tek(&s);
        assert_eq!(t.neden, Neden::CpuDolu);
        assert_eq!(t.kanit.iter().find(|k| k.olcu == Olcu::CpuYuzde).map(|k| k.deger), Some(98.0));
        let t = tek(&sistem(|sn, o| {
            if sn == 31 {
                (o.cpu_yuzde, o.ram_yuzde) = (Some(98.0), Some(97.0));
            }
        }));
        assert_eq!(t.neden, Neden::RamDolu);
        // Aynı yük başka bir anda ise ilgisizdir.
        let t = tek(&sistem(|sn, o| {
            if sn == 45 || sn == 29 {
                o.cpu_yuzde = Some(98.0);
            }
        }));
        assert_eq!(t.neden, Neden::Bilinmiyor);
    }

    #[test]
    fn gecersiz_deger_yok_sayilir() {
        let t = tek(&sistem(|_, o| (o.cpu_yuzde, o.ram_yuzde) = (Some(f64::NAN), Some(f64::INFINITY))));
        assert_eq!(t.neden, Neden::Bilinmiyor);
        assert!(t.kanit.iter().all(|k| k.deger.is_finite() && k.oturum_ort.is_finite()));
    }

    #[test]
    fn baslangic_bilinmiyorsa_eslesmez() {
        let k = Kayit { baslangic_ms: None, ..kayit() };
        let r = rapor(&k, &sistem(|_, o| o.cpu_yuzde = Some(98.0)), &RaporAyari::default()).unwrap();
        assert_eq!((r.oturum.baslangic_ms, r.oturum.sure_ms), (None, 60_190));
        assert_eq!((r.takilmalar[0].zaman_ms, r.takilmalar[0].neden), (None, Neden::Bilinmiyor));
    }
}
