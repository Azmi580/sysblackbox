//! Kara kutu geçmiş kayıtlarını okuma, katman birleştirme, boşluk tespiti,
//! piksel tabanlı seyreltme, seçim, anlık teşhis ve belirlenimli demo üretimi.
//!
//! Bu modül GTK içermez; tüm mantık saf işlevlerle yürütülür ve birim testleriyle doğrulanır.

mod demo;
pub mod karsilastirma;
#[cfg(test)]
mod testler;

pub use demo::demo_verisi_uret;
use karsilastirma::KarsilastirmaAraligi;

use std::collections::HashMap;
use std::path::Path;

use ortak::ayar::{Ayar, KaraKutuAyari, TeshisAyari};
use ortak::kayit::{birlestir, dosyalar, ilk_zaman, oku, Deger, GpuKaydi, Katman, Kayit, Program};
use ortak::teshis::ros::{ros_olaylari, RosOlayi};
use ortak::teshis::{teshis, Sonuc};

/// Geçmiş sayfasındaki zaman aralığı seçimi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Aralik {
    Saat1,
    #[default]
    Saat24,
    Gun30,
}

impl Aralik {
    pub fn sure_ms(self) -> u64 {
        match self {
            Aralik::Saat1 => 3_600_000,
            Aralik::Saat24 => 86_400_000,
            Aralik::Gun30 => 30 * 86_400_000,
        }
    }
}

/// Katman bilgisiyle birlikte bir kara kutu kaydı.
#[derive(Debug, Clone, PartialEq)]
pub struct ZamanKaydi {
    pub kayit: Kayit,
    pub katman: Katman,
}

/// Zaman eksenli grafikte çizilecek tek nokta (veya seyreltilmiş sütun).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZamanNoktasi {
    pub zaman_ms: u64,
    pub ort: f64,
    pub tepe: f64,
}

/// Grafik tıklaması veya zaman araması sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecimSonucu {
    Bosluk,
    Kayit(usize),
}

/// Arka plan okuyucu iş parçacığına gönderilen istekler.
#[derive(Debug, Clone, PartialEq)]
pub enum ArkaPlanIstek {
    Yukle {
        istek_no: u64,
        aralik: Aralik,
        ayar: Ayar,
    },
    Karsilastir {
        istek_no: u64,
        aralik: KarsilastirmaAraligi,
        ayar: Ayar,
    },
    Sil {
        istek_no: u64,
    },
    Kapat,
}

/// Bekleyen arka plan isteklerini birleştirir: ardışık `Yukle` ve `Karsilastir`
/// isteklerinden yalnız sonuncusu çalıştırılır, aradaki `Sil` istekleri asla atlanmaz;
/// `Kapat` varsa yalnız `Kapat` döner.
pub fn istekleri_birlestir(
    ilk: ArkaPlanIstek,
    bekleyenler: impl IntoIterator<Item = ArkaPlanIstek>,
) -> Vec<ArkaPlanIstek> {
    let mut cikti = Vec::new();
    let mut son_yukle: Option<ArkaPlanIstek> = None;
    let mut son_karsilastir: Option<ArkaPlanIstek> = None;

    for istek in std::iter::once(ilk).chain(bekleyenler) {
        match istek {
            ArkaPlanIstek::Kapat => return vec![ArkaPlanIstek::Kapat],
            ArkaPlanIstek::Sil { .. } => {
                // Silmeden önceki bekleyen okumalar geçersizdir; silme sırası korunur.
                son_yukle = None;
                son_karsilastir = None;
                cikti.push(istek);
            }
            ArkaPlanIstek::Yukle { .. } => {
                son_yukle = Some(istek);
            }
            ArkaPlanIstek::Karsilastir { .. } => {
                son_karsilastir = Some(istek);
            }
        }
    }

    if let Some(y) = son_yukle {
        cikti.push(y);
    }
    if let Some(k) = son_karsilastir {
        cikti.push(k);
    }
    cikti
}

