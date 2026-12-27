//! FPS istatistikleri. Hepsi kare süresinden hesaplanır; dosyadaki `fps` sütunu kullanılmaz.
//!
//! - **Ortalama FPS:** kare sayısı / toplam kare süresi. Anlık FPS'lerin ortalaması değildir.
//! - **%1 low:** en yavaş %1'lik kare diliminin ortalama süresinin FPS karşılığı. %0,1 low aynısının binde biri.
//!   MangoHud'un gösterdiği değer sürüme göre değişir (0.7.2'den beri HUD'da dilimin sınırındaki tek kare),
//!   bu yüzden birebir tutmayabilir.
//!
//! `log_interval = 0` iken her kare kayıttadır ve sonuç kesindir. `log_interval > 0` iken yalnız belirli
//! aralıklarla son kare yazılır: uzun kareler örneğe daha sık denk gelir, kısa takılmalar kaçabilir. Bu
//! durumda her örnek temsil ettiği kare sayısıyla (1 / süre) tartılır ve sonuç yaklaşıktır (`Yontem::Ornekleme`).

use crate::bicim::Ornek;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Yontem {
    HerKare,
    /// Sonuçlar yaklaşık.
    Ornekleme,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Istatistik {
    pub yontem: Yontem,
    pub ornek_sayisi: usize,
    pub ort_fps: f64,
    /// 100 örnekten azsa `None`.
    pub dusuk_yuzde_1: Option<f64>,
    /// 1000 örnekten azsa `None`.
    pub dusuk_binde_1: Option<f64>,
    pub medyan_kare_ms: f64,
    pub en_uzun_kare_ms: f64,
}

/// Ardışık iki örneğin arası ikincinin kare süresi kadarsa arada kayıp kare yoktur.
/// Çiftlerin en az %90'ı böyleyse her kare yazılmıştır.
pub fn yontem(ornekler: &[Ornek]) -> Yontem {
    let uyan = ornekler
        .windows(2)
        .filter(|c| {
            let ara = c[1].gecen_ns.saturating_sub(c[0].gecen_ns) as f64 / 1e6;
            (ara - c[1].kare_ms).abs() <= (c[1].kare_ms * 0.1).max(0.5)
        })
        .count();
    let cift = ornekler.len().saturating_sub(1);
    if cift > 0 && uyan * 10 >= cift * 9 { Yontem::HerKare } else { Yontem::Ornekleme }
}

pub fn istatistik(ornekler: &[Ornek]) -> Option<Istatistik> {
    let yontem = yontem(ornekler);
    let mut sureler: Vec<f64> = ornekler.iter().map(|o| o.kare_ms).collect();
    sureler.sort_by(|a, b| b.total_cmp(a));
    let agirlik = |ms: f64| if yontem == Yontem::HerKare { 1.0 } else { 1.0 / ms };
    let toplam: f64 = sureler.iter().map(|s| agirlik(*s)).sum();
    // En yavaş `pay`lık dilim; sınıra denk gelen kare dilime düştüğü kadar sayılır.
    let en_yavas_fps = |pay: f64| {
        let hedef = toplam * pay;
        let (mut kare, mut sure) = (0.0, 0.0);
        for s in &sureler {
            let a = agirlik(*s).min(hedef - kare);
            if a <= 0.0 {
                break;
            }
            kare += a;
            sure += a * s;
        }
        1000.0 * kare / sure
    };
    let n = sureler.len();
    Some(Istatistik {
        yontem,
        ornek_sayisi: n,
        en_uzun_kare_ms: *sureler.first()?,
        medyan_kare_ms: sureler[n / 2],
        ort_fps: en_yavas_fps(1.0),
        dusuk_yuzde_1: (n >= 100).then(|| en_yavas_fps(0.01)),
        dusuk_binde_1: (n >= 1000).then(|| en_yavas_fps(0.001)),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct TakilmaAyari {
    /// Kare, çevresindeki karelerin medyanının en az bu kadar katı sürmeli.
    pub medyan_kati: f64,
    /// Ve medyandan en az bu kadar uzun olmalı: 300 FPS'te 3 ms yerine 9 ms süren kare hissedilmez.
    pub en_az_fark_ms: f64,
    /// Medyanın alındığı, kareyi ortalayan pencere (3-1001). Menü ile oyun arasındaki FPS farkı
    /// takılma sayılmasın diye bütün oturumun medyanı kullanılmaz.
    pub pencere_kare: usize,
    /// Araları bundan kısa takılmalar tek olaydır.
    pub birlestirme_ms: f64,
}

impl Default for TakilmaAyari {
    fn default() -> Self {
        Self { medyan_kati: 2.5, en_az_fark_ms: 15.0, pencere_kare: 121, birlestirme_ms: 250.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Takilma {
    /// Uzun karenin başladığı an, kaydın başından beri.
    pub baslangic_ns: u64,
    pub bitis_ns: u64,
    pub en_uzun_kare_ms: f64,
    /// En uzun karenin çevresindeki medyan.
    pub medyan_ms: f64,
    /// Olaydaki uzun kare sayısı.
    pub kare_sayisi: u32,
}

/// Zaman sırasındaki örneklerde takılma olayları.
pub fn takilmalar(ornekler: &[Ornek], a: &TakilmaAyari) -> Vec<Takilma> {
    let yari = a.pencere_kare.clamp(3, 1001) / 2;
    let mut sirali: Vec<f64> = Vec::with_capacity(2 * yari + 1);
    let yer = |v: &[f64], ms: f64| v.partition_point(|x| x.total_cmp(&ms).is_lt());
    for o in ornekler.iter().take(yari) {
        sirali.insert(yer(&sirali, o.kare_ms), o.kare_ms);
    }
    let mut olaylar: Vec<Takilma> = Vec::new();
    for (i, o) in ornekler.iter().enumerate() {
        if let Some(giren) = ornekler.get(i + yari) {
            sirali.insert(yer(&sirali, giren.kare_ms), giren.kare_ms);
        }
        if i > yari {
            sirali.remove(yer(&sirali, ornekler[i - yari - 1].kare_ms));
        }
        let medyan_ms = sirali[(sirali.len() - 1) / 2];
        if o.kare_ms < medyan_ms * a.medyan_kati || o.kare_ms - medyan_ms < a.en_az_fark_ms {
            continue;
        }
        let baslangic_ns = o.gecen_ns.saturating_sub((o.kare_ms * 1e6) as u64);
        match olaylar.last_mut() {
            Some(s) if baslangic_ns.saturating_sub(s.bitis_ns) as f64 <= a.birlestirme_ms * 1e6 => {
                s.bitis_ns = o.gecen_ns;
                s.kare_sayisi += 1;
                if o.kare_ms > s.en_uzun_kare_ms {
                    s.en_uzun_kare_ms = o.kare_ms;
                    s.medyan_ms = medyan_ms;
                }
            }
            _ => olaylar.push(Takilma {
                baslangic_ns,
                bitis_ns: o.gecen_ns,
                en_uzun_kare_ms: o.kare_ms,
                medyan_ms,
                kare_sayisi: 1,
            }),
        }
    }
    olaylar
}

#[cfg(test)]
mod testler {
    use super::*;

    fn kareler(sureler: impl IntoIterator<Item = f64>) -> Vec<Ornek> {
        let mut gecen_ns = 0;
        let mut ekle = |kare_ms: f64| {
            gecen_ns += (kare_ms * 1e6) as u64;
            Ornek { gecen_ns, kare_ms }
        };
        sureler.into_iter().map(&mut ekle).collect()
    }

    /// Aynı oyunu `aralik_ms` aralıkla örnekler: o anda en son biten kare.
    fn ornekle(hepsi: &[Ornek], aralik_ms: u64) -> Vec<Ornek> {
        let aralik = aralik_ms * 1_000_000;
        let son = hepsi.last().unwrap().gecen_ns;
        (1..=son / aralik)
            .filter_map(|i| {
                let an = i * aralik;
                let sira = hepsi.partition_point(|o| o.gecen_ns <= an).checked_sub(1)?;
                Some(Ornek { gecen_ns: an, kare_ms: hepsi[sira].kare_ms })
            })
            .collect()
    }

    fn yakin(a: f64, b: f64, pay: f64) {
        assert!((a - b).abs() <= b * pay, "{a} ile {b}");
    }

    #[test]
    fn her_kare_kesin() {
        // 990 kare 10 ms, 9 kare 50 ms, 1 kare 100 ms.
        let i = istatistik(&kareler((0..1000).map(|i| match i {
            500 => 100.0,
            _ if i % 100 == 7 && i != 507 => 50.0,
            _ => 10.0,
        })))
        .unwrap();
        assert_eq!((i.yontem, i.ornek_sayisi), (Yontem::HerKare, 1000));
        yakin(i.ort_fps, 1000.0 * 1000.0 / (9900.0 + 450.0 + 100.0), 1e-9);
        yakin(i.dusuk_yuzde_1.unwrap(), 1000.0 / 55.0, 1e-9);
        yakin(i.dusuk_binde_1.unwrap(), 10.0, 1e-9);
        assert_eq!((i.medyan_kare_ms, i.en_uzun_kare_ms), (10.0, 100.0));
    }

    #[test]
    fn az_ornekte_low_verilmez() {
        assert_eq!(istatistik(&[]), None);
        let i = istatistik(&kareler([10.0; 99])).unwrap();
        assert_eq!((i.dusuk_yuzde_1, i.dusuk_binde_1), (None, None));
        let i = istatistik(&kareler([10.0; 999])).unwrap();
        assert!(i.dusuk_yuzde_1.is_some() && i.dusuk_binde_1.is_none());
        // Tek örnekten her karenin yazıldığı söylenemez.
        assert_eq!(istatistik(&kareler([10.0])).unwrap().yontem, Yontem::Ornekleme);
    }

    #[test]
    fn ornekleme_isaretlenir_ve_ortalamaya_yaklasir() {
        // Yarısı 5 ms, yarısı 20 ms süren kareler: gerçek ortalama 80 FPS.
        let hepsi = kareler((0..40_000).map(|i| if (i / 50) % 2 == 0 { 5.0 } else { 20.0 }));
        let kesin = istatistik(&hepsi).unwrap();
        yakin(kesin.ort_fps, 80.0, 1e-9);
        for aralik in [1, 100] {
            let i = istatistik(&ornekle(&hepsi, aralik)).unwrap();
            assert_eq!(i.yontem, Yontem::Ornekleme, "{aralik}");
            yakin(i.ort_fps, 80.0, 0.05);
            yakin(i.dusuk_yuzde_1.unwrap(), 50.0, 0.01);
        }
    }

    #[test]
    fn takilmalar_bulunur_ve_birlesir() {
        let mut s = vec![10.0; 1000];
        (s[300], s[305], s[700]) = (60.0, 90.0, 40.0);
        let o = kareler(s);
        let t = takilmalar(&o, &TakilmaAyari::default());
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].kare_sayisi, t[0].en_uzun_kare_ms, t[0].medyan_ms), (2, 90.0, 10.0));
        assert_eq!((t[0].baslangic_ns, t[0].bitis_ns), (3_000_000_000, 3_190_000_000));
        assert_eq!(t[1].kare_sayisi, 1);
        let kati = TakilmaAyari { medyan_kati: 5.0, ..Default::default() };
        assert_eq!(takilmalar(&o, &kati).len(), 1);
    }

    #[test]
    fn sahne_degisimi_ve_kucuk_oynama_takilma_degil() {
        let menu_oyun = kareler((0..2000).map(|i| if i < 1000 { 3.0 } else { 25.0 }));
        assert!(takilmalar(&menu_oyun, &TakilmaAyari::default()).is_empty());
        let mut s = vec![3.0; 500];
        s[250] = 10.0;
        assert!(takilmalar(&kareler(s), &TakilmaAyari::default()).is_empty());
    }

    #[test]
    fn uc_durumlar() {
        let a = TakilmaAyari::default();
        assert!(takilmalar(&[], &a).is_empty());
        assert!(takilmalar(&kareler([500.0]), &a).is_empty());
        for pencere_kare in [0, 3, usize::MAX] {
            let mut s = vec![10.0; 50];
            s[0] = 100.0;
            s[49] = 100.0;
            assert_eq!(takilmalar(&kareler(s), &TakilmaAyari { pencere_kare, ..a.clone() }).len(), 2);
        }
    }
}
