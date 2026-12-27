//! İki zaman aralığını karşılaştırma: takvim sınırları (yerel saat / yaz saati uyumlu),
//! özel aralık doğrulama, belirgin fark eşikleri, yetersiz veri kontrolü, arka plan
//! okuma/hesap ve belirlenimli demo verisi.

use std::collections::HashMap;
use std::path::Path;

use gtk::glib;

use ortak::ayar::Ayar;
use ortak::kayit::{
    dosyalar, karsilastir, oku, Deger, GpuKaydi, Karsilastirma, Katman, Kayit, Program,
};

use super::{bellek_yuzde, gpu_kaydi_bul, katmanlari_birlestir, Aralik};

// --- Belirgin fark eşikleri (hem mutlak hem göreli koşul aranır) ---

/// Yüzde değerlerinde (CPU, GPU) en az mutlak puan farkı.
pub const BELIRGIN_YUZDE_PUAN: f64 = 10.0;
/// Yüzde değerlerinde en az göreli değişim oranı (%25).
pub const BELIRGIN_YUZDE_GORELI: f64 = 0.25;
/// Sıcaklıkta (°C) en az mutlak fark.
pub const BELIRGIN_SICAKLIK_C: f64 = 5.0;
/// Sıcaklıkta en az göreli değişim oranı (%8).
pub const BELIRGIN_SICAKLIK_GORELI: f64 = 0.08;
/// Bellek kullanımında toplam belleğe göre en az mutlak yüzde puan farkı.
pub const BELIRGIN_BELLEK_YUZDE_PUAN: f64 = 10.0;
/// Bellek kullanımında en az göreli değişim oranı (%20).
pub const BELIRGIN_BELLEK_GORELI: f64 = 0.20;
/// Disk hızında en az kat oranı (2 kat artış ya da yarıya düşüş).
pub const BELIRGIN_DISK_KAT: f64 = 2.0;
/// Disk hızında en az mutlak fark (5 MB/sn).
pub const BELIRGIN_DISK_BAYT_SN: f64 = 5_000_000.0;

/// Uzun aralıklarda istenen en az kayıt süresi (10 dakika).
const EN_AZ_UZUN_KAYIT_MS: u64 = 10 * 60_000;
/// Çok kısa özel aralıklarda istenen taban kayıt süresi (10 saniye).
const EN_AZ_KISA_KAYIT_MS: u64 = 10_000;

/// Karşılaştırma hazır seçimleri.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HazirSecim {
    #[default]
    DunBugun,
    Son1Saat,
    Son7Gun,
    Ozel,
}

/// Kapalı zaman aralığı (`bas_ms..=son_ms`, Unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZamanDilimi {
    pub bas_ms: u64,
    pub son_ms: u64,
}

impl ZamanDilimi {
    pub fn sure_ms(self) -> u64 {
        self.son_ms.saturating_sub(self.bas_ms)
    }
}

/// Birinci (eski, solda) ve ikinci (yeni, sağda) karşılaştırma aralıkları.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KarsilastirmaAraligi {
    pub birinci: ZamanDilimi,
    pub ikinci: ZamanDilimi,
}

/// Özel aralık doğrulama hatası.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OzelAralikHatasi {
    BitisBaslangictanOnce,
    Gelecekte,
}

/// Belirgin değişim saptanan ölçüm türü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FarkOlcusu {
    Cpu,
    Gpu { sira: usize, ad: String, coklu: bool },
    Bellek,
    CpuSicaklik,
    GpuSicaklik { sira: usize, ad: String, coklu: bool },
    DiskOkuma,
    DiskYazma,
}

/// İki aralık arasında hem mutlak hem göreli eşiği aşan belirgin fark.
#[derive(Debug, Clone, PartialEq)]
pub struct BelirginFark {
    pub olcu: FarkOlcusu,
    pub artti: bool,
    pub birinci: f64,
    pub ikinci: f64,
}