/// Okuma iş parçacığında tek seferde hazırlanmış geçmiş verisi ve özetleri.
#[derive(Debug, Clone, PartialEq)]
pub struct YuklenenVeri {
    pub kayitlar: Vec<ZamanKaydi>,
    pub ozet: AralikOzeti,
    pub birlesik: Option<Kayit>,
    /// `(gpu_sirasi, gpu_adi)` çiftleri — aynı adlı iki kartı ayrı tutar.
    pub gpu_anahtarlari: Vec<(usize, String)>,
    pub ros_var: bool,
    pub ros_olaylari: Vec<RosOlayi>,
    pub kayit_kapali_notu: bool,
}

/// Geçmiş sayfası veri yükleme durumu.
#[derive(Debug, Clone, PartialEq)]
pub enum GecmisDurumu {
    Veri(YuklenenVeri),
    HicKayitYok,
    KayitKapaliBos,
    DosyalarBozuk,
    AralikBos {
        kayit_kapali_notu: bool,
    },
}

/// Üst sonuç kartında gösterilen özet istatistikleri.
#[derive(Debug, Clone, PartialEq)]
pub struct AralikOzeti {
    pub kaydedilen_ms: u64,
    pub cpu: Option<Deger>,
    pub bellek_yuzde: Option<Deger>,
    pub en_yuksek_sicaklik_c: Option<f64>,
    pub en_yogun_indeks: Option<usize>,
}

/// Seçili an için teşhis sonucu.
#[derive(Debug, Clone, PartialEq)]
pub enum AnTeshisi {
    YetersizKayit,
    NedenYok,
    Sonuclar(Vec<Sonuc>),
}

/// Seçili ana yakın bulunan program örneği.
#[derive(Debug, Clone, PartialEq)]
pub struct YakinProgramlar {
    pub zaman_ms: u64,
    pub programlar: Vec<Program>,
}

/// İki katmandan gelen kayıtları aynı süreyi çift saymadan birleştirir.
///
/// - `Saat1` ve `Saat24`: Ayrıntı katmanı önceliklidir; ilk ayrıntı kaydının
///   başlangıcından öncekiler Özet katmanından tamamlanır.
/// - `Gun30`: Özet katmanı önceliklidir; son özet kaydından sonrakiler (veya
///   hiç özet yoksa tamamı) Ayrıntı katmanından tamamlanır.
pub fn katmanlari_birlestir(
    aralik: Aralik,
    mut ayrinti: Vec<Kayit>,
    mut ozet: Vec<Kayit>,
) -> Vec<ZamanKaydi> {
    ayrinti.sort_by_key(|k| k.zaman_ms);
    ozet.sort_by_key(|k| k.zaman_ms);

    let mut sonuc = Vec::with_capacity(ayrinti.len() + ozet.len());
    match aralik {
        Aralik::Saat1 | Aralik::Saat24 => {
            if let Some(ilk_ayrinti_bas) = ayrinti.first().map(Kayit::baslangic_ms) {
                for k in ozet {
                    if k.zaman_ms <= ilk_ayrinti_bas {
                        sonuc.push(ZamanKaydi {
                            kayit: k,
                            katman: Katman::Ozet,
                        });
                    }
                }
                for k in ayrinti {
                    sonuc.push(ZamanKaydi {
                        kayit: k,
                        katman: Katman::Ayrinti,
                    });
                }
            } else {
                for k in ozet {
                    sonuc.push(ZamanKaydi {
                        kayit: k,
                        katman: Katman::Ozet,
                    });
                }
            }
        }
        Aralik::Gun30 => {
            if let Some(son_ozet_bitis) = ozet.last().map(|k| k.zaman_ms) {
                for k in ozet {
                    sonuc.push(ZamanKaydi {
                        kayit: k,
                        katman: Katman::Ozet,
                    });
                }
                for k in ayrinti {
                    if k.baslangic_ms() >= son_ozet_bitis {
                        sonuc.push(ZamanKaydi {
                            kayit: k,
                            katman: Katman::Ayrinti,
                        });
                    }
                }
            } else {
                for k in ayrinti {
                    sonuc.push(ZamanKaydi {
                        kayit: k,
                        katman: Katman::Ayrinti,
                    });
                }
            }
        }
    }
    sonuc.sort_by_key(|z| z.kayit.zaman_ms);
    sonuc
}

