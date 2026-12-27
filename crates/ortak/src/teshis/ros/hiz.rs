//! Topic'in beklenen hızı ve altına düştüğü aralıklar. Canlı izleme (saniyede bir nokta) ile kara kutu
//! (10 saniyelik ortalamalar, dakikalık özetler) aynı kuralı kullanır; aradaki fark `Ornek::sure_ms`tir.

use std::collections::VecDeque;

/// İki örnek arası bundan uzunsa aradaki süre ölçülmemiştir: uyku ya da köprünün yeniden başlaması.
pub const EN_UZUN_ARA_MS: u64 = super::super::EN_UZUN_ARA_MS;
/// Uzun özet kayıtlarında tek bir ortalama, süresi yetse de hızın kararlı olduğunu göstermez.
const EN_AZ_ORNEK: usize = 2;

/// Kuralın eşikleri.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HizAyari {
    /// Bir hızın beklenen sayılması için kararlı kalması gereken süre.
    pub ogrenme_ms: u64,
    /// Öğrenirken aynı hız sayılan oynama.
    pub tolerans_yuzde: f64,
    /// Kararlı sayılmak için sürenin en az bu kadarı `tolerans_yuzde` içinde geçmeli.
    pub kararli_yuzde: f64,
    /// Bundan önce öğrenilen hız artık beklenmez.
    pub unutma_ms: u64,
    /// Hız beklenenin en az bu kadar altına inerse düşük sayılır.
    pub dusus_yuzde: f64,
    /// Düşük hız bundan kısa sürerse söylenmez.
    pub en_az_ms: u64,
    /// Bu kadar süren kararlı düşük hız kalıcı sayılır ve yeni beklenen olur.
    pub alisma_ms: u64,
}

impl Default for HizAyari {
    fn default() -> Self {
        HizAyari {
            ogrenme_ms: 30_000,
            tolerans_yuzde: 15.0,
            kararli_yuzde: 75.0,
            unutma_ms: 300_000,
            dusus_yuzde: 20.0,
            en_az_ms: 5_000,
            alisma_ms: 180_000,
        }
    }
}

/// `zaman_ms`de biten `sure_ms`lik ölçüm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ornek {
    pub zaman_ms: u64,
    pub sure_ms: u64,
    /// Sürenin ortalaması; susan topic'te 0, ölçülmediyse `None`.
    pub hz: Option<f64>,
    /// Süre içindeki en düşük hız.
    pub en_az_hz: Option<f64>,
}