/// Arka plan iş parçacığından dönen eksiksiz karşılaştırma sonucu.
#[derive(Debug, Clone, PartialEq)]
pub struct KarsilastirmaSonucu {
    pub aralik: KarsilastirmaAraligi,
    pub karsilastirma: Karsilastirma,
    pub yeterli_veri: bool,
    pub birinci_sure_ms: u64,
    pub ikinci_sure_ms: u64,
    pub farklar: Vec<BelirginFark>,
    pub hic_dosya_yok: bool,
    pub kayit_kapali_notu: bool,
}

fn dt_ms(dt: &glib::DateTime) -> u64 {
    (dt.to_unix().max(0) as u64).saturating_mul(1_000)
}

/// Yerel saat ve yaz saati (DST) geçişlerini koruyarak hazır aralık sınırlarını hesaplar.
///
/// `86_400_000 ms` çıkarmaz; `glib::DateTime`'ın takvim aritmetiğini kullanır.
pub fn hazir_aralik_hesapla(secim: HazirSecim, simdi: &glib::DateTime) -> KarsilastirmaAraligi {
    let tz = simdi.timezone();
    let simdi_ms = dt_ms(simdi);

    match secim {
        HazirSecim::DunBugun | HazirSecim::Ozel => {
            let bugun_bas = glib::DateTime::new(
                &tz,
                simdi.year(),
                simdi.month(),
                simdi.day_of_month(),
                0,
                0,
                0.0,
            )
            .map(|d| dt_ms(&d))
            .unwrap_or(simdi_ms);

            let dun = simdi.add_days(-1).ok();
            let dun_bas = dun
                .as_ref()
                .and_then(|d| {
                    glib::DateTime::new(&tz, d.year(), d.month(), d.day_of_month(), 0, 0, 0.0).ok()
                })
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|| bugun_bas.saturating_sub(86_400_000));

            let dun_son = dun
                .as_ref()
                .and_then(|d| {
                    glib::DateTime::new(
                        &tz,
                        d.year(),
                        d.month(),
                        d.day_of_month(),
                        simdi.hour(),
                        simdi.minute(),
                        f64::from(simdi.second()),
                    )
                    .ok()
                })
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|| dun_bas.saturating_add(simdi_ms.saturating_sub(bugun_bas)));

            KarsilastirmaAraligi {
                birinci: ZamanDilimi {
                    bas_ms: dun_bas,
                    son_ms: dun_son.max(dun_bas),
                },
                ikinci: ZamanDilimi {
                    bas_ms: bugun_bas,
                    son_ms: simdi_ms.max(bugun_bas),
                },
            }
        }
        HazirSecim::Son1Saat => {
            let bir_once = simdi
                .add_hours(-1)
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|_| simdi_ms.saturating_sub(3_600_000));
            let iki_once = simdi
                .add_hours(-2)
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|_| bir_once.saturating_sub(3_600_000));
            KarsilastirmaAraligi {
                birinci: ZamanDilimi {
                    bas_ms: iki_once,
                    son_ms: bir_once,
                },
                ikinci: ZamanDilimi {
                    bas_ms: bir_once,
                    son_ms: simdi_ms,
                },
            }
        }
        HazirSecim::Son7Gun => {
            let yedi_once = simdi
                .add_days(-7)
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|_| simdi_ms.saturating_sub(7 * 86_400_000));
            let ondort_once = simdi
                .add_days(-14)
                .map(|d| dt_ms(&d))
                .unwrap_or_else(|_| yedi_once.saturating_sub(7 * 86_400_000));
            KarsilastirmaAraligi {
                birinci: ZamanDilimi {
                    bas_ms: ondort_once,
                    son_ms: yedi_once,
                },
                ikinci: ZamanDilimi {
                    bas_ms: yedi_once,
                    son_ms: simdi_ms,
                },
            }
        }
    }
}

/// Özel zaman dilimini doğrular: bitiş başlangıçtan önce veya gelecekte olamaz.
pub fn ozel_dilim_dogrula(
    dilim: ZamanDilimi,
    simdi_ms: u64,
) -> Result<ZamanDilimi, OzelAralikHatasi> {
    if dilim.son_ms <= dilim.bas_ms {
        return Err(OzelAralikHatasi::BitisBaslangictanOnce);
    }
    if dilim.bas_ms > simdi_ms || dilim.son_ms > simdi_ms {
        return Err(OzelAralikHatasi::Gelecekte);
    }
    Ok(dilim)
}

