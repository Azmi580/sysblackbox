//! Canlı teşhis tamponu ve Özet sayfası için üç durumlu karar mantığı.
//!
//! Bu modül GTK içermez; tüm hesaplar `ortak::teshis::olcumlerden` çıktısı
//! üzerinde saf işlevlerle yürütülür ve birim testleriyle doğrulanır.

use std::collections::VecDeque;

use ortak::ayar::{Ayar, TeshisAyari};
use ortak::kayit::Program;
use ortak::olcum::{AjanOlcumu, Zorlanma};
use ortak::teshis::{olcumlerden, Onem, Sonuc};

/// `ortak::teshis` ile aynı azami örnek aralığı (uyku/kopukluk sınırı).
const EN_UZUN_ARA_MS: u64 = 15_000;
/// Özet sayfasında aynı anda gösterilecek en fazla neden sayısı.
pub const EN_COK_NEDEN: usize = 3;

/// Pencere tarafında canlı teşhis için tutulan sınırlı `AjanOlcumu` tamponu.
///
/// Hem zaman penceresi (`pencere_sn + pay`) hem de azami örnek sayısı ile
/// sınırlıdır; Özet sayfası görünmüyorken de birikir, bağlantı kopunca temizlenir.
#[derive(Debug, Clone)]
pub struct TeshisTamponu {
    olcumler: VecDeque<AjanOlcumu>,
    saklama_ms: u64,
    en_cok_adet: usize,
}

impl TeshisTamponu {
    pub fn ayardan(ayar: &Ayar) -> Self {
        let pencere_sn = ayar.teshis.pencere_sn.max(20);
        let pay_sn = 30_u64;
        let aralik_ms = ayar.yenileme_ms.max(250);
        let tahmin_adet = ((pencere_sn.saturating_add(pay_sn)).saturating_mul(1000) / aralik_ms)
            .saturating_add(16);
        let en_cok_adet = (tahmin_adet as usize).clamp(120, 2400);
        Self::yeni(pencere_sn.saturating_add(pay_sn).saturating_mul(1000), en_cok_adet)
    }

    pub fn yeni(saklama_ms: u64, en_cok_adet: usize) -> Self {
        let gercek_adet = en_cok_adet.max(4);
        Self {
            olcumler: VecDeque::with_capacity(gercek_adet.min(512)),
            saklama_ms: saklama_ms.max(1_000),
            en_cok_adet: gercek_adet,
        }
    }