/// Katmana göre iki ardışık kayıt arasında boşluk sayılmayan azami ara (ms).
///
/// Özet kaydının `sure_ms` alanı uykuyu içermez; bu nedenle özet katmanının
/// normal `ozet_araligi_dk` periyodu hoşgörüyle korunur.
pub fn bosluk_esigi_ms(katman: Katman, ayar: &KaraKutuAyari) -> u64 {
    match katman {
        Katman::Ayrinti => {
            let temel = ayar.ayrinti_araligi_sn.max(5).saturating_mul(1_000);
            temel.saturating_mul(3).saturating_add(5_000)
        }
        Katman::Ozet => {
            let temel = ayar.ozet_araligi_dk.max(1).saturating_mul(60_000);
            temel.saturating_mul(2).saturating_add(30_000)
        }
    }
}

/// İki ardışık kayıt arasında uyku/kapalı kalma veya saat geri alımı boşluğu var mı.
pub fn bosluk_var_mi(onceki: &ZamanKaydi, sonraki: &ZamanKaydi, ayar: &KaraKutuAyari) -> bool {
    if sonraki.kayit.zaman_ms < onceki.kayit.zaman_ms {
        return true;
    }
    let ara = sonraki
        .kayit
        .baslangic_ms()
        .saturating_sub(onceki.kayit.zaman_ms);
    let esik = bosluk_esigi_ms(onceki.katman, ayar).max(bosluk_esigi_ms(sonraki.katman, ayar));
    ara > esik
}

/// Kayıtlardan tek bir metrik serisini boşluk ve `None` değerlerinde bölünmüş parçalar halinde çıkarır.
pub fn seriyi_parcala<F>(
    kayitlar: &[ZamanKaydi],
    ayar: &KaraKutuAyari,
    mut al: F,
) -> Vec<Vec<ZamanNoktasi>>
where
    F: FnMut(&Kayit) -> Option<Deger>,
{
    let mut parcalar: Vec<Vec<ZamanNoktasi>> = Vec::new();
    let mut aktif: Vec<ZamanNoktasi> = Vec::new();

    for (i, zk) in kayitlar.iter().enumerate() {
        if i > 0 && bosluk_var_mi(&kayitlar[i - 1], zk, ayar) && !aktif.is_empty() {
            parcalar.push(std::mem::take(&mut aktif));
        }
        match al(&zk.kayit).filter(|d| d.ort.is_finite() && d.tepe.is_finite()) {
            Some(d) => {
                aktif.push(ZamanNoktasi {
                    zaman_ms: zk.kayit.zaman_ms,
                    ort: d.ort,
                    tepe: d.tepe.max(d.ort),
                });
            }
            None => {
                if !aktif.is_empty() {
                    parcalar.push(std::mem::take(&mut aktif));
                }
            }
        }
    }
    if !aktif.is_empty() {
        parcalar.push(aktif);
    }
    parcalar
}