/// Verilen yerel gün (bugünden `gun_geriye` gün önce) ve saat/dakikadan doğrulanmış dilim kurar.
pub fn ozel_gun_dilimi(
    simdi: &glib::DateTime,
    gun_geriye: u32,
    bas_saat: i32,
    bas_dk: i32,
    bit_saat: i32,
    bit_dk: i32,
) -> Result<ZamanDilimi, OzelAralikHatasi> {
    let tz = simdi.timezone();
    let hedef_gun = simdi
        .add_days(-(gun_geriye as i32))
        .map_err(|_| OzelAralikHatasi::BitisBaslangictanOnce)?;
    let bas = glib::DateTime::new(
        &tz,
        hedef_gun.year(),
        hedef_gun.month(),
        hedef_gun.day_of_month(),
        bas_saat,
        bas_dk,
        0.0,
    )
    .map_err(|_| OzelAralikHatasi::BitisBaslangictanOnce)?;
    let son = glib::DateTime::new(
        &tz,
        hedef_gun.year(),
        hedef_gun.month(),
        hedef_gun.day_of_month(),
        bit_saat,
        bit_dk,
        0.0,
    )
    .map_err(|_| OzelAralikHatasi::BitisBaslangictanOnce)?;
    ozel_dilim_dogrula(
        ZamanDilimi {
            bas_ms: dt_ms(&bas),
            son_ms: dt_ms(&son),
        },
        dt_ms(simdi),
    )
}

/// Bir aralıkta karşılaştırma cümlesi kurabilmek için gereken en az kayıt süresi (ms).
///
/// Aralık en az 100 dakikaysa `max(%10, 10 dk)`; daha kısa aralıklarda aralığın `%10`'u
/// (en az 10 sn) aranır.
pub fn en_az_kayit_ms(aralik_sure_ms: u64) -> u64 {
    if aralik_sure_ms == 0 {
        return EN_AZ_KISA_KAYIT_MS;
    }
    let yuzde_on = aralik_sure_ms / 10;
    if aralik_sure_ms >= 10 * EN_AZ_UZUN_KAYIT_MS {
        yuzde_on.max(EN_AZ_UZUN_KAYIT_MS)
    } else {
        yuzde_on.max(EN_AZ_KISA_KAYIT_MS).min(aralik_sure_ms)
    }
}

/// İki aralıkta da karşılaştırma sonucu kuracak kadar kayıt var mı.
pub fn veri_yeterli_mi(aralik: KarsilastirmaAraligi, birinci_ms: u64, ikinci_ms: u64) -> bool {
    birinci_ms > 0
        && ikinci_ms > 0
        && birinci_ms >= en_az_kayit_ms(aralik.birinci.sure_ms())
        && ikinci_ms >= en_az_kayit_ms(aralik.ikinci.sure_ms())
}

fn yuzde_belirgin_mi(eski: f64, yeni: f64) -> bool {
    if !eski.is_finite() || !yeni.is_finite() {
        return false;
    }
    let fark = (yeni - eski).abs();
    fark >= BELIRGIN_YUZDE_PUAN && (fark / eski.abs().max(1.0)) >= BELIRGIN_YUZDE_GORELI
}

fn sicaklik_belirgin_mi(eski: f64, yeni: f64) -> bool {
    if !eski.is_finite() || !yeni.is_finite() {
        return false;
    }
    let fark = (yeni - eski).abs();
    fark >= BELIRGIN_SICAKLIK_C && (fark / eski.abs().max(1.0)) >= BELIRGIN_SICAKLIK_GORELI
}

fn bellek_belirgin_mi(eski_yuzde: f64, yeni_yuzde: f64) -> bool {
    if !eski_yuzde.is_finite() || !yeni_yuzde.is_finite() {
        return false;
    }
    let fark = (yeni_yuzde - eski_yuzde).abs();
    fark >= BELIRGIN_BELLEK_YUZDE_PUAN
        && (fark / eski_yuzde.abs().max(1.0)) >= BELIRGIN_BELLEK_GORELI
}

