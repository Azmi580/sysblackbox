//! İzlenen topic'in hız ve yaş geçmişi, beklenen hızın altına düştüğü aralıklar.

use crate::ayar::HizAyari;
use crate::sozlesme::{OlcumDurumu, TopicOlcumu};
use std::collections::VecDeque;

/// İki nokta arası bundan uzunsa aradaki süre ölçülmemiştir: uyku ya da köprünün yeniden başlaması.
const EN_UZUN_ARA_MS: u64 = 15_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nokta {
    /// Unix zamanı, milisaniye.
    pub zaman_ms: u64,
    /// Yalnız `Olculuyor` durumunda dolu. Susan topic'te 0, yayıncısı olmayanda `None`.
    pub hz: Option<f64>,
    pub yas_ms: Option<f64>,
}

/// Sabit boylu tampon; dolunca en eski nokta düşer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gecmis {
    noktalar: VecDeque<Nokta>,
}

impl Gecmis {
    pub fn noktalar(&self) -> impl ExactSizeIterator<Item = &Nokta> + DoubleEndedIterator {
        self.noktalar.iter()
    }

    pub(crate) fn ekle(&mut self, zaman_ms: u64, o: &TopicOlcumu, boy: usize) {
        match self.noktalar.back() {
            Some(son) if son.zaman_ms == zaman_ms => return,
            // Saat geri alındı: eski noktalar yeni zamanla karışmasın.
            Some(son) if son.zaman_ms > zaman_ms => self.noktalar.clear(),
            _ => {}
        }
        while self.noktalar.len() >= boy.max(1) {
            self.noktalar.pop_front();
        }
        let hz = o.hz.filter(|_| o.durum == OlcumDurumu::Olculuyor);
        self.noktalar.push_back(Nokta { zaman_ms, hz, yas_ms: o.yas_ms });
    }

    pub fn dususler(&self, a: &HizAyari) -> Vec<Dusus> {
        self.degerlendir(a, None).dususler
    }

    pub fn degerlendir(&self, a: &HizAyari, verilen: Option<f64>) -> HizSonucu {
        let noktalar: Vec<Nokta> = self.noktalar.iter().copied().collect();
        degerlendir(&noktalar, a, verilen)
    }
}