/// Kesintisiz parçaları piksel sütun sayısına göre seyreltir.
///
/// Her parça kendi içinde seyreltilir; böylece farklı parçalar arasındaki boşluk
/// asla kapanmaz, sütun başına ortalama ile birlikte tepe değeri korunur.
pub fn parcalari_seyrelt(
    parcalar: &[Vec<ZamanNoktasi>],
    bas_ms: u64,
    son_ms: u64,
    sutun_sayisi: usize,
) -> (Vec<Vec<ZamanNoktasi>>, bool) {
    let sutun = sutun_sayisi.max(2);
    let aralik = son_ms.saturating_sub(bas_ms).max(1) as f64;
    let mut sonuc = Vec::with_capacity(parcalar.len());
    let mut tepe_ayri = false;

    for parca in parcalar {
        if parca.is_empty() {
            continue;
        }
        let mut cikti: Vec<ZamanNoktasi> = Vec::with_capacity(parca.len().min(sutun));
        let mut mevcut_sutun: Option<usize> = None;
        let mut top_ort = 0.0_f64;
        let mut sayac = 0_usize;
        let mut en_tepe = f64::NEG_INFINITY;
        let mut top_zaman = 0_u128;

        let kapat = |cikti: &mut Vec<ZamanNoktasi>,
                     top_ort: f64,
                     sayac: usize,
                     en_tepe: f64,
                     top_zaman: u128,
                     tepe_ayri: &mut bool| {
            if sayac > 0 {
                let ort = top_ort / sayac as f64;
                if sayac > 1 || (en_tepe - ort).abs() > 0.5 {
                    *tepe_ayri = true;
                }
                cikti.push(ZamanNoktasi {
                    zaman_ms: (top_zaman / sayac as u128) as u64,
                    ort,
                    tepe: en_tepe.max(ort),
                });
            }
        };

        for &n in parca {
            let oran = (n.zaman_ms.saturating_sub(bas_ms) as f64 / aralik).clamp(0.0, 1.0);
            let s = (oran * (sutun - 1) as f64).round() as usize;
            if mevcut_sutun == Some(s) {
                top_ort += n.ort;
                sayac += 1;
                en_tepe = en_tepe.max(n.tepe);
                top_zaman += u128::from(n.zaman_ms);
            } else {
                kapat(
                    &mut cikti,
                    top_ort,
                    sayac,
                    en_tepe,
                    top_zaman,
                    &mut tepe_ayri,
                );
                mevcut_sutun = Some(s);
                top_ort = n.ort;
                sayac = 1;
                en_tepe = n.tepe;
                top_zaman = u128::from(n.zaman_ms);
            }
        }
        kapat(
            &mut cikti,
            top_ort,
            sayac,
            en_tepe,
            top_zaman,
            &mut tepe_ayri,
        );
        if !cikti.is_empty() {
            sonuc.push(cikti);
        }
    }

    (sonuc, tepe_ayri)
}

/// Hedef zamana en yakın kaydı bulur; hedef bir boşluğa denk geliyorsa `Bosluk` döner.
pub fn en_yakin_kayit(
    kayitlar: &[ZamanKaydi],
    hedef_ms: u64,
    ayar: &KaraKutuAyari,
) -> SecimSonucu {
    if kayitlar.is_empty() {
        return SecimSonucu::Bosluk;
    }

    let idx = kayitlar.partition_point(|z| z.kayit.zaman_ms < hedef_ms);

    if let Some(sag) = kayitlar.get(idx) {
        if hedef_ms >= sag.kayit.baslangic_ms() && hedef_ms <= sag.kayit.zaman_ms {
            return SecimSonucu::Kayit(idx);
        }
    }

    if idx == 0 {
        let ilk = &kayitlar[0];
        let fark = ilk.kayit.baslangic_ms().saturating_sub(hedef_ms);
        return if fark <= bosluk_esigi_ms(ilk.katman, ayar) / 2 {
            SecimSonucu::Kayit(0)
        } else {
            SecimSonucu::Bosluk
        };
    }

    if idx >= kayitlar.len() {
        let son_idx = kayitlar.len() - 1;
        let son = &kayitlar[son_idx];
        let fark = hedef_ms.saturating_sub(son.kayit.zaman_ms);
        return if fark <= bosluk_esigi_ms(son.katman, ayar) / 2 {
            SecimSonucu::Kayit(son_idx)
        } else {
            SecimSonucu::Bosluk
        };
    }

    let sol = &kayitlar[idx - 1];
    let sag = &kayitlar[idx];
    if bosluk_var_mi(sol, sag, ayar) {
        return SecimSonucu::Bosluk;
    }

    let sol_fark = hedef_ms.saturating_sub(sol.kayit.zaman_ms);
    let sag_fark = sag.kayit.baslangic_ms().saturating_sub(hedef_ms);
    if sol_fark <= sag_fark {
        SecimSonucu::Kayit(idx - 1)
    } else {
        SecimSonucu::Kayit(idx)
    }
}

/// Ortak zaman ekseni için piksel genişliğine göre üst üste binmeyecek etiket zamanları üretir.
pub fn eksen_etiket_zamanlari(bas_ms: u64, son_ms: u64, genislik_px: i32) -> Vec<u64> {
    if son_ms <= bas_ms || genislik_px < 80 {
        return Vec::new();
    }
    let en_cok = ((genislik_px / 90) as usize).clamp(2, 7);
    let aralik = son_ms - bas_ms;
    (0..en_cok)
        .map(|i| bas_ms + (aralik.saturating_mul(i as u64)) / (en_cok as u64 - 1))
        .collect()
}

