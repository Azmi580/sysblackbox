//! İzlenen topic'in hız ve yaş geçmişi, beklenen hızın altına düştüğü aralıklar.

use crate::sozlesme::{OlcumDurumu, TopicOlcumu};
use ortak::teshis::ros::hiz::{self, HizAyari, Ornek, EN_UZUN_ARA_MS};
use std::collections::VecDeque;

pub use ortak::teshis::ros::hiz::{BeklenenHiz, Dusus, HizKaynagi, HizSonucu};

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

/// Kuralı noktalara uygular; kural kara kutuyla ortaktır, bkz. `ortak::teshis::ros::hiz::degerlendir`.
pub fn degerlendir(noktalar: &[Nokta], a: &HizAyari, verilen: Option<f64>) -> HizSonucu {
    let ornekler: Vec<Ornek> = (noktalar.iter().enumerate())
        .map(|(i, n)| {
            // Nokta, öncekinden beri geçen süreyi anlatır; ilk noktada ve boşluktan sonra süre bilinmez.
            let onceki = i.checked_sub(1).map_or(u64::MAX, |o| noktalar[o].zaman_ms);
            let ara = n.zaman_ms.saturating_sub(onceki);
            let sure_ms = if ara <= EN_UZUN_ARA_MS { ara } else { 0 };
            Ornek { zaman_ms: n.zaman_ms, sure_ms, hz: n.hz, en_az_hz: n.hz }
        })
        .collect();
    hiz::degerlendir(&ornekler, a, verilen)
}

/// Öğrenilen hıza göre düşüşler.
pub fn dususler(noktalar: &[Nokta], a: &HizAyari) -> Vec<Dusus> {
    degerlendir(noktalar, a, None).dususler
}

/// Öğrenilen hız.
pub fn beklenen_hz(noktalar: &[Nokta], a: &HizAyari) -> Option<f64> {
    degerlendir(noktalar, a, None).beklenen.map(|b| b.hz)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn noktalar_kurala_dogru_aktarilir() {
        let a = HizAyari::default();
        let mut n: Vec<Nokta> = (0..70)
            .map(|i| Nokta { zaman_ms: 1_000_000 + 1000 * i, hz: Some(if i < 60 { 10.0 } else { 6.0 }), yas_ms: None })
            .collect();
        let d = dususler(&n, &a);
        assert_eq!((d.len(), d[0].baslangic_ms, d[0].bitis_ms, d[0].suruyor), (1, 1_059_000, 1_069_000, true));
        assert_eq!(beklenen_hz(&n, &a), Some(10.0));
        // Uyku düşüşü böler; kalan parçalar kısadır.
        n[64..].iter_mut().for_each(|x| x.zaman_ms += 3_600_000);
        assert_eq!(dususler(&n[..68], &a), []);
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