fn disk_belirgin_mi(eski: f64, yeni: f64) -> bool {
    if !eski.is_finite() || !yeni.is_finite() || eski < 0.0 || yeni < 0.0 {
        return false;
    }
    let fark = (yeni - eski).abs();
    if fark < BELIRGIN_DISK_BAYT_SN {
        return false;
    }
    let buyuk = eski.max(yeni);
    let kucuk = eski.min(yeni);
    (buyuk / kucuk.max(1.0)) >= BELIRGIN_DISK_KAT
}

/// İki aralık arasındaki belirgin (hem mutlak hem göreli eşiği aşan) değişimleri çıkarır.
pub fn belirgin_degisimler(k: &Karsilastirma) -> Vec<BelirginFark> {
    let (Some(a), Some(b)) = (&k.birinci, &k.ikinci) else {
        return Vec::new();
    };
    let mut farklar = Vec::new();

    if let (Some(ac), Some(bc)) = (a.cpu, b.cpu) {
        if yuzde_belirgin_mi(ac.ort, bc.ort) {
            farklar.push(BelirginFark {
                olcu: FarkOlcusu::Cpu,
                artti: bc.ort > ac.ort,
                birinci: ac.ort,
                ikinci: bc.ort,
            });
        }
    }

    if let (Some(ar), Some(br)) = (bellek_yuzde(a), bellek_yuzde(b)) {
        if bellek_belirgin_mi(ar.ort, br.ort) {
            farklar.push(BelirginFark {
                olcu: FarkOlcusu::Bellek,
                artti: br.ort > ar.ort,
                birinci: ar.ort,
                ikinci: br.ort,
            });
        }
    }

    if let (Some(as_), Some(bs_)) = (a.cpu_sicaklik_c, b.cpu_sicaklik_c) {
        if sicaklik_belirgin_mi(as_.ort, bs_.ort) {
            farklar.push(BelirginFark {
                olcu: FarkOlcusu::CpuSicaklik,
                artti: bs_.ort > as_.ort,
                birinci: as_.ort,
                ikinci: bs_.ort,
            });
        }
    }

    let coklu_gpu = a.gpular.len().max(b.gpular.len()) > 1;
    let mut ad_sayaci: HashMap<&str, usize> = HashMap::new();
    for ag in &a.gpular {
        let sira = *ad_sayaci
            .entry(ag.ad.as_str())
            .and_modify(|n| *n += 1)
            .or_insert(0);
        let Some(bg) = gpu_kaydi_bul(&b.gpular, sira, &ag.ad) else {
            continue;
        };
        if let (Some(ak), Some(bk)) = (ag.kullanim, bg.kullanim) {
            if yuzde_belirgin_mi(ak.ort, bk.ort) {
                farklar.push(BelirginFark {
                    olcu: FarkOlcusu::Gpu {
                        sira,
                        ad: ag.ad.clone(),
                        coklu: coklu_gpu,
                    },
                    artti: bk.ort > ak.ort,
                    birinci: ak.ort,
                    ikinci: bk.ort,
                });
            }
        }
        if let (Some(as_), Some(bs_)) = (ag.sicaklik_c, bg.sicaklik_c) {
            if sicaklik_belirgin_mi(as_.ort, bs_.ort) {
                farklar.push(BelirginFark {
                    olcu: FarkOlcusu::GpuSicaklik {
                        sira,
                        ad: ag.ad.clone(),
                        coklu: coklu_gpu,
                    },
                    artti: bs_.ort > as_.ort,
                    birinci: as_.ort,
                    ikinci: bs_.ort,
                });
            }
        }
    }

    if let (Some(ao), Some(bo)) = (a.disk_okuma_sn, b.disk_okuma_sn) {
        if disk_belirgin_mi(ao.ort, bo.ort) {
            farklar.push(BelirginFark {
                olcu: FarkOlcusu::DiskOkuma,
                artti: bo.ort > ao.ort,
                birinci: ao.ort,
                ikinci: bo.ort,
            });
        }
    }
    if let (Some(ay), Some(by)) = (a.disk_yazma_sn, b.disk_yazma_sn) {
        if disk_belirgin_mi(ay.ort, by.ort) {
            farklar.push(BelirginFark {
                olcu: FarkOlcusu::DiskYazma,
                artti: by.ort > ay.ort,
                birinci: ay.ort,
                ikinci: by.ort,
            });
        }
    }

    farklar
}