impl Ornek {
    fn baslangic_ms(&self) -> u64 {
        self.zaman_ms.saturating_sub(self.sure_ms)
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
    /// Son örnekte hâlâ düşük.
    pub suruyor: bool,
    /// Düşüş başladığında beklenen hız.
    pub beklenen_hz: f64,
    pub en_dusuk_hz: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HizKaynagi {
    /// Kullanıcı ayarda verdi.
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
    /// Son örnekte geçerli olan; düzenli hız görülmediyse `None`.
    pub beklenen: Option<BeklenenHiz>,
    pub dususler: Vec<Dusus>,
}

/// Beklenen hızı öğrenir ve altına düşülen aralıkları çıkarır. Örnekler zaman sırasında olmalı.
///
/// - Hız, `ogrenme_ms` boyunca kararlı kalırsa öğrenilir. Sonradan daha yüksek bir hız aynı süre kararlı kalırsa
///   beklenen ona yükselir: yük altında açılan topic'in düşük hali kalıcı olmaz. Kısa sıçrama yükseltmez.
/// - Yalnız önceki örneklere bakılır; hızlanan topic'in eski hali düşüş sayılmaz.
/// - Düzenli hızı olmayan topic'te hiçbir şey öğrenilmez.
/// - Düşüş `alisma_ms` sürer ve yeni hız kararlıysa beklenen ona iner, düşüş kapanır. Susan topic'e alışılmaz.
/// - Ölçülmeyen süre (uyku, köprünün kapalı olması, yayıncının gitmesi) düşüşü bitirir.
/// - `verilen` hız öğrenmenin yerine geçer, değişmez; altında kalındıkça düşüş sürer.
pub fn degerlendir(ornekler: &[Ornek], a: &HizAyari, verilen: Option<f64>) -> HizSonucu {
    let verilen = verilen.filter(|h| h.is_finite() && *h > 0.0);
    // Söylenmeyecek kadar kısa bir düşüşe alışılmaz.
    let alisma_ms = a.alisma_ms.max(a.ogrenme_ms).max(a.en_az_ms);
    // Öğrenilen hızlar ve öğrenildikleri an; en yükseği beklenendir.
    let mut ogrenilen: VecDeque<(u64, f64)> = VecDeque::new();
    let mut beklenen = verilen;
    let mut sonuc = Vec::new();
    let mut acik: Option<Dusus> = None;
    for (i, o) in ornekler.iter().enumerate() {
        let bas = o.baslangic_ms();
        let bitisik = i > 0 && {
            let onceki = ornekler[i - 1].zaman_ms;
            onceki <= o.zaman_ms && bas.saturating_sub(onceki) <= EN_UZUN_ARA_MS
        };
        if !bitisik {
            kapat(&mut acik, &mut sonuc, a);
        }
        // Süren düşüşte beklenen hız değişmez.
        if verilen.is_none() && acik.is_none() {
            while ogrenilen.front().is_some_and(|(z, _)| *z <= bas.saturating_sub(a.unutma_ms)) {
                ogrenilen.pop_front();
            }
            beklenen = ogrenilen.iter().map(|(_, h)| *h).reduce(f64::max);
        }
        let dusuk = beklenen.zip(o.hz).filter(|(b, hz)| *hz < b * (1.0 - a.dusus_yuzde / 100.0));
        if let Some((beklenen_hz, hz)) = dusuk {
            let en_az = o.en_az_hz.unwrap_or(hz);
            let d = acik.get_or_insert(Dusus {
                baslangic_ms: bas,
                bitis_ms: o.zaman_ms,
                suruyor: false,
                beklenen_hz,
                en_dusuk_hz: en_az,
            });
            d.bitis_ms = o.zaman_ms;
            d.en_dusuk_hz = d.en_dusuk_hz.min(en_az);
        } else {
            kapat(&mut acik, &mut sonuc, a);
        }
        if verilen.is_some() {
            continue;
        }
        let Some(kararli) = kararli_hiz(&ornekler[..=i], a) else { continue };
        if acik.is_some_and(|d| d.bitis_ms - d.baslangic_ms >= alisma_ms) {
            kapat(&mut acik, &mut sonuc, a);
            ogrenilen.clear();
            beklenen = Some(kararli);
        } else if acik.is_none() {
            beklenen = Some(beklenen.map_or(kararli, |b| b.max(kararli)));
        }
        ogrenilen.push_back((o.zaman_ms, kararli));
    }
    if let Some(d) = &mut acik {
        d.suruyor = true;
    }
    kapat(&mut acik, &mut sonuc, a);
    let kaynak = if verilen.is_some() { HizKaynagi::Verilen } else { HizKaynagi::Ogrenilen };
    HizSonucu { beklenen: beklenen.map(|hz| BeklenenHiz { hz, kaynak }), dususler: sonuc }
}

fn kapat(acik: &mut Option<Dusus>, sonuc: &mut Vec<Dusus>, a: &HizAyari) {
    sonuc.extend(acik.take().filter(|d| d.bitis_ms.saturating_sub(d.baslangic_ms) >= a.en_az_ms));
}

/// Son örnekte biten, ölçülmüş `ogrenme_ms` sürenin ortanca hızı. Sürenin `kararli_yuzde` kadarı ona yakın değilse
/// `None`.
fn kararli_hiz(ornekler: &[Ornek], a: &HizAyari) -> Option<f64> {
    let son = ornekler.last().filter(|o| o.hz.is_some())?;
    let en_eski = son.baslangic_ms().saturating_sub(a.unutma_ms.max(a.ogrenme_ms));
    let (mut hizlar, mut sure) = (Vec::new(), 0u64);
    for o in ornekler.iter().rev().take_while(|o| o.zaman_ms >= en_eski) {
        if let Some(hz) = o.hz.filter(|_| o.sure_ms > 0) {
            hizlar.push((hz, o.sure_ms));
            sure = sure.saturating_add(o.sure_ms);
        }
        if sure >= a.ogrenme_ms && hizlar.len() >= EN_AZ_ORNEK {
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

    const BAS: u64 = 1_000_000;

    /// `aralik_sn` saniyelik ardışık örnekler; her çift `(saniye, hız)`.
    fn seri(aralik_sn: u64, parcalar: &[(u64, Option<f64>)]) -> Vec<Ornek> {
        let hepsi = parcalar.iter().flat_map(|(sn, hz)| std::iter::repeat_n(*hz, (sn / aralik_sn) as usize));
        hepsi
            .enumerate()
            .map(|(i, hz)| {
                // Gerçekteki gibi küçük oynama.
                let hz = hz.map(|h| h * (1.0 + 0.01 * (i % 3) as f64));
                let sure_ms = aralik_sn * 1000;
                Ornek { zaman_ms: BAS + (i as u64 + 1) * sure_ms, sure_ms, hz, en_az_hz: hz }
            })
            .collect()
    }

    fn hesapla(n: &[Ornek]) -> HizSonucu {
        degerlendir(n, &HizAyari::default(), None)
    }

    /// Düşüşlerin başlangıç ve bitiş saniyesi, sürüyor mu, beklenen hızı.
    fn dususler(n: &[Ornek]) -> Vec<(u64, u64, bool, f64)> {
        let sn = |ms: u64| (ms - BAS) / 1000;
        let ozet = |d: &Dusus| (sn(d.baslangic_ms), sn(d.bitis_ms), d.suruyor, d.beklenen_hz.round());
        hesapla(n).dususler.iter().map(ozet).collect()
    }

    fn ogrenilen(n: &[Ornek]) -> f64 {
        let b = hesapla(n).beklenen.unwrap();
        assert_eq!(b.kaynak, HizKaynagi::Ogrenilen);
        b.hz.round()
    }

    /// Canlı izlemenin ve kara kutunun aralığı.
    const ARALIKLAR: [u64; 2] = [1, 10];

    #[test]
    fn dusus_bulunur_ve_biter() {
        for ara in ARALIKLAR {
            let n = seri(ara, &[(60, Some(10.0)), (20, Some(6.0)), (20, Some(10.0))]);
            assert_eq!(dususler(&n), [(60, 80, false, 10.0)]);
            // O anda sona erseydi "sürüyor" denirdi.
            assert_eq!(dususler(&n[..n.len() * 8 / 10]), [(60, 80, true, 10.0)]);
        }
    }

    #[test]
    fn kisa_kucuk_ve_ogrenilmemis_dusus_soylenmez() {
        assert_eq!(dususler(&seri(1, &[(60, Some(10.0)), (4, Some(2.0)), (9, Some(10.0))])), []);
        for ara in ARALIKLAR {
            assert_eq!(dususler(&seri(ara, &[(60, Some(10.0)), (30, Some(8.5))])), []);
            assert_eq!(dususler(&seri(ara, &[(20, Some(10.0)), (20, Some(3.0))])), []);
        }
        assert_eq!(hesapla(&[]), HizSonucu::default());
    }

    /// /odom: yük altında 22 Hz ile açıldı, yük kalktıkça 50 Hz'e çıktı, sonra yavaşladı.
    #[test]
    fn yuk_altinda_ogrenilen_hiz_yukselir() {
        for ara in ARALIKLAR {
            let n = seri(ara, &[(60, Some(22.0)), (60, Some(35.0)), (60, Some(50.0)), (20, Some(10.0))]);
            let ana_kadar = |sn: u64| &n[..(sn / ara) as usize];
            for (sn, en_az) in [(60, 22.0), (120, 35.0), (180, 50.0)] {
                assert!((en_az..=en_az + 1.0).contains(&ogrenilen(ana_kadar(sn))), "{ara} {sn}");
            }
            assert_eq!(dususler(ana_kadar(180)), []);
            let d = dususler(&n);
            assert!(matches!(d[..], [(180, 200, true, b)] if (50.0..=51.0).contains(&b)), "{d:?}");
        }
    }

    #[test]
    fn oynak_ama_kararli_hiz_da_ogrenilir() {
        let mut n = seri(1, &[(60, Some(22.0)), (60, Some(35.0))]);
        for (i, x) in n[60..].iter_mut().enumerate() {
            x.hz = Some([35.0, 31.0, 39.0, 33.0, 27.0, 36.0, 38.0, 32.0][i % 8]);
        }
        assert!((ogrenilen(&n) - 34.0).abs() <= 2.0);
    }

    #[test]
    fn kisa_sicrama_yukseltmez() {
        for ara in ARALIKLAR {
            let n = seri(ara, &[(60, Some(3.8)), (20, Some(10.0)), (40, Some(3.8))]);
            assert_eq!((ogrenilen(&n), dususler(&n)), (4.0, vec![]));
        }
    }

    #[test]
    fn verilen_hiz_ogrenilenin_yerine_gecer() {
        let a = HizAyari::default();
        for ara in ARALIKLAR {
            let yavas = seri(ara, &[(300, Some(3.8))]);
            assert_eq!((ogrenilen(&yavas), dususler(&yavas)), (4.0, vec![]));
            let s = degerlendir(&yavas, &a, Some(10.0));
            assert_eq!(s.beklenen, Some(BeklenenHiz { hz: 10.0, kaynak: HizKaynagi::Verilen }));
            // Verilen hıza alışılmaz.
            assert!(s.dususler.len() == 1 && s.dususler[0].suruyor);
            let hizli = seri(ara, &[(60, Some(3.8)), (60, Some(10.0))]);
            assert!(!degerlendir(&hizli, &a, Some(10.0)).dususler[0].suruyor);
            assert_eq!((ogrenilen(&hizli), dususler(&hizli)), (10.0, vec![]));
            for bozuk in [0.0, -1.0, f64::NAN, f64::INFINITY] {
                assert_eq!(degerlendir(&yavas, &a, Some(bozuk)), hesapla(&yavas));
            }
        }
    }

    #[test]
    fn kalici_yavaslamaya_alisilir_susana_alisilmaz() {
        for ara in ARALIKLAR {
            let n = seri(ara, &[(60, Some(50.0)), (240, Some(10.0)), (20, Some(5.0))]);
            let ana_kadar = |sn: u64| &n[..(sn / ara) as usize];
            assert!(dususler(ana_kadar(230))[0].2);
            let d = dususler(ana_kadar(300));
            assert!(matches!(d[..], [(60, 240, false, _)]), "{d:?}");
            assert_eq!(ogrenilen(ana_kadar(300)), 10.0);
            // Yeni hızın da altına düşerse yeniden söylenir.
            let d = dususler(&n);
            assert!(matches!(d[..], [_, (300, 320, true, 10.0)]), "{d:?}");
            assert!(dususler(&seri(ara, &[(60, Some(50.0)), (600, Some(0.0))]))[0].2);
        }
        // En kısa düşüş süresi alışmadan uzunsa düşüş yine söylenir.
        let a = HizAyari { en_az_ms: 300_000, ..Default::default() };
        let n = seri(10, &[(60, Some(50.0)), (600, Some(10.0))]);
        assert_eq!(degerlendir(&n, &a, None).dususler.len(), 1);
    }

    #[test]
    fn eski_hiz_unutulur() {
        let n = |sn| seri(10, &[(60, Some(20.0)), (sn, None), (20, Some(5.0))]);
        assert_eq!((dususler(&n(200)).len(), dususler(&n(310)).len()), (1, 0));
    }

    #[test]
    fn duzensiz_topicte_sonuc_yok() {
        let mut n = seri(1, &[(200, Some(1.0))]);
        for (i, x) in n.iter_mut().enumerate() {
            x.hz = Some(((i * 7919) % 100) as f64);
        }
        assert_eq!(hesapla(&n), HizSonucu::default());
    }

    #[test]
    fn olculmeyen_ara_sureye_katilmaz() {
        let mut n = seri(1, &[(60, Some(10.0)), (6, Some(5.0))]);
        n[63..].iter_mut().for_each(|x| x.zaman_ms += 3_600_000);
        assert_eq!(dususler(&n), []);
    }

    /// Dakikalık özetlerde tek ortalama hızı öğretmez.
    #[test]
    fn uzun_ozetler() {
        assert_eq!(dususler(&seri(300, &[(300, Some(20.0)), (300, Some(12.0))])), []);
        let d = dususler(&seri(300, &[(600, Some(20.0)), (300, Some(12.0))]));
        assert!(matches!(d[..], [(600, 900, true, _)]), "{d:?}");
    }
}
