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
        let noktalar: Vec<Nokta> = self.noktalar.iter().copied().collect();
        dususler(&noktalar, a)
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
    /// Düşüşten önce öğrenilen hız.
    pub beklenen_hz: f64,
    pub en_dusuk_hz: f64,
}

/// Zaman sırasındaki noktalardan düşüşleri çıkarır.
///
/// Beklenen hız yalnız düşüşten **önceki** noktalardan öğrenilir; topic sonradan hızlandıysa eski hali düşüş
/// sayılmaz. Düzenli hızı olmayan topic'te hiçbir şey öğrenilmez, sonuç boş kalır. Kalıcı olarak yavaşlatılan
/// topic, eski hız geçmişten düşene kadar düşük görünür; sonra yeni hız beklenen olur.
pub fn dususler(noktalar: &[Nokta], a: &HizAyari) -> Vec<Dusus> {
    let Some(en_yuksek) = beklenen_hz(noktalar, a) else { return Vec::new() };
    let esik = |beklenen: f64| beklenen * (1.0 - a.dusus_yuzde / 100.0);
    let mut sonuc = Vec::new();
    let mut acik: Option<Dusus> = None;
    for (i, n) in noktalar.iter().enumerate() {
        let ara = ara_ms(noktalar, i);
        if ara == 0 {
            kapat(&mut acik, &mut sonuc, a);
        }
        // Baştaki noktalardan öğrenilen hız hepsinden öğrenileni geçemez; çoğu nokta burada elenir.
        let Some(hz) = n.hz.filter(|h| *h < esik(en_yuksek)) else {
            kapat(&mut acik, &mut sonuc, a);
            continue;
        };
        if let Some(d) = &mut acik {
            if hz < esik(d.beklenen_hz) {
                d.bitis_ms = n.zaman_ms;
                d.en_dusuk_hz = d.en_dusuk_hz.min(hz);
                continue;
            }
            kapat(&mut acik, &mut sonuc, a);
        }
        if let Some(beklenen) = beklenen_hz(&noktalar[..i], a).filter(|b| hz < esik(*b)) {
            acik = Some(Dusus {
                baslangic_ms: n.zaman_ms - ara,
                bitis_ms: n.zaman_ms,
                suruyor: false,
                beklenen_hz: beklenen,
                en_dusuk_hz: hz,
            });
        }
    }
    if let Some(d) = &mut acik {
        d.suruyor = true;
    }
    kapat(&mut acik, &mut sonuc, a);
    sonuc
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

/// En az `ogrenme_ms` boyunca, küçük oynamalarla korunan en yüksek hız. Öyle bir hız yoksa `None`.
pub fn beklenen_hz(noktalar: &[Nokta], a: &HizAyari) -> Option<f64> {
    let mut hizlar: Vec<(f64, u64)> = (0..noktalar.len())
        .filter_map(|i| Some((noktalar[i].hz.filter(|h| *h > 0.0)?, ara_ms(noktalar, i))))
        .filter(|(_, ara)| *ara > 0)
        .collect();
    hizlar.sort_by(|x, y| y.0.total_cmp(&x.0));
    let (mut son, mut sure) = (0, 0);
    for bas in 0..hizlar.len() {
        let alt = hizlar[bas].0 * (1.0 - a.tolerans_yuzde / 100.0);
        while son < hizlar.len() && hizlar[son].0 >= alt {
            sure += hizlar[son].1;
            son += 1;
        }
        if sure >= a.ogrenme_ms.max(1) {
            return Some(hizlar[(bas + son) / 2].0);
        }
        sure -= hizlar[bas].1;
    }
    None
}

#[cfg(test)]
mod testler {
    use super::*;

    const A: HizAyari = HizAyari { ogrenme_ms: 30_000, tolerans_yuzde: 10.0, dusus_yuzde: 20.0, en_az_ms: 5_000 };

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