/// Topic'in beklenen hızının altında kaldığı aralık.
///
/// Köprü hızı kayan pencerede (varsayılan 5 sn) ölçer: başlangıç ve bitiş birkaç saniye geç görünebilir.
/// Başka bir olayla eşleştirirken bu pay bırakılmalı.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dusus {
    pub baslangic_ms: u64,
    pub bitis_ms: u64,
    /// Son noktada hâlâ düşük.
    pub suruyor: bool,
    /// Düşüş başladığında beklenen hız.
    pub beklenen_hz: f64,
    pub en_dusuk_hz: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HizKaynagi {
    /// `Ayar::beklenen_hz` ile kullanıcı verdi.
    Verilen,
    Ogrenilen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeklenenHiz {
    pub hz: f64,
    pub kaynak: HizKaynagi,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HizSonucu {
    /// Son noktada geçerli olan; düzenli hız görülmediyse `None`.
    pub beklenen: Option<BeklenenHiz>,
    pub dususler: Vec<Dusus>,
}

/// Beklenen hızı öğrenir ve altına düşülen aralıkları çıkarır. Noktalar zaman sırasında olmalı.
///
/// - Hız, `ogrenme_ms` boyunca kararlı kalırsa öğrenilir. Sonradan daha yüksek bir hız aynı süre kararlı kalırsa
///   beklenen ona yükselir: yük altında açılan topic'in düşük hali kalıcı olmaz. Kısa sıçrama yükseltmez.
/// - Yalnız önceki noktalara bakılır; hızlanan topic'in eski hali düşüş sayılmaz.
/// - Düzenli hızı olmayan topic'te hiçbir şey öğrenilmez.
/// - Düşüş `alisma_ms` sürer ve yeni hız kararlıysa beklenen ona iner, düşüş kapanır. Susan topic'e alışılmaz.
/// - `verilen` hız öğrenmenin yerine geçer, değişmez; altında kalındıkça düşüş sürer.
pub fn degerlendir(noktalar: &[Nokta], a: &HizAyari, verilen: Option<f64>) -> HizSonucu {
    let verilen = verilen.filter(|h| h.is_finite() && *h > 0.0);
    let mut beklenen = verilen;
    let mut sonuc = Vec::new();
    let mut acik: Option<Dusus> = None;
    for (i, n) in noktalar.iter().enumerate() {
        let ara = ara_ms(noktalar, i);
        let dusuk = beklenen.zip(n.hz).filter(|(b, hz)| *hz < b * (1.0 - a.dusus_yuzde / 100.0));
        if ara == 0 || dusuk.is_none() {
            kapat(&mut acik, &mut sonuc, a);
        }
        if let Some((beklenen_hz, hz)) = dusuk {
            let d = acik.get_or_insert(Dusus {
                baslangic_ms: n.zaman_ms - ara,
                bitis_ms: n.zaman_ms,
                suruyor: false,
                beklenen_hz,
                en_dusuk_hz: hz,
            });
            d.bitis_ms = n.zaman_ms;
            d.en_dusuk_hz = d.en_dusuk_hz.min(hz);
        }
        if verilen.is_some() {
            continue;
        }
        let Some(kararli) = kararli_hiz(&noktalar[..=i], a) else { continue };
        let alisildi = acik.is_some_and(|d| d.bitis_ms - d.baslangic_ms >= a.alisma_ms.max(a.ogrenme_ms));
        if alisildi {
            kapat(&mut acik, &mut sonuc, a);
            beklenen = Some(kararli);
        } else {
            beklenen = Some(beklenen.map_or(kararli, |b| b.max(kararli)));
        }
    }
    if let Some(d) = &mut acik {
        d.suruyor = true;
    }
    kapat(&mut acik, &mut sonuc, a);
    let kaynak = if verilen.is_some() { HizKaynagi::Verilen } else { HizKaynagi::Ogrenilen };
    HizSonucu { beklenen: beklenen.map(|hz| BeklenenHiz { hz, kaynak }), dususler: sonuc }
}

/// Öğrenilen hıza göre düşüşler; kurallar `degerlendir`de.
pub fn dususler(noktalar: &[Nokta], a: &HizAyari) -> Vec<Dusus> {
    degerlendir(noktalar, a, None).dususler
}

/// Öğrenilen hız; kurallar `degerlendir`de.
pub fn beklenen_hz(noktalar: &[Nokta], a: &HizAyari) -> Option<f64> {
    degerlendir(noktalar, a, None).beklenen.map(|b| b.hz)
}

fn kapat(acik: &mut Option<Dusus>, sonuc: &mut Vec<Dusus>, a: &HizAyari) {
    sonuc.extend(acik.take().filter(|d| d.bitis_ms - d.baslangic_ms >= a.en_az_ms));
}

/// Önceki noktadan beri ölçülen süre; ilk noktada ve boşluktan sonra 0.
fn ara_ms(noktalar: &[Nokta], i: usize) -> u64 {
    let onceki = i.checked_sub(1).map_or(u64::MAX, |o| noktalar[o].zaman_ms);
    let ara = noktalar[i].zaman_ms.saturating_sub(onceki);
    if ara <= EN_UZUN_ARA_MS { ara } else { 0 }
}

/// Ölçülmüş son `ogrenme_ms` sürenin ortanca hızı; sürenin `kararli_yuzde` kadarı ona yakın değilse `None`.
fn kararli_hiz(noktalar: &[Nokta], a: &HizAyari) -> Option<f64> {
    let (mut hizlar, mut sure) = (Vec::new(), 0);
    for i in (0..noktalar.len()).rev() {
        let ara = ara_ms(noktalar, i);
        if let Some(hz) = noktalar[i].hz.filter(|_| ara > 0) {
            hizlar.push((hz, ara));
            sure += ara;
        }
        if sure >= a.ogrenme_ms.max(1) {
            hizlar.sort_by(|x, y| x.0.total_cmp(&y.0));
            let ortanca = hizlar[hizlar.len() / 2].0;
            let pay = ortanca * a.tolerans_yuzde / 100.0;
            let yakin: u64 = hizlar.iter().filter(|(h, _)| (h - ortanca).abs() <= pay).map(|(_, s)| s).sum();
            return (ortanca > 0.0 && yakin as f64 >= sure as f64 * a.kararli_yuzde / 100.0).then_some(ortanca);
        }
    }
    None
}

#[cfg(test)]
mod testler {
    use super::*;

    const A: HizAyari = HizAyari {
        ogrenme_ms: 30_000,
        tolerans_yuzde: 15.0,
        kararli_yuzde: 75.0,
        dusus_yuzde: 20.0,
        en_az_ms: 5_000,
        alisma_ms: 180_000,
    };

    /// Saniyede bir nokta; her çift `(saniye, hız)`.
    fn seri(parcalar: &[(usize, Option<f64>)]) -> Vec<Nokta> {
        let hizlar = parcalar.iter().flat_map(|(n, hz)| std::iter::repeat_n(*hz, *n));
        hizlar
            .enumerate()
            .map(|(i, hz)| {
                // Gerçekteki gibi küçük oynama.
                let hz = hz.map(|h| h * (1.0 + 0.01 * (i % 3) as f64));
                Nokta { zaman_ms: 1_000_000 + 1000 * i as u64, hz, yas_ms: None }
            })
            .collect()
    }

    #[test]
    fn dusus_bulunur_ve_biter() {
        let n = seri(&[(60, Some(10.0)), (10, Some(6.0)), (20, Some(10.0))]);
        let d = dususler(&n, &A);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].baslangic_ms, d[0].bitis_ms), (1_059_000, 1_069_000));
        assert!(!d[0].suruyor && (d[0].beklenen_hz - 10.0).abs() < 0.3 && d[0].en_dusuk_hz == 6.0);
        // O anda sona erseydi "sürüyor" denirdi.
        assert!(dususler(&n[..70], &A)[0].suruyor);
    }

    #[test]
    fn kisa_kucuk_ve_ogrenilmemis_dusus_soylenmez() {
        assert_eq!(dususler(&seri(&[(60, Some(10.0)), (4, Some(2.0)), (9, Some(10.0))]), &A), []);
        assert_eq!(dususler(&seri(&[(60, Some(10.0)), (30, Some(8.5))]), &A), []);
        assert_eq!(dususler(&seri(&[(20, Some(10.0)), (20, Some(3.0))]), &A), []);
        assert_eq!(dususler(&[], &A), []);
    }

    #[test]
    fn hizlanan_topicin_eski_hali_dusus_degil() {
        assert_eq!(dususler(&seri(&[(60, Some(10.0)), (60, Some(30.0))]), &A), []);
    }

    fn ogrenilen(n: &[Nokta]) -> f64 {
        let b = degerlendir(n, &A, None).beklenen.unwrap();
        assert_eq!(b.kaynak, HizKaynagi::Ogrenilen);
        b.hz.round()
    }

    /// /odom: yük altında 22 Hz ile açıldı, yük kalktıkça 50 Hz'e çıktı, sonra yavaşladı.
    #[test]
    fn yuk_altinda_ogrenilen_hiz_yukselir() {
        let n = seri(&[(60, Some(22.0)), (60, Some(35.0)), (60, Some(50.0)), (20, Some(10.0))]);
        assert_eq!([60, 120, 180].map(|i| ogrenilen(&n[..i])), [22.0, 35.0, 51.0]);
        assert_eq!(dususler(&n[..180], &A), []);
        let d = dususler(&n, &A);
        assert_eq!((d.len(), d[0].baslangic_ms, d[0].beklenen_hz.round()), (1, 1_179_000, 51.0));
        assert!(d[0].suruyor);
    }

    #[test]
    fn oynak_ama_kararli_hiz_da_ogrenilir() {
        let mut n = seri(&[(60, Some(22.0)), (60, Some(35.0))]);
        for (i, x) in n[60..].iter_mut().enumerate() {
            x.hz = Some([35.0, 31.0, 39.0, 33.0, 27.0, 36.0, 38.0, 32.0][i % 8]);
        }
        assert!((ogrenilen(&n) - 34.0).abs() <= 2.0);
    }

    #[test]
    fn kisa_sicrama_yukseltmez() {
        let n = seri(&[(60, Some(3.8)), (12, Some(10.0)), (40, Some(3.8))]);
        assert_eq!((ogrenilen(&n), dususler(&n, &A).len()), (4.0, 0));
    }

    #[test]
    fn verilen_hiz_ogrenilenin_yerine_gecer() {
        let yavas = seri(&[(300, Some(3.8))]);
        assert_eq!((ogrenilen(&yavas), dususler(&yavas, &A).len()), (4.0, 0));
        let s = degerlendir(&yavas, &A, Some(10.0));
        assert_eq!(s.beklenen, Some(BeklenenHiz { hz: 10.0, kaynak: HizKaynagi::Verilen }));
        // Verilen hıza alışılmaz.
        assert!(s.dususler.len() == 1 && s.dususler[0].suruyor);
        let hizli = seri(&[(60, Some(3.8)), (60, Some(10.0))]);
        assert!(!degerlendir(&hizli, &A, Some(10.0)).dususler[0].suruyor);
        assert_eq!(ogrenilen(&hizli), 10.0);
        for bozuk in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(degerlendir(&yavas, &A, Some(bozuk)), degerlendir(&yavas, &A, None));
        }
    }

    #[test]
    fn kalici_yavaslamaya_alisilir_susana_alisilmaz() {
        let n = seri(&[(60, Some(50.0)), (240, Some(10.0)), (10, Some(5.0))]);
        assert!(dususler(&n[..230], &A)[0].suruyor);
        let d = dususler(&n[..300], &A);
        assert!(d.len() == 1 && !d[0].suruyor && d[0].bitis_ms - d[0].baslangic_ms == 180_000, "{d:?}");
        assert_eq!(ogrenilen(&n[..300]), 10.0);
        // Yeni hızın da altına düşerse yeniden söylenir.
        let d = dususler(&n, &A);
        assert!(d.len() == 2 && d[1].suruyor && d[1].beklenen_hz.round() == 10.0);
        assert!(dususler(&seri(&[(60, Some(50.0)), (240, Some(0.0))]), &A)[0].suruyor);
    }

    #[test]
    fn duzensiz_topicte_sonuc_yok() {
        let n: Vec<Nokta> = (0..200u64)
            .map(|i| Nokta { zaman_ms: 1000 * i, hz: Some(((i * 7919) % 100) as f64), yas_ms: None })
            .collect();
        assert_eq!(dususler(&n, &A), []);
    }

    #[test]
    fn susan_topic_dusus_yayincisi_giden_degil() {
        let d = dususler(&seri(&[(60, Some(10.0)), (10, Some(0.0))]), &A);
        assert!(d[0].suruyor && d[0].en_dusuk_hz == 0.0);
        assert_eq!(dususler(&seri(&[(60, Some(10.0)), (10, None)]), &A), []);
    }

    #[test]
    fn olculmeyen_ara_sureye_katilmaz() {
        let mut n = seri(&[(60, Some(10.0)), (6, Some(5.0))]);
        for x in &mut n[63..] {
            x.zaman_ms += 3_600_000;
        }
        assert_eq!(dususler(&n, &A), []);
    }

    #[test]
    fn tampon_sinirli_ve_saat_geri_alinabilir() {
        let mut g = Gecmis::default();
        let o = |durum| TopicOlcumu { hz: Some(5.0), durum, ..Default::default() };
        for i in 0..20 {
            g.ekle(1000 + i, &o(OlcumDurumu::Olculuyor), 8);
        }
        g.ekle(1019, &o(OlcumDurumu::Olculuyor), 8);
        assert_eq!((g.noktalar().len(), g.noktalar().next().unwrap().zaman_ms), (8, 1012));
        g.ekle(500, &o(OlcumDurumu::YayinciYok), 8);
        assert_eq!(g.noktalar().copied().collect::<Vec<_>>(), [Nokta { zaman_ms: 500, hz: None, yas_ms: None }]);
    }
}