/// Bir kayıt için bellek kullanım yüzdesi (`ram / ram_toplam * 100`).
pub fn bellek_yuzde(k: &Kayit) -> Option<Deger> {
    if k.ram_toplam == 0 {
        return None;
    }
    let r = k.ram?;
    let t = k.ram_toplam as f64;
    Some(Deger {
        ort: (r.ort * 100.0 / t).clamp(0.0, 100.0),
        tepe: (r.tepe * 100.0 / t).clamp(0.0, 100.0),
    })
}

/// Kayıt listesi için tüm ağır özet hesaplarını (ve varsa ROS olaylarını) tek seferde paketler.
pub fn yuklenen_veri_hazirla(
    kayitlar: Vec<ZamanKaydi>,
    kayit_kapali_notu: bool,
    teshis_ayari: &TeshisAyari,
) -> YuklenenVeri {
    let ham: Vec<Kayit> = kayitlar.iter().map(|z| z.kayit.clone()).collect();
    let (ozet, birlesik) = aralik_ozeti_ve_birlesik_ham(&kayitlar, &ham);
    let gpu_anahtarlari = gpu_anahtarlari(&kayitlar);
    let ros_var = ham.iter().any(|k| k.ros.is_some());
    let ros_olay_listesi = if ros_var {
        ros_olaylari(&ham, teshis_ayari)
    } else {
        Vec::new()
    };
    YuklenenVeri {
        kayitlar,
        ozet,
        birlesik,
        gpu_anahtarlari,
        ros_var,
        ros_olaylari: ros_olay_listesi,
        kayit_kapali_notu,
    }
}