    /// Yeni ölçümü ekler ve süre/adet sınırlarının dışındaki eski örnekleri budar.
    pub fn ekle(&mut self, olcum: AjanOlcumu) {
        let son_zaman = olcum.olcum.zaman_ms;
        self.olcumler.push_back(olcum);

        while self.olcumler.len() > self.en_cok_adet {
            self.olcumler.pop_front();
        }

        if son_zaman > 0 {
            let sinir = son_zaman.saturating_sub(self.saklama_ms);
            while let Some(ilk) = self.olcumler.front() {
                if self.olcumler.len() > 2 && ilk.olcum.zaman_ms < sinir {
                    self.olcumler.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn temizle(&mut self) {
        self.olcumler.clear();
    }

    pub fn dilim(&mut self) -> &[AjanOlcumu] {
        self.olcumler.make_contiguous()
    }

    pub fn son_olcum(&self) -> Option<AjanOlcumu> {
        self.olcumler.back().cloned()
    }

    #[cfg(test)]
    pub fn uzunluk(&self) -> usize {
        self.olcumler.len()
    }
}

/// Özet kartının "Yetersiz veri" durumundaki kısa nedeni.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YetersizNeden {
    SureYetersiz { olculen_sn: u64, gereken_sn: u64 },
    EskiAjan,
}

/// Özet sayfasındaki ana durum kartının üç durumu.
#[derive(Debug, Clone, PartialEq)]
pub enum OzetDurumu {
    YetersizVeri(YetersizNeden),
    Sorun(Vec<Sonuc>),
    Yolunda { bilgiler: Vec<Sonuc> },
}

/// Ölçüm diliminde son `pencere_sn` içinde gerçekten ölçülmüş süreyi (ms) hesaplar.
///
/// Uyku/kopukluk boşlukları (`> 15 sn` veya saat geri alımı) ölçülmüş süre sayılmaz
/// ve pencere sondan geriye giderken böyle bir boşlukta durur.
pub fn olculen_sure_ms(olcumler: &[AjanOlcumu], pencere_sn: u64) -> u64 {
    let pencere_ms = pencere_sn.saturating_mul(1000);
    if pencere_ms == 0 || olcumler.len() < 2 {
        return 0;
    }

    let araliklar: Vec<(u64, u64)> = olcumler
        .windows(2)
        .filter_map(|c| {
            let sure = c[1].olcum.zaman_ms.checked_sub(c[0].olcum.zaman_ms)?;
            (sure > 0 && sure <= EN_UZUN_ARA_MS).then_some((c[1].olcum.zaman_ms, sure))
        })
        .collect();

    let mut toplam = 0_u64;
    let mut bas = araliklar.len();
    while bas > 0 && toplam < pencere_ms {
        if let Some(&(sonraki_zaman, sonraki_sure)) = araliklar.get(bas) {
            let onceki_zaman = araliklar[bas - 1].0;
            let sonraki_baslangic = sonraki_zaman.saturating_sub(sonraki_sure);
            if onceki_zaman > sonraki_zaman
                || sonraki_baslangic.saturating_sub(onceki_zaman) > pencere_ms
            {
                break;
            }
        }
        bas -= 1;
        toplam = toplam.saturating_add(araliklar[bas].1);
    }
    toplam
}

/// Tek bir `Zorlanma` yapısında en az bir alanın dolu olup olmadığını kontrol eder.
pub fn zorlanma_dolu_mu(z: &Zorlanma) -> bool {
    z.cpu_isi_kisma_ms.is_some()
        || z.cpu_isi_kisma_sayisi.is_some()
        || z.cpu_baski.is_some()
        || z.bellek_baski.is_some()
        || z.disk_baski.is_some()
        || z.takas_giris_bayt_sn.is_some()
        || z.takas_cikis_bayt_sn.is_some()
        || z.gpu_kisitlama.iter().any(Option::is_some)
}

/// Ölçüm diliminde ajanın herhangi bir zorlanma alanı bildirip bildirmediğini kontrol eder.
pub fn zorlanma_var_mi(olcumler: &[AjanOlcumu]) -> bool {
    olcumler.iter().any(|o| zorlanma_dolu_mu(&o.zorlanma))
}

/// Canlı ölçüm diliminden Özet sayfasının üç durumundan birini seçer.
pub fn ozet_durumunu_sec(
    olcumler: &[AjanOlcumu],
    programlar: &[Program],
    ayar: &TeshisAyari,
) -> OzetDurumu {
    let gereken_sn = ayar.en_az_sn.min(ayar.pencere_sn);
    let gereken_ms = gereken_sn.saturating_mul(1000);
    let olculen_ms = olculen_sure_ms(olcumler, ayar.pencere_sn);

    if olculen_ms < gereken_ms {
        return OzetDurumu::YetersizVeri(YetersizNeden::SureYetersiz {
            olculen_sn: olculen_ms / 1000,
            gereken_sn,
        });
    }

    let sonuclar = olcumlerden(olcumler, programlar, ayar);
    let sorunlar: Vec<Sonuc> = sonuclar
        .iter()
        .filter(|s| matches!(s.onem, Onem::Uyari | Onem::Kritik))
        .take(EN_COK_NEDEN)
        .cloned()
        .collect();

    if !sorunlar.is_empty() {
        return OzetDurumu::Sorun(sorunlar);
    }

    if !zorlanma_var_mi(olcumler) && sonuclar.is_empty() {
        return OzetDurumu::YetersizVeri(YetersizNeden::EskiAjan);
    }

    let bilgiler: Vec<Sonuc> = sonuclar
        .into_iter()
        .filter(|s| s.onem == Onem::Bilgi)
        .take(EN_COK_NEDEN)
        .collect();

    OzetDurumu::Yolunda { bilgiler }
}

#[cfg(test)]
mod testler {
    use super::*;
    use ortak::ayar::Ayar;
    use ortak::olcum::{Baski, Cekirdek, Cpu, Gpu, GpuKisitlama, Olcum};
    use ortak::teshis::Tur;

    fn ayar() -> TeshisAyari {
        Ayar::metinden("").teshis
    }

    fn saglikli_olcum(sn: u64) -> AjanOlcumu {
        AjanOlcumu {
            olcum: Olcum {
                zaman_ms: sn * 1000,
                cpu: Cpu {
                    kullanim_yuzde: 25.0,
                    cekirdekler: vec![Cekirdek::default()],
                    ..Default::default()
                },
                ..Default::default()
            },
            zorlanma: Zorlanma {
                cpu_isi_kisma_ms: Some(0),
                cpu_baski: Some(Baski {
                    bir_kismi: 0.2,
                    tamami: None,
                }),
                bellek_baski: Some(Baski {
                    bir_kismi: 0.0,
                    tamami: Some(0.0),
                }),
                disk_baski: Some(Baski {
                    bir_kismi: 0.1,
                    tamami: Some(0.0),
                }),
                ..Default::default()
            },
        }
    }

    #[test]
    fn yetersiz_sure_ve_bosluk_hesabi() {
        let a = ayar();
        // 15 örnek = 14 sn < 20 sn
        let kisa: Vec<AjanOlcumu> = (1..=15).map(saglikli_olcum).collect();
        assert_eq!(olculen_sure_ms(&kisa, a.pencere_sn), 14_000);
        assert_eq!(
            ozet_durumunu_sec(&kisa, &[], &a),
            OzetDurumu::YetersizVeri(YetersizNeden::SureYetersiz {
                olculen_sn: 14,
                gereken_sn: 20,
            })
        );

        // 15 sn + 1 saat uyku boşluğu + 10 sn -> sondan geriye yalnız 9 sn sayılır
        let mut bosluklu: Vec<AjanOlcumu> = (1..=16).map(saglikli_olcum).collect();
        bosluklu.extend((3700..=3709).map(saglikli_olcum));
        assert_eq!(olculen_sure_ms(&bosluklu, a.pencere_sn), 9_000);
        assert!(matches!(
            ozet_durumunu_sec(&bosluklu, &[], &a),
            OzetDurumu::YetersizVeri(YetersizNeden::SureYetersiz { olculen_sn: 9, .. })
        ));
    }

    #[test]
    fn eski_ajan_zorlanma_yoksa_yolunda_demez() {
        let a = ayar();
        let eski: Vec<AjanOlcumu> = (1..=30)
            .map(|sn| AjanOlcumu {
                olcum: Olcum {
                    zaman_ms: sn * 1000,
                    ..Default::default()
                },
                zorlanma: Zorlanma::default(),
            })
            .collect();
        assert_eq!(
            ozet_durumunu_sec(&eski, &[], &a),
            OzetDurumu::YetersizVeri(YetersizNeden::EskiAjan)
        );
    }

    #[test]
    fn saglikli_ve_yeterli_veri_yolunda_doner() {
        let a = ayar();
        let dizi: Vec<AjanOlcumu> = (1..=25).map(saglikli_olcum).collect();
        assert_eq!(
            ozet_durumunu_sec(&dizi, &[], &a),
            OzetDurumu::Yolunda {
                bilgiler: Vec::new(),
            }
        );
    }

    #[test]
    fn bilgi_tek_basina_yolunda_kalir() {
        let a = ayar();
        let dizi: Vec<AjanOlcumu> = (1..=25)
            .map(|sn| {
                let mut o = saglikli_olcum(sn);
                o.olcum.gpular = vec![Gpu {
                    ad: "RTX".to_owned(),
                    kullanim_yuzde: Some(99),
                    sicaklik_c: Some(68),
                    ..Default::default()
                }];
                o.zorlanma.gpu_kisitlama = vec![Some(GpuKisitlama {
                    sicaklik: false,
                    guc: false,
                })];
                o
            })
            .collect();
        match ozet_durumunu_sec(&dizi, &[], &a) {
            OzetDurumu::Yolunda { bilgiler } => {
                assert_eq!(bilgiler.len(), 1);
                assert_eq!(bilgiler[0].tur, Tur::GpuSiniri);
                assert_eq!(bilgiler[0].onem, Onem::Bilgi);
            }
            diger => panic!("Bilgi tek başına Yolunda olmalıydı, gelen: {diger:?}"),
        }
    }

    #[test]
    fn sorun_durumunda_en_cok_uc_neden_ve_sira_korunur() {
        let a = ayar();
        // 4 ayrı Uyarı/Kritik nedeni aynı anda tetikle: BellekBaskisi, CpuIsinma, CpuDoygun, GpuIsinma
        let dizi: Vec<AjanOlcumu> = (1..=26)
            .map(|sn| AjanOlcumu {
                olcum: Olcum {
                    zaman_ms: sn * 1000,
                    cpu: Cpu {
                        kullanim_yuzde: 98.0,
                        sicaklik_c: Some(97.0),
                        cekirdekler: vec![Cekirdek::default()],
                        ..Default::default()
                    },
                    gpular: vec![Gpu {
                        ad: "RTX".to_owned(),
                        kullanim_yuzde: Some(99),
                        sicaklik_c: Some(92),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                zorlanma: Zorlanma {
                    cpu_isi_kisma_ms: Some(700),
                    cpu_baski: Some(Baski {
                        bir_kismi: 50.0,
                        tamami: None,
                    }),
                    bellek_baski: Some(Baski {
                        bir_kismi: 30.0,
                        tamami: Some(10.0),
                    }),
                    gpu_kisitlama: vec![Some(GpuKisitlama {
                        sicaklik: true,
                        guc: false,
                    })],
                    ..Default::default()
                },
            })
            .collect();

        match ozet_durumunu_sec(&dizi, &[], &a) {
            OzetDurumu::Sorun(nedenler) => {
                assert_eq!(nedenler.len(), 3);
                // Kritik olanlar Tur sırasıyla başa gelir: BellekBaskisi, CpuIsinma, GpuIsinma
                assert_eq!(
                    nedenler.iter().map(|s| s.tur).collect::<Vec<_>>(),
                    vec![Tur::BellekBaskisi, Tur::CpuIsinma, Tur::GpuIsinma]
                );
            }
            diger => panic!("Sorun bekleniyordu, gelen: {diger:?}"),
        }
    }

    #[test]
    fn tampon_adet_ve_sure_sinirini_korur() {
        let mut t = TeshisTamponu::yeni(10_000, 5);
        for sn in 1..=8 {
            t.ekle(saglikli_olcum(sn));
        }
        assert_eq!(t.uzunluk(), 5);
        t.temizle();
        assert_eq!(t.uzunluk(), 0);
    }
}