fn dilim_kayitlari_oku(klasor: &Path, dilim: ZamanDilimi) -> Vec<Kayit> {
    let aralik_turu = if dilim.sure_ms() <= 86_400_000 {
        Aralik::Saat24
    } else {
        Aralik::Gun30
    };
    let ayrinti = oku(klasor, Katman::Ayrinti, dilim.bas_ms, dilim.son_ms);
    let ozet = oku(klasor, Katman::Ozet, dilim.bas_ms, dilim.son_ms);
    katmanlari_birlestir(aralik_turu, ayrinti, ozet)
        .into_iter()
        .map(|z| z.kayit)
        .collect()
}

/// Arka plan iş parçacığında iki aralığı okuyup birleştirir ve karşılaştırma sonucunu üretir.
pub fn klasorden_karsilastir(
    klasor: &Path,
    aralik: KarsilastirmaAraligi,
    ayar: &Ayar,
) -> KarsilastirmaSonucu {
    let hic_dosya_yok = dosyalar(klasor, Katman::Ayrinti).is_empty()
        && dosyalar(klasor, Katman::Ozet).is_empty();
    let kayit_kapali_notu = !ayar.kara_kutu.acik;

    if hic_dosya_yok {
        return KarsilastirmaSonucu {
            aralik,
            karsilastirma: Karsilastirma::default(),
            yeterli_veri: false,
            birinci_sure_ms: 0,
            ikinci_sure_ms: 0,
            farklar: Vec::new(),
            hic_dosya_yok: true,
            kayit_kapali_notu,
        };
    }

    let birinci_k = dilim_kayitlari_oku(klasor, aralik.birinci);
    let ikinci_k = dilim_kayitlari_oku(klasor, aralik.ikinci);
    sonuc_paketle(aralik, &birinci_k, &ikinci_k, false, kayit_kapali_notu)
}

fn sonuc_paketle(
    aralik: KarsilastirmaAraligi,
    birinci: &[Kayit],
    ikinci: &[Kayit],
    hic_dosya_yok: bool,
    kayit_kapali_notu: bool,
) -> KarsilastirmaSonucu {
    let kars = karsilastir(birinci, ikinci);
    let birinci_sure_ms = kars.birinci.as_ref().map_or(0, |k| k.sure_ms);
    let ikinci_sure_ms = kars.ikinci.as_ref().map_or(0, |k| k.sure_ms);
    let yeterli_veri = veri_yeterli_mi(aralik, birinci_sure_ms, ikinci_sure_ms);
    let farklar = if yeterli_veri {
        belirgin_degisimler(&kars)
    } else {
        Vec::new()
    };
    KarsilastirmaSonucu {
        aralik,
        karsilastirma: kars,
        yeterli_veri,
        birinci_sure_ms,
        ikinci_sure_ms,
        farklar,
        hic_dosya_yok,
        kayit_kapali_notu,
    }
}