fn aralik_ozeti_ve_birlesik_ham(
    kayitlar: &[ZamanKaydi],
    ham: &[Kayit],
) -> (AralikOzeti, Option<Kayit>) {
    let birlesik = birlestir(ham);

    let kaydedilen_ms = kayitlar
        .iter()
        .fold(0_u64, |t, z| t.saturating_add(z.kayit.sure_ms));

    let cpu = birlesik.as_ref().and_then(|k| k.cpu);
    let bellek_yuzde_ozet = birlesik.as_ref().and_then(bellek_yuzde);

    let mut en_sicak: Option<f64> = None;
    for z in kayitlar {
        if let Some(c) = z.kayit.cpu_sicaklik_c.filter(|d| d.tepe.is_finite()) {
            en_sicak = Some(en_sicak.map_or(c.tepe, |m| m.max(c.tepe)));
        }
        for g in &z.kayit.gpular {
            if let Some(c) = g.sicaklik_c.filter(|d| d.tepe.is_finite()) {
                en_sicak = Some(en_sicak.map_or(c.tepe, |m| m.max(c.tepe)));
            }
        }
    }

    let en_yogun_indeks = kayitlar
        .iter()
        .enumerate()
        .filter_map(|(i, z)| {
            let c = z.kayit.cpu?;
            c.ort.is_finite().then_some((i, c.ort))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i);

    (
        AralikOzeti {
            kaydedilen_ms,
            cpu,
            bellek_yuzde: bellek_yuzde_ozet,
            en_yuksek_sicaklik_c: en_sicak,
            en_yogun_indeks,
        },
        birlesik,
    )
}

/// Seçilen anda biten, boşluğu aşmayan dilim üzerinden teşhis çalıştırır.
pub fn secilen_an_teshisi(
    kayitlar: &[ZamanKaydi],
    secilen_indeks: usize,
    ayar: &Ayar,
) -> AnTeshisi {
    if secilen_indeks >= kayitlar.len() {
        return AnTeshisi::YetersizKayit;
    }

    let pencere_ms = ayar.teshis.pencere_sn.saturating_mul(1_000);
    let mut bas = secilen_indeks;
    let mut toplanan = kayitlar[secilen_indeks].kayit.sure_ms;

    while bas > 0 && toplanan < pencere_ms {
        if bosluk_var_mi(&kayitlar[bas - 1], &kayitlar[bas], &ayar.kara_kutu) {
            break;
        }
        bas -= 1;
        toplanan = toplanan.saturating_add(kayitlar[bas].kayit.sure_ms);
    }

    let gereken_ms = ayar
        .teshis
        .en_az_sn
        .min(ayar.teshis.pencere_sn)
        .saturating_mul(1_000);
    if toplanan < gereken_ms {
        return AnTeshisi::YetersizKayit;
    }

    let dilim: Vec<Kayit> = kayitlar[bas..=secilen_indeks]
        .iter()
        .map(|z| z.kayit.clone())
        .collect();
    let sonuclar = teshis(&dilim, &ayar.teshis);
    if sonuclar.is_empty() {
        AnTeshisi::NedenYok
    } else {
        AnTeshisi::Sonuclar(sonuclar)
    }
}

/// Seçilen ana en yakın program kaydını bulur.
///
/// Özet katmanında kaydın kendisi kullanılır; ayrıntı katmanında boşluk aşmadan
/// `2 * program_araligi_sn` içindeki en yakın `program_sure_ms > 0` kaydı seçilir.
pub fn yakin_programlar(
    kayitlar: &[ZamanKaydi],
    secilen_indeks: usize,
    ayar: &KaraKutuAyari,
) -> Option<YakinProgramlar> {
    let secilen = kayitlar.get(secilen_indeks)?;
    if secilen.kayit.program_sure_ms > 0 && !secilen.kayit.programlar.is_empty() {
        return Some(YakinProgramlar {
            zaman_ms: secilen.kayit.zaman_ms,
            programlar: secilen.kayit.programlar.clone(),
        });
    }
    if secilen.katman == Katman::Ozet {
        return None;
    }

    let en_uzak_ms = ayar.program_araligi_sn.max(10).saturating_mul(2_000);
    let hedef_ms = secilen.kayit.zaman_ms;
    let mut en_iyi: Option<(u64, usize)> = None;

    let mut i = secilen_indeks;
    while i > 0 {
        if bosluk_var_mi(&kayitlar[i - 1], &kayitlar[i], ayar) {
            break;
        }
        i -= 1;
        let fark = hedef_ms.saturating_sub(kayitlar[i].kayit.zaman_ms);
        if fark > en_uzak_ms {
            break;
        }
        if kayitlar[i].kayit.program_sure_ms > 0 && !kayitlar[i].kayit.programlar.is_empty() {
            en_iyi = Some((fark, i));
            break;
        }
    }

    let mut j = secilen_indeks;
    while j + 1 < kayitlar.len() {
        if bosluk_var_mi(&kayitlar[j], &kayitlar[j + 1], ayar) {
            break;
        }
        j += 1;
        let fark = kayitlar[j].kayit.zaman_ms.saturating_sub(hedef_ms);
        if fark > en_uzak_ms {
            break;
        }
        if kayitlar[j].kayit.program_sure_ms > 0 && !kayitlar[j].kayit.programlar.is_empty() {
            if en_iyi.is_none_or(|(eski, _)| fark < eski) {
                en_iyi = Some((fark, j));
            }
            break;
        }
    }

    let (_, idx) = en_iyi?;
    Some(YakinProgramlar {
        zaman_ms: kayitlar[idx].kayit.zaman_ms,
        programlar: kayitlar[idx].kayit.programlar.clone(),
    })
}

/// Verilen klasörden seçili aralığı okur ve sayfa durumunu sınıflandırır.
pub fn klasorden_yukle(klasor: &Path, aralik: Aralik, simdi_ms: u64, ayar: &Ayar) -> GecmisDurumu {
    let kapali_notu = !ayar.kara_kutu.acik;
    let ayrinti_dosyalar = dosyalar(klasor, Katman::Ayrinti);
    let ozet_dosyalar = dosyalar(klasor, Katman::Ozet);

    if ayrinti_dosyalar.is_empty() && ozet_dosyalar.is_empty() {
        return if ayar.kara_kutu.acik {
            GecmisDurumu::HicKayitYok
        } else {
            GecmisDurumu::KayitKapaliBos
        };
    }

    let bas_ms = simdi_ms.saturating_sub(aralik.sure_ms());
    let ayrinti = oku(klasor, Katman::Ayrinti, bas_ms, simdi_ms);
    let ozet = oku(klasor, Katman::Ozet, bas_ms, simdi_ms);
    let birlesik = katmanlari_birlestir(aralik, ayrinti, ozet);

    if !birlesik.is_empty() {
        return GecmisDurumu::Veri(yuklenen_veri_hazirla(birlesik, kapali_notu, &ayar.teshis));
    }

    let herhangi_saglam = ayrinti_dosyalar
        .iter()
        .chain(&ozet_dosyalar)
        .any(|(_, yol)| ilk_zaman(yol).is_some());

    if herhangi_saglam {
        GecmisDurumu::AralikBos {
            kayit_kapali_notu: kapali_notu,
        }
    } else {
        GecmisDurumu::DosyalarBozuk
    }
}

/// Grafik üzerinde klavye ile gezinme komutları.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KlavyeKomutu {
    Sol,
    Sag,
    SayfaYukari,
    SayfaAsagi,
    Bas,
    Son,
    Temizle,
}