/// `--demo` ve `--demo-sorun` için Dün/Bugün arasında belirgin fark gösteren demo karşılaştırması.
pub fn demo_karsilastirma_uret(aralik: KarsilastirmaAraligi, silindi: bool) -> KarsilastirmaSonucu {
    if silindi {
        return KarsilastirmaSonucu {
            aralik,
            karsilastirma: Karsilastirma::default(),
            yeterli_veri: false,
            birinci_sure_ms: 0,
            ikinci_sure_ms: 0,
            farklar: Vec::new(),
            hic_dosya_yok: true,
            kayit_kapali_notu: false,
        };
    }

    let gib = 1024.0 * 1024.0 * 1024.0;
    let ram_toplam = (32.0 * gib) as u64;
    let sure_hesap = |dilim: ZamanDilimi| {
        let toplam = dilim.sure_ms();
        if toplam == 0 {
            0
        } else {
            (toplam * 8 / 10).max(1_000).min(toplam)
        }
    };
    let sure_1 = sure_hesap(aralik.birinci);
    let sure_2 = sure_hesap(aralik.ikinci);

    let prog = |ad: &str, cpu: f64, ram_gb: f64| Program {
        ad: ad.to_owned(),
        cpu: Deger::tek(cpu),
        ram: Deger::tek(ram_gb * gib),
        bekleme: None,
    };

    // Eski aralık (dün / önceki): sakin kullanım
    let eski = Kayit {
        zaman_ms: aralik.birinci.son_ms,
        sure_ms: sure_1,
        cpu: Some(Deger { ort: 21.0, tepe: 48.0 }),
        cpu_sicaklik_c: Some(Deger { ort: 56.0, tepe: 68.0 }),
        ram: Some(Deger {
            ort: 11.8 * gib,
            tepe: 14.2 * gib,
        }),
        ram_toplam,
        takas: Some(Deger {
            ort: 0.4 * gib,
            tepe: 0.6 * gib,
        }),
        disk_okuma_sn: Some(Deger {
            ort: 11_000_000.0,
            tepe: 42_000_000.0,
        }),
        disk_yazma_sn: Some(Deger {
            ort: 4_500_000.0,
            tepe: 18_000_000.0,
        }),
        ag_indirme_sn: Some(Deger {
            ort: 1_400_000.0,
            tepe: 5_200_000.0,
        }),
        ag_yukleme_sn: Some(Deger {
            ort: 320_000.0,
            tepe: 1_100_000.0,
        }),
        fan_devir: Some(Deger {
            ort: 1_480.0,
            tepe: 1_950.0,
        }),
        gpular: vec![GpuKaydi {
            ad: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
            kullanim: Some(Deger { ort: 24.0, tepe: 52.0 }),
            sicaklik_c: Some(Deger { ort: 58.0, tepe: 67.0 }),
            ..Default::default()
        }],
        programlar: vec![
            prog("firefox", 6.5, 2.6),
            prog("code", 4.1, 1.9),
            prog("gnome-shell", 2.0, 0.5),
            prog("pipewire", 0.5, 0.08),
        ],
        program_sure_ms: sure_1,
        ..Default::default()
    };

    // Yeni aralık (bugün / son): yoğun çalışma, belirgin CPU/RAM/sıcaklık/disk artışı
    let yeni = Kayit {
        zaman_ms: aralik.ikinci.son_ms,
        sure_ms: sure_2,
        cpu: Some(Deger { ort: 49.0, tepe: 89.0 }),
        cpu_sicaklik_c: Some(Deger { ort: 74.0, tepe: 91.0 }),
        ram: Some(Deger {
            ort: 21.6 * gib,
            tepe: 26.8 * gib,
        }),
        ram_toplam,
        takas: Some(Deger {
            ort: 2.1 * gib,
            tepe: 3.4 * gib,
        }),
        disk_okuma_sn: Some(Deger {
            ort: 42_000_000.0,
            tepe: 160_000_000.0,
        }),
        disk_yazma_sn: Some(Deger {
            ort: 19_000_000.0,
            tepe: 75_000_000.0,
        }),
        ag_indirme_sn: Some(Deger {
            ort: 4_600_000.0,
            tepe: 14_800_000.0,
        }),
        ag_yukleme_sn: Some(Deger {
            ort: 980_000.0,
            tepe: 3_200_000.0,
        }),
        fan_devir: Some(Deger {
            ort: 2_380.0,
            tepe: 2_980.0,
        }),
        gpular: vec![GpuKaydi {
            ad: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
            kullanim: Some(Deger { ort: 54.0, tepe: 88.0 }),
            sicaklik_c: Some(Deger { ort: 72.0, tepe: 82.0 }),
            ..Default::default()
        }],
        programlar: vec![
            prog("rustc", 24.0, 4.2),
            prog("firefox", 11.2, 6.4),
            prog("blender", 8.5, 5.1),
            prog("code", 5.8, 2.8),
            prog("gnome-shell", 2.4, 0.6),
        ],
        program_sure_ms: sure_2,
        ..Default::default()
    };

    sonuc_paketle(aralik, &[eski], &[yeni], false, false)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn belirgin_fark_esik_kurali_mutlak_ve_goreli_ister() {
        // Yüzde: 50 -> 55 (mutlak 5 < 10) belirgin değil
        assert!(!yuzde_belirgin_mi(50.0, 55.0));
        // Yüzde: 80 -> 90 (mutlak 10 >= 10 ama göreli %12,5 < %25) belirgin değil
        assert!(!yuzde_belirgin_mi(80.0, 90.0));
        // Yüzde: 22 -> 48 (mutlak 26 ve göreli > %100) belirgin
        assert!(yuzde_belirgin_mi(22.0, 48.0));

        // Sıcaklık: 60 -> 64 (4°C < 5°C) değil; 60 -> 67 (7°C ve %11,6 >= %8) belirgin
        assert!(!sicaklik_belirgin_mi(60.0, 64.0));
        assert!(sicaklik_belirgin_mi(60.0, 67.0));

        // Bellek: 35% -> 42% (7 puan < 10) değil; 35% -> 50% (15 puan ve %42 >= %20) belirgin
        assert!(!bellek_belirgin_mi(35.0, 42.0));
        assert!(bellek_belirgin_mi(35.0, 50.0));

        // Disk: 1 MB -> 3 MB (3 kat ama fark 2 MB < 5 MB) değil
        assert!(!disk_belirgin_mi(1_000_000.0, 3_000_000.0));
        // Disk: 10 MB -> 18 MB (8 MB >= 5 MB ama 1,8 kat < 2) değil
        assert!(!disk_belirgin_mi(10_000_000.0, 18_000_000.0));
        // Disk: 10 MB -> 25 MB (15 MB >= 5 MB ve 2,5 kat >= 2) belirgin
        assert!(disk_belirgin_mi(10_000_000.0, 25_000_000.0));
    }

    #[test]
    fn yetersiz_veri_kurali_uzun_ve_kisa_aralik() {
        let dilim_24s = ZamanDilimi {
            bas_ms: 0,
            son_ms: 24 * 3_600_000,
        };
        let aralik_24s = KarsilastirmaAraligi {
            birinci: dilim_24s,
            ikinci: dilim_24s,
        };
        // 24 saatte %10 = 2,4 saat = 8_640_000 ms
        assert!(!veri_yeterli_mi(aralik_24s, 600_000, 10_000_000));
        assert!(veri_yeterli_mi(aralik_24s, 9_000_000, 9_000_000));

        // 1 saatte orantılı %10 = 6 dk = 360_000 ms
        let dilim_1s = ZamanDilimi {
            bas_ms: 0,
            son_ms: 3_600_000,
        };
        let aralik_1s = KarsilastirmaAraligi {
            birinci: dilim_1s,
            ikinci: dilim_1s,
        };
        assert!(!veri_yeterli_mi(aralik_1s, 300_000, 1_800_000));
        assert!(veri_yeterli_mi(aralik_1s, 400_000, 400_000));
    }

    #[test]
    fn hazir_aralik_gun_basi_ve_ayni_saat_dilimi() {
        let tz = glib::TimeZone::new(Some("Europe/Istanbul"));
        let simdi = glib::DateTime::new(&tz, 2026, 6, 15, 14, 30, 0.0).unwrap();

        let db = hazir_aralik_hesapla(HazirSecim::DunBugun, &simdi);
        let b1 = glib::DateTime::from_unix_utc((db.birinci.bas_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&tz)
            .unwrap();
        let s1 = glib::DateTime::from_unix_utc((db.birinci.son_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&tz)
            .unwrap();
        let b2 = glib::DateTime::from_unix_utc((db.ikinci.bas_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&tz)
            .unwrap();
        let s2 = glib::DateTime::from_unix_utc((db.ikinci.son_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&tz)
            .unwrap();

        assert_eq!((b1.day_of_month(), b1.hour(), b1.minute()), (14, 0, 0));
        assert_eq!((s1.day_of_month(), s1.hour(), s1.minute()), (14, 14, 30));
        assert_eq!((b2.day_of_month(), b2.hour(), b2.minute()), (15, 0, 0));
        assert_eq!((s2.day_of_month(), s2.hour(), s2.minute()), (15, 14, 30));

        // Yaz saati geçiş günü (Europe/Berlin, 29 Mart 2026 02:00 -> 03:00):
        // gün başı 00:00 ve dünün aynı yerel saati 14:30 korunur.
        let dst_tz = glib::TimeZone::new(Some("Europe/Berlin"));
        let dst_gun = glib::DateTime::new(&dst_tz, 2026, 3, 29, 14, 30, 0.0).unwrap();
        let dst_db = hazir_aralik_hesapla(HazirSecim::DunBugun, &dst_gun);
        let dst_b2 = glib::DateTime::from_unix_utc((dst_db.ikinci.bas_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&dst_tz)
            .unwrap();
        let dst_s1 = glib::DateTime::from_unix_utc((dst_db.birinci.son_ms / 1000) as i64)
            .unwrap()
            .to_timezone(&dst_tz)
            .unwrap();
        assert_eq!((dst_b2.day_of_month(), dst_b2.hour()), (29, 0));
        assert_eq!((dst_s1.day_of_month(), dst_s1.hour(), dst_s1.minute()), (28, 14, 30));
    }

    #[test]
    fn ozel_aralik_dogrulama_gecersizleri_reddeder() {
        let simdi_ms = 1_750_000_000_000_u64;
        assert_eq!(
            ozel_dilim_dogrula(
                ZamanDilimi {
                    bas_ms: simdi_ms - 10_000,
                    son_ms: simdi_ms - 20_000,
                },
                simdi_ms
            ),
            Err(OzelAralikHatasi::BitisBaslangictanOnce)
        );
        assert_eq!(
            ozel_dilim_dogrula(
                ZamanDilimi {
                    bas_ms: simdi_ms - 10_000,
                    son_ms: simdi_ms + 5_000,
                },
                simdi_ms
            ),
            Err(OzelAralikHatasi::Gelecekte)
        );
        assert!(ozel_dilim_dogrula(
            ZamanDilimi {
                bas_ms: simdi_ms - 60_000,
                son_ms: simdi_ms - 10_000,
            },
            simdi_ms
        )
        .is_ok());
    }

    #[test]
    fn demo_karsilastirma_belirgin_fark_uretir() {
        let tz = glib::TimeZone::new(Some("Europe/Istanbul"));
        let simdi = glib::DateTime::new(&tz, 2026, 6, 15, 16, 0, 0.0).unwrap();
        let aralik = hazir_aralik_hesapla(HazirSecim::DunBugun, &simdi);
        let sonuc = demo_karsilastirma_uret(aralik, false);
        assert!(sonuc.yeterli_veri);
        assert!(sonuc.farklar.iter().any(|f| f.olcu == FarkOlcusu::Cpu && f.artti));
        assert!(sonuc.farklar.iter().any(|f| f.olcu == FarkOlcusu::Bellek && f.artti));
        assert!(sonuc
            .karsilastirma
            .programlar
            .iter()
            .any(|p| p.ad == "rustc" && p.birinci.is_none() && p.ikinci.is_some()));

        // Gece yarısından hemen sonra (00:15): kaydedilen süre aralığın kendisinden uzun olamaz.
        let gece = glib::DateTime::new(&tz, 2026, 6, 15, 0, 15, 0.0).unwrap();
        let gece_aralik = hazir_aralik_hesapla(HazirSecim::DunBugun, &gece);
        let gece_sonuc = demo_karsilastirma_uret(gece_aralik, false);
        assert!(gece_sonuc.birinci_sure_ms <= gece_aralik.birinci.sure_ms());
        assert!(gece_sonuc.ikinci_sure_ms <= gece_aralik.ikinci.sure_ms());
    }
}