/// Klavye gezinme komutuna göre bir sonraki seçilecek kayıt zamanını (ms) hesaplar.
pub fn klavye_hedef_ms(
    kayitlar: &[ZamanKaydi],
    secim_sonucu: Option<SecimSonucu>,
    secilen_ms: Option<u64>,
    komut: KlavyeKomutu,
    genislik: i32,
) -> Option<u64> {
    let n = kayitlar.len();
    if n == 0 || matches!(komut, KlavyeKomutu::Temizle) {
        return None;
    }
    let sutun = (genislik.max(40) as usize).min(1600);
    let kucuk_adim = (n / sutun).max(1);
    let buyuk_adim = (n / 10).max(5);

    let mevcut_idx = match secim_sonucu {
        Some(SecimSonucu::Kayit(i)) => i.min(n - 1),
        _ => match secilen_ms {
            Some(ms) => kayitlar.partition_point(|z| z.kayit.zaman_ms < ms).min(n - 1),
            None => n - 1,
        },
    };

    let yeni_idx = match komut {
        KlavyeKomutu::Sol => mevcut_idx.saturating_sub(kucuk_adim),
        KlavyeKomutu::Sag => (mevcut_idx + kucuk_adim).min(n - 1),
        KlavyeKomutu::SayfaYukari => mevcut_idx.saturating_sub(buyuk_adim),
        KlavyeKomutu::SayfaAsagi => (mevcut_idx + buyuk_adim).min(n - 1),
        KlavyeKomutu::Bas => 0,
        KlavyeKomutu::Son => n - 1,
        KlavyeKomutu::Temizle => return None,
    };
    Some(kayitlar[yeni_idx].kayit.zaman_ms)
}

/// Kayıt içindeki ekran kartlarını `(aynı_ad_sırası, ad)` anahtarıyla eşler.
///
/// Kart sırası değişse ya da bir kart geçici olarak yok/uykuda olsa bile seri karışmaz;
/// aynı adlı iki kart yine ayrı seriler olarak tutulur.
pub fn gpu_kaydi_bul<'a>(
    gpular: &'a [GpuKaydi],
    ayni_ad_sirasi: usize,
    ad: &str,
) -> Option<&'a GpuKaydi> {
    gpular.iter().filter(|g| g.ad == ad).nth(ayni_ad_sirasi)
}

/// Kayıtlarda görünen benzersiz `(aynı_ad_sırası, ad)` GPU anahtarlarını sırayla döndürür (en çok 4).
pub fn gpu_anahtarlari(kayitlar: &[ZamanKaydi]) -> Vec<(usize, String)> {
    let mut anahtarlar: Vec<(usize, String)> = Vec::new();
    for z in kayitlar {
        let mut sayac: HashMap<&str, usize> = HashMap::new();
        for g in &z.kayit.gpular {
            let sira = *sayac
                .entry(g.ad.as_str())
                .and_modify(|n| *n += 1)
                .or_insert(0);
            if !anahtarlar.iter().any(|(idx, ad)| *idx == sira && ad == &g.ad) {
                anahtarlar.push((sira, g.ad.clone()));
                if anahtarlar.len() >= 4 {
                    return anahtarlar;
                }
            }
        }
    }
    anahtarlar
}
